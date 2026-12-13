// Server/Online: what the online mod does inside the game. It runs as one more script of the hook
// Kerosene uses (a fiber on the game's script thread), and it is independent of Kerosene's menu:
// nothing here needs the menu to be on. The Rust side (crates/vg-online) decides; this file only
// carries it out, one text command at a time:
//
//   TIME <h> <m>                  the game's clock
//   WEATHER <name>                a weather type (am_ is added when the name has none)
//   MONEY <delta>                 pocket cash, up or down
//   NOTICE <text>                 a line in the corner
//   STANDIN <x> <y> <z> <h>       the server's own player, hidden, moved to where the zone is
//   PUPPET <id> <x> <y> <z> <h> [model flags speed weapon vehicle]
//                                 another player's body: made when missing, then walked, turned, armed
//                                 and shot from as the other player does
//   DROP <id>                     a player left
//   SHOW <0|1>                    the server's stand-in and puppets visible, for a look (off by default)
//   PVP <0|1>                     friendly fire: the players' bodies can be hurt (a hit is reported)
//   HURT <from> <amount>          another player hit this one: the damage lands here (own health is own)
//   CROWD <0|1>                   the server's crowd and traffic are what this game shows
//   ENT <p|v> <id> <model> <x> <y> <z> <h> <speed> <flags>
//                                 one figure (ped or vehicle) of the server's crowd
//   ENTCLEAR                      the connection ended: the crowd it sent goes
//   HITENT <id> <amount>          (server) a player hit a figure of the crowd it owns
//
// What it gives the layer, as lines through vg_kero_online_send:
//   POS <x> <y> <z> <h> <model> <flags> <speed> <weapon> <vehicle>   the local player, ten times a second
//   HIT <player> <amount>      a puppet lost health (it is healed at once: health is the victim's own)
//   HITENT <id> <amount>       a figure of the crowd lost health
//   ENT ...                    (server) the figures around the stand-in, five times a second
//
// The numbers are hex for the model keys and the weapon, decimal for the rest.
#include "kerosene.h"

#include <cmath>
#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <unordered_map>
#include <unordered_set>
#include <vector>

extern "C" {
int vg_kero_online_role();                         // 0 off, 1 client, 2 server
int vg_kero_online_poll(char* buf, int cap);       // the next command; its length, 0 when none
void vg_kero_online_send(const char* line);        // a line for the layer
}

