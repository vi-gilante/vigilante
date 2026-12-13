// Server/Online: what the online mod does inside the game. It runs as one more script of the hook
// Kerosene uses (a fiber on the game's script thread), and it is independent of Kerosene's menu:
// nothing here needs the menu to be on. The Rust side (crates/vg-online) decides; this file only
// carries it out, one text command at a time:
//
//   TIME <h> <m>                the game's clock
//   WEATHER <name>              a weather type (am_ is added when the name has none)
//   MONEY <delta>               pocket cash, up or down
//   NOTICE <text>               a line in the corner
//   STANDIN <x> <y> <z> <h>     the server's own player, hidden, moved to where the zone is
//   PUPPET <id> <x> <y> <z> <h> a remote player's body, placed (made when missing)
//   DROP <id>                   a remote player left
//   SHOW <0|1>                  the stand-in and the puppets visible, for a look (off by default)
//
// The client reports where its player is, a few times a second.
#include "kerosene.h"

#include <cstdlib>
#include <cstring>
#include <string>
#include <unordered_map>
#include <vector>

extern "C" {
int vg_kero_online_role();                         // 0 off, 1 client, 2 server
int vg_kero_online_poll(char* buf, int cap);       // the next command; its length, 0 when none
void vg_kero_online_pos(float x, float y, float z, float heading);
}

namespace {

struct Puppet {
    Ped ped;
    bool made = false;
};
std::unordered_map<int, Puppet> g_puppets;
bool g_show = false;
int g_role = 0;  // 1 client, 2 server: a client sees the other players' bodies, the server's stay hidden unless SHOW 1
bool g_standInReady = false;
bool g_standInShown = true;
double g_lastReport = 0;

constexpr uint64_t kPuppetModelName = 0;  // chosen below: the protagonist's model, whose key is confirmed in game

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

void hide(Ped p, bool visible) {
    ENTITY::SET_ENTITY_VISIBLE(p, visible ? TRUE : FALSE);
}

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
    if (g_standInShown == g_show) {
    } else {
        g_standInShown = g_show;
    }
    hide(me, g_show);
    ENTITY::SET_ENTITY_COORDS(me, vec(x, y, z), FALSE, FALSE, FALSE, FALSE, 0.0f);
    ENTITY::SET_ENTITY_HEADING(me, h);
}

void puppet(int id, float x, float y, float z, float h) {
    Puppet& p = g_puppets[id];
    if (!p.made) {
        const uint64_t key = util::modelKey("player_story000_00");
        if (!game::loadModel(key, 4000)) {
            util::log("online: puppet %d: the model did not load", id);
            return;
        }
        Ped ped;
        if (!game::createPed(key, vec(x, y, z), h, &ped) || !ped.valid()) {
            util::log("online: puppet %d: the body was not made", id);
            return;
        }
        p.ped = ped;
        p.made = true;
        ENTITY::SET_ENTITY_INVINCIBLE(ped, TRUE);
        ENTITY::FREEZE_ENTITY_POSITION(ped, TRUE);
        util::log("online: puppet %d made", id);
    }
    hide(p.ped, g_role == 1 || g_show);
    ENTITY::SET_ENTITY_COORDS(p.ped, vec(x, y, z), FALSE, FALSE, FALSE, FALSE, 0.0f);
    ENTITY::SET_ENTITY_HEADING(p.ped, h);
}

void drop(int id) {
    auto it = g_puppets.find(id);
    if (it == g_puppets.end()) return;
    if (it->second.made) {
        Ped ped = it->second.ped;
        game::deleteEntity(ped);
    }
    g_puppets.erase(it);
    util::log("online: puppet %d removed", id);
}

void run(const char* line) {
    const std::vector<std::string> w = words(line);
    if (w.empty()) return;
    const std::string& c = w[0];
    auto f = [&](size_t i) { return i < w.size() ? static_cast<float>(atof(w[i].c_str())) : 0.0f; };
    if (c == "TIME" && w.size() >= 3) setClock(atoi(w[1].c_str()), atoi(w[2].c_str()));
    else if (c == "WEATHER" && w.size() >= 2) setWeather(w[1]);
    else if (c == "MONEY" && w.size() >= 2) addMoney(atoll(w[1].c_str()));
    else if (c == "NOTICE" && std::strlen(line) > 7) util::notify("%s", line + 7);
    else if (c == "STANDIN" && w.size() >= 5) standIn(f(1), f(2), f(3), f(4));
    else if (c == "PUPPET" && w.size() >= 6) puppet(atoi(w[1].c_str()), f(2), f(3), f(4), f(5));
    else if (c == "DROP" && w.size() >= 2) drop(atoi(w[1].c_str()));
    else if (c == "SHOW" && w.size() >= 2) g_show = w[1] == "1";
    else util::log("online: a command this build does not know: %s", line);
}

void onlineMain() {
    const int role = vg_kero_online_role();
    if (role == 0) return;
    g_role = role;
    util::log("online: script running as the %s", role == 2 ? "server" : "client");
    static char line[512];
    for (;;) {
        scriptWait(0);
        while (vg_kero_online_poll(line, sizeof(line)) > 0) run(line);
        if (role == 1) {
            const double t = util::now();
            if (t - g_lastReport >= 0.1) {
                g_lastReport = t;
                const Ped me = PLAYER::PLAYER_PED_ID();
                if (me.valid()) {
                    const Vector3 p = ENTITY::GET_ENTITY_COORDS(me, TRUE);
                    vg_kero_online_pos(p.x, p.y, p.z, ENTITY::GET_ENTITY_HEADING(me));
                }
            }
        }
    }
}

}  // namespace

extern "C" void vg_kero_online_register() { scriptRegister(nullptr, onlineMain); }
