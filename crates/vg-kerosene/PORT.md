# Kerosene port level

Vendored from ACDevkit/Kerosene (MIT): **v0.11.0-alpha** (e185d44), from 0.10.0-alpha (ceb9154). Still off unless
`VIGILANTE_KEROSENE=1`; the load path is unchanged, so nothing runs by default.

Merged file by file (three-way, base ceb9154) so the program's own adaptations stay: no DLL (`vg_kero_register`),
the panel rows instead of the drawn overlay (`ui.cpp` drawMenu), the data folder the program made (`util.cpp`),
the larp-layer keys of VIgilante, no addons / second-copy check / self test / lab / Visuals / speedometer drawing.

Replaced by stubs on purpose (`vendor/kerosene/src`):
- `updates.cpp`: upstream asks git.kerosene.gg / GitHub over WinHTTP for the latest tag; here it never connects.
- `pads.cpp`: upstream reads PlayStation / Switch pads from HID on a thread and patches the game's GameInput object
  with code stubs; here `pads::block` just forwards to ViceHook's `blockGameInput`, as 0.10.0 did.

The 0.11.0 locale files (`data/locales`) are written to the Kerosene folder when missing, like the lists.
Source only, no binaries are vendored; the only DLL Kerosene's own source links is none (no hid, setupapi or winhttp).
Not run in the game (never started here): compiled and unit tested only.