namespace {

enum Flag : unsigned { F_VEH = 1, F_SPRINT = 4, F_CROUCH = 8, F_AIM = 16, F_SHOOT = 32, F_DEAD = 64, F_AIR = 128 };

// A body that stands for something that lives in another game: a player, or a figure of the crowd.
struct Actor {
    bool isVeh = false, made = false, dead = false, moving = false;
    Entity e;
    uint64_t model = 0;
    Vector3 t, vel;                      // where it is said to be, and how fast that moves (worked out here)
    float h = 0, speed = 0;
    unsigned flags = 0;
    uint32_t weapon = 0, weaponHave = 0;
    int weaponTries = 0;
    double seen = 0, tSet = 0, lastTask = 0, lastShot = 0;
    int full = 0;                        // its health when whole; a loss from it is a hit
    double ghostAt = 0;                  // a server vehicle: when it last was let pass through the player's vehicle
    uint32_t homeGroup = 0;              // a player's body: the relationship group it was made in
    uint64_t pkModel = 0;                // a player's last car, left where it is (0: none): model and place as reported
    Vector3 pkPos;
    float pkH = 0;
    Entity pkCar;
    bool pkMade = false;
    uint64_t vmodel = 0;                 // a player in a vehicle: the vehicle's model
    Vehicle car;
    bool inCar = false;
    int ride = 0, seat = 0;              // a player riding in another player's vehicle: that player's id + 1 (0: none), and the seat
    Vehicle seated;                      // the vehicle this body was last put into as a rider
    double lastHurt = 0;                 // a player's body: when a hit was last sent for it
    Actor() {
        t.x = t.y = t.z = 0;
        vel = t;
    }
};

std::unordered_map<int, Actor> g_players;
std::unordered_map<uint32_t, Actor> g_crowd;
std::unordered_map<uint32_t, Entity> g_sent;  // server: the figures last sent, by id
std::unordered_set<uint64_t> g_bad;           // models that would not load or be made
bool g_show = false, g_pvp = false, g_crowdOn = true;
int g_role = 0;  // 1 client, 2 server: a client sees the other players' bodies, the server's stay hidden unless SHOW 1
bool g_standInReady = false;
double g_lastReport = 0, g_lastEnt = 0, g_lastSweep = 0, g_shotUntil = 0, g_lastStat = 0;
// The vehicles this player was in or entered lately (the newest first): never swept.
constexpr int kMyCars = 4;
Vehicle g_myCars[kMyCars];
// Metres. The client wipes its own crowd inside kWipe of the player, and makes the server's figures inside the same
// distance, so that the two cover the same ground (no local figure beside a server's one, no hole between them). The
// server's game reports a ring wider than that, from the stand-in (which sits up to a zone's half width from a player).
constexpr int kShotDamage = 25;  // a shot that hits a player's body when the game gives no damage
constexpr float kWipe = 180.0f;
constexpr float kServerRadius = 260.0f;
constexpr float kMakeSlack = 25.0f;  // a made figure goes away only this much further out: no flicker at the edge
unsigned g_skippedFar = 0;
uint32_t g_wthSent = 0, g_wthWant = 0;  // server: the weather last reported; client: the weather the server's game is in
int g_clockDrift = 0;                   // client: the server's clock less this one's, in game seconds, at the last look
double g_lastWorld = 0, g_lastKeep = 0;
constexpr int kClockSlack = 150;       // game seconds: a clock further off than this is set to the server's
unsigned g_entRecv = 0, g_entSent = 0, g_swept = 0, g_spared = 0;  // counted for the line every ten seconds
constexpr int kFull = 100000;
constexpr double kStale = 3.0;  // a figure not heard of for this long is gone

std::vector<std::string> words(const char* text) {
    std::vector<std::string> out;
    std::string cur;
    for (const char* p = text;; ++p) {
        if (*p == ' ' || *p == 0) {
            if (!cur.empty()) out.push_back(cur);
            cur.clear();
            if (*p == 0) break;
        } else {
            cur += *p;
        }
    }
    return out;
}

Vector3 vec(float x, float y, float z) {
    Vector3 v;
    v.x = x;
    v.y = y;
    v.z = z;
    return v;
}

float dist(Vector3 a, Vector3 b) {
    const float dx = a.x - b.x, dy = a.y - b.y, dz = a.z - b.z;
    return std::sqrt(dx * dx + dy * dy + dz * dz);
}

Vector3 coordsOf(const Entity& e) { return ENTITY::GET_ENTITY_COORDS(e, TRUE); }

float dist2(Vector3 a, Vector3 b) {
    const float dx = a.x - b.x, dy = a.y - b.y;
    return std::sqrt(dx * dx + dy * dy);
}

// A handle is two words (a, b) and its first alone is not unique: the figures of a whole crowd had one id. Both, mixed.
uint32_t netId(const Entity& e) {
    uint64_t h = e.a * 0x9E3779B97F4A7C15ull ^ (e.b + 0x7F4A7C159E3779B9ull) * 0xC2B2AE3D27D4EB4Full;
    h ^= h >> 29;
    h *= 0xBF58476D1CE4E5B9ull;
    h ^= h >> 32;
    return static_cast<uint32_t>(h & 0x7fffffffu);
}

uint64_t hex(const std::string& s) { return std::strtoull(s.c_str(), nullptr, 16); }

void send(const char* fmt, ...) {
    char buf[384];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(buf, sizeof buf, fmt, ap);
    va_end(ap);
    vg_kero_online_send(buf);
}

bool isOurs(const Entity& e) {
    for (const auto& kv : g_players)
        if (kv.second.e == e || kv.second.car == e || (kv.second.pkMade && kv.second.pkCar == e)) return true;
    for (const auto& kv : g_crowd)
        if (kv.second.e == e) return true;
    return false;
}

void hide(Entity p, bool visible) { ENTITY::SET_ENTITY_VISIBLE(p, visible ? TRUE : FALSE); }

// ---- the world's settings ---------------------------------------------------------------------------

void setClock(int h, int m) {
    if (h < 0 || h > 23 || m < 0 || m > 59) {
        util::log("online: the time %d:%d is not a time", h, m);
        return;
    }
    CLOCK::SET_CLOCK_TIME(h, m, 0, FALSE);
    util::log("online: clock set to %02d:%02d", h, m);
}

void setWeather(const std::string& name) {
    std::string n = util::lower(name);
    if (n == "sun") n = "sunny";
    if (n == "storm") n = "thunder_storm";
    if (weather::applyName(n) || weather::applyName("am_" + n)) {
        util::log("online: weather set to %s", n.c_str());
    } else {
        util::log("online: no weather called %s", n.c_str());
    }
}

// The weather the server's game is in: set now and kept, and the game's own weather update stopped on this client (the
// server drives it; the same call Kerosene's Keep This Weather makes). Called again every few seconds, in case it is lifted.
void followWeather(uint32_t hash, bool announce) {
    if (!hash) return;
    constexpr uint64_t kSetWeather = 0x01F6A4A5A6E8B0E5ull;
    constexpr uint64_t kFrozen = 0x247EEB5028B53208ull;
    if (g_wthWant != hash || announce) {
        vh::invoke<void>(kSetWeather, hash, 1, 1, 0, 0.0f, 2, 0);  // now, persistent, clouds too
        util::log("online: weather follows the server: %08x", hash);
    }
    g_wthWant = hash;
    vh::invoke<void>(kFrozen, 1);
}

// The server's clock (hours, minutes, seconds): this one is set to it when it is further off than the slack.
void syncClock(int h, int m, int s) {
    const int mine = CLOCK::GET_CLOCK_HOURS() * 3600 + CLOCK::GET_CLOCK_MINUTES() * 60 + CLOCK::GET_CLOCK_SECONDS();
    int diff = (h * 3600 + m * 60 + s) - mine;
    while (diff > 43200) diff -= 86400;
    while (diff < -43200) diff += 86400;
    g_clockDrift = diff;
    if (std::abs(diff) > kClockSlack) {
        CLOCK::SET_CLOCK_TIME(h, m, s, FALSE);
        util::log("online: the clock was %d game seconds off the server's: set to %02d:%02d:%02d", diff, h, m, s);
    }
}

void addMoney(int64_t delta) {
    int64_t before = 0, after = 0;
    wallet::Result r;
    if (delta >= 0) {
        r = wallet::add(delta, &before, &after);
    } else {
        int64_t cash = 0;
        r = wallet::read(&cash);
        if (r == wallet::Result::Ok) r = wallet::set(std::max<int64_t>(1, cash + delta), &before, &after);
    }
    util::log("online: money %+lld: %s (%lld -> %lld)", static_cast<long long>(delta), wallet::text(r),
              static_cast<long long>(before), static_cast<long long>(after));
}

// ---- bodies -----------------------------------------------------------------------------------------

bool makeBody(Actor& a, bool veh, uint64_t key, Vector3 pos, float h) {
    if (key == 0 || g_bad.count(key)) return false;
    if (!game::loadModel(key, 1500)) {
        g_bad.insert(key);
        util::log("online: model %llx did not load", static_cast<unsigned long long>(key));
        return false;
    }
    Entity ent;
    const bool ok = veh ? game::createVehicle(key, pos, h, &ent) : game::createPed(key, pos, h, &ent);
    if (!ok || !ent.valid()) {
        g_bad.insert(key);
        util::log("online: model %llx was not made", static_cast<unsigned long long>(key));
        return false;
    }
    a.e = ent;
    a.made = true;
    a.model = key;
    a.full = 0;
    return true;
}

void removeBody(Actor& a) {
    if (a.pkMade) {
        Entity parked = a.pkCar;
        game::deleteEntity(parked);
        a.pkMade = false;
        a.pkCar = Entity();
    }
    if (a.inCar) {
        Entity car = a.car;
        game::deleteEntity(car);
        a.inCar = false;
        a.car = Entity();
    }
    if (a.made) {
        Entity e = a.e;
        game::deleteEntity(e);
    }
    a.made = false;
    a.dead = false;
    a.moving = false;
    a.weaponHave = 0;
    a.weaponTries = 0;
}

// A player's body for the others. With friendly fire on it stands in a relationship group of ours (VG_ONLINE_FOES) that
// hates the player's group: the game gives no lock-on, no aim and no damage against a friend, and the body (made in the
// player's own model) is in the player's own group. With it off the body goes back to the group it was made in. The
// hashes are logged.
void puppetSide(Actor& a) {
    if (g_role != 1 || !a.made) return;
    static uint32_t foes = 0;  // a relationship group of ours that hates the player's: made once
    static bool tried = false;
    const Ped me = PLAYER::PLAYER_PED_ID();
    const uint32_t mine = me.valid() ? static_cast<uint32_t>(PED::GET_PED_RELATIONSHIP_GROUP_HASH(me)) : 0;
    if (!tried && mine) {
        tried = true;
        static const char kName[] = "VG_ONLINE_FOES";
        uint32_t h = 0;
        const bool ok = vh::invoke<BOOL>(0xD6A6DBC9C781CF9Aull, reinterpret_cast<uint64_t>(kName), reinterpret_cast<uint64_t>(&h)) != 0;
        foes = h ? h : util::joaat(kName);
        PED::SET_RELATIONSHIP_BETWEEN_GROUPS(5, foes, mine);  // 5: hate, both ways
        PED::SET_RELATIONSHIP_BETWEEN_GROUPS(5, mine, foes);
        util::log("online: a group of foes for the players' bodies: made %d, hash %08x, the player's group %08x", ok ? 1 : 0, foes, mine);
    }
    const bool first = a.homeGroup == 0;
    if (first) a.homeGroup = PED::GET_PED_RELATIONSHIP_GROUP_HASH(a.e);
    const uint32_t want = (g_pvp && foes) ? foes : a.homeGroup;
    PED::SET_PED_RELATIONSHIP_GROUP_HASH(a.e, want);
    ENTITY::SET_ENTITY_CAN_BE_TARGETED_WITHOUT_LOS(a.e, TRUE);
    if (g_pvp) {
        ENTITY::SET_ENTITY_CAN_BE_DAMAGED(a.e, TRUE);
        ENTITY::SET_ENTITY_CAN_BE_DAMAGED_BY_RELATIONSHIP_GROUP(a.e, TRUE, mine);
    }
    if (first || g_pvp)
        util::log("online: a player's body: group was %08x, wanted %08x, now %08x", a.homeGroup, want,
                  static_cast<uint32_t>(PED::GET_PED_RELATIONSHIP_GROUP_HASH(a.e)));
}

void setupPed(Actor& a, bool player) {
    ENTITY::SET_ENTITY_MAX_HEALTH(a.e, kFull);
    ENTITY::SET_ENTITY_HEALTH(a.e, kFull, Entity(), FALSE, FALSE);
    PED::SET_BLOCKING_OF_NON_TEMPORARY_EVENTS(a.e, TRUE);
    // The server's bodies only stand for the players; a client's can be hurt when friendly fire is on.
    ENTITY::SET_ENTITY_INVINCIBLE(a.e, (g_role == 2 || (player && !g_pvp)) ? TRUE : FALSE);
    hide(a.e, g_role == 1 || g_show);
    if (player) puppetSide(a);
}

// Where the figure is said to be now: the new place, and how fast that has been moving.
void aim(Actor& a, Vector3 p, float h, float speed, unsigned flags, double now) {
    const double dt = now - a.tSet;
    if (a.tSet > 0 && dt > 0.02) {
        const float k = static_cast<float>(1.0 / std::min(dt, 1.0));
        Vector3 v = vec((p.x - a.t.x) * k, (p.y - a.t.y) * k, (p.z - a.t.z) * k);
        a.vel = vec(a.vel.x + (v.x - a.vel.x) * 0.5f, a.vel.y + (v.y - a.vel.y) * 0.5f, a.vel.z + (v.z - a.vel.z) * 0.5f);
    }
    if (a.tSet == 0 || dt > 0.02) a.tSet = now;
    a.t = p;
    a.h = h;
    a.speed = speed;
    a.flags = flags;
    a.seen = now;
}

void equip(Actor& a) {
    if (g_role != 1 || a.weapon == 0 || a.weapon == a.weaponHave || a.weaponTries >= 3) return;
    ++a.weaponTries;
    if (!WEAPON::HAS_PED_GOT_WEAPON(a.e, a.weapon, 0, FALSE)) weapons::giveTo(a.e, a.weapon);
    WEAPON::SET_CURRENT_PED_WEAPON(a.e, a.weapon, TRUE, 0, FALSE, FALSE, 0);
    a.weaponHave = a.weapon;
    a.weaponTries = 0;
}

void shoot(Actor& a, double now) {
    if (g_role != 1 || !(a.flags & F_SHOOT) || now - a.lastShot < 0.15) return;
    const uint32_t w = a.weaponHave ? a.weaponHave : a.weapon;
    if (w == 0) return;
    a.lastShot = now;
    const Vector3 from0 = coordsOf(a.e);
    const Vector3 fwd = ENTITY::GET_ENTITY_FORWARD_VECTOR(a.e);
    const Vector3 from = vec(from0.x + fwd.x * 0.6f, from0.y + fwd.y * 0.6f, from0.z + 0.4f);
    const Vector3 to = vec(from0.x + fwd.x * 60.0f, from0.y + fwd.y * 60.0f, from0.z + 0.4f + fwd.z * 60.0f);
    MISC::SHOOT_SINGLE_BULLET_BETWEEN_COORDS(from, to, g_pvp ? 1 : 0, TRUE, w, a.e, TRUE, -1.0f, FALSE);
}

// The vehicle the player is in or enters goes to the front of the ring of the last few (a vehicle already in it moves up).
void noteCar(const Vehicle& cur) {
    if (!cur.valid() || (g_myCars[0].valid() && g_myCars[0] == cur)) return;
    int at = kMyCars - 1;
    for (int i = 0; i < kMyCars; ++i)
        if (g_myCars[i].valid() && g_myCars[i] == cur) at = i;
    for (int i = at; i > 0; --i) g_myCars[i] = g_myCars[i - 1];
    g_myCars[0] = cur;
}

// A figure that is not in a vehicle: damage seen, then walked to where it is said to be.
void stepPed(Actor& a, int id, bool player, double now) {
    if (a.flags & F_DEAD) {
        if (!a.dead) {
            a.dead = true;
            ENTITY::SET_ENTITY_HEALTH(a.e, 0, Entity(), FALSE, FALSE);
        }
        return;
    }
    if (a.dead) {  // alive again: a new body at the next word of it
        removeBody(a);
        return;
    }
    if (g_role == 1 && (!player || g_pvp)) {
        const int hp = ENTITY::GET_ENTITY_HEALTH(a.e);
        if (a.full == 0) {
            a.full = hp > 0 ? hp : 0;
        } else if (hp < a.full) {
            const int dmg = std::min(a.full - hp, 2000);
            if (ENTITY::IS_ENTITY_DEAD(a.e)) PED::RESURRECT_PED(a.e);
            ENTITY::SET_ENTITY_HEALTH(a.e, a.full, Entity(), FALSE, FALSE);
            if (player) {
                a.lastHurt = now;
                send("HIT %d %d", id, dmg);
            }
            else send("HITENT %d %d", id, dmg);
            util::log("online: hit %s %d for %d", player ? "player" : "figure", id, dmg);
        }
    }
    // The game gives no damage to a body it counts as a friend, whatever group it is put in. A shot of this player's that
    // is aimed at the body counts as a hit all the same (a fixed damage; the game's own, when it does damage, is the other path).
    if (g_role == 1 && player && g_pvp && now - a.lastHurt > 0.25) {
        const Ped me = PLAYER::PLAYER_PED_ID();
        if (me.valid() && PED::IS_PED_SHOOTING(me)) {
            const Entity aimed = game::aimedEntity();
            if (aimed.valid() && aimed == a.e) {
                a.lastHurt = now;
                send("HIT %d %d", id, kShotDamage);
                util::log("online: shot at player %d: a hit of %d (the game gave no damage)", id, kShotDamage);
            }
        }
    }
    equip(a);
    shoot(a, now);
    const Vector3 cur = coordsOf(a.e);
    const float d = dist(cur, a.t);
    if (d > 12.0f) {
        ENTITY::SET_ENTITY_COORDS(a.e, a.t, FALSE, FALSE, FALSE, FALSE, 0.0f);
        ENTITY::SET_ENTITY_HEADING(a.e, a.h);
        a.moving = false;
        return;
    }
    if (a.speed < 0.4f) {
        if (d > 0.7f) {
            if (now - a.lastTask > 0.4) {
                a.lastTask = now;
                TASK::TASK_GO_TO_COORD_ANY_MEANS(a.e, a.t, 1.0f, Entity(), FALSE, 0, 0.0f);
                a.moving = true;
            }
        } else {
            if (a.moving) {
                TASK::CLEAR_PED_TASKS(a.e, FALSE, FALSE);
                a.moving = false;
            }
            ENTITY::SET_ENTITY_HEADING(a.e, a.h);
        }
    } else if (now - a.lastTask > 0.25) {
        a.lastTask = now;
        const float ahead = 0.35f;
        const Vector3 pred = vec(a.t.x + a.vel.x * ahead, a.t.y + a.vel.y * ahead, a.t.z);
        const float spd = a.speed < 1.8f ? 1.0f : (a.speed < 4.8f ? 2.0f : 3.0f);
        TASK::TASK_GO_TO_COORD_ANY_MEANS(a.e, pred, spd, Entity(), FALSE, 0, 0.0f);
        a.moving = true;
    }
}

// A vehicle follows where it is said to be by the game's own physics: its velocity is the reported one plus a pull toward
// the place (so the wheels, the suspension and the other bodies keep working), its heading turns a part of the way each
// frame. Only a miss of more than 12 m, or a first sight, is a teleport.
void stepCar(const Entity& car, const Actor& a, double now) {
    const float ahead = static_cast<float>(std::min(now - a.tSet, 0.5));
    const Vector3 want = vec(a.t.x + a.vel.x * ahead, a.t.y + a.vel.y * ahead, a.t.z + a.vel.z * ahead);
    const Vector3 cur = coordsOf(car);
    const float miss = dist(cur, want);
    if (miss > 12.0f) {
        ENTITY::SET_ENTITY_COORDS_NO_OFFSET(car, want, FALSE, FALSE, FALSE, 0.0f);
        ENTITY::SET_ENTITY_HEADING(car, a.h);
        ENTITY::SET_ENTITY_VELOCITY(car, a.vel);
        return;
    }
    // The pull closes the gap in about 0.4 s; the car is let be within half a metre (no shake at rest).
    const float k = miss < 0.5f ? 0.0f : 2.5f;
    ENTITY::SET_ENTITY_VELOCITY(car, vec(a.vel.x + (want.x - cur.x) * k, a.vel.y + (want.y - cur.y) * k, a.vel.z + (want.z - cur.z) * k));
    float dh = a.h - ENTITY::GET_ENTITY_HEADING(car);
    while (dh > 180.0f) dh -= 360.0f;
    while (dh < -180.0f) dh += 360.0f;
    if (std::fabs(dh) > 1.0f) ENTITY::SET_ENTITY_HEADING(car, ENTITY::GET_ENTITY_HEADING(car) + dh * 0.25f);
}

// A player's last car, where the player left it: a same-model car held there for the others to see (kept while its
// owner is out of it and within this client's ground; the one in use is the player's own, below).
void stepParked(Actor& a, int id) {
    const Ped me = PLAYER::PLAYER_PED_ID();
    const bool want = g_role == 1 && a.pkModel && !a.inCar && !(a.flags & F_VEH) && me.valid() &&
                      dist2(a.pkPos, coordsOf(me)) < kWipe + 25.0f;
    if (a.pkMade && !game::exists(a.pkCar)) a.pkMade = false;
    if (a.pkMade && (!want || dist(coordsOf(a.pkCar), a.pkPos) > 4.0f)) {  // entered, taken away or parked elsewhere
        Entity parked = a.pkCar;
        game::deleteEntity(parked);
        a.pkMade = false;
        a.pkCar = Entity();
    }
    if (!want || a.pkMade) return;
    Actor tmp;
    if (makeBody(tmp, true, a.pkModel, a.pkPos, a.pkH)) {
        a.pkCar = tmp.e;
        a.pkMade = true;
        hide(a.pkCar, true);
        ENTITY::FREEZE_ENTITY_POSITION(a.pkCar, TRUE);
        util::log("online: player %d's car is parked", id);
    }
}

void stepPlayer(Actor& a, int id, double now) {
    stepParked(a, id);
    if (!a.made) return;
    if (!game::exists(a.e)) {
        a.made = false;
        return;
    }
    // A player riding in another player's vehicle sits in that vehicle (the owner's own, or its stand-in here), and no vehicle
    // is made for the rider: the rider's vehicle word is the same vehicle.
    if (a.ride > 0 && !(a.flags & F_DEAD)) {
        Vehicle rv;
        auto owner = g_players.find(a.ride - 1);
        if (owner != g_players.end()) {
            if (owner->second.inCar && game::exists(owner->second.car)) rv = owner->second.car;
        } else {
            rv = game::vehicle();  // no body for it here: the vehicle is this player's own
        }
        if (a.inCar) {
            Entity car = a.car;
            game::deleteEntity(car);
            a.inCar = false;
            a.car = Entity();
        }
        if (rv.valid()) {
            if (!(a.seated.valid() && a.seated == rv)) {
                PED::SET_PED_INTO_VEHICLE(a.e, rv, a.seat);
                a.seated = rv;
                util::log("online: player %d rides with player %d (seat %d)", id, a.ride - 1, a.seat);
            }
            return;
        }
        a.seated = Vehicle();
        stepPed(a, id, true, now);
        return;
    }
    if (a.seated.valid()) {  // got out
        a.seated = Vehicle();
        TASK::CLEAR_PED_TASKS_IMMEDIATELY(a.e, FALSE, FALSE);
        ENTITY::SET_ENTITY_COORDS(a.e, a.t, FALSE, FALSE, FALSE, FALSE, 0.0f);
    }
    if ((a.flags & F_VEH) && a.vmodel && !(a.flags & F_DEAD)) {
        if (!a.inCar) {
            Actor tmp;
            if (makeBody(tmp, true, a.vmodel, a.t, a.h)) {
                a.car = tmp.e;
                a.inCar = true;
                PED::SET_PED_INTO_VEHICLE(a.e, a.car, -1);
                hide(a.car, g_role == 1 || g_show);
                util::log("online: player %d is in a vehicle", id);
            }
        }
        if (a.inCar) {
            if (!game::exists(a.car)) {
                a.inCar = false;
                return;
            }
            stepCar(a.car, a, now);
            return;
        }
    } else if (a.inCar) {
        Entity car = a.car;
        game::deleteEntity(car);
        a.inCar = false;
        a.car = Entity();
        ENTITY::SET_ENTITY_COORDS(a.e, a.t, FALSE, FALSE, FALSE, FALSE, 0.0f);
    }
    stepPed(a, id, true, now);
}

// ---- commands ---------------------------------------------------------------------------------------

// The server's own player is the zone's observer: it stays where the zone is, unseen.
void standIn(float x, float y, float z, float h) {
    const Ped me = PLAYER::PLAYER_PED_ID();
    if (!me.valid()) return;
    if (!g_standInReady) {
        g_standInReady = true;
        ENTITY::SET_ENTITY_INVINCIBLE(me, TRUE);
        ENTITY::FREEZE_ENTITY_POSITION(me, TRUE);
        util::log("online: the stand-in player is the game's own player, hidden and held in place");
    }
    hide(me, g_show);
    ENTITY::SET_ENTITY_COORDS(me, vec(x, y, z), FALSE, FALSE, FALSE, FALSE, 0.0f);
    ENTITY::SET_ENTITY_HEADING(me, h);
}

// PUPPET <id> x y z h [model flags speed weapon vehicle]
void puppet(const std::vector<std::string>& w, double now) {
    auto f = [&](size_t i) { return i < w.size() ? static_cast<float>(atof(w[i].c_str())) : 0.0f; };
    const int id = atoi(w[1].c_str());
    const Vector3 p = vec(f(2), f(3), f(4));
    Actor& a = g_players[id];
    const uint64_t model = w.size() > 6 ? hex(w[6]) : 0;
    const unsigned flags = w.size() > 7 ? static_cast<unsigned>(atoi(w[7].c_str())) : 0;
    a.weapon = w.size() > 9 ? static_cast<uint32_t>(hex(w[9])) : 0;
    a.vmodel = w.size() > 10 ? hex(w[10]) : 0;
    a.pkModel = w.size() > 15 ? hex(w[11]) : 0;
    if (a.pkModel) {
        a.pkPos = vec(f(12), f(13), f(14));
        a.pkH = f(15);
    }
    a.ride = w.size() > 17 ? std::max(0, atoi(w[16].c_str())) : 0;
    a.seat = w.size() > 17 ? std::clamp(atoi(w[17].c_str()), -1, 6) : 0;
    aim(a, p, f(5), w.size() > 8 ? f(8) : 0.0f, flags, now);
    if (a.made && model && model != a.model) removeBody(a);  // it changed into someone else
    if (!a.made) {
        uint64_t key = model;
        if (key == 0 || g_bad.count(key)) key = util::modelKey("player_story000_00");
        if (!makeBody(a, false, key, p, a.h)) return;
        setupPed(a, true);
        util::log("online: puppet %d made", id);
    }
}

void drop(int id) {
    auto it = g_players.find(id);
    if (it == g_players.end()) return;
    removeBody(it->second);
    g_players.erase(it);
    util::log("online: puppet %d removed", id);
}

void clearCrowd() {
    for (auto& kv : g_crowd) removeBody(kv.second);
    g_crowd.clear();
}

void setPvp(bool on) {
    g_pvp = on;
    for (auto& kv : g_players)
        if (kv.second.made) {
            ENTITY::SET_ENTITY_INVINCIBLE(kv.second.e, (g_role == 2 || !on) ? TRUE : FALSE);
            puppetSide(kv.second);
        }
    util::log("online: friendly fire %s", on ? "on" : "off");
}

// Another player hit this one: the damage lands here, because a player is its own authority over its health.
void hurt(int from, int amount) {
    const Ped me = PLAYER::PLAYER_PED_ID();
    if (!me.valid() || amount <= 0) return;
    const int before = ENTITY::GET_ENTITY_HEALTH(me);
    Entity by;
    auto it = g_players.find(from);
    if (it != g_players.end() && it->second.made) by = it->second.e;
    PED::APPLY_DAMAGE_TO_PED(me, amount, 0, by, FALSE, 0);
    util::log("online: hurt %d by player %d (health %d -> %d)", amount, from, before, ENTITY::GET_ENTITY_HEALTH(me));
}

// ENT <p|v> <id> <model> x y z h speed flags
void ent(const std::vector<std::string>& w, double now) {
    if (g_role != 1 || !g_crowdOn || w.size() < 10) return;
    const uint32_t id = static_cast<uint32_t>(strtoul(w[2].c_str(), nullptr, 10));
    auto f = [&](size_t i) { return static_cast<float>(atof(w[i].c_str())); };
    ++g_entRecv;
    Actor& a = g_crowd[id];
    a.isVeh = w[1] == "v";
    const uint64_t model = hex(w[3]);
    if (a.made && model != a.model) removeBody(a);
    a.model = model;
    aim(a, vec(f(4), f(5), f(6)), f(7), f(8), static_cast<unsigned>(atoi(w[9].c_str())), now);
}

// A server hits a figure of its own crowd for a client.
void hitCrowd(uint32_t id, int amount) {
    auto it = g_sent.find(id);
    if (it == g_sent.end() || amount <= 0) return;
    Entity e = it->second;
    if (!game::exists(e)) return;
    PED::APPLY_DAMAGE_TO_PED(e, amount, 0, Entity(), FALSE, 0);
}

void run(const char* line, double now) {
    const std::vector<std::string> w = words(line);
    if (w.empty()) return;
    const std::string& c = w[0];
    auto f = [&](size_t i) { return i < w.size() ? static_cast<float>(atof(w[i].c_str())) : 0.0f; };
    if (c == "TIME" && w.size() >= 3) setClock(atoi(w[1].c_str()), atoi(w[2].c_str()));
    else if (c == "WEATHER" && w.size() >= 2) setWeather(w[1]);
    else if (c == "WEATHERH" && w.size() >= 2 && g_role == 1) followWeather(static_cast<uint32_t>(hex(w[1])), true);
    else if (c == "CLOCK" && w.size() >= 4 && g_role == 1) syncClock(atoi(w[1].c_str()), atoi(w[2].c_str()), atoi(w[3].c_str()));
    else if (c == "MONEY" && w.size() >= 2) addMoney(atoll(w[1].c_str()));
    else if (c == "NOTICE" && std::strlen(line) > 7) util::notify("%s", line + 7);
    else if (c == "STANDIN" && w.size() >= 5) standIn(f(1), f(2), f(3), f(4));
    else if (c == "PUPPET" && w.size() >= 6) puppet(w, now);
    else if (c == "DROP" && w.size() >= 2) drop(atoi(w[1].c_str()));
    else if (c == "SHOW" && w.size() >= 2) g_show = w[1] == "1";
    else if (c == "PVP" && w.size() >= 2) setPvp(w[1] == "1");
    else if (c == "HURT" && w.size() >= 3) hurt(atoi(w[1].c_str()), atoi(w[2].c_str()));
    else if (c == "CROWD" && w.size() >= 2) {
        g_crowdOn = w[1] == "1";
        if (!g_crowdOn) clearCrowd();
        util::log("online: the server's crowd %s", g_crowdOn ? "on" : "off");
    } else if (c == "ENT") ent(w, now);
    else if (c == "ENTCLEAR") clearCrowd();
    else if (c == "HITENT" && w.size() >= 3) hitCrowd(static_cast<uint32_t>(strtoul(w[1].c_str(), nullptr, 10)), atoi(w[2].c_str()));
    else util::log("online: a command this build does not know: %s", line);
}

// ---- the loops --------------------------------------------------------------------------------------

// The client tells where its player is and what it does.
void report(double now) {
    if (now - g_lastReport < 0.1) return;
    g_lastReport = now;
    const Ped me = PLAYER::PLAYER_PED_ID();
    if (!me.valid()) return;
    if (PED::IS_PED_SHOOTING(me)) g_shotUntil = now + 0.3;
    const Vehicle car = game::vehicle();
    const bool inCar = car.valid();
    const Entity body = inCar ? car : me;
    const Vector3 p = coordsOf(body);
    unsigned flags = 0;
    if (inCar) flags |= F_VEH;
    if (TASK::IS_PED_SPRINTING(me)) flags |= F_SPRINT;
    if (PED::IS_PED_DUCKING(me)) flags |= F_CROUCH;
    if (PLAYER::IS_PLAYER_FREE_AIMING(game::player())) flags |= F_AIM;
    if (now < g_shotUntil) flags |= F_SHOOT;
    if (ENTITY::IS_ENTITY_DEAD(me)) flags |= F_DEAD;
    if (PED::IS_PED_JUMPING(me) || PED::IS_PED_FALLING(me)) flags |= F_AIR;
    alignas(16) uint64_t cur[2] = {};
    WEAPON::GET_CURRENT_PED_WEAPON(me, reinterpret_cast<Any>(cur), 0, FALSE);
    noteCar(car);
    // The last car, when the player is out of it and it is still there: model, place, heading (0 and zeros: none).
    unsigned long long pkModel = 0;
    Vector3 pk = vec(0, 0, 0);
    float pkH = 0;
    if (!inCar && g_myCars[0].valid() && game::exists(g_myCars[0])) {
        pkModel = static_cast<unsigned long long>(game::modelOf(g_myCars[0]));
        pk = coordsOf(g_myCars[0]);
        pkH = ENTITY::GET_ENTITY_HEADING(g_myCars[0]);
    }
    // In another player's vehicle (the stand-in of it here): who, and in which seat, so that player's client seats this
    // body in its own vehicle instead of making another.
    int ride = 0, seat = 0;
    if (inCar)
        for (const auto& kv : g_players)
            if (kv.second.inCar && kv.second.car.valid() && kv.second.car == car) {
                ride = kv.first + 1;
                for (int s = -1; s < 6; ++s)
                    if (VEHICLE::GET_PED_IN_VEHICLE_SEAT(car, s) == me) {
                        seat = s;
                        break;
                    }
                break;
            }
    send("POS %.2f %.2f %.2f %.3f %llx %u %.2f %x %llx %llx %.2f %.2f %.2f %.3f %d %d", p.x, p.y, p.z, ENTITY::GET_ENTITY_HEADING(body),
         static_cast<unsigned long long>(game::modelOf(me)), flags, ENTITY::GET_ENTITY_SPEED(body), static_cast<uint32_t>(cur[0]),
         inCar ? static_cast<unsigned long long>(game::modelOf(car)) : 0ull, pkModel, pk.x, pk.y, pk.z, pkH, ride, seat);
}

// The server tells which figures are around its stand-in.
void emitCrowd(double now) {
    if (now - g_lastEnt < 0.2) return;
    g_lastEnt = now;
    g_sent.clear();
    for (const Ped& p : game::nearbyPeds(kServerRadius, 70)) {
        if (isOurs(p) || PED::GET_VEHICLE_PED_IS_USING(p, FALSE).valid()) continue;
        const Vector3 c = coordsOf(p);
        unsigned flags = 0;
        if (ENTITY::IS_ENTITY_DEAD(p)) flags |= F_DEAD;
        if (TASK::IS_PED_SPRINTING(p)) flags |= F_SPRINT;
        const uint32_t id = netId(p);
        g_sent[id] = p;
        ++g_entSent;
        send("ENT p %u %llx %.2f %.2f %.2f %.3f %.2f %u", id, static_cast<unsigned long long>(game::modelOf(p)), c.x, c.y, c.z,
             ENTITY::GET_ENTITY_HEADING(p), ENTITY::GET_ENTITY_SPEED(p), flags);
    }
    for (const Vehicle& v : game::nearbyVehicles(kServerRadius, 40)) {
        if (isOurs(v)) continue;
        const Vector3 c = coordsOf(v);
        const uint32_t id = netId(v);
        ++g_entSent;
        send("ENT v %u %llx %.2f %.2f %.2f %.3f %.2f 0", id, static_cast<unsigned long long>(game::modelOf(v)), c.x, c.y, c.z,
             ENTITY::GET_ENTITY_HEADING(v), ENTITY::GET_ENTITY_SPEED(v));
    }
}

// A client that gets the server's crowd shows no crowd of its own: none made, and what is left goes.
void suppress(double now, bool active) {
    if (!active) return;
    PED::SET_PED_DENSITY_MULTIPLIER_THIS_FRAME(0.0f);
    PED::SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME(0.0f);
    VEHICLE::SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(0.0f);
    VEHICLE::SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(0.0f);
    VEHICLE::SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME(0.0f);
    const Ped me = PLAYER::PLAYER_PED_ID();
    if (!me.valid()) return;
    // The vehicle the player is in or entering is remembered, and never swept (it was, with the player in it).
    noteCar(PED::GET_VEHICLE_PED_IS_USING(me, FALSE));
    if (now - g_lastSweep < 1.5) return;
    g_lastSweep = now;
    const Vector3 here = coordsOf(me);
    const Entity aimed = game::aimedEntity();
    // What stays: ours, the player's vehicle and whoever sits in it, what the player aims at, and anything close enough
    // to be touched, driven, entered or fought (a figure the player has reached is the player's to deal with).
    auto spared = [&](const Entity& e, bool ped) {
        if (isOurs(e)) return true;
        for (int i = 0; i < kMyCars; ++i)
            if (g_myCars[i].valid() && e == g_myCars[i]) return true;
        if (aimed.valid() && e == aimed) return true;
        if (ped) {
            const Vehicle in = PED::GET_VEHICLE_PED_IS_USING(e, FALSE);
            if (in.valid())
                for (int i = 0; i < kMyCars; ++i)
                    if (g_myCars[i].valid() && in == g_myCars[i]) return true;
        }
        return dist(coordsOf(e), here) < 14.0f;
    };
    int gone = 0, kept = 0;
    for (Ped p : game::nearbyPeds(kWipe, 80)) {
        if (p == me) continue;
        if (spared(p, true)) ++kept;
        else if (game::deleteEntity(p)) ++gone;
    }
    for (Vehicle v : game::nearbyVehicles(kWipe, 50)) {
        if (spared(v, false)) ++kept;
        else if (game::deleteEntity(v)) ++gone;
    }
    g_swept += gone;
    g_spared += kept;
    if (gone) util::log("online: %d figure(s) of this game's own crowd taken away, %d kept near the player", gone, kept);
}

void stepCrowd(double now) {
    bool made = false;
    // Only ground this player's game has around it gets a figure: further out the world is not loaded (no floor
    // under it, no model), and a car made there falls, burns or runs a player down unseen.
    const Ped me = PLAYER::PLAYER_PED_ID();
    const bool haveMe = me.valid();
    const Vector3 here = haveMe ? coordsOf(me) : vec(0, 0, 0);
    for (auto it = g_crowd.begin(); it != g_crowd.end();) {
        Actor& a = it->second;
        if (now - a.seen > kStale) {
            removeBody(a);
            it = g_crowd.erase(it);
            continue;
        }
        const float d = haveMe ? dist2(a.t, here) : 0.0f;
        const bool inRange = !haveMe || (d < kWipe && std::fabs(a.t.z - here.z) < 120.0f);
        if (a.made && haveMe && (d > kWipe + kMakeSlack || std::fabs(a.t.z - here.z) > 150.0f)) {
            removeBody(a);  // it left the ground this player's game has: the figure is the server's, not made here
            ++it;
            continue;
        }
        if (!a.made && !inRange) {
            ++g_skippedFar;
            ++it;
            continue;
        }
        if (!a.made && !made) {  // one new body a turn: making one waits for its model
            made = true;
            if (makeBody(a, a.isVeh, a.model, a.t, a.h)) {
                if (a.isVeh) hide(a.e, true);
                else setupPed(a, false);
            }
        } else if (a.made) {
            if (!game::exists(a.e)) a.made = false;
            else if (a.isVeh) {
                // A server vehicle is set to where the server says it is, several times a second: it goes through the
                // player's own body and vehicle instead of hitting them (a car that appears in the player's car).
                if (now - a.ghostAt > 0.3 && haveMe) {
                    a.ghostAt = now;
                    ENTITY::SET_ENTITY_NO_COLLISION_ENTITY(a.e, me, TRUE);
                    const Vehicle using_ = PED::GET_VEHICLE_PED_IS_USING(me, FALSE);
                    if (using_.valid()) ENTITY::SET_ENTITY_NO_COLLISION_ENTITY(a.e, using_, TRUE);
                }
                stepCar(a.e, a, now);
            }
            else stepPed(a, static_cast<int>(it->first), false, now);
        }
        ++it;
    }
}

// Every ten seconds: how much of the crowd moved, so a silent crowd is seen as one.
void stats(double now) {
    if (now - g_lastStat < 10.0) return;
    g_lastStat = now;
    if (g_role == 2) {
        if (g_standInReady) {
            const Ped me = PLAYER::PLAYER_PED_ID();
            const Vector3 at = me.valid() ? coordsOf(me) : vec(0, 0, 0);
            util::log("online: crowd: %u entries sent in 10 s; stand-in at %.0f %.0f %.0f", g_entSent, at.x, at.y, at.z);
        }
    } else {
        unsigned made = 0;
        for (const auto& kv : g_crowd)
            if (kv.second.made) ++made;
        const Ped me = PLAYER::PLAYER_PED_ID();
        Vector3 here = me.valid() ? coordsOf(me) : vec(0, 0, 0);
        float nearest = -1.0f, farthest = 0.0f;
        for (const auto& kv : g_crowd) {
            const float d = dist2(kv.second.t, here);
            if (nearest < 0 || d < nearest) nearest = d;
            if (d > farthest) farthest = d;
        }
        util::log("online: crowd: %u entries received in 10 s, %zu known (%.0f to %.0f m away), %u made here, %u left out as too far; own crowd taken away %u, kept %u; player at %.0f %.0f %.0f; clock %+d s off the server's",
                  g_entRecv, g_crowd.size(), nearest < 0 ? 0.0f : nearest, farthest, made, g_skippedFar, g_swept, g_spared, here.x, here.y, here.z, g_clockDrift);
        g_skippedFar = 0;
    }
    g_entSent = g_entRecv = g_swept = g_spared = 0;
}

void onlineMain() {
    const int role = vg_kero_online_role();
    if (role == 0) return;
    g_role = role;
    util::log("online: script running as the %s", role == 2 ? "server" : "client");
    static char line[512];
    for (;;) {
        scriptWait(0);
        const double now = util::now();
        stats(now);
        while (vg_kero_online_poll(line, sizeof(line)) > 0) run(line, now);
        if (role == 1) {
            report(now);
            if (g_wthWant && now - g_lastKeep >= 5.0) {  // the weather stays the server's
                g_lastKeep = now;
                followWeather(g_wthWant, false);
            }
            stepCrowd(now);
            bool active = false;
            for (const auto& kv : g_crowd)
                if (now - kv.second.seen < kStale) active = true;
            // The server supplies all of the crowd and traffic: a client has none of its own from the first frame of the
            // script (density 0 every frame, what is left swept), also while the server has not sent any (another zone
            // than its stand-in's, a link that came back). /set crowd off gives the game its own crowd back.
            (void)active;
            suppress(now, g_crowdOn);
        } else {
            if (g_standInReady && g_crowdOn) emitCrowd(now);
            // The server's game is the world's clock and weather: reported for the clients to follow.
            if (now - g_lastWorld >= 1.0) {
                g_lastWorld = now;
                send("CLK %d %d %d", CLOCK::GET_CLOCK_HOURS(), CLOCK::GET_CLOCK_MINUTES(), CLOCK::GET_CLOCK_SECONDS());
                const Hash next = MISC::GET_NEXT_WEATHER_TYPE_HASH_NAME();
                if (next && next != g_wthSent) {
                    g_wthSent = next;
                    send("WTH %x", static_cast<uint32_t>(next));
                }
            }
        }
        for (auto& kv : g_players) {
            Actor& a = kv.second;
            if (role == 1) {
                stepPlayer(a, kv.first, now);
            } else if (a.made) {
                hide(a.e, g_show);
                ENTITY::SET_ENTITY_COORDS(a.e, a.t, FALSE, FALSE, FALSE, FALSE, 0.0f);
                ENTITY::SET_ENTITY_HEADING(a.e, a.h);
            }
        }
    }
}

}  // namespace

extern "C" void vg_kero_online_register() { scriptRegister(nullptr, onlineMain); }
