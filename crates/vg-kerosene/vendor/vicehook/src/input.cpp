// Input: ViceHook's own view of the keyboard and pads, and keeping them from
// the game while a plugin asks (blockGameInput).
//
// VIctory and darner feed the game's pad from GetAsyncKeyState (keyboard
// bindings) and XInputGetState (Xbox pads, and whatever DS4Windows or Steam
// shows as one). larp reads controllers through SDL 3 instead
// (SDL_GetGamepadButton / SDL_GetGamepadAxis), PlayStation pads included,
// which XInput never sees. ViceHook reads both and merges them, so a pad the
// game sees reaches plugins whatever the layer. While blocked, those answer
// "nothing pressed" (all keys; the pad's d-pad, A / cross and B / circle) to
// every caller but ViceHook, which calls the originals.
#define VICEHOOK_BUILDING
#include <windows.h>
#include <xinput.h>

#include <atomic>
#include <cstdlib>
#include <cstring>

#include "core.h"
#include "../sdk/inc/main.h"

static_assert(sizeof(VhPad) == sizeof(XINPUT_GAMEPAD), "VhPad has XINPUT_GAMEPAD's layout");

extern "C" void larp_kero_block(uint32_t what);  // VIgilante: the layer does the blocking

namespace {

using KeyFn = SHORT(WINAPI*)(int);
using PadFn = DWORD(WINAPI*)(DWORD, XINPUT_STATE*);
KeyFn g_key = GetAsyncKeyState;  // the original once hooked
PadFn g_pad;                     // the original XInputGetState, or null without XInput

std::atomic<uint32_t> g_block;
std::atomic<ULONGLONG> g_blockAt;
uint32_t g_blockNext;  // asked during the current tick

constexpr WORD kPadNav = XINPUT_GAMEPAD_DPAD_UP | XINPUT_GAMEPAD_DPAD_DOWN | XINPUT_GAMEPAD_DPAD_LEFT |
                         XINPUT_GAMEPAD_DPAD_RIGHT | XINPUT_GAMEPAD_A | XINPUT_GAMEPAD_B;

bool blocked(uint32_t what) {
    // A block lapses when ticks stop (pause menu, loading): never strand the player.
    return (g_block.load(std::memory_order_relaxed) & what) && GetTickCount64() - g_blockAt.load() < 500;
}

SHORT WINAPI hkKey(int vk) { return blocked(VH_BLOCK_KEYBOARD) ? 0 : g_key(vk); }

DWORD WINAPI hkPad(DWORD slot, XINPUT_STATE* state) {
    DWORD r = g_pad(slot, state);
    if (r == ERROR_SUCCESS && state && blocked(VH_BLOCK_PAD_NAV)) state->Gamepad.wButtons &= ~kPadNav;
    return r;
}

// The original is stored before the hook goes live: the layer's own threads may call the target (larp polls
// SDL_GetGamepadButton all the time) the moment it is enabled, and the detour calls through *original.
// VIgilante: nothing is hooked here. The layer itself keeps blocked input from the title.
template <typename F>
bool hook(void*, void*, F*) {
    return false;
}

// ---------------------------------------------------------------------------
// SDL 3, when the layer has it loaded (larp: bin\SDL3.dll). ViceHook opens the
// gamepads the layer sees: SDL_OpenGamepad on one the layer already opened
// returns the same gamepad (reference counted), and the layer's own
// SDL_UpdateGamepads keeps its state current. SDL locks its joysticks around
// each call, so reading from the script thread is safe.
// ---------------------------------------------------------------------------
enum : int { kSdlSouth, kSdlEast, kSdlWest, kSdlNorth, kSdlBack, kSdlGuide, kSdlStart, kSdlLeftStick,
             kSdlRightStick, kSdlLeftShoulder, kSdlRightShoulder, kSdlUp, kSdlDown, kSdlLeft, kSdlRight };
enum : int { kSdlLeftX, kSdlLeftY, kSdlRightX, kSdlRightY, kSdlLeftTrigger, kSdlRightTrigger };
const struct { int sdl; WORD bit; } kSdlButtons[] = {
    {kSdlSouth, XINPUT_GAMEPAD_A},       {kSdlEast, XINPUT_GAMEPAD_B},
    {kSdlWest, XINPUT_GAMEPAD_X},        {kSdlNorth, XINPUT_GAMEPAD_Y},
    {kSdlBack, XINPUT_GAMEPAD_BACK},     {kSdlStart, XINPUT_GAMEPAD_START},
    {kSdlLeftStick, XINPUT_GAMEPAD_LEFT_THUMB}, {kSdlRightStick, XINPUT_GAMEPAD_RIGHT_THUMB},
    {kSdlLeftShoulder, XINPUT_GAMEPAD_LEFT_SHOULDER}, {kSdlRightShoulder, XINPUT_GAMEPAD_RIGHT_SHOULDER},
    {kSdlUp, XINPUT_GAMEPAD_DPAD_UP},    {kSdlDown, XINPUT_GAMEPAD_DPAD_DOWN},
    {kSdlLeft, XINPUT_GAMEPAD_DPAD_LEFT}, {kSdlRight, XINPUT_GAMEPAD_DPAD_RIGHT},
};

using SdlButtonFn = bool(__cdecl*)(void*, int);
struct Sdl {
    uint32_t* (__cdecl* gamepads)(int*);  // SDL_GetGamepads: ids, freed with SDL_free
    void* (__cdecl* open)(uint32_t);
    void (__cdecl* close)(void*);
    bool (__cdecl* connected)(void*);
    const char* (__cdecl* name)(void*);
    int16_t (__cdecl* axis)(void*, int);
    void (__cdecl* release)(void*);  // SDL_free
    uint32_t (__cdecl* wasInit)(uint32_t);
    SdlButtonFn button;  // the original SDL_GetGamepadButton (its trampoline once hooked)
} g_sdl;
bool g_sdlReady;
ULONGLONG g_sdlLook, g_sdlScan;  // next look for SDL3.dll / at its gamepad list
constexpr int kSdlMax = 8;
void* g_sdlPads[kSdlMax];
uint32_t g_sdlIds[kSdlMax];
int g_sdlCount;

bool sdlNav(int b) { return b == kSdlSouth || b == kSdlEast || (b >= kSdlUp && b <= kSdlRight); }
bool __cdecl hkSdlButton(void* pad, int b) {
    bool down = g_sdl.button(pad, b);
    return down && sdlNav(b) && blocked(VH_BLOCK_PAD_NAV) ? false : down;
}

void sdlFind(ULONGLONG now) {
    if (g_sdlReady || now < g_sdlLook) return;
    g_sdlLook = now + 2000;
    HMODULE m = GetModuleHandleW(L"SDL3.dll");
    if (!m) return;
    auto get = [m](const char* n) { return reinterpret_cast<void*>(GetProcAddress(m, n)); };
    g_sdl.gamepads = reinterpret_cast<decltype(g_sdl.gamepads)>(get("SDL_GetGamepads"));
    g_sdl.open = reinterpret_cast<decltype(g_sdl.open)>(get("SDL_OpenGamepad"));
    g_sdl.close = reinterpret_cast<decltype(g_sdl.close)>(get("SDL_CloseGamepad"));
    g_sdl.connected = reinterpret_cast<decltype(g_sdl.connected)>(get("SDL_GamepadConnected"));
    g_sdl.name = reinterpret_cast<decltype(g_sdl.name)>(get("SDL_GetGamepadName"));
    g_sdl.axis = reinterpret_cast<decltype(g_sdl.axis)>(get("SDL_GetGamepadAxis"));
    g_sdl.release = reinterpret_cast<decltype(g_sdl.release)>(get("SDL_free"));
    g_sdl.wasInit = reinterpret_cast<decltype(g_sdl.wasInit)>(get("SDL_WasInit"));
    void* button = get("SDL_GetGamepadButton");
    if (!g_sdl.gamepads || !g_sdl.open || !g_sdl.close || !g_sdl.connected || !g_sdl.axis || !g_sdl.release || !button) {
        vhLog("input: SDL3.dll is loaded but lacks the gamepad functions: not read");
        g_sdlLook = ~0ull;
        return;
    }
    bool hooked = hook(button, reinterpret_cast<void*>(&hkSdlButton), &g_sdl.button);
    if (!hooked) g_sdl.button = reinterpret_cast<SdlButtonFn>(button);
    g_sdlReady = true;
    vhLog("input: SDL 3 loaded by the layer: its gamepads are read too%s",
          hooked ? "" : " (SDL_GetGamepadButton not hooked: those pads cannot be blocked)");
}

// SDL's gamepad part is up. When the layer shuts it down (SDL_Quit, on the way out) SDL frees every gamepad,
// ours included: they are forgotten, never touched again.
constexpr uint32_t kSdlInitGamepad = 0x2000;
bool sdlUp() {
    if (!g_sdlReady) return false;
    if (g_sdl.wasInit && !(g_sdl.wasInit(kSdlInitGamepad) & kSdlInitGamepad)) {
        g_sdlCount = 0;
        return false;
    }
    return true;
}

void sdlScan(ULONGLONG now) {
    if (now < g_sdlScan) return;
    g_sdlScan = now + 2000;
    for (int i = 0; i < g_sdlCount;) {  // drop the ones unplugged
        if (g_sdl.connected(g_sdlPads[i])) { i++; continue; }
        vhLog("input: SDL gamepad %u gone", g_sdlIds[i]);
        g_sdl.close(g_sdlPads[i]);
        g_sdlPads[i] = g_sdlPads[--g_sdlCount];
        g_sdlIds[i] = g_sdlIds[g_sdlCount];
    }
    int n = 0;
    uint32_t* ids = g_sdl.gamepads(&n);
    if (!ids) return;  // SDL's gamepad part not started yet
    for (int k = 0; k < n && g_sdlCount < kSdlMax; k++) {
        bool have = false;
        for (int i = 0; i < g_sdlCount; i++) have = have || g_sdlIds[i] == ids[k];
        if (have) continue;
        if (void* p = g_sdl.open(ids[k])) {
            g_sdlIds[g_sdlCount] = ids[k];
            g_sdlPads[g_sdlCount++] = p;
            const char* name = g_sdl.name ? g_sdl.name(p) : nullptr;
            vhLog("input: SDL gamepad %u: %s", ids[k], name ? name : "(no name)");
        }
    }
    g_sdl.release(ids);
}

SHORT flipY(int16_t v) { return static_cast<SHORT>(v == -32768 ? 32767 : -v); }  // SDL: down positive; XInput: up
BYTE trigger(int16_t v) { return static_cast<BYTE>(v <= 0 ? 0 : v >> 7); }        // 0..32767 to 0..255

// ---------------------------------------------------------------------------
// Every pad, merged: buttons ORed, triggers and each stick from the pad that
// pushes it furthest. Polling an empty XInput slot is slow (about a
// millisecond), so empty slots are only looked at again every two seconds.
// ---------------------------------------------------------------------------
XINPUT_STATE g_padState[XUSER_MAX_COUNT];
bool g_padOn[XUSER_MAX_COUNT];
ULONGLONG g_padRetry[XUSER_MAX_COUNT];
ULONGLONG g_padPolled;
XINPUT_GAMEPAD g_merged;
bool g_anyPad;

void stickInto(SHORT& x, SHORT& y, SHORT nx, SHORT ny) {
    if (std::abs(int(nx)) + std::abs(int(ny)) > std::abs(int(x)) + std::abs(int(y))) x = nx, y = ny;
}

void merge(const XINPUT_GAMEPAD& g) {
    g_anyPad = true;
    g_merged.wButtons |= g.wButtons;
    if (g.bLeftTrigger > g_merged.bLeftTrigger) g_merged.bLeftTrigger = g.bLeftTrigger;
    if (g.bRightTrigger > g_merged.bRightTrigger) g_merged.bRightTrigger = g.bRightTrigger;
    stickInto(g_merged.sThumbLX, g_merged.sThumbLY, g.sThumbLX, g.sThumbLY);
    stickInto(g_merged.sThumbRX, g_merged.sThumbRY, g.sThumbRX, g.sThumbRY);
}

void pollPads() {
    ULONGLONG now = GetTickCount64();
    if (now == g_padPolled) return;
    g_padPolled = now;
    g_merged = {};
    g_anyPad = false;
    if (g_pad)
        for (DWORD i = 0; i < XUSER_MAX_COUNT; i++) {
            if (!g_padOn[i] && now < g_padRetry[i]) continue;
            g_padOn[i] = g_pad(i, &g_padState[i]) == ERROR_SUCCESS;
            if (!g_padOn[i]) g_padRetry[i] = now + 2000;
            else merge(g_padState[i].Gamepad);
        }
    sdlFind(now);
    if (!sdlUp()) return;
    sdlScan(now);
    for (int i = 0; i < g_sdlCount; i++) {
        void* p = g_sdlPads[i];
        XINPUT_GAMEPAD g{};
        for (auto& b : kSdlButtons)
            if (g_sdl.button(p, b.sdl)) g.wButtons |= b.bit;
        g.sThumbLX = g_sdl.axis(p, kSdlLeftX);
        g.sThumbLY = flipY(g_sdl.axis(p, kSdlLeftY));
        g.sThumbRX = g_sdl.axis(p, kSdlRightX);
        g.sThumbRY = flipY(g_sdl.axis(p, kSdlRightY));
        g.bLeftTrigger = trigger(g_sdl.axis(p, kSdlLeftTrigger));
        g.bRightTrigger = trigger(g_sdl.axis(p, kSdlRightTrigger));
        merge(g);
    }
}

}  // namespace

