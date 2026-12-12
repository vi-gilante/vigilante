// The script hook Kerosene runs on, as far as it needs it, inside the program. Adapted from
// ViceHook's src/core.cpp (MIT, (c) 2026 Ethan Aldrich, https://github.com/0x000NULL/vicehook,
// the larp-support branch at 1f455cf). Left out: the plugin loader, the console, the tracer,
// the overlay window and MinHook. The tick is detoured by the program before the title runs,
// and drawing goes to the program's own panels.
#include <windows.h>
#include <xinput.h>

#include <algorithm>
#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <mutex>
#include <unordered_map>
#include <vector>

#include "core.h"
#include "main.h"

extern "C" void larp_kero_log(const char* utf8);
extern "C" void larp_kero_notice(const char* utf8);
extern "C" void larp_kero_frame();

void vhLog(const char* fmt, ...) {
    char text[1024];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(text, sizeof(text), fmt, ap);
    va_end(ap);
    larp_kero_log(text);
}

namespace {

uint8_t* g_base;
uint32_t g_build;
std::unordered_map<uint64_t, void*> g_natives;

constexpr uint64_t kPlayerPedId = 0x6471F11FF69D8A77ull, kGetFrameCount = 0x030EFF3E882056A7ull,
                   kThisThread = 0x9410969FAAADA3CBull;

IMAGE_NT_HEADERS64* ntOf(uint8_t* base) {
    auto dos = reinterpret_cast<IMAGE_DOS_HEADER*>(base);
    return reinterpret_cast<IMAGE_NT_HEADERS64*>(base + dos->e_lfanew);
}

IMAGE_SECTION_HEADER* textOf(uint8_t* base) {
    auto nt = ntOf(base);
    auto sec = IMAGE_FIRST_SECTION(nt);
    for (int i = 0; i < nt->FileHeader.NumberOfSections; i++)
        if (memcmp(sec[i].Name, ".text", 6) == 0) return &sec[i];
    return nullptr;
}

// Finds each native's handler by the id its error path loads. As ViceHook does it.
size_t scanNatives() {
    auto nt = ntOf(g_base);
    auto& pd = nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_EXCEPTION];
    auto funcs = reinterpret_cast<RUNTIME_FUNCTION*>(g_base + pd.VirtualAddress);
    size_t count = pd.Size / sizeof(RUNTIME_FUNCTION);
    auto text = textOf(g_base);
    if (!text) return 0;
    uint32_t t0 = text->VirtualAddress, t1 = t0 + text->Misc.VirtualSize;
    std::unordered_map<uint64_t, int> seen;
    for (size_t i = 0; i < count; i++) {
        uint32_t begin = funcs[i].BeginAddress, end = funcs[i].EndAddress;
        if (begin < t0 || end > t1 || end - begin < 0x10) continue;
        uint8_t* f = g_base + begin;
        uint32_t len = std::min<uint32_t>(end - begin, 0x50);
        for (uint32_t o = 0; o + 4 <= len; o++) {
            if (f[o] != 0x83 || f[o + 1] != 0x79 || f[o + 2] != 0x10 || f[o + 3] != 0x00) continue;
            uint8_t* tgt = nullptr;
            for (uint32_t k = o + 4; k < o + 16 && k + 6 <= end - begin; k++) {
                if (f[k] == 0x78) { tgt = f + k + 2 + static_cast<int8_t>(f[k + 1]); break; }
                if (f[k] == 0x0F && f[k + 1] == 0x88) { tgt = f + k + 6 + *reinterpret_cast<int32_t*>(f + k + 2); break; }
            }
            if (!tgt || tgt < g_base + t0 || tgt + 24 > g_base + t1) break;
            for (int k = 0; k < 14; k++) {
                if ((tgt[k] == 0x48 || tgt[k] == 0x49) && tgt[k + 1] >= 0xB8 && tgt[k + 1] <= 0xBF) {
                    uint64_t id = *reinterpret_cast<uint64_t*>(tgt + k + 2);
                    if (++seen[id] == 1) g_natives[id] = f;
                    else g_natives.erase(id);  // ambiguous: never bound
                    break;
                }
            }
            break;
        }
    }
    return g_natives.size();
}

