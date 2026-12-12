# VIgilante

A fork of larp that also takes in anything found in other forks and upstreams that can help.

VIgilante is the launcher, menu and fixes on top of larp (below: the larp README it is built from). The upstreams it follows are listed at the end.

> **Tested status:** VIgilante 2.2.1 is **tested on NVIDIA** (Windows, DX12 GPU with DLSS); **3.0.0 has not
> been played yet**. **AMD is
> experimental**: one RX 6750 XT test ran for about 5 minutes without a crash, at about 18 fps with freezes,
> and the picture has not been confirmed. Intel is untested. Send logs (see below).

## Goals

VIgilante exists to make the game run **smoothly** and to make **starting and managing it painless**. Everything below serves one of two aims:

1. **A smooth experience.** Average frame rate is not the problem on a modern card: the problem is the stalls, the one-second to fourteen-second freezes when the world is entered and the title makes pipelines, textures and buffers it was not given ahead of time on the thread that draws. The work here finds what stalls the frame, names the cause in the logs, and makes it ready before it is needed, even at the price of a longer first minute or two at the start. The measure is the **1% low** and the **worst frame**, not the average.
2. **A quality-of-life launcher.** One window that sets the game up, keeps your settings in profiles, installs what is missing, loads your saves safely, updates itself and tells you what is happening, so nobody has to edit `.ini` files or type environment variables.

## What was improved

### Smooth play (the engine)

| Problem seen | What now happens | Switch |
|---|---|---|
| Freezes of 1 to 14 s after a world entry: a pipeline a draw asks for is made on the drawing thread | The pipelines a draw asked for in earlier runs are noted and made and kept while the game warms up; the start takes about 1 to 2 minutes longer | `VIGILANTE_PREMAKE_DRAWN`, `VIGILANTE_DRAWN_KEEP_MAX`, `VIGILANTE_PREMAKE_EXTRA` |
| A big texture's host copy is allocated on first use, with the card's memory under pressure | Copies of the texture descriptions the title asks for again and again (and those earlier runs asked for) are made ahead by a thread of their own, within a card-memory budget | `VIGILANTE_TEXTURE_AHEAD`, `_MB`, `_MAX` |
| A list waits for its scratch buffer to be made | Full-size scratch chunks are kept made ahead | `VIGILANTE_SCRATCH_AHEAD` |
| A draw waits for a not-yet-made quad-mask variant | It can go on with the base pipeline for the moment (it removes stalls; blocky shadows may show early on; not in the Default profiles since 2.0.15) | `VIGILANTE_QUAD_ASYNC` |
| Memory growth, the driver's shader cache filling RAM | Orphaned copies let go; the driver cache trimmed | `VIGILANTE_MEMORY_ORPHANS`, `VIGILANTE_DRIVER_CACHE_TRIM` |
| "Where did that frame go?" | Every thread's stack is printed for stalls shorter than the watchdog's, to be read against the matching `.pdb` | `VIGILANTE_STALL_SAMPLE_MS` |

**Measured** on an RTX 4070, 4-minute runs on the same route, against the same build without the switches: stalls over one second **10 down to 1 or 2 per run**, time lost to stalls **about 50 s down to about 7 s**, the worst stall **12.8 s down to about 1.7 s**, the 1% low **1.6 fps up to 8 to 28 fps** (it varies from run to run; one stall of about 1.6 s remains at a texture or buffer made on first use). All of it is **off by default**: new behaviour is an option, and a shared product's default does not change. Every variable is on the launcher's ADVANCED page and in `docs/environment-variables.md`.

### Quality-of-life launcher

- **Profiles, and fifteen ready-made ones.** *Default - Series X* (2160p, 1440p, 1080p) and *Default - Series S* (1080p, 720p), each in High, Mid and Low, carry the tested engine options, the console, the resolution through DLSS, the frame cap, the intro skipped, a 3000 MB streaming budget (Series S Mid 2500, Low 2000) and a card memory budget of 10240 MB (12288 MB at 2160p). They are written again at every update (the launcher says so), so Duplicate one to keep changes; your own profiles are never touched.
- **Everything on one page set:** PLAY, SETTINGS, PROFILES, SAVES, SETUP (folders, DLSS / FSR / the D3D12 runtime fetched on a click) and ADVANCED (every `VIGILANTE_*` variable with its values, default and meaning, a search box and a group filter).
- **Saves with a safety net:** load a save from the bundled library or any `.zip`; what was there is copied to `saves-backups` first and can be restored.
- **A live log** of the running game on the PLAY page (hide it and bring it back), so a crash or a long start is not a black box.
- **Updates without ceremony:** the launcher checks at every start, downloads the new `vigilante.exe` on a yes, and **restarts itself into it**.
- **Looks and behaves like one program:** themed message boxes and file pickers instead of Windows dialogs, drop-downs that open on the monitor the launcher is on, the right layout at 125% and 150% scaling.

### Mouse and keyboard

The layer's mouse and keyboard (Darner's bindings, keyboard driving, mouse on the map) is the older stack, kept behind **`VIGILANTE_KBM_EXPERIMENTAL=0`**. The default is now the stack of GIMZZY larp 2.0.0, itself Darner's code carried further: a `bindings.ini` beside `vigilante.exe` (written with a default on first use; or point `VIGILANTE_MNK_BINDINGS` at one) turns keys and mouse buttons into the pad's buttons, triggers and left stick; the mouse look is a native 1:1 look hook; the title's menus and the map get a real pointer. It is experimental: read the notes in `docs/environment-variables.md` and report what you see.

## All changes, in detail

- **Launcher** with profiles (Play / Settings / Profiles pages), VIgilante art and Darner colours. It opens
  first, also when the game is started from AmericasLauncher. Opt out with `VIGILANTE_LAUNCHER=0` or a
  `launcher-off.txt` file in the VIgilante folder (the launcher has a switch for it).
