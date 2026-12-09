// Kerosene - vehicle parts, read through the game's own code (research; used by the lab command `vmod`).
//
// Why: the natives that fit / remove / read a vehicle's mod items (0xF8D9..., 0xBAF4..., 0x5F92...) ran from a plugin
// but changed nothing in the 2026-12-04 tests (research\paint\NOTES.md). Their stubs resolve the car and its
// "CVehicleModComponent" and quietly do nothing when either is missing, so a no-op could mean "this car has no
// component" rather than "the game blocks plugins". letilav0/VISE (MIT, plugins/vise-menu/src/scarlett_runtime.cpp)
// shows the game's own functions that resolve the car, find its mod component and read a slot. Calling those
// (read only) says which case it is. Same build only (PE timestamp 1794606036), every call under SEH, nothing
// written, and nothing runs unless the lab file asks.
#include "kerosene.h"

#include <cstring>

namespace vmods {

#if defined(_WIN32) && defined(_MSC_VER)
namespace {
constexpr uint32_t kImageSize = 0x0B06D000u;
constexpr uint64_t kEntityResolveRva = 0x007BA630;  // entity* (const guid16*)
constexpr uint64_t kVehicleResolveRva = 0x00D35050; // CVehicle* (const guid16*)
constexpr uint64_t kModCompRva = 0x04E681D0;        // CVehicleModComponent* (uint32 ecs handle), the one VISE reads through
constexpr uint64_t kModCompC1ERva = 0x04E68150;     // the same component through the ECS accessor
constexpr uint64_t kPartGetRva = 0x01244DC0;        // void (uint32* out, uint32 ecs handle, uint32 slot hash)
// The game's own "add this item to the car" (0.10.0): (CVehicleModComponent* via the ECS accessor, const item def*, uint32
// flag, bool). Applying a preset calls it for each new part (0x03815BE0, flag as given, then 1); it has no kit check,
// unlike the fit native. If the item is waiting to be taken off, adding it keeps it. Its first bytes are checked.
constexpr uint64_t kAddPartRva = 0x03D1E560;
const uint8_t kAddPartSig[] = {0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53,
                               0x48, 0x81, 0xEC, 0x58, 0x04, 0x00, 0x00, 0x48, 0x89, 0xCE};
using AddPartFn = void(__fastcall*)(uint64_t comp, uint64_t def, uint32_t flag, uint8_t b);

using ResolveFn = uint64_t(__fastcall*)(const void*);
using CompFn = uint64_t(__fastcall*)(uint32_t);
using PartGetFn = void(__fastcall*)(uint32_t*, uint32_t, uint32_t);

uint64_t g_base = 0;
int g_state = 0;

bool readable(uint64_t p, size_t n) {
    if (p < 0x10000 || p + n < p) return false;
    MEMORY_BASIC_INFORMATION mi;
    for (uint64_t q = p & ~0xFFFull; q < p + n; q += 0x1000)
        if (!VirtualQuery(reinterpret_cast<void*>(q), &mi, sizeof(mi)) || mi.State != MEM_COMMIT ||
            (mi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) || !(mi.Protect & 0xEE))
            return false;
    return true;
}
bool peek(uint64_t p, void* out, size_t n) {
    if (!readable(p, n)) return false;
    memcpy(out, reinterpret_cast<const void*>(p), n);
    return true;
}
bool executable(uint64_t rva) {
    MEMORY_BASIC_INFORMATION mi;
    return VirtualQuery(reinterpret_cast<void*>(g_base + rva), &mi, sizeof(mi)) && mi.State == MEM_COMMIT &&
           (mi.Protect & (PAGE_EXECUTE | PAGE_EXECUTE_READ | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY));
}

bool check() {
    if (g_state) return g_state > 0;
    g_state = -1;
    g_base = reinterpret_cast<uint64_t>(getGameBase());
    uint32_t pe = 0, stamp = 0, size = 0;
    if (!g_base || !peek(g_base + 0x3C, &pe, 4) || pe < 0x40 || pe > 0x1000 || !peek(g_base + pe + 8, &stamp, 4) ||
        !peek(g_base + pe + 0x18 + 0x38, &size, 4))
        return false;
    if (stamp != KEROSENE_GAME_BUILD || size != kImageSize) return false;
    for (uint64_t rva : {kEntityResolveRva, kVehicleResolveRva, kModCompRva, kModCompC1ERva, kPartGetRva})
        if (!executable(rva)) return false;
    g_state = 1;
    return true;
}

uint64_t guardedResolve(uint64_t rva, uint64_t a, uint64_t b) {
    alignas(16) uint64_t guid[2] = {a, b};
    __try {
        return reinterpret_cast<ResolveFn>(g_base + rva)(guid);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}
uint64_t guardedComp(uint64_t rva, uint32_t ecs) {
    __try {
        return reinterpret_cast<CompFn>(g_base + rva)(ecs);
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return 0;
    }
}
bool guardedPartGet(uint32_t ecs, uint32_t slot, uint32_t* out) {
    *out = 0;
    __try {
        reinterpret_cast<PartGetFn>(g_base + kPartGetRva)(out, ecs, slot);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        *out = 0;
        return false;
    }
}
}  // namespace

bool inspect(const Entity& veh, Info* out) {
    *out = Info{};
    if (!check()) return false;
    out->entity = guardedResolve(kEntityResolveRva, veh.a, veh.b);
    out->vehicle = guardedResolve(kVehicleResolveRva, veh.a, veh.b);
    const uint64_t at = out->vehicle ? out->vehicle : out->entity;
    uint32_t ecs = 0;
    if (at && peek(at + 0x9C, &ecs, 4)) out->ecs = ecs;
    if (out->ecs) {
        out->comp = guardedComp(kModCompRva, out->ecs);
        out->compC1E = guardedComp(kModCompC1ERva, out->ecs);
    }
    return true;
}

bool slot(const Info& info, uint32_t slotHash, uint32_t* out) {
    *out = 0;
    if (!check() || !info.ecs || !info.comp) return false;
    return guardedPartGet(info.ecs, slotHash, out);
}

// The mod kit the car was made with (CVehicleModComponent +0x2E0, fittedModKitHash: VISE player-swap-and-mods doc).
// A police car's parts belong to its kit, so a copy needs the kit before the parts.
uint32_t kit(const Info& info) {
    const uint64_t c = info.compC1E ? info.compC1E : info.comp;
    uint32_t k = 0;
    if (!check() || !c || !peek(c + 0x2E0, &k, 4)) return 0;
    return k;
}

// The parts fitted now: CVehicleModComponent +0x304 count, +0x308 array of item defs, each def's hash at +0x20 (the
// layout the game's apply-preset routine 0x03815BE0 walks).
bool parts(const Info& info, std::vector<Part>* out) {
    out->clear();
    const uint64_t c = info.compC1E;
    uint32_t n = 0;
    uint64_t arr = 0;
    if (!check() || !c || !peek(c + 0x304, &n, 4) || n > 1024 || !peek(c + 0x308, &arr, 8)) return false;
    if (n && !arr) return false;
    for (uint32_t i = 0; i < n; ++i) {
        Part p;
        if (!peek(arr + 8ull * i, &p.def, 8) || !p.def || !peek(p.def + 0x20, &p.hash, 4)) return false;
        out->push_back(p);
    }
    return true;
}

bool addPart(const Info& info, uint64_t def) {
    static int s_sig = 0;  // 0 unchecked, 1 matches, -1 doesn't
    if (!check() || !info.compC1E || !def) return false;
    if (!s_sig) {
        uint8_t got[sizeof kAddPartSig] = {};
        s_sig = peek(g_base + kAddPartRva, got, sizeof got) && memcmp(got, kAddPartSig, sizeof got) == 0 ? 1 : -1;
        if (s_sig < 0) util::log("vmods: the game's add-part routine isn't where 1.0.2.1 has it: parts can't be put back");
    }
    if (s_sig < 0) return false;
    __try {
        reinterpret_cast<AddPartFn>(g_base + kAddPartRva)(info.compC1E, def, 0, 1);
        return true;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        s_sig = -1;  // never again this session
        util::log("vmods: the game's add-part routine faulted: switched off for this session");
        return false;
    }
}

#else  // the simulator, and builds that aren't MSVC
bool inspect(const Entity&, Info* out) {
    *out = Info{};
    return false;
}
bool slot(const Info&, uint32_t, uint32_t* out) {
    *out = 0;
    return false;
}
uint32_t kit(const Info&) { return 0; }
bool parts(const Info&, std::vector<Part>* out) {
    out->clear();
    return false;
}
bool addPart(const Info&, uint64_t) { return false; }
#endif

}  // namespace vmods
