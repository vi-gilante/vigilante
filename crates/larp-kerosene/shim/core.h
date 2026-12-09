// What the two ViceHook sources we compile (spawn.cpp, input.cpp) and our shim share. The
// declarations follow ViceHook's src/core.h (MIT, (c) 2026 Ethan Aldrich), cut to what is here.
#pragma once
#include <windows.h>

#include <cstdint>

void vhLog(const char* fmt, ...);

// vh.cpp
struct NativeContext {
    uint64_t* args;
    uint64_t* ret;
    int32_t argc;
    int32_t retc;
};
using Handler = void (*)(NativeContext*);
uint8_t* gameBase();

// input.cpp
void inputStart();
bool keyDownRaw(int vk);
WORD padButtonsRaw();
uint8_t padTriggersRaw();
void inputEndFrame();
