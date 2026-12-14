# Default profiles: the [env] sets

The 18 shipped `Default - ...` profiles (`apps/vigilante/src/launcher/default-profiles/*.ini`) carry one of four
environment sets. A default profile is not an engine default: every option below is off in the engine unless a
profile turns it on. Only the `[env]` blocks differ between the sets; `[settings]`, `[menu]` and `[controls]` are the
per-profile resolution, upscaler and memory values.

| Set | Profiles |
| --- | --- |
| full | Series X 1080p / 1440p / 2160p, Mid and High (6) |
| lean | all six Series S, and Series X Low (3): 9 in all |
| benchmark | Series X 1440p Benchmark: the full set plus `LICM`, `PACE`, `PERF_OVERLAY` (set to 0: the benchmark starts without the overlay; the other profiles leave it at its default, on) |
| fair bench | Series S 1080p Fair Bench and Series X 2160p Fair Bench: no `[env]` lines at all (see below) |

| Key | full | lean | What it is for |
| --- | --- | --- | --- |
| `VIGILANTE_PREMAKE_DRAWN` | 1 | 1 | pipelines the title drew in earlier runs are made and kept at the start |
| `VIGILANTE_PREMAKE_EXTRA` | 20000 | 10000 | more listed pipelines made at the start (memory: lean keeps fewer) |
| `VIGILANTE_DRAWN_KEEP_MAX` | 30000 | 20000 | cap of pipelines kept (drawn ones are about 7,000 in a played cache) |
| `VIGILANTE_PIPE_URGENT` | 3 | 3 | workers that make only what a draw waits for now |
| `VIGILANTE_HEAP_ONE` | 1 | 1 | one heap of each kind is made at a time |
| `VIGILANTE_PATCH_ZERO` | 1 | 1 | Intel: the memory-clearing loop runs as native code (never reached where the CPU has `clzero`) |
| `VIGILANTE_TITLE_PRIORITY_MAX` | 0 | 0 | the title's job threads stop spinning at the highest priority |
| `VIGILANTE_READ_HANDLES` | 1 | 1 | one file handle per loading thread (only on drives without seek penalty) |
| `VIGILANTE_SAMPLER_ORDER` | 1 | 1 | samplers in one order so cached pipelines are found (NVIDIA only; first start rebuilds the pipeline cache once) |
| `VIGILANTE_UPLOAD_AHEAD` | 1 | not set | upload memory made ahead, up to 768 MB of RAM |
| `VIGILANTE_BARRIER_DEDUP` | 1 | 1 | a repeated global barrier is recorded once |
| `VIGILANTE_RT_COUNTERS_VRAM` | 1 | 1 | ray-tracing counters buffer in card memory |
| `VIGILANTE_SKIP_INTRO`, `VIGILANTE_VEHICLE_AUTO_CENTER` | 1, 0 | 1, 0 | user preferences, unchanged |

Not in any default, on purpose: `VIGILANTE_COMPILE_ASYNC` (skips draws of pipelines not made yet; with a cold or
partly warm pipeline cache it dropped over a million draws in one run), `VIGILANTE_CACHE_ARCHIVE` (hides the loose
cache from an existing install until it is migrated), `VIGILANTE_TEXTURE_AHEAD` and its siblings (colour banding),
`ZEROED_HEAPS`, `TILED_LANE_PAIRS`, `LOCAL_SHADOW_FIX` (picture or VRAM effects not yet judged), `TRUEKEYS`
(replaces the mouse and keyboard), `READINGS` and `GPU_PASSES` (diagnostics). Tests in `launcher/profile.rs` pin all
of this.

## The fair bench class (3.1.4)

`Default - Series S - 1080p - Fair Bench` and `Default - Series X - 2160p - Fair Bench` hold the "bench config" of the
actiVIty fair test (activity.wtf/method, read 2026-12-14): the console's own values for the game's settings, the title's
own upscaler (`upscaler = off`: it renders at two thirds of the output, 1280x720 or 2560x1440), the frame-rate cap
and desired frame rate raised to 60, the sync interval 1, and every "set by the bench" row at the title's value (frame
generation, Reflex, upscaler sharpening off; texture detail full; depth of field 100). The bench's page takes fidelity
points off for any shortcut, so these two profiles carry **no `[env]` line**: nothing that changes what is drawn or
leaves work out, and nothing that only speeds the run up either, so the two profiles measure the layer as it ships.

Absent on purpose, each with its reason:

| Not set | Why |
| --- | --- |
| `VIGILANTE_COMPILE_ASYNC`, `QUAD_ASYNC`, `PIPELINE_WAIT_MS`, `RT=0`, `LOCAL_SHADOW_FIX` | leave shaders, pipelines or draws out, or replace shaders |
| `VIGILANTE_UPSCALER`, `UPSCALER_SCALE`, `FRAME_GENERATION`, `REFLEX`, `DRAW_SCALE`, `DOF`, `SHARPENING`, `TEXTURE_DETAIL` | the shortcuts the page switches off |
| `PREMAKE_DRAWN`, `PREMAKE_EXTRA`, `DRAWN_KEEP_MAX`, `PIPE_URGENT`, `HEAP_ONE`, `PATCH_ZERO`, `TITLE_PRIORITY_MAX`, `READ_HANDLES`, `SAMPLER_ORDER`, `UPLOAD_AHEAD`, `BARRIER_DEDUP`, `RT_COUNTERS_VRAM` | smoothness options of the other classes: none changes the picture, but they are timing helps the bench does not list, so they stay out |
| `VIGILANTE_PACE`, `LICM` | not judged for this: left out |
| `SKIP_INTRO`, `VEHICLE_AUTO_CENTER`, `PERF_OVERLAY` | user preferences; the page does not need them |
| logging switches | frame logging is the bench's own |

`[menu]` holds only `console`. `stream_budget` (3000 in the other profiles) lowers the title's texture pool from its
6236 MB, and the page says "no texture memory cap", so it is not set. `card_budget` is not set either: without a value
the layer goes by the system's own budget for the card (a value names a lower one, which then holds).

Rows of the page that these profiles do not hold: Render scale (the game's) 1/1 (with the title's own upscaler its
meaning is not clear: the title's scaler renders at two thirds whatever it reads, and a native value could change the
render size); Volumetrics quality 4 and Water quality 4 (both consoles: our quality lists run low to ultra, and the title's
4 is its "custom" level, which is not offered); and for Series S Grass detail distance 0.8 and Texture level bias -1.5, which
our option lists do not offer (a profile drops a value its option does not list). These stay at the title's default.
