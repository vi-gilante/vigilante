# Next: VISE as a built-in optional mod

**Not played.** The game was never started with this build; nothing here is a claim that VISE works in it.

## What is new

- A **VISE** entry on the launcher's **MODS** tab, **off by default**, per profile, like TrueKeys. VISE (letilav0, MIT) is
  a mod loader with a Luau script runtime, a trainer menu (F4 or Insert) and a loose-file plugin. It is third party and
  not part of VIgilante.
- Nothing is bundled. **Get VISE** (only on your click, after a question) downloads one pinned release (v0.3.2, size and
  SHA-256 fixed in the program), checks the files in it against its own checksum list, and keeps them in
  `%LOCALAPPDATA%\VIgilante\vise`. An update keeps the old files in `previous-<date>`. Files that are not VISE's, or
  that you changed, are never replaced.
- With it on, the layer loads `vise_core.dll` before the title starts and logs `VISE loaded` and whether the build check
  matched (build 1.0.2.1, offline). A missing download gives a hint on the page and in the log, and the game starts
  without it.
- Three switches choose the plugins: trainer menu (on), Luau scripts (on), loose-file overrides (off; changes game data).
  `VIGILANTE_VISE`, `VIGILANTE_VISE_MENU`, `_LUAU`, `_VFS` (see environment-variables.md).
- Not installed on purpose: VISE's mouse-and-keyboard plugin (it needs VISE's `xinput1_4.dll` proxy and would double
  TrueKeys) and that proxy itself.

## Known limits

- VISE and Kerosene both hook the game's script thread: use one at a time.
- While VISE's menu is open the keys still reach the game (its key capture is part of the proxy we do not use).
- VISE reads the game's thread-local block at a fixed slot that, in VIgilante's process, belongs to `vigilante.exe`.
  Whether VISE's script tick runs is **unverified**: the log line `VISE script ticks` one minute after the match says.
- Launcher texts exist in English, French, Spanish, German and Russian. There is no pt-BR table in the launcher.

See [third-party-vise.md](../third-party-vise.md) for the licence.