- **Default profiles (twelve, from 2.0.0):** the launcher ships *Default - Series X - 1440p|1080p - High|Mid|Low* and *Default - Series S - 1080p|720p - High|Mid|Low*, to trial and compare. All carry the tested smooth-play options (and skip the intro, keep the vehicle camera where you put it, 12 GB card budget); the output size follows the name, the tier is the DLSS mode (High quality, Mid balanced, Low performance), a Series X profile caps at 60 fps and a Series S one at 40 fps with a streaming budget of 3000, 2500 or 2000 MB for High, Mid and Low. They are written again at every update, so a change to one is lost then: Duplicate it first (the Profiles page says so). Your own profiles are never touched. The engine options come from the tests; the picture choices are a starting point, and the best of them will become the recommended ones.
- **Self-update restarts the launcher (1.2.1):** when an update is installed the launcher starts the new version by itself and closes.
- **Smooth-play warm-up (1.2.0, opt-in):** the first seconds of a world entry used to stall for up to 14 s while the title made pipelines and textures on the frame's own thread. Set these in the launcher's ADVANCED page (or as environment variables), play a run or two so the game learns what it draws, and later runs make and keep those first (the start takes about 1 to 2 minutes longer): `VIGILANTE_PREMAKE_DRAWN=1`, `VIGILANTE_QUAD_ASYNC=1`, `VIGILANTE_TEXTURE_AHEAD=1` (`VIGILANTE_TEXTURE_AHEAD_MB=3072`), `VIGILANTE_SCRATCH_AHEAD=256`, and `VIGILANTE_PREMAKE_EXTRA=20000` with `VIGILANTE_DRAWN_KEEP_MAX=30000` to keep more. All are off by default; see `docs/environment-variables.md`. **Since 2.0.15** the Default profiles leave `QUAD_ASYNC`, `TEXTURE_AHEAD`, `SCRATCH_AHEAD` and `SCREEN_EARLY` off, because one of them bands colours. Measured on an RTX 4070 (4-minute runs, same route): stalls over 1 s 10 to 1 to 2 per run, time lost to stalls about 50 s to about 7 s, worst stall 12.8 s to 1.7 s, 1% low 1.6 fps to 8 to 28 fps (it varies between runs; one stall of about 1.6 s remains at a texture or scratch buffer made on first use).
- **Saves page (1.1.3):** load a game save from the `saves-library` folder (copied from AmericasLauncher) or any `.zip`; what is there is copied to `saves-backups` first, and a backup can be restored. **Live log (1.1.3):** tick "Keep the launcher open while the game runs" on PLAY and the banner shows the game's log. **Updates (1.1.3):** the launcher looks for a newer version at every start and on PLAY. **ADVANCED (1.1.3):** type to search, and narrow by group.
- **Setup page (standalone launcher):** a fourth tab, SETUP.
  - *Folders:* choose the VIgilante home, the shader cache and the saves folder (Browse, or Default to reset). The choices are
    kept in `launcher-paths.ini` beside `vigilante.exe` and become `VIGILANTE_CACHE_DIR`, `VIGILANTE_DATA_DIR` and the folder VIgilante
    runs from; `logs\play.log` goes in the home. Moving the home moves the cache and saves with it unless they were
    chosen themselves. The game folder is the footer's title, shown here too.
  - *First run:* LAUNCH asks before it makes anything that is missing (the folders, `logs`, a default `options.ini`;
    an existing `options.ini` is never overwritten).
  - *Components:* DLSS (NVIDIA/DLSS v310.9.16: super resolution, ray reconstruction, frame generation), FSR (FidelityFX
    SDK v2.3.0), the D3D12 Agility runtime 1.620.2 and, optionally, NVIDIA Streamline v2.14.16 are fetched from the
    vendors' public repositories into `dlss`, `fsr`, `D3D12`, `streamline` beside `vigilante.exe` (about 113, 127, 35 and
    276 MB). Each has Install / Reinstall, and one button installs what is missing. At LAUNCH, anything missing that suits
    the card (DLSS only on NVIDIA) is offered with Yes (download, then start), No (start without; not asked again,
    `setup-declined.txt`) or Cancel. Downloads use the launcher's own HTTP client (WinHTTP) and PowerShell. Nothing is created or
    downloaded without a click or a Yes.
  - *Replacement shaders:* the Setup page installs the set for your card, `bin\shader-replace-nvidia` (NVIDIA and
    Intel) or `bin\shader-replace-amd`. A `shader-replace` folder from an older version keeps working.
  - If the game stops within three seconds of LAUNCH, the launcher stays open and shows the last lines of
    `logs\play.log.err` instead of closing.
- **Keyboard and mouse:** Darner's bindings ported. Keyboard driving is on by default (F1 > Controls
  switches it off, or `VIGILANTE_KEYBOARD_DRIVING=0`): W/S throttle and brake, A/D steer, Space handbrake.
  F5 forces on-foot controls, F6 toggles mouse capture. A mouse button bound in `controls.ini` (Mouse1 to
  Mouse5, also `LeftMouse`, `RightMouse`, `XButton1`, `XButton2`) does only that: `melee = Mouse4` (melee is the
  jump / X button) no longer also opens the weapon wheel, and `rt = Mouse4` frees the left button from its trigger.
- **Menus:** F1 settings menu with mouse support, sliders and a Keys tab; Darner theme; F3 levels.
- **NVIDIA shader heap:** a launcher button, or once as administrator
  `vigilante.exe nv-profile --mb 2048` (`--mb 1024` for 8 GB cards).
- **Memory guard** (low-memory compile gate) and a **profile log** `vigilante-profile-*.log` in the `logs` folder of the VIgilante home
  (`VIGILANTE_PROFILE_LOG=0` turns it off, `full` adds per-card timings, which cost frame time). Frames of
  60 ms or more are named in it with the draws, pipelines being made, driver compiles, free memory and
  working set.
- **AMD wave64 retry:** console wave64 compute programs the host's 64-lane form refuses are translated
  once more as for 32 lanes on cards that run both widths. Untested in play.
- **ADVANCED page (standalone launcher):** a fifth tab that sets every `VIGILANTE_*` variable (the 65 documented ones with
  their values, default and what they do, plus the ~110 only the code names) per profile, so a debug configuration is one
  profile. Click a row to type its value, the cross puts it back to unset, Filter finds by name, text or group, "Only
  set" shows what the profile changes, Add takes any other `VIGILANTE_NAME=value`. The values are given to the game when it
  starts, after everything the launcher sets itself. They are kept in the profile's `[env]` section.