struct Script {
    HMODULE module;
    void (*main)();
    void* fiber = nullptr;
    ULONGLONG wakeAt = 0;
    bool dead = false;
};

std::vector<Script*> g_scripts;  // registered before the title runs, then the tick thread's
Script* g_current;
void* g_tickFiber;
DWORD g_tickThread;

void WINAPI scriptEntry(void* p) {
    auto s = static_cast<Script*>(p);
    __try {
        s->main();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        vhLog("a script faulted (0x%08X) and was stopped", GetExceptionCode());
    }
    s->dead = true;
    for (;;) SwitchToFiber(g_tickFiber);
}

std::vector<KeyboardHandler> g_keyboard;
BYTE g_keyWas[256];

const struct { WORD bit; BYTE vk; } kPadKeys[] = {
    {XINPUT_GAMEPAD_A, VK_GAMEPAD_A},
    {XINPUT_GAMEPAD_B, VK_GAMEPAD_B},
    {XINPUT_GAMEPAD_X, VK_GAMEPAD_X},
    {XINPUT_GAMEPAD_Y, VK_GAMEPAD_Y},
    {XINPUT_GAMEPAD_RIGHT_SHOULDER, VK_GAMEPAD_RIGHT_SHOULDER},
    {XINPUT_GAMEPAD_LEFT_SHOULDER, VK_GAMEPAD_LEFT_SHOULDER},
    {XINPUT_GAMEPAD_DPAD_UP, VK_GAMEPAD_DPAD_UP},
    {XINPUT_GAMEPAD_DPAD_DOWN, VK_GAMEPAD_DPAD_DOWN},
    {XINPUT_GAMEPAD_DPAD_LEFT, VK_GAMEPAD_DPAD_LEFT},
    {XINPUT_GAMEPAD_DPAD_RIGHT, VK_GAMEPAD_DPAD_RIGHT},
    {XINPUT_GAMEPAD_START, VK_GAMEPAD_MENU},
    {XINPUT_GAMEPAD_BACK, VK_GAMEPAD_VIEW},
    {XINPUT_GAMEPAD_LEFT_THUMB, VK_GAMEPAD_LEFT_THUMBSTICK_BUTTON},
    {XINPUT_GAMEPAD_RIGHT_THUMB, VK_GAMEPAD_RIGHT_THUMBSTICK_BUTTON},
};

bool gameHasFocus() {
    HWND fg = GetForegroundWindow();
    DWORD pid = 0;
    GetWindowThreadProcessId(fg, &pid);
    return fg && pid == GetCurrentProcessId();
}

void pollKeyboard() {
    bool focus = gameHasFocus();
    bool alt = keyDownRaw(VK_MENU);
    WORD pad = focus ? padButtonsRaw() : 0;
    uint8_t triggers = focus ? padTriggersRaw() : 0;
    for (int vk = 1; vk < 255; vk++) {
        bool down;
        if (vk >= VK_GAMEPAD_A && vk <= VK_GAMEPAD_RIGHT_THUMBSTICK_LEFT) {
            down = false;
            for (auto& k : kPadKeys)
                if (k.vk == vk) down = (pad & k.bit) != 0;
            if (vk == VK_GAMEPAD_LEFT_TRIGGER) down = (triggers & 1) != 0;
            if (vk == VK_GAMEPAD_RIGHT_TRIGGER) down = (triggers & 2) != 0;
        } else {
            down = focus && keyDownRaw(vk);
        }
        if (down == (g_keyWas[vk] != 0)) continue;
        g_keyWas[vk] = down;
        BYTE scan = static_cast<BYTE>(MapVirtualKeyW(vk, MAPVK_VK_TO_VSC));
        for (auto h : g_keyboard) h(vk, 1, scan, FALSE, alt, down ? FALSE : TRUE, down ? FALSE : TRUE);
    }
}

