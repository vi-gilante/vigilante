// VIgilante: no HID reader and no GameInput filter. Upstream's pads.cpp (0.10.2 / 0.11.0) opens the PlayStation
// and Switch Pro pads straight from HID on a thread of its own and patches the game's GameInput object with
// code stubs; the program has its own pad input (and its own GameInput), so neither is wanted. What stays is
// the one call every module makes to keep input from the game, forwarded to ViceHook as 0.10.0 did.
#include "kerosene.h"

namespace pads {
bool readHid(util::Pad*, int*) { return false; }
int connectedFamily() { return 0; }
void padSeen() {}
void keepFromGame() {}
void block(uint32_t what) {
    // Without a keyboard filter in the layer the menu keys keep the whole keyboard, as before 0.10.2.
    uint32_t flags = what & (VH_BLOCK_KEYBOARD | VH_BLOCK_PAD_NAV);
    if (what & kBlockMenuKeys) flags |= VH_BLOCK_KEYBOARD;
    blockGameInput(flags);
}
bool blockKey(int) { return false; }
void tick() {}
void shutdown() {}
}  // namespace pads