- **Launcher drop-downs and value lists (1.0.9):** every drop-down is a window in the launcher's own colours. On the ADVANCED page a variable with a fixed set of values opens a list (unset, the values with the default marked, a value of your own); the ones the code only names offer unset / 1 / 0 / your own.
- **Upstream performance ports (1.0.9, none changes a shader, so no recompile expected):** larp #497 (descriptor reader no longer spins while a writer is preempted), #528 (default pipeline workers capped by RAM), #552 (faster pipeline compile, caching and startup queuing), #525 (draw and heap tables, lock-free descriptor heap, write-watch pruning, pool caps) and #526 (xmem page reuse, DirectStorage stall fix, audio scratch reuse; its F10 menu fast-path is left out until the upstream F10 changes are in). Not yet measured on this build.
- **Ray tracing off switch (1.1.2, untested on the title):** the launcher's Engine & Memory > Ray tracing (or `VIGILANTE_RT=0`) turns host ray tracing off for the run, the path a card below DXR tier 1.1 takes: no structures are built, the programs that need them are dropped, and their memory and the 512 MB positions' pool are not used. On by default. The ADVANCED page also lists `VIGILANTE_MEM_LINE`, `VIGILANTE_MEM_OWNERS`, `VIGILANTE_SHADERS_HINTS` and `VIGILANTE_TLS_WATCH` now.
- **New banner (1.1.1):** the launcher's PLAY page has a new illustration.
- **Launcher polish (1.1.0):** smooth rounded corners and borders everywhere, the text box in the launcher's own look, the pre-warm box with progress bar (it starts the game by itself at 100%; Skip hands the warming to the game) and a Pre-warm on/off shortcut on the PLAY page, profile Export / Import, and SETUP > Check for update.
- **Diagnostics (1.1.0, off by default):** `VIGILANTE_MEM_OWNERS=1` logs live D3D12 memory by heap type and creation stack; `VIGILANTE_MEM_LINE=1` writes the memory account (card target and use) at the normal log level.
- **F3 cycle (1.0.10):** F3 shows the performance overlay at level 1, then 2, 3, hidden, and 1 again; Shift+F3 is gone.
- **Launcher self-update:** SETUP > Check for update asks the project's releases for the newest version. If it is newer, it asks before downloading, replaces `vigilante.exe` (the old one stays as `vigilante.exe.old` until the next start) and the new one runs the next time the launcher is opened. Nothing is checked or downloaded unasked.
- **Profile export / import:** the PROFILES page has Export… (the selected profile to an .ini file, with its picture settings, start options, controls and `VIGILANTE_` variables) and Import… (adds a profile from such a file under a free name).
- **Pre-warm cache before launch (option, off by default):** the launcher's Engine & Memory group. With it on, LAUNCH opens a box in the launcher's style with a progress bar while `vigilante shaders precompile` compiles the pipelines recorded in earlier runs (with the profile's environment). The game starts by itself when it reaches 100% (after a clean finish); **Launch** is there if it stopped on an error; **Skip** stops it and starts the game at once, so the game's own warm-up does the rest; Esc backs out. A failure is said and the game can start anyway.
- **Environment variables win over controls.ini (1.0.9):** `VIGILANTE_MOUSE_SENS`, `VIGILANTE_MOUSE_INVERT_Y`, `VIGILANTE_WHEEL_SCROLL_INVERT`, `VIGILANTE_VEHICLE_AUTO_CENTER` and `VIGILANTE_KEYBOARD_DRIVING`, when set (the ADVANCED page, a script), are no longer overridden by the same line in controls.ini.
- **Launcher drop-downs work by mouse (1.0.9):** a click chooses, a click elsewhere or Esc closes, and nothing is left drawn behind.
- **Overlay panels fit longer translations (1.0.9):** a panel widens when a row's text would run into the right-aligned text (the French pipeline cache title over its count).
- **Shareable pipeline recordings (1.0.9, larp #530):** `vigilante.exe shaders export|info|import|precompile`: a `.hints` file lists the pipelines a run created (no game shader code in it), so another PC can compile them offline from its own game files and skip first-draw stutter. A `.hints` file placed in `hints\` beside vigilante.exe is imported at launch (`VIGILANTE_SHADERS_HINTS=0` turns that off); with none there, nothing changes. No shader or translator change, so no recompile. See docs/environment-variables.md.
- **Shader timing log (1.0.9):** the debug "shaders" line says how many seconds went into getting host shaders, to tell translation from pipeline compiles on a run that translates.
- **Launcher fixes:** the title bar shows the real version (it said v0.1.0); the game is started with no standard input
  and, if Windows refuses with "the request is not supported" (os error 50), once more from vigilante.exe's own folder, and
  the message then says both attempts.
- **Shader cache kept across releases:** the translated-shader cache key no longer follows the release version (it is vg-gpu's own pinned version, 0.1.0). A release that does not change the translator or its settings keeps every translated shader, so there is no recompile at the first start. 1.0.4 changed the version and so made one; 1.0.5 goes back to the key of 1.0.3 and earlier, whose entries are still on disk.
- **Even frame pacing (option, off by default):** `VIGILANTE_PACE=1` or the launcher's "Even frame pacing". A present ready early is held back (at most 0.6 of a frame, on a thread of its own, the copy already sent) until the mean frame time has passed, so frames reach the screen at an even beat; not with frame generation, Streamline or Reflex. Aimed at 1% lows; not yet measured on this build. Ported from Darner's pacer by way of Vect/veccnf (GPL-3.0).
- **Fewer periodic hitches (VIgilante PR #464):** the 5-second resource sweep no longer drains the GPU, freed shadow memory
  goes through the background reaper, and the ray-tracing structure copies use barriers on their own resources.
- **Long-frame log:** the `slow frame:` line in the profile log starts at 50 ms and says where the frame's time went:
  preparing submissions, waiting for the GPU, title memory copies, copy-back, plus draws, pipelines being made, compiles
  and memory.
- **Two mouse sensitivities:** `sensitivity` (normal view) and `aim_sensitivity` (while the aim button is held, the
  right mouse button by default), each 0.1 to 10 and independent. Both are sliders in F1 > Controls and drop-downs in the
  launcher's game options; without `aim_sensitivity` in `controls.ini` aiming uses `sensitivity`, as before. Reset
  mouse settings puts both back to 1.
- **Live frame stream (debug):** the launcher's "Debug: live frame stream log" (or
  `VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME=1`, also in F1 > HUD) writes `frames-live.csv` in the launcher's `logs` folder, one
  line per frame: time since the last present, draws, pipelines being made, driver compiles running, CPU submit and GPU
  wait ms, title-memory copy ms, copy-back ms, and the PC's free, the process's working-set and private memory. Watch it
  while you play with `Get-Content -Wait logs\frames-live.csv`, then sort by `interval_ms` to see what ran around each
  hitch. Off by default; nothing is opened or measured when off. The existing `slow frame:` lines in the profile log
  remain.
- **Named VIgilante:** the menu, launcher and docs say VIgilante where they said Larp. Environment variables
  (`VIGILANTE_*`; the older `LARP_*` spelling is still read for now), `vigilante.exe`, the folder and the NVIDIA driver profile name are unchanged, so existing setups keep working.
- **Loading is not compiling:** the top overlay says "Loading cached pipelines" while a batch comes from the cache and
  "Compiling pipelines" when it is compiled; the log line when the queue is ready says how many were loaded from the
  cache and how many compiled.
- **Upstream VIgilante fixes** merged up to 2026-12-06 (d16 integer views, one-time pipelines never budget-dropped, DXIL
  validator, both descriptor heap sizes, native pipeline blobs scoped to the adapter and driver, the crash
  diagnostics `VIGILANTE_STACKS_AT_KILL=1` and `VIGILANTE_TITLE_WATCHDOG=0`, `VIGILANTE_AGILITY=0`, the NVIDIA 616.x shadow shader
  guard, and more).

## Install (3.0.0)

1. Take a working `Larp\` folder (see the VIgilante quick start below) and stop every running `vigilante.exe`.
2. Download `VIgilante-3.0.0.zip` from the
   [3.0.0 release](https://git.gtahub.st/johnders/VIgilante/releases/tag/v3.0.0) and replace
   `VIgilante\bin\vigilante.exe` with the one inside. Keep it in `bin` beside the shader folder.
3. NVIDIA only: run `vigilante.exe nv-profile --mb 2048` once as administrator (or use the launcher's button).
4. The first start after updating rebuilds the native pipeline cache (about 4 minutes): it is scoped to the adapter and
   driver now.

The one exe runs on NVIDIA and AMD; "NVIDIA" in the name is the tested status, not a separate build.

## Known issues

- AMD (RDNA2): device removal in play, cause not found. Run with `VIGILANTE_D3D12_DRED=1` and send `play.log`
  and `data\<title id>\crashes.log` with the driver version.
- Micro-stutter in busy scenes (about 9000 draws a frame) is being investigated; send the newest
  `vigilante-profile-*.log` (in the `logs` folder) after a few minutes of play.
- New menu texts are English only.
- The Setup page's downloads and folder picker have been run on one machine only; the FSR zip is a samples package
  (the three DLLs are taken from its FSR sample).
- A shader cache of tens of GB on a nearly full system drive is a suspect for stutter: keep room on the drive that holds
  `%LOCALAPPDATA%\D3DSCache` and `NVIDIA\DXCache`, and the Windows pagefile.

---

# VIgilante (Community Enhanced Fork)

A modified version of [VIctory](https://github.com/Marvisak/VIctory), a
compatibility layer that runs an Xbox Series title natively on Windows from
files the user supplies.

**This repository contains no game files, code or assets.** You need your own
copy of the game. It is not affiliated with or endorsed by the game's
developer or publisher.

> **Community & Backup Channel (Fluxer):** Join **[https://fluxer.gg/AIsq2bg7](https://fluxer.gg/AIsq2bg7)** for release announcements, AMD/Linux testing, troubleshooting, and backup updates.
>
> **Codeberg Mirror (backup if GitHub is unavailable):** **[https://codeberg.org/gamingwithhomie/larp](https://codeberg.org/gamingwithhomie/larp)** — same code, branches, tags, and release ZIPs (`larp-v1.0.11-windows-nvidia.zip`, `larp-v1.0.11-linux-proton.zip`, `larp-v1.0.11-windows-amd.zip`).

---

## Documentation Hub

| Guide | What It Covers |
|---|---|
| **[Releases — Which One Do I Download?](docs/releases.md)** | Stable vs AMD channels, FULL vs UPDATE zips, updating without recompiling shaders, verifying SHA-256 |
| **[Setup, Quick Start & Save Migration](docs/setup-and-quickstart.md)** | Required `Larp\` folder structure, `nv-profile`, VRAM presets (`series-s` vs `series-x`), laptop iGPU fix, save transfers, AmericasLauncher |
| **[Troubleshooting, Exit Codes & Crash Offsets](docs/troubleshooting-and-crashes.md)** | Instant fixes for `-2005270523`, `-1073741819` (AMD), `-1073740791` (`WaterTarget`), `-2147483645` (`+0x3e42541`, `+0x247af2d`, etc.) |
| **[Controls, Mouse & Keyboard, DualSense & Mods](docs/controls-and-input.md)** | Raw Input mouse capture, default PC GTA keys, custom [`controls.example.ini`](docs/controls.example.ini), native DualSense USB/BT, `mods\` loader |
| **[Community FAQ (Q&A)](docs/faq.md)** | Why RAM/FPS is better (UMA), Ray Tracing & resolution defaults, 5–10 min 8 GB crash fix, Profile Inspector `victory.exe` mistake, building from source |
| **[CLI & Environment Variables Reference](docs/environment-variables.md)** | Every `vigilante.exe` command and `VIGILANTE_*` environment switch |

---

## Original Stock Source vs. Enhanced Fork

Both the **untouched original `vigilante` release (`1c2a608`)** and our **Community Enhanced Fork** are preserved in this repository:

| Version | Branch / Release | Direct Source ZIP |
|---|---|---|
| **Enhanced Fork (Recommended)** | [`main`](https://github.com/gamingwithhomie/larp/tree/main) / [**Latest Release**](https://github.com/gamingwithhomie/larp/releases/latest) | [Download Enhanced Source (.zip)](https://github.com/gamingwithhomie/larp/archive/refs/heads/main.zip) |
| **Original Stock `larp` (`1c2a608`)** | [`stock-original`](https://github.com/gamingwithhomie/larp/tree/stock-original) branch / `v1c2a608-stock-original` git tag (archive — not on the Releases page) | [Download Stock Source (.zip)](https://github.com/gamingwithhomie/larp/archive/refs/tags/v1c2a608-stock-original.zip) |

---

## 5-Step Quick Start

> **Easiest (v1.1.0+):** Download the **FULL** zip from [**Releases**](https://github.com/gamingwithhomie/larp/releases/latest) (`larp-v1.1.0-windows-nvidia-FULL.zip`) — it is the complete ready-to-run `Larp\` folder (`configure.cmd`, `series-s.cmd`, `series-x.cmd`, `bin\vigilante.exe`, `bin\dlss\`, `bin\fsr\`, `bin\D3D12\`, `bin\shader-replace\`). No separate base/CNF package needed. Extract it, run `configure.cmd` once (point it at your own game folder), then `series-x.cmd` / `series-s.cmd`. The smaller **UPDATE** zip is only for people who already have a working `Larp\` folder (it replaces `bin\vigilante.exe`).

1. **Extract the FULL release zip** (or, if updating, extract the UPDATE zip over your existing `Larp\` folder).
2. **Run `configure.cmd`** and select your unpacked game folder (containing `game_scarlett_master.exe` and `.rpf` files).
3. **NVIDIA GPUs — Set Shader Heap once** (open **Windows PowerShell as Administrator** and paste one line):
   ```powershell
   & "C:\path\to\VIgilante\bin\vigilante.exe" nv-profile --mb 2048
   ```
   *(Use `--mb 1024` for 8 GB VRAM cards; no NVIDIA Profile Inspector needed!)*
4. **Laptops / CPUs with Integrated Graphics:** Go to **Windows Settings > System > Display > Graphics**, add `VIgilante\bin\vigilante.exe`, and set it to **High Performance** (your dedicated GPU).
5. **Launch via `series-s.cmd`** (recommended for 8–12 GB VRAM) or **`series-x.cmd`** (16 GB+ VRAM). **Wait for the shader compilation counter at the top of the window to reach 100%** — keyboard, mouse, and controller input are intentionally held until compilation finishes!

---

## Fast Self-Diagnosis (Most Common Issues)

*(Full details and register/offset tables in **[docs/troubleshooting-and-crashes.md](docs/troubleshooting-and-crashes.md)**.)*

| Symptom / Error | Cause & Fix |
|---|---|
| **`exit -2005270523`** (`0x887A0005` after loading screen) | **GPU Device Removed.** On NVIDIA, run `& "C:\path\to\VIgilante\bin\vigilante.exe" nv-profile --mb 2048` (or `1024`) from **Admin PowerShell**. On 8–12 GB cards, use `series-s.cmd` and set `stream_budget = 2500` in `options.ini`. |
| **`exit -1073741819`** (`0xC0000005` on **AMD RX 9060 XT / 9070 / 9070 XT**) | **AMD `amdxc64` shader compiler crash.** Replace `VIgilante\bin\vigilante.exe` with [**v2+**](https://github.com/gamingwithhomie/larp/releases/latest) AND **delete the entire `VIgilante\cache` folder** before launching so broken cached DXIL is rebuilt. |
| **`exit -1073740791`** (`WaterTarget: no host copy`) | **Wrong GPU or out of VRAM.** Force `VIgilante\bin\vigilante.exe` to **High Performance** in Windows Graphics Settings (fixes laptops/iGPUs), launch `series-s.cmd`, and set `stream_budget = 2000` in `options.ini`. |
| **`exit -2147483645`** (`+0x3e42541` in `crashes.log` after title screen) | **Missing texture DB file.** Verify `<game_dir>\data\ttdb\graphics\ttdb_graphics.ttpf` (`34,411,776` bytes) exists — incomplete game dumps sometimes omit the `graphics\` subfolder. |
| **`exit -2147483645`** (`+0x247af2d` at `System Init`, Frame 0) | **Custom output resolution assert.** **Fixed in [v4+](https://github.com/gamingwithhomie/larp/releases/latest)** (`2560x1440`, `1920x1080`, `1664x936`, `1280x720` now launch cleanly via legacy UI layout + 2 MiB-aligned UI pool sizing). On older builds, delete `resolution = ...` from `settings.ini`. |
| **`Error: no replacement shaders: none of these folders exists`** | You ran `vigilante.exe` outside the full VIgilante package. Place `vigilante.exe` inside **`VIgilante\bin\`** next to `shader-replace\`, `dlss\`, and `fsr\`, and launch via `series-s.cmd` / `series-x.cmd`. |
| **Keyboard / Mouse / Controller doesn't respond at startup** | Wait for the pipeline compilation bar at the top of the screen to finish! For DualSense/controllers, also **close Steam and DS4Windows** so they don't hijack the controller. |
| **Where is `controls.ini`? / How to transfer Darner saves?** | `controls.ini` is optional — copy [`docs/controls.example.ini`](docs/controls.example.ini) to `Larp\controls.ini` to customize keys. For saves, copy **both** `saves\` and `storage\` into `Larp\data\7952987A\` ([guide](docs/setup-and-quickstart.md#4-migrating-game-saves-darner--victory--foxhound--larp)). |
| **Missing voice audio on phone calls** | **Fixed in [v5+](https://github.com/gamingwithhomie/larp/releases/latest)** — ported `DECODE_CONVERT_OPUS` + `CONVERT_PCM` sample-rate conversion (`xapu.dll`) and XMA2 overlap carry/resume (`acphal.dll`). Update `VIgilante\bin\vigilante.exe` to the latest release. |

---

## Reporting Bugs (`vigilante zip-logs`)

If you hit an issue not covered above, generate a sanitized log archive (your **Windows username is automatically stripped**):

```powershell
& "C:\path\to\VIgilante\bin\vigilante.exe" zip-logs
```

Attach the generated `logs\vigilante-logs-*.zip` in your VIgilante home along with your GPU, driver version, CPU, RAM, and launcher (`series-s` / `series-x`) in **[GitHub Issues](https://github.com/gamingwithhomie/larp/issues)** or our **[Fluxer Community Channel](https://fluxer.gg/AIsq2bg7)**.

---

## What's Added in This Fork

Features ported from **Darner** (`GPL-3.0-or-later`) and community patches into `vigilante.exe`:

- **Phone Call & Voice Audio Fix (`xapu.dll` + `acphal.dll` + XMA2)** — full `DECODE_CONVERT_OPUS` and `CONVERT_PCM` sample-rate/pitch conversion, unaligned output safety, `ApuHeapGetState`, and XMA2 overlap-buffer carry/resume so in-game phone calls play cleanly.
- **Custom Output Resolution Fix (`1440p` / `1080p` / `936p` / `720p`)** — prevents the `System Init` Frame 0 (`+0x247AF2D`) assert when setting custom output resolutions in `settings.ini` or `F1`.

- **v3.0.0** — the code is renamed from larp to VIgilante: crates `vg-*`, the app package `vigilante`, the environment variables only `VIGILANTE_X` (the old `LARP_X` are no longer read), the old-log and old-profile migrations and the `larp\mods` and `larp\mfg` lookups are gone, and the cache image files are now `vg-image-*.dll` (the old ones are rebuilt, and can be deleted). Not played, not measured. Notes: `docs/release-notes/3.0.0.md`.
- **v2.2.8** — two optional third-party additions, both off by default and never played: a SETUP-page download of MFG Unlocker v1.7.3 (size and SHA-256 pinned) and VISE v0.3.2 as an entry on the MODS tab (pinned download, loaded by the layer; one of VISE or Kerosene at a time). No Default profile value changed. Notes: `docs/release-notes/2.2.8.md`.
- **v2.2.7** — TrueKeys (MODS tab, off by default) brought up to upstream 0.1.9: the world map answers W A S D again where two Windows clocks drift, a trigger pressure meter (tap Alt, mouse up / down), Settings with the mouse, scope zoom on the wheel, the vehicle camera stays where you look, Rest on Backspace, horn on G, H for the wardrobe. An unchanged `truekeys.ini` is updated, an edited one is left alone. Includes everything of 2.2.6. No Default profile value changed.
- **v2.2.6** — Opt-in Scoped copy barrier (SETTINGS > Engine & Memory, off by default; measured as no significant gain on an RTX 4070). Launcher: a SESSIONS tab (track record of every play session: fps over time, percentiles, the profile used), the PLAY Profile card shows the profile again, the graphics card pill sits on the banner above the profile pill, the update button and language box fit their words. No Default profile value changed.
- **v2.2.5** — TrueKeys keyboard layouts (AZERTY, QWERTZ, Spanish, Italian, Portuguese, UK, Nordic, US International, detect from Windows; English unchanged, never played). The launcher in French, Spanish, German and Russian, chosen from the language of Windows or a dropdown on the PLAY page. No Default profile value changed. Not played yet.
- **v2.2.4** — Kerosene, a story-mode menu (F9, F11 noclip, F12 ghost camera), as the second mod on the MODS tab, off by default. Never played. The banner picture in the launcher is clipped to its rounded corners. No Default profile value changed. Not played yet.
- **v2.2.3** — A VIgilante label over the game, above the performance panel (F2 hides it, on by default). A MODS tab, with TrueKeys keyboard and mouse as the first mod (off by default). Three 3840x2160 Default profiles, new memory budgets in the Default profiles. Three changes from larpcity/larp as options, off by default (VIGILANTE_READ_HANDLES, VIGILANTE_SAMPLER_ORDER, VIGILANTE_UPLOAD_AHEAD). Not played yet.
- **v2.2.2** — Squares on water fixed (new NVIDIA replacement-shader pack). The program carries its own C++ runtime, so an old Visual C++ runtime no longer crashes it at start. The launcher warns about an old runtime or NVIDIA driver and marks cards as hardware or virtual. Optional depth of field setting. Experimental ultra-wide output. Not played yet.
- **v2.2.1** — Replacement shaders have a folder for each kind of card (`shader-replace-nvidia`, `shader-replace-amd`), and the game reads the one for the card it runs on. Existing folders keep working; the shaders are unchanged.
- **v2.2.0** — One build for NVIDIA and AMD. AMD support is experimental: card-specific workarounds ported from iceboerg00/larp-amd (GPL-3.0-or-later, with the work of the projects it names), switched on only for AMD cards, and AMD's own replacement shaders. FSR now loads (it never did, on any card). The components question has Yes, No and Cancel again, and FSR is asked for only off NVIDIA.
- **v2.1.2** — Launcher only. The PLAY screen warns when NVIDIA's shader heap is at its 512 MB default (it can end the game with a device removal, and a driver update can reset it), with a button that sets it after Windows asks for administrator permission. The log fills the window and scrolls.
- **v2.1.1** — Keyboard and mouse. `I` `K` `J` `L` are look up, down, left and right, `E` is also D-pad right and `C` also right stick click, in new and existing `bindings.ini` files; a key you set, or already use for something else, wins. F1 > Keys now reads and writes `bindings.ini` (it wrote `controls.ini`, which the default mouse and keyboard did not read for keys), and `bindings.ini` is now the only place the keys are read from: at the first start it is brought up to date once (keys you had set in `controls.ini` are copied in where it had its defaults; the old file is kept as `bindings.ini.before-2.1.1`). A changed key works at once; the key pictures on screen follow the same file only from the next start (F1 > Keys has a Restart row). Also in 2.1.1: the launcher installs an update only if it is signed with the project's key, the program has version information and no folder names from the build PC, and packages are unpacked without a PowerShell script. F1's Invert Y, Invert wheel and Re-center view now work with it. With `VIGILANTE_KBM_EXPERIMENTAL=0` the menu and the pictures use `controls.ini` as before.
- **v2.1.0** — Performance and stability. The Default profiles turn on four options: `VIGILANTE_PATCH_ZERO=1` (Intel processors: the game's memory-clearing loop runs as native code instead of being emulated at every use; does nothing on AMD processors), `VIGILANTE_HEAP_ONE=1` (one graphics memory heap of a kind is made at a time), `VIGILANTE_COMPILE_ASYNC=1` with `VIGILANTE_PIPE_URGENT=3` (a draw whose pipeline is not ready is skipped for a moment instead of freezing the picture). Measured on an RTX 4070 with an i9-13900K, in play on different routes: frames over 55 ms went from 3.3% to 0.6-1.5% with the native loop, about 1 fps more on average, and one freeze at world entry (about 1.5 s) instead of two. If something is missing or wrong in the picture, set `VIGILANTE_COMPILE_ASYNC=0`; after a new crash, set `VIGILANTE_PATCH_ZERO=0`. All four stay off unless a profile turns them on; your own profiles keep what they set. New logging options for reports, all off: `VIGILANTE_FREEZE_LOG`, `VIGILANTE_SLOW_FRAMES`, `VIGILANTE_PIPE_TIMES`, `VIGILANTE_HEAP_TIMES`. The version is part of the shader cache key, so the first start recompiles shaders once.
- **v2.0.15** — Fixes colour banding (flat colour steps in the sky, water and skin) with the Default profiles: they no longer turn on `VIGILANTE_QUAD_ASYNC`, `VIGILANTE_SCRATCH_AHEAD`, `VIGILANTE_SCREEN_EARLY` and `VIGILANTE_TEXTURE_AHEAD`. One of the four causes it; which one is not known yet. Pipeline pre-making stays on. A profile of your own keeps the values it sets: set the four to `0` there. The version is part of the shader cache key, so the first start recompiles shaders once.
- **v2.0.14** — Run logs go into a `logs` folder in your VIgilante folder and are named `vigilante-profile-<time>.log`; at the launcher's start, your existing `larp-*.log` files are moved there (renamed, never deleted or overwritten) and the status line says how many. The `larp.exe` copy beside `vigilante.exe` is no longer kept or updated (an old one on disk is left alone and ignored). Visible texts say VIgilante, not larp. New opt-in `VIGILANTE_BACKGROUND_ECORES=1`: on a CPU with efficiency cores (Intel hybrid), the Direct3D background workers and the pipeline threads are moved to them so they stop competing with the title's threads; it does nothing on other CPUs. Advanced: the texture-ahead memory (MB), seconds and maximum rows are pick-lists. The version is part of the shader cache key, so the first start recompiles shaders once.
- **v2.0.13** — Launcher: the window is 20% bigger (1344 x 864) and uses the room on the Play, Settings and Profiles pages. New Default profile `Default - Series X - 1440p - Benchmark` (40 fps, DLSS Quality, LICM 2, PACE 1, overlay off): the profile that rendered cleanly in the colour tests. The run log gains, once a second, where the title's time goes outside "preparing" (submission-lock wait, frame-cap sleep, time in Present) and a line of CPU time by thread (`VIGILANTE_THREAD_TIMES=0` turns it off). New opt-in texture-ahead options, all off: `VIGILANTE_TEXTURE_AHEAD_CARD`, `_BIG`, `_DEEP`, `_LET_GO_S`. Known and not understood: with the `Default - Series X - 1440p - High` profile some builds showed posterised colours that the Benchmark profile did not; the cause is not found yet. The version number is part of the shader cache key, so the first start recompiles shaders once.
- **v2.0.12** — Launcher: the Setup page scrolls with the mouse wheel, so every component (including Replacement shaders and Streamline) can be reached. The version is part of the shader cache key, so the first start recompiles shaders once.
- **v2.0.11** — Fixes the black terrain, banded colours and missing ground that 2.0.9 and 2.0.10 could show: VIgilante's "compact placed view shapes" change is taken out again (the bisect: with only that change reverted the picture is right). Launcher: derived profiles. A profile can be based on another (`base = <name>` in its file) and holds only what it overrides, so the Default profiles can keep improving while your own profiles follow them. The Settings page shows "Based on X, N overrides", an Overrides/All filter, an override chip with the base value and a reset on each changed row; the Profiles page lists derived profiles under their base and has New from this, Change base and Make standalone.
- **v2.0.10** — Launcher: the update check, saves list and downloads use a built-in WinHTTP client instead of curl.exe (fixes "curl.exe is not available ... os error 50"). New Setup component "Replacement shaders": downloads or repairs the shader-replace folder from the release page, and the "Not running" box offers it when the game stops with "no replacement shaders". The DLSS SR marker in the CARD_TIMES log line. The VIgilante changes to the DirectStorage store and to the retained descriptor bitmaps, tried after 2.0.9, are not in: a run with them looked worse and they are held back until checked.
- **v2.0.9** — CPU-side trims from larp, always on and with no change in what is drawn: compact title-memory copy indices, borrowed release ranges and mip layouts, per-frame fault scratch and cached idle copy candidates, a lock-free range set for heap queries, views indexed by compact hashes, compact placed view shapes, and fewer clones in the ray-tracing live holds. New opt-in switches: VIGILANTE_REFLEX_SLEEP=0 (skip the driver's pre-tick Reflex sleep) and VIGILANTE_MOVREL_WATERFALL=1 (a translator lever from Darner).
- **v2.0.8** — ports from Darner and veccnf, each opt-in: VIGILANTE_TITLE_PRIORITY_MAX (the title's threads held at a priority at most), VIGILANTE_SCREEN_EARLY (passes over the screen made first), VIGILANTE_POOL_SMALL (small textures of the alias pool at 4 KiB steps), VIGILANTE_LICM 1-3 (loop-invariant code motion in the shader translator) and VIGILANTE_WINDOW_POOL (card-mapped window buffers kept for reuse). The twelve Default profiles turn on the first two. VIGILANTE_PERF_OVERLAY=off/false/no now really mean off, and the overlay key is F3 in the texts.
- **v2.0.7** — a progress box over the launcher while an update downloads (bytes, a bar, then unpacking and putting it in place), and while the save library is fetched (the SAVES page no longer freezes the first time it is opened: the fetch runs on its own thread).
- **v2.0.6** — the graphics card chip in the title bar is a drop-down of the adapters the system has (kept in `launcher-gpu.txt`, handed to the game as `VIGILANTE_GPU`; it replaces the Settings option of 2.0.5); the saves download works (the file names are encoded) and the archives are also kept as the `saves-library` release here, tried first.
- **v2.0.5** — the round VI logo is the program's icon (Explorer, taskbar, Alt+Tab); a Graphics card option (default, NVIDIA, AMD, Intel; `VIGILANTE_GPU` also takes a part of a card name or `#2`) for machines that pick the integrated card, and the adapters found are logged.
- **v2.0.4** — fixed: the SAVES page was empty on an install made by updates (a release holds only the program); the first time it is opened with an empty library, the save archives are downloaded from AmericasLauncher. The zip now holds `vigilante.exe` only (no `larp.exe` copy). Timing added to the log: texture misses and the DLSS feature at world entry.
- **v2.0.3** — fixed: after Check for updates the launcher now restarts by itself (it failed with "The handle is invalid"). It takes effect from the update after this one, since the restart code is the old version's.
- **v2.0.2** — from the upstreams: the long-session slowdown fix (origin: placed views no longer grow the view table by about 15,000 entries a second; `VIGILANTE_OWNERLESS_VIEWS`); two options, off by default: `VIGILANTE_COMPILE_ASYNC` (a draw whose pipeline is not made yet is skipped while the workers make it; experimental) and `VIGILANTE_ZEROED_HEAPS` (veccnf: the card's copies of title memory placed in zeroed heaps, not committed one by one). No shader recompile.
- **v2.0.1** — the default cache and data folders are beside the program (`VIgilante\cache`, `VIgilante\data`; older `%LOCALAPPDATA%` ones are moved there by a rename); the Default profiles keep the vehicle camera where you put it; from GIMZZY larp 2.0.0: `v_interp_p2_f16` obeys omod and clamp (blocky smoke, fire, blood), idle descriptor-table copies are freed, and `VIGILANTE_TILED_SHADOW_TOGETHER` (off) for the tiled shadow blocks. Programs using `v_interp_p2_f16` are translated again (a one-time shader rebuild for them).
- **v2.0.0** — the new names. The program is **`vigilante.exe`** (the release zip also holds `larp.exe`, a copy, so scripts and shortcuts that say `larp.exe` keep working; the two are kept the same program by every update). The variables are **`VIGILANTE_X`** (`VIGILANTE_X` is still read; the new one wins); profiles saved with the old names are converted after a backup. The default folders are `%LOCALAPPDATA%\VIgilante\cache` and `\data` (the old `larp` ones are moved, never copied or deleted). Twelve Default profiles (Series X 1440p/1080p, Series S 1080p/720p, each High/Mid/Low), which cannot be renamed or deleted.
- **v1.3.1** — launcher: Ctrl+A, Ctrl+C, Ctrl+X and Ctrl+V in the ADVANCED search box; both Default profiles set `VIGILANTE_QUAD_ASYNC=1` again (the stall it removes costs more than the early blocky shadows it may cause). Engine unchanged.
- **v1.3.0** — mouse and keyboard: the GIMZZY 2.0.0 stack (`bindings.ini` pad, native 1:1 look, menu and map pointer) is now the default (`VIGILANTE_KBM_EXPERIMENTAL=0` brings the old one back); keyboard driving (W/S gas and brake, Shift/Ctrl lean, Space handbrake); the F1 menu takes the mouse; the F1 sensitivity and aim sensitivity scale the native look. The Series X Default profile uses DLSS quality. No shader recompile.
- **v1.2.2** — launcher: a Show log button brings back a hidden live log; the Default profiles skip the intro (`VIGILANTE_SKIP_INTRO=1`) and no longer set `VIGILANTE_QUAD_ASYNC` (a suspected cause of blocky shadows in the first minute). Engine unchanged.
- **v1.2.1** — launcher: two shipped Default profiles (Series S Medium, Series X High) with the smooth-play options, replaced at every update (a note on the Profiles page and on a change); the self-update restarts the launcher into the new version. Engine unchanged from 1.2.0.
- **v1.2.0** — engine, all new behaviour opt-in and off by default: `VIGILANTE_PREMAKE_DRAWN` (+ `VIGILANTE_DRAWN_KEEP_MAX`, `VIGILANTE_PREMAKE_EXTRA`) makes and keeps the pipelines draws asked for in earlier runs while warming up; `VIGILANTE_TEXTURE_AHEAD` and `VIGILANTE_SCRATCH_AHEAD` keep texture copies and list scratch made ahead; `VIGILANTE_QUAD_ASYNC`, `VIGILANTE_DRIVER_CACHE_TRIM`, `VIGILANTE_MEMORY_ORPHANS` (from VIgilante, #468) and `VIGILANTE_STALL_SAMPLE_MS` (stall stacks). No cache-key change: the pipeline cache is kept. Every variable is on the ADVANCED page.
- **v1.1.3** — launcher only: SAVES page (load a save archive with a backup first; `saves-library/` credits AmericasLauncher), keep the launcher open with a live log, update check at every start and on PLAY, ADVANCED search box and group filter, drop-downs on the monitor the launcher is on, themed message boxes and file pickers. No shader recompile.
- **v1.1.2** — input batch (#146 pad/KB+M ownership + short taps, #134 opt-in keyboard driving, #136 key-cap prompts in auto, #144 output-size HUD compositing), FG pacing judder fix (#186); AMD/Linux branches add PR #183 wide-heap (2M) lighting/water/facial replacement shaders (``bin\shader-replace\heap-2097152``) — use the UPDATE zip so the new shaders land too.
- **v1.1.1 Hotfix** — wave64 stall-guard retry fixes the 3 refused lighting pipelines (`CS_CalcRasterClassificationListCounts`) broken since v1.0.10 on 32-lane hosts (NVIDIA + Linux/Proton), faster pipeline prewarm (only previously-used variants), Wine/Proton fixes (worker stack, sparse, guard), Streamline FG backend (opt-in `VIGILANTE_FG_BACKEND=streamline`), DittoSR upscaler/frame generator, device-removal diagnostics (`VIGILANTE_D3D12_DRED=1`, `VIGILANTE_BYTE_VIEWS=0`, `VIGILANTE_SHADER_REPLACE=0`). **Note:** shader-translator changes mean one full shader recompile on first launch after updating — after that the cache is reused.
- **9-Language UI Localisation (`--lang` / `VIGILANTE_LANGUAGE` / `F1` Language Menu)** — English, Deutsch, Français, Español, Polski, Português (Brasil), Türkçe, 简体中文, and 繁體中文 with automatic OS language detection and Unicode/CJK overlay rendering (PR #13, #53, #48).
- **Standalone CPU DSP Reverb (`chad.dll`)** — real partitioned frequency-domain FFT convolution for room/tunnel/environment acoustic reverb instead of dry silence (PR #1).
- **Opt-in Stutter-Free Pipeline Wait Budget (`VIGILANTE_PIPELINE_WAIT_MS=8`)** — caps per-frame graphics pipeline compilation wait so new shaders while driving don't hitch the render thread (PR #3).
- **Full Mouse & Keyboard Support (`VIGILANTE_CONTROLS=auto|mnk|pad`)** — Raw Input (`WM_INPUT`) mouse look, LMB/RMB triggers, MMB/XButton1/XButton2, scroll-wheel cycling, sensitivity/invert options, and custom `controls.ini`.
- **Native DualSense / DualSense Edge / DualShock 4 HID** (USB & Bluetooth) with rumble, lightbar (`VIGILANTE_DS_LIGHTBAR=RRGGBB|off`), **adaptive triggers** (`VIGILANTE_DS_TRIGGERS=1`), and trigger rumble (`VIGILANTE_DS_TRIGGER_RUMBLE=1`).
- **PlayStation & PC Keyboard Button Prompts** (`VIGILANTE_PROMPTS=auto|playstation|keys|xbox`).
- **Auto NVIDIA Shader Heap Fix (`vigilante nv-profile`)** — sets `0x001ABC0F` (`1024` or `2048` MiB) via NVAPI without NVIDIA Profile Inspector.
- **AMD `amdxc64` Crash Fixes** — includes both the DXIL `size_view_handle` non-uniform buffer query fix and automatic skip of `cad3ecfdcdcf2a7d` on AMD GPUs (`VIGILANTE_LEAVE_OUT` also supported).
- **MFG Unlocker support (`VIGILANTE_MFG_UNLOCKER=1`, off by default)** — loads the third-party MFG Unlocker DLL, which shows DLSS frame generation on cards where it is otherwise hidden (RTX 20/30 series, some 40-series setups; not needed where the game already lists it). The launcher's SETUP page can download it (v1.7.3, SHA-256 checked); not tested in the game yet.
- **Built-in `mods\` DLL/ASI Loader + Z-ROX Controller Hold (`VIGILANTE_TRAINER=1`)**.
- **Display Mode, Refresh Rate & Dark Title Bar** (`VIGILANTE_DISPLAY_MODE=borderless|fullscreen|windowed`, `VIGILANTE_DISPLAY_REFRESH=<Hz>`, `VIGILANTE_DARK_TITLE=auto|1|0`).
- **Live Exposure / Brightness Slider (`VIGILANTE_EXPOSURE` + `F1` Menu)** (`-2.0` to `+2.0` EV live).
- **Native HDR10 Output (`VIGILANTE_HDR=1`)** (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`).
- **Startup Hardware & Driver Advisor** + **One-Click Log Packager (`vigilante zip-logs`)** + **DirectStorage & Preload Thread Tuning** (`VIGILANTE_DSTORAGE_WORKERS`, `VIGILANTE_DSTORAGE_STAGING_MB`, `VIGILANTE_PRELOAD_THREADS`).

---

## Building from Source

Requirements: Windows 10/11 x64, Rust (`1.98+` or latest `stable`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

```powershell
$env:RUSTUP_TOOLCHAIN = 'stable'
cargo build --release -p vigilante
# Then copy target\release\vigilante.exe into your VIgilante\bin\ folder!
```

---

## Credits & License

- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors (`GPL-3.0-or-later`).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, and Z-ROX controller hold.
- **GIMZZY larp 2.0.0** (`GPL-3.0-or-later`): the `bindings.ini` mouse and keyboard pad, the native 1:1 mouse look and the menu and map pointer behind `VIGILANTE_KBM_EXPERIMENTAL=1` (`mnk.rs`, `menumouse.rs`, `mouselook.rs`) are taken from it; they are Darner's code (v2026.12.04.01) carried further, see their headers.
- **[AmericasLauncher](https://github.com/isaac-btw/AmericasLauncher)** by isaac-btw and contributors (`GPL-2.0-only`): the save archives in [`saves-library/`](saves-library/README.md) are copied from its `saves` folder, and the SAVES page follows its Auto Save idea. Thank you.
- **[Kerosene](https://github.com/ACDevkit/Kerosene)** by ACDevkit and contributors (MIT) and **[ViceHook](https://github.com/0x000NULL/vicehook)** by Ethan Aldrich (MIT): the Kerosene mod on the MODS tab, notices in [`crates/vg-kerosene/vendor/`](crates/vg-kerosene/vendor/). Body Shape: Modmee, after the research of KLVS and Z-ROX.
- **[VISE](https://github.com/letilav0/vise)** by letilav0 (MIT): the VISE mod on the MODS tab (downloaded on request, never bundled); see [docs/third-party-vise.md](docs/third-party-vise.md).
- **[TrueKeys](https://github.com/FiveNine/truekeys)** by FiveNine and contributors (MIT): the TrueKeys mod on the MODS tab.
- **[MFG Unlocker](https://github.com/dashdogy/MFG-Unlocker)** by dashdogy (Michael Robles) (MIT; its DLL also embeds XeSS frame generation data derived from Intel's XeSS SDK, which is Intel's work under Intel's licence terms, not MIT): not shipped with VIgilante. The launcher's SETUP page downloads release v1.7.3 from its release page on your click, after checking its SHA-256, for the option `VIGILANTE_MFG_UNLOCKER`.
- **[XCL](https://github.com/ivall/xcl)** by ivall and contributors (`GPL-2.0-only`) as behavioral reference.

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

---

## Upstreams

VIgilante is a fork of larp. Darner is a fork of larp too, and is one upstream among the others. Changes are taken from each of them where they help, tested here, and often made an option that is off by default. The repositories followed:

| Upstream | Repository | What is taken from it |
| --- | --- | --- |
| **larp** (the base) | [gamingwithhomie/larp](https://github.com/gamingwithhomie/larp) | The code this fork is built on; its fixes and performance work are merged in regularly. |
| **Darner** | [tyr0nsur/Darner](https://github.com/tyr0nsur/Darner) | DualSense, button prompts, `nv-profile`, HDR10, exposure, AMD fixes, options and ports. |
| **Darner** (mirror used here) | [TrustNo1/Darner](https://git.gtahub.st/TrustNo1/Darner) | The same project, followed through this mirror too. |
| **GIMZZY larp** | [aldnatael/CNF-GIMZZY-AldnataelFIX](https://git.gtahub.st/aldnatael/CNF-GIMZZY-AldnataelFIX) | The mouse and keyboard stack (`bindings.ini`, native look, menu and map pointer). |
| **veccnf** | [Vect/veccnf](https://git.gtahub.st/Vect/veccnf) | Options and performance changes, compared and ported one at a time. |

Also used as references, credited above: [VIctory](https://github.com/Marvisak/VIctory), [AmericasLauncher](https://github.com/isaac-btw/AmericasLauncher) and [XCL](https://github.com/ivall/xcl).