void runScripts() {
    g_tickFiber = IsThreadAFiber() ? GetCurrentFiber() : ConvertThreadToFiber(nullptr);
    if (!g_tickFiber) return;
    ULONGLONG now = GetTickCount64();
    for (auto s : g_scripts) {
        if (s->dead || now < s->wakeAt) continue;
        if (!s->fiber) s->fiber = CreateFiber(1 << 20, scriptEntry, s);
        if (!s->fiber) { s->dead = true; continue; }
        g_current = s;
        SwitchToFiber(s->fiber);
        g_current = nullptr;
    }
}

constexpr int64_t kElectFrames = 60, kLostFrames = 90;
Handler g_original, g_frameCount, g_thisThread;
std::atomic<bool> g_ticking{false};
int64_t g_lastFrame = -1, g_electStart = -1, g_chosen = -1, g_chosenSeen;
struct Seen { int64_t id, frames, last; };
std::vector<Seen> g_seen;
bool g_inputStarted;

int64_t callInt(Handler h) {
    uint64_t ret[4] = {};
    NativeContext ctx{nullptr, ret, 0, 1};
    h(&ctx);
    return static_cast<int64_t>(static_cast<int32_t>(ret[0]));
}

// The scripts run in one game script thread: the one that asks on the most frames.
bool elected(int64_t frame, int64_t thread) {
    if (g_chosen >= 0) {
        if (thread == g_chosen) { g_chosenSeen = frame; return true; }
        if (frame - g_chosenSeen < kLostFrames) return false;
        vhLog("game script thread %lld stopped: electing another", static_cast<long long>(g_chosen));
        g_chosen = -1;
        g_electStart = -1;
    }
    if (g_electStart < 0) { g_electStart = frame; g_seen.clear(); }
    auto it = std::find_if(g_seen.begin(), g_seen.end(), [&](const Seen& s) { return s.id == thread; });
    if (it == g_seen.end()) g_seen.push_back({thread, 1, frame});
    else if (it->last != frame) { it->frames++; it->last = frame; }
    if (frame - g_electStart < kElectFrames || g_seen.empty()) return false;
    auto best = std::max_element(g_seen.begin(), g_seen.end(), [](const Seen& x, const Seen& y) {
        return x.frames != y.frames ? x.frames < y.frames : x.id > y.id;
    });
    g_chosen = best->id;
    g_chosenSeen = frame;
    vhLog("scripts run in game script thread %lld (%lld of %lld frames)", static_cast<long long>(g_chosen),
          static_cast<long long>(best->frames), static_cast<long long>(frame - g_electStart));
    return g_chosen == thread;
}

void onTick() {
    int64_t frame = callInt(g_frameCount);
    if (frame == g_lastFrame) return;
    int64_t thread = callInt(g_thisThread);
    if (thread <= 0 || !elected(frame, thread)) return;
    g_lastFrame = frame;
    g_tickThread = GetCurrentThreadId();
    if (!g_inputStarted) {
        g_inputStarted = true;
        inputStart();
    }
    pollKeyboard();
    runScripts();
    inputEndFrame();
    larp_kero_frame();
    g_tickThread = 0;
}

void tickGuarded() {
    __try {
        onTick();
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        vhLog("tick faulted (0x%08X)", GetExceptionCode());
        g_tickThread = 0;
    }
}

}  // namespace

uint8_t* gameBase() { return g_base; }

// Reads the natives of the image at `base`. The address of the one the tick goes on, or null
// when this image lacks what the tick needs.
extern "C" void* larp_kero_bind(void* base) {
    g_base = static_cast<uint8_t*>(base);
    g_build = ntOf(g_base)->FileHeader.TimeDateStamp;
    size_t n = scanNatives();
    vhLog("natives bound: %zu (game build %u)", n, g_build);
    auto ped = g_natives.find(kPlayerPedId), frames = g_natives.find(kGetFrameCount),
         thread = g_natives.find(kThisThread);
    if (ped == g_natives.end() || frames == g_natives.end() || thread == g_natives.end()) return nullptr;
    g_frameCount = reinterpret_cast<Handler>(frames->second);
    g_thisThread = reinterpret_cast<Handler>(thread->second);
    return ped->second;
}

