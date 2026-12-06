# CLI Commands & Environment Variables Reference

> **Names (2.0.0):** every variable is `VIGILANTE_X`. The older `LARP_X` spelling still works (the new one wins when both are set), and profiles saved before 2.0.0 are converted by the launcher (after a backup).

---

## 1. CLI Subcommands (`larp.exe`)

| Command | Description |
|---|---|
| `larp.exe run "<game_exe>" --execute [--console series-x\|series-s] [--stream-budget <MB>]` | Runs the title (normally invoked via `series-s.cmd` / `series-x.cmd`). |
| `larp.exe nv-profile` | Shows the current NVIDIA driver shader heap (`0x001ABC0F`) setting for `larp.exe` (no Admin needed). |
| `larp.exe nv-profile --mb 2048` *(or `1024`)* | Creates/updates the `"VIgilante (shader heap)"` NVIDIA driver profile (run from **Administrator** PowerShell/CMD). |
| `larp.exe nv-profile --remove` | Removes the `"VIgilante (shader heap)"` NVIDIA profile (requires Administrator). |
| `larp.exe zip-logs` | Bundles `logs/*.log`, `options.ini`, `controls.ini`, `crashes.log`, and `settings.ini` into `Larp\logs\larp-logs-<timestamp>.zip` with your Windows username stripped out. |
| `larp.exe config` | Displays active `VIGILANTE_GAME_DIR`, `VIGILANTE_CACHE_DIR`, and `VIGILANTE_DATA_DIR` paths. |
| `larp.exe shaders export <out.hints> [--from <file.hints>...] [--no-local] [--build <label>]` | Exports recorded pipelines (`created-pipelines.bin` + `quad-pipelines.txt`) from your local cache (and/or merges existing `.hints` files) into a compressed, BLAKE3-checksummed `.hints` bundle containing **no copyrighted game shader code**. |
| `larp.exe shaders info <file.hints>` | Verifies a `.hints` recording's checksum and prints its build label, pipeline count, quad-mask variant count, and unique shader hashes per stage. |
| `larp.exe shaders import <file.hints> [<game_path>...] [--jobs <N>]` | Resolves shader hashes from a shared `.hints` file against your own game files (`VIGILANTE_GAME_DIR` or explicit paths) and populates `<cache_dir>\pipelines\`. |
| `larp.exe shaders precompile [<file.hints>] [--game <path>...] [--jobs <N>] [--shaders-only]` | Translates recorded shaders into `<cache_dir>\shaders\` and compiles host D3D12 pipelines into `<cache_dir>\pipelines\blobs*\` offline (skipping already-cached blobs). Pass `<file.hints>` to import and precompile in one step, or `--shaders-only` to skip host D3D12 compilation. |

---

## 2. Environment Variables (`VIGILANTE_*`)

Set these in `Larp\bin\launch.ps1` (or in your shell before running `larp.exe run`):

### Input, Mouse & DualSense
| Variable | Values | Default | Description |
|---|---|---|---|
| `VIGILANTE_CONTROLS` | `auto`, `mnk`, `pad` | `auto` | `mnk` forces PC Mouse & Keyboard mode; `pad` disables Raw Input mouse capture; `auto` uses KB+M until a gamepad is used. |
| `VIGILANTE_MOUSE_SENS` | float (e.g. `1.0`, `1.5`) | `1.0` | Mouse look sensitivity multiplier (can also be set in `controls.ini`). |
| `VIGILANTE_MOUSE_INVERT_Y` | `0`, `1` | `0` | Inverts vertical mouse look when `1`. |
| `VIGILANTE_WHEEL_SCROLL_INVERT` | `0`, `1` | `0` | Inverts scroll-wheel weapon/radio cycling direction. |
| `VIGILANTE_RT` | `0` | on | `0` turns host ray tracing off for the run (the path a card below DXR tier 1.1 takes): no ray-tracing structures are built, the programs that need them are dropped, and their memory and the positions' pool are not used. Also the launcher's Ray tracing option (Engine & Memory). Untested on the title; try it before relying on it. |
| `VIGILANTE_MEM_LINE` | `1` | off | Writes the layer's memory account at the normal log level (it is a debug line otherwise), every 30 s and when the card's use passes its budget: the card's target and use, what each pool holds, the streamed textures' heaps, and how many textures were placed past the target. Also on with `VIGILANTE_MEM_OWNERS=1`. |
| `VIGILANTE_MEM_OWNERS` | `1` | off | Diagnostic: counts live D3D12 memory by heap type and by creation call stack, logged every 30 s (stacks are `larp.exe` offsets, resolved against `larp.pdb`). Slows resource creation a little; leave off for play. |
| `VIGILANTE_VEHICLE_AUTO_CENTER` | `0`, `1` | `1` | Set `0` to keep the vehicle camera where you left it (no auto-center; build 1.0.2.1). Also `vehicle_auto_center` in `controls.ini`. |
| `VIGILANTE_KEYBOARD_DRIVING` | `0`, `1` | `0` | Set `1` for keyboard driving: at the wheel W / S are gas / brake, Shift / Ctrl lean, right / left mouse buttons are LB / RB (build 1.0.2.1). Also `keyboard_driving` in `controls.ini`. |
| `VIGILANTE_PROMPTS` | `auto`, `playstation`, `keys`, `xbox` | `auto` | In-game button icon style, chosen once at start. `auto` = key caps with `VIGILANTE_CONTROLS=mnk` or when no controller is connected, PlayStation symbols if a DualSense/DS4 is connected, otherwise Xbox; `keys` = PC keyboard key caps. |
| `VIGILANTE_DS_TRIGGERS` | `0`, `1` | `0` (`1` in `launch.ps1`) | Enables DualSense adaptive triggers over USB & Bluetooth. |
| `VIGILANTE_DS_TRIGGER_RUMBLE` | `0`, `1` | `0` | Mirrors controller rumble onto DualSense triggers. |
| `VIGILANTE_DS_LIGHTBAR` | `RRGGBB` hex or `off` | blue | Custom DualSense LED lightbar color (e.g. `FF0080`) or `off`. |

### Display, HDR, Upscaling & Frame Generation
| Variable | Values | Default | Description |
|---|---|---|---|
| `VIGILANTE_DISPLAY_MODE` | `windowed`, `borderless`, `fullscreen` | `windowed` | Automatically enters Borderless or Exclusive Fullscreen at startup. |
| `VIGILANTE_DISPLAY_REFRESH` | `<Hz>` (`24..500`) | desktop | Target refresh rate when `VIGILANTE_DISPLAY_MODE=fullscreen`. |
| `VIGILANTE_DARK_TITLE` | `auto`, `1`, `0` | `auto` | Applies Windows 10/11 dark title bar (`auto` follows system theme). |
| `VIGILANTE_EXPOSURE` | `-2.0` .. `+2.0` | `0.0` | Live brightness offset in EV (also adjustable live in the `F1` menu). |
| `VIGILANTE_SKIP_INTRO` | `0`, `1` | `0` | Skips the intro movie at start (the 3840x2160, 450-frame first movie), straight to the menu. No later movie is skipped. |
| `VIGILANTE_SKIP_BINK` | `0`, `1`, `all` | `0` | Skips Bink movies: `1` those that play once (logos, intros), `all` the looping ones too (menu backgrounds, which then stay dark). Movies looked up by `GetProcAddress` are not wrapped. |
| `VIGILANTE_EXPOSURE` | `-2.0` .. `+2.0` | `0.0` | Live brightness offset in EV (also adjustable live in the `F10` menu). |
| `VIGILANTE_HDR` | `0`, `1` | `0` | Enables native HDR10 (`DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020`) when Windows HDR is on. |
| `VIGILANTE_HDR_MAX_NITS` | `200..10000` | EDID | Overrides display peak luminance reported to the title in HDR10 mode. |
| `VIGILANTE_HDR_PAPER_WHITE` | `80..500` | `150` | SDR HUD / UI brightness in nits when `VIGILANTE_HDR=1`. |
| `VIGILANTE_MFG_UNLOCKER` | `0`, `1` | `0` | Loads `winmm.dll` from `mfg\` before D3D12/NGX init to unlock DLSS Frame Gen on RTX 30-series GPUs. |
| `VIGILANTE_MFG_UNLOCKER_DLL` | `<path>` | unset | Explicit path to MFGUnlocker `winmm.dll`. |
| `VIGILANTE_CVV` | `0`, `1`, `off`, `on` | `0` (`off`) | Opt-in NVIDIA NVAPI CPU-Visible VRAM (CVV) for NVIDIA GPUs with Resizable BAR / expanded BAR1 (> 256 MiB) when D3D12 `GPU_UPLOAD` is unavailable (e.g. RTX 20 Turing or Windows 10 / pre-24H2 RTX 30/40/50; also toggleable in `F1` -> `nvapi_cvv`, applies on next start). |
| `VIGILANTE_FG_HUDLESS` | `0`, `off`, `false`, `no` to disable | on | Frame generation excludes the title's interface (DLSS-G `HUDLess` / FSR `HUDLessColor`) by capturing the frame before the UI composite. Set to `0` only if that capture misbehaves; frame generation then works as before it existed. |
| `VIGILANTE_FG_PACE_MADE` | `0` to disable | on | Frame generation paces the shown frames from when the GPU has made the first generated one, not from the title's present. Before, the generated frame reached the screen a generation's GPU time late while the title's own frame kept its slot, so the gaps alternated short and long (judder at an even frame count). `0` restores the old timing. |
| `VIGILANTE_FG_BACKEND` | `ngx`, `streamline` | `ngx` | Backend of DLSS frame generation. `ngx` is larp's own path (Windows and Wine alike). `streamline` is opt-in: NVIDIA Streamline (`sl.interposer.dll` + `sl.dlss_g`/`sl.reflex`/`sl.pcl`/`sl.common`, `nvngx_dlssg.dll`) is loaded before the device, the direct queue and swap chain are made through its proxies, and DLSS-G generates and paces frames at each present; Reflex then goes through Streamline. Without it, nothing of Streamline is loaded. Anything missing: a warning and the plain present. |
| `VIGILANTE_STREAMLINE_DIR` | `<path>` | first holding `sl.interposer.dll` of `<exe>\streamline`, `<exe>\dlss`, `VIGILANTE_DLSS_PATH` | Streamline's folder (`VIGILANTE_FG_BACKEND=streamline` only). |
| `VIGILANTE_STREAMLINE_VERIFY` | `0` to skip | on | Authenticode signature check of `sl.interposer.dll` before it is loaded (`VIGILANTE_FG_BACKEND=streamline` only). |
| `VIGILANTE_STREAMLINE_LOG` | `<folder>` | unset | Streamline's own verbose log in that folder (`VIGILANTE_FG_BACKEND=streamline` only). |
| `VIGILANTE_SL_BUFFERS` | `2..8` | `4` | Back buffers of the swap chain while Streamline owns it (`VIGILANTE_FG_BACKEND=streamline` only). |
| `VIGILANTE_DITTOSR_PATH` | `<folder>` | `dittosr\` beside `larp.exe` | Folder holding DittoSR's `amd_fidelityfx_dx12.dll` (and its `dittosr.ini`): the upscaler `dittosr` and the frame generator `ditto` in the `F1` menu. DittoSR's frame generation is given the frame without the interface and the interface is put back over its frames unmoved (off with `VIGILANTE_FG_HUDLESS=0`). |
| `VIGILANTE_MOUSE_CAMERA` | `direct`, `1`, `native` | unset (right stick) | Opt-in direct 1:1 mouse camera (no stick deadzone/smoothing) ported from Darner; `VIGILANTE_MOUSE_CAMERA_SENS` sets radians per mouse count (default `0.0015`). |
| `VIGILANTE_MAP_MOUSE` | `0` to disable | on (mouse & keyboard) | Mouse on the world map: click = waypoint, drag = pan, wheel = zoom, right click = back. |
| `VIGILANTE_FIRST_PERSON` | `0`, `1` | `0` | The title's own first-person view (also the `F1` `first_person` row and `F7` in game). Game build 1.0.2.1 only. |

### Mods, AMD Workarounds, Performance & Diagnostics
| Variable | Values | Default | Description |
|---|---|---|---|
| `VIGILANTE_NO_MODS` | `0`, `1` | `0` | Skips loading `.dll`/`.asi` files from `mods\` when `1`. |
| `VIGILANTE_HOST_NAME` | `<file name>` (e.g. `host.exe`) | unset | From the start of `run --execute` until the mods are loaded (a `winmm.dll` proxy beside `larp.exe`, MFG Unlocker, `mods\`; a library loaded early, such as NVIDIA's, can pull the proxy in on its own), the process' main module goes by this file name, in the same folder, for mods that only start in a host program they know (`GetModuleFileNameW(NULL)` in their `DllMain`). Put back right after, so larp's own path is unchanged. `winmm.dll` is delay-loaded, so a proxy beside `larp.exe` is loaded by full path at that point instead of at process start; the log and the run summary name the `winmm.dll` in use. |
| `VIGILANTE_AGILITY` | `0` | unset (Agility SDK 1.620 from `bin\D3D12\`) | `0` runs on Windows' own D3D12 runtime instead of the bundled Agility SDK; buffer views then fall back to by-element. Without a `bin\D3D12\D3D12Core.dll`, or with one of another version, larp also asks Windows for that runtime or version. For bisecting `0x887A0005`. |
| `VIGILANTE_TRAINER` | `0`, `1` | `0` | Maps Z-ROX shared controller-hold page at `0x5A52_4F58_0000`. |
| `VIGILANTE_AMD_GLASS_PREPASS` | `0`, `1` | `0` | Keeps breakable-glass shader `cad3ecfdcdcf2a7d` on AMD GPUs when `1` (skipped by default on AMD to prevent `amdxc64` crash). |
| `VIGILANTE_LEAVE_OUT` | `<hash1>,<hash2>` | unset | Comma-separated 16-hex-char shader hashes whose pipelines should be skipped. |
| `VIGILANTE_PRELOAD_THREADS` | `low`, `medium`, `high`, `max`, `<1..32>` | `high` (75%) | Worker thread count for background shader/pipeline compilation. |
| `VIGILANTE_PRELOAD` | `0`, `1` | `0` | Pipeline preload run: makes the pipelines earlier runs listed, saves the list and blobs, then exits before any input, so the next start's menu hold is short. `VIGILANTE_PRELOAD_FLUSH_S` (default `10`) is the wait for the blob writer before exiting. |
| `VIGILANTE_SHADERS_HINTS` | `<file.hints>`, `<folder>`, `0`/`off` | auto (`Larp\hints\*.hints`, `Larp\*.hints`, `Larp\bin\hints\*.hints`, `Larp\bin\*.hints`) | Bundled `.hints` shader recordings automatically imported into `<cache_dir>\pipelines\` on launch (`larp run --execute`) and before `larp shaders precompile`, so startup warmup compiles them automatically with no extra steps. Already-imported files are skipped in <1 ms via `<cache_dir>\pipelines\imported-hints.txt`. Set `0`/`off` to disable. |
| `VIGILANTE_WORKER_STACK_MB` | `0`, `<1..1024>` | `64` under Wine, Rust default elsewhere | Stack size of the pipeline worker threads. Under Wine, vkd3d-proton's DXIL to SPIR-V translation can recurse past the 2 MiB default. Reserved, not committed. `0` = Rust default (2 MiB). |
| `VIGILANTE_GUARD_HOT` | `<ms>`, `0` | `20` under Wine, `0` elsewhere | A guarded memory block the title writes again within this time of its guarding stays unguarded that long and is re-copied at each refresh instead. Fewer write faults and protection changes, which are far more costly under Wine. `0` = off. |
| `VIGILANTE_WINE_NO_SPARSE` | `0`, `1` | `1` under Wine, `0` elsewhere | No reserved (tiled) buffers: ray tracing structure memory, the positions pool and streamed geometry buffers are made whole. Works around an NVIDIA driver GPU VA mapping failure under Proton + vkd3d-proton (`intermapRegisterDmaMapping: Failed to insert new mapping node`) that took the whole PC down. `0` = keep reserved buffers. |
| `VIGILANTE_PROFILE_LOG` | `0` | on | Every run of the title writes its log (fps and ms per frame, pipeline, memory and compile reports; `full` adds the card's time by what ran, which costs frame time) to `larp-profile-<UTC date-time>.log` in the folder of `larp.exe` (the current folder if that is not writable), and switches `VIGILANTE_CARD_TIMES` on unless you set it. `0` turns it off. `larp.exe zip-logs` includes these files. |
| `VIGILANTE_PACE` | `0`, `1` | `0` (off) | Opt-in even frame pacing without frame generation: a present that is ready early is held back (up to 0.6 of a frame, by a thread of its own, the copy already sent so the frame rate is untouched) until the mean frame time since the last one has passed, so frames reach the screen at an even beat. Not applied while DLSS/FSR frame generation, Streamline or Reflex run. Ported from Darner via veccnf; Darner measured frames 10 ms or more apart 76% -> 16% and the 95th-percentile frame time 64 -> 47 ms. A log line every 5 s says how many were held. |
| `VIGILANTE_LICM` | `0`, `1`, `2`, `3` | 0 (off) | Opt-in loop-invariant code motion in the shader translator: 1 pure values leave their loops, 2 also constant buffer rows at constant indices from blocks a loop runs only sometimes, 3 also descriptor handles. Ported from Darner (where level 2 is on and took 2.8 ms of an RTX 2080 Ti's frame in one scene); not measured here. It changes every translated shader, so the first run with it re-translates and recompiles everything (the cache keeps the old ones apart). |
| `VIGILANTE_POOL_SMALL` | `0`, `1` | 0 (off) | Opt-in: in the alias pool (cards without room for a host copy each), a small texture (64 KiB or less, not a target) is laid out and made at multiples of 4 KiB instead of 64 KiB, so its copies take less card memory. Ported from Darner, where it is on for a discrete NVIDIA card; its pool differs from ours, and it saw device losses from small textures on another driver, so measure before trusting it. |
| `VIGILANTE_SCREEN_EARLY` | `0`, `1` | 0 (off) | Opt-in: a pass over the screen (no vertex input, no depth) is queued, when the title creates it, ahead of the other graphics pipelines, so it is made before the world's first draw asks for it. Ported from Darner, where it is on; not measured here yet. |
| `VIGILANTE_TITLE_PRIORITY_MAX` | `-1`, `0`, `1`, `2` | unset (off) | Opt-in: every thread of the title is held at this priority at most (0 is normal), the audio thread at time critical is kept. Ten job threads ask for highest and spin while they wait, taking processors from the submitting thread; Darner measured 52.6 to 48.1 ms a frame with 0. Not measured here yet. |
| `VIGILANTE_PIPELINE_WAIT_MS` | `<ms>` (e.g. `8`) | `0` (off) | Opt-in per-frame wait budget (ms) for non-lasting graphics pipelines to eliminate shader-compilation hitches while driving. |
| `VIGILANTE_COMPILE_MEMORY` | `0`, `1` | `1` | A driver shader compile starts only while the PC's commit (the system's own figures, pagefile growth counted), less what the compiles running are expected to take, stays over the commit floor; otherwise it waits (up to 60 s on a pipeline worker, 8 s elsewhere) and is then refused rather than risk the process. `0` turns the wait off. Ported from Darner. |
| `VIGILANTE_COMMIT_FLOOR_MB` | `<MB>`, `0` | `4096` | Commit that must remain after a driver compile starts. `0`: not checked. |
| `VIGILANTE_MEMORY_FLOOR_MB` | `<MB>`, `0` | `1024` | Soft floor of free physical memory: under it driver compiles go one at a time (none is refused for that alone). `0`: not checked. |
| `VIGILANTE_COMMIT_GROWTH` | `0` | counted | `0`: commit left is the system's limit of the moment only; by default what the pagefiles may still grow by is counted too. |
| `VIGILANTE_LANGUAGE` | `auto`, `en`, `de`, `fr`, `es`, `pl`, `pt-BR`, `tr`, `zh-CN`, `zh-TW` | `auto` (OS UI) | UI/overlay/CLI language (also switchable live in the `F1` menu or via `--lang`). |
| `VIGILANTE_DSTORAGE_WORKERS` | `<1..64>` | logical cores | Worker thread count for DirectStorage decompression. |
| `VIGILANTE_DSTORAGE_STAGING_MB` | `<16..512>` | `32` | DirectStorage staging buffer size in MiB for fast NVMe drives. |
| `VIGILANTE_STACKS_AT_KILL` | `0`, `1` | `0` | `1` prints every thread's stack when the title's 30 s watchdog kills the run (write to address 0, `+0x23cf683`), to name what the frame loop was stuck in. |
| `VIGILANTE_TITLE_WATCHDOG` | `0` | unset (left alone) | `0` tells the title's 30 s watchdog to quit (1.0.2.1 only), so a long stall is not ended as a crash at `+0x23cf683`. A real hang then stays a hang. |
| `VIGILANTE_NO_ADVISOR` | `0`, `1` | `0` | Silences startup NVIDIA shader heap and XMP/EXPO RAM speed warnings. |
| `VIGILANTE_D3D12_DEBUG` | `0`, `1` | `0` | Enables the Windows D3D12 debug layer (requires Graphics Tools optional feature). |
| `VIGILANTE_D3D12_DRED` | set / unset | unset | Device-removed data: on a device removal the log names the command each list stopped at and the faulting GPU address. Small CPU cost. |
| `VIGILANTE_BYTE_VIEWS` | `0` | unset (on where supported) | `0` makes every buffer view by element instead of `ID3D12Device15::TryCreateShaderResourceView` byte-offset views. For bisecting `0x887A0005`. |
| `VIGILANTE_SHADER_REPLACE` | `<folder>`, `0` | `bin\shader-replace` | Folder of replacement shaders; `0` runs every shader as translated (no folder needed). For bisecting `0x887A0005`. |
| `VIGILANTE_FAST_HEAP_TABLES` | `0`/`off` to disable (takes effect on restart) | on | Fast-path `(list.id(), heaps)` cache check in `draw::State::heap_buffers` and `view_shifts`. |
| `VIGILANTE_OPT_COPY_BATCH` | `0`/`off` to disable (takes effect on restart) | on | Unifies disjoint `pieces_send` + `small_send` + `heapfeed` copies into one `copy_send`, sorts/coalesces contiguous copies, and orders overlapping runs on one `ID3D12GraphicsCommandList7` with a `COPY_DEST` global enhanced barrier. |
| `VIGILANTE_OPT_VIEW_MIRROR` | `0`/`off` to disable (takes effect on restart) | on | Skips redundant `null_for` D3D12 calls via per-slot `null_kind`, shadows `strides` to avoid no-op WC GPU memory flushes, and uses a lock-free `is_buffer` bitset in `HostHeap::note_buffer` (on top of 64-stripe `HostHeap::made`). |
| `VIGILANTE_OPT_LIST_REUSE` | `0`/`off` to disable (takes effect on restart) | on | Skips redundant `HostList::clear()` in `HostList::reset()` on already-released lists, guards empty `own_back()`, and batches `SPARE_STATES`/`IDLE` locks in `list::recycle()`. |
| `VIGILANTE_OPT_RELEASE_HELD` | `0`/`off` to disable (takes effect on restart) | on | Skips contending on `RELEASING` during speculative `queue::release_held` calls (`try_lock` + `RECHECK` handoff), and drops completed release-only COM uploads/shadows on a bounded low-priority `larp-reaper` thread. |
| `VIGILANTE_PREMAKE_DRAWN` | `1` | off | Warm-up for smooth play. A pipeline a draw asks for is noted (`drawn-pipelines.txt` in the pipeline cache); the next start makes and keeps those while it warms up, so a draw does not create them on the title's thread (a stall of up to 14 s in a first run). Needs a run or two to learn the set; the start takes longer (about 1 to 2 minutes). |
| `VIGILANTE_DRAWN_KEEP_MAX` | number | `6000` | With `VIGILANTE_PREMAKE_DRAWN=1`: the most pipelines kept this way. A larger number keeps more in memory. |
| `VIGILANTE_PREMAKE_EXTRA` | number | `0` | With `VIGILANTE_PREMAKE_DRAWN=1`: also make and keep the first this many listed graphics pipelines (not only the drawn ones). Raise `VIGILANTE_DRAWN_KEEP_MAX` with it. Costs memory. |
| `VIGILANTE_TEXTURE_AHEAD` | `1` | off | Keeps host copies of the title's textures made ahead by a thread of its own, for the descriptions the title asks for repeatedly (and those earlier runs asked for, `texture-ahead.txt`), so the first use does not wait for the card's memory to be allocated. Uses card memory (see `VIGILANTE_TEXTURE_AHEAD_MB`). |
| `VIGILANTE_TEXTURE_AHEAD_MB` | number | `1536` | With `VIGILANTE_TEXTURE_AHEAD=1`: the most MB of card memory held in textures made ahead. |
| `VIGILANTE_TEXTURE_AHEAD_MAX` | number | `16` | With `VIGILANTE_TEXTURE_AHEAD=1`: the most copies of one description kept ahead. |
| `VIGILANTE_SCRATCH_AHEAD` | MiB | `0` (off) | Keeps this many MiB of full-size (4 MiB) list scratch chunks made ahead by a thread of its own, so a list that needs one does not wait for the card-mapped buffer to be made. Also raises the most scratch kept while no list holds it. |
| `VIGILANTE_QUAD_ASYNC` | `1` | off | A draw that wants the quad mask variant of a pipeline that is not made yet goes on with the base pipeline (drawn whole, as without the mask) instead of waiting; the variant is noted for the next start. |
| `VIGILANTE_DRIVER_CACHE_TRIM` | seconds | `0` (off) | Every this many seconds the driver's shader cache (D3DSCache) is let out of the working set, which it fills while pipelines are made. |
| `VIGILANTE_MEMORY_ORPHANS` | `1` | off | Lets go the numbered copies of title memory that only the table holds (#468), returning memory. A shader that reads such a copy after it is let go reads zeros for a frame. |
| `VIGILANTE_STALL_SAMPLE_MS` | milliseconds | unset (off) | Diagnostics: every stall (no frame begun) that lasts this long gets every thread's stack printed to the log, up to 30 times a run (use with `VIGILANTE_STALL_S`, which only reports stalls of 20 s). Resolve the offsets against the matching `.pdb`. |
| `VIGILANTE_TILED_SHADOW_TOGETHER` | `1` | off | The six tiled shadow programs (`CS_ShadowRenderTiled*`) keep the 64 console lanes of a wave together (the stripped form) instead of two lanes to a host thread. From GIMZZY larp 2.0.0, where dark blocks on foliage, fences and clothes went away with it (RTX 4080, Proton); not yet seen on this build, so it is a switch. Those programs are made again (their cache key changes). |
| `VIGILANTE_COMPILE_ASYNC` | `1` | off | **Experimental.** A draw whose pipeline is not made yet is skipped for that frame while the workers make it (it is queued at once), so no title thread waits or compiles at a first draw. The culling chain, compute and bake draws and full-screen passes still wait, as without it. From GIMZZY larp 2.0.0 (on there). Skipped draws are counted in the log (`draws skipped while their pipeline is made`). A one-time set-up draw can be lost: GIMZZY saw hair and the sky stay wrong for minutes after cold runs; see the two settings below, which limit that. |
| `VIGILANTE_COMPILE_ASYNC_AFTER` | `<title frame>` | `2400` | With `VIGILANTE_COMPILE_ASYNC=1`: nothing is skipped before this title frame, so the load and the first minutes of the world wait as always. |
| `VIGILANTE_COMPILE_ASYNC_WINDOW` | `<title frames>` | `300` | With `VIGILANTE_COMPILE_ASYNC=1`: a pipeline's draws are skipped for this many title frames from its first skip; after that it is waited for as without the option, so no draw of one pipeline is lost for good. |
| `VIGILANTE_ZEROED_HEAPS` | `1` | off | The card's copies of title memory and of buffer objects are placed in 64 MB heaps made zeroed (each piece used once, so every buffer still starts on zeros) instead of being committed one by one, about 0.35 ms each on an 8-core PC (5,193 of them made a 2.6 s hitch at a movie's start). From veccnf (c5c3d132), where it is on. Buffers over 8 MB, or past the waste limit, are committed as before. |
| `VIGILANTE_ZEROED_HEAPS_WASTE_MB` | `<MB>` | `512` | With `VIGILANTE_ZEROED_HEAPS=1`: the bytes left unused in heaps kept alive before buffers are committed again. |
| `VIGILANTE_GPU` | `nvidia` / `amd` / `intel` / `<part of a name>` / `#<n>` | unset (the card Windows prefers) | Which graphics card the game runs on: by vendor, by a part of the adapter name (`4070`), or by its place in the list (`#2`, from 1). The log lists every adapter found ("host device: adapter found"). Nothing matching: a warning, and the usual card is used. The launcher's Graphics card option sets the vendor choices. |
| `VIGILANTE_OWNERLESS_VIEWS` | `<n>` | `1048576` | The table entries kept for views that have no resource (origin a3e55315 and 97bf3946: placed views no longer take a new shape each for the stack bytes in their padding, which grew the table by about 15,000 entries a second and took 16.7 GB after 70 minutes). `0` keeps all, as before. |
| `VIGILANTE_KBM_EXPERIMENTAL` | `0`, `1` | `1` | Mouse and keyboard from GIMZZY larp 2.0.0 (Darner's code): keys and mouse buttons as the pad's buttons, triggers and left stick from `bindings.ini` beside `larp.exe` (written with a default on first use, or give `VIGILANTE_MNK_BINDINGS` a path), native 1:1 mouse look, a real pointer on the title's menus and the map. Replaces the layer's own mouse and keyboard while on; 0 brings the layer's own back. |
