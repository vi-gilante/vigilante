// What Kerosene's code calls in the parts left out: addons (a loader for other people's DLLs)
// and the check for a second copy. There are no addons, and there is one copy.
#include "kerosene.h"

namespace addons {
void shutdown() {}
void entitySpawned(int, uint64_t, const Entity&) {}
void playerModelChanged(uint64_t, uint64_t) {}
std::vector<std::string> dataLines(int) { return {}; }
std::vector<std::pair<std::string, std::string>> themeSources() { return {}; }
void event(uint32_t) {}
void teleported(Vector3, bool) {}
void readSettings(const util::Ini&) {}
void writeSettings(util::Ini&) {}
}  // namespace addons

namespace instance {
std::string status() { return "built into VIgilante"; }
}  // namespace instance