// The tick: PLAYER_PED_ID's detour.
extern "C" void larp_kero_tick(NativeContext* ctx) {
    bool idle = false;
    if (ctx->argc >= 0 && g_ticking.compare_exchange_strong(idle, true)) {
        tickGuarded();
        g_ticking = false;
    }
    g_original(ctx);
}

// The function as it was, once the detour is in. Before the title runs.
extern "C" void larp_kero_original(void* original) {
    g_original = reinterpret_cast<Handler>(original);
    g_natives[kPlayerPedId] = original;  // the scripts' own calls skip the detour
}

// ---- the API main.h declares --------------------------------------------------------------

VH_API void scriptRegister(HMODULE module, void (*main)()) { g_scripts.push_back(new Script{module, main}); }

VH_API void scriptUnregister(HMODULE module) {
    for (auto s : g_scripts)
        if (s->module == module) s->dead = true;
}

VH_API void scriptWait(DWORD ms) {
    Script* s = g_current;
    if (!s || GetCurrentFiber() != s->fiber) return;
    s->wakeAt = GetTickCount64() + ms;
    SwitchToFiber(g_tickFiber);
}

namespace {
uint64_t g_args[32];
uint64_t g_ret[16];
int g_argc;
uint64_t g_id;
std::unordered_map<uint64_t, bool> g_warned;

void warnOnce(uint64_t id, const char* what) {
    if (g_warned[id]) return;
    g_warned[id] = true;
    vhLog("native 0x%016llX: %s", static_cast<unsigned long long>(id), what);
}

int callHandler(void* handler, NativeContext* ctx) {
    __try {
        reinterpret_cast<Handler>(handler)(ctx);
        return 0;
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        return static_cast<int>(GetExceptionCode());
    }
}
}  // namespace

VH_API void nativeInit(uint64_t id) {
    g_id = id;
    g_argc = 0;
}

VH_API void nativePush64(uint64_t cell) {
    if (g_argc < 32) g_args[g_argc++] = cell;
}

VH_API uint64_t* nativeCall() {
    memset(g_ret, 0, sizeof(g_ret));
    if (GetCurrentThreadId() != g_tickThread || !g_current) {
        warnOnce(g_id, "called outside a script fiber: refused");
        return g_ret;
    }
    auto it = g_natives.find(g_id);
    if (it == g_natives.end()) {
        warnOnce(g_id, "not in this game build");
        return g_ret;
    }
    NativeContext ctx{g_args, g_ret, g_argc, 4};
    if (int code = callHandler(it->second, &ctx)) {
        char msg[64];
        snprintf(msg, sizeof(msg), "faulted (0x%08X)", static_cast<unsigned>(code));
        warnOnce(g_id, msg);
        memset(g_ret, 0, sizeof(g_ret));
    }
    return g_ret;
}

VH_API BOOL nativeExists(uint64_t id) { return g_natives.count(id) ? TRUE : FALSE; }

VH_API void keyboardHandlerRegister(KeyboardHandler handler) { g_keyboard.push_back(handler); }

VH_API void keyboardHandlerUnregister(KeyboardHandler handler) {
    g_keyboard.erase(std::remove(g_keyboard.begin(), g_keyboard.end(), handler), g_keyboard.end());
}

VH_API uint32_t getGameVersion() { return g_build; }
VH_API uint32_t getHookVersion() { return 0x000302; }  // the version adapted
VH_API void logLine(const char* utf8) { larp_kero_log(utf8); }
VH_API void* getGameBase() { return g_base; }
VH_API void showNotification(const char* utf8) { larp_kero_notice(utf8); }

// The program's panels draw the menu from rows (ui.cpp). What Kerosene would draw over the
// picture itself (markers, hints) is not shown.
VH_API void drawRect(float, float, float, float, uint32_t) {}
VH_API void drawText(const char*, float, float, float, uint32_t, int) {}
VH_API int createTexture(const char*) { return -1; }
VH_API void drawImage(int, float, float, float, float, float) {}
