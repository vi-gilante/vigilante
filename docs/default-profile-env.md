# Default profiles: the [env] sets

The 16 shipped `Default - ...` profiles (`apps/vigilante/src/launcher/default-profiles/*.ini`) carry one of three
environment sets. A default profile is not an engine default: every option below is off in the engine unless a
profile turns it on. Only the `[env]` blocks differ between the sets; `[settings]`, `[menu]` and `[controls]` are the
per-profile resolution, upscaler and memory values.

| Set | Profiles |
| --- | --- |
| full | Series X 1080p / 1440p / 2160p, Mid and High (6) |
| lean | all six Series S, and Series X Low (3): 9 in all |
| benchmark | Series X 1440p Benchmark: the full set plus `LICM`, `PACE`, `PERF_OVERLAY` (set to 0: the benchmark starts without the overlay; the other profiles leave it at its default, on) |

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
