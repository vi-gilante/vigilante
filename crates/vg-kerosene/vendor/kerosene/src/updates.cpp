// VIgilante: no update check. Upstream's updates.cpp asks git.kerosene.gg / GitHub for the latest tag over
// WinHTTP; the program makes no connection of its own for a menu, so this stands in for it: nothing is ever
// sent, `enabled()` can be set (the settings row) but is never acted on.
#include "kerosene.h"

namespace updates {
namespace {
bool g_enabled = false;
}  // namespace

bool& enabled() { return g_enabled; }
State state() { return State::Unknown; }
std::string latestText() { return {}; }
std::string status() { return "off (no network in VIgilante)"; }
void tick(double) { ui::settings.versionState = 0; }
void checkNow() {}
bool newer(const std::string&, const std::string&) { return false; }
bool valid(const std::string&) { return false; }
}  // namespace updates