void inputStart() {
    HMODULE x = GetModuleHandleW(L"xinput1_4.dll");
    if (!x) x = LoadLibraryW(L"xinput1_4.dll");
    g_pad = x ? reinterpret_cast<PadFn>(GetProcAddress(x, "XInputGetState")) : nullptr;
    sdlFind(GetTickCount64());
}

bool keyDownRaw(int vk) { return g_key(vk) < 0; }

WORD padButtonsRaw() {
    pollPads();
    return g_merged.wButtons;
}

uint8_t padTriggersRaw() {
    pollPads();
    uint8_t t = 0;
    if (g_merged.bLeftTrigger > XINPUT_GAMEPAD_TRIGGER_THRESHOLD) t |= 1;
    if (g_merged.bRightTrigger > XINPUT_GAMEPAD_TRIGGER_THRESHOLD) t |= 2;
    return t;
}

void inputEndFrame() {
    larp_kero_block(g_blockNext);
    g_block = g_blockNext;
    g_blockAt = GetTickCount64();
    g_blockNext = 0;
}

VH_API void blockGameInput(uint32_t what) { g_blockNext |= what; }

VH_API BOOL getPadState(VhPad* out) {
    if (!out) return FALSE;
    pollPads();
    memcpy(out, &g_merged, sizeof(*out));
    return g_anyPad ? TRUE : FALSE;
}
