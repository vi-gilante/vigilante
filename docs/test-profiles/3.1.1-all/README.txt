VIgilante test build "3.1.1 all" (branch integ/3.1.1-test = vg-3.1.0 + feat/basics-tab + perf/cpu-hasher-profile + feat/gpu-passes +
feat/archive-migrate, four real merge commits). NOTHING WAS PLAYED, NOTHING IS MEASURED. Unit tests and a compile only.
vigilante.exe is a PLAIN cargo build (profile release-fast): it carries personal paths and must NEVER be published.
Report: benchmark\reports\aggregate-311-2026-12-12.md (merge conflicts, option classification with code evidence, risks).

== What is inside the exe ==
 1. Basics tab (launcher): a first settings group "Basics" with the most used options (same values as the other tabs), the Upscaler mode
    drop-down with real render sizes, the frame generator "Auto (...)" entry, a memory recommendation row with "Apply preset" (only on click).
 2. CPU: the layer's fast hasher on the remaining submit-path maps (always on, output-neutral by construction) and the exe is built with
    fat LTO + one codegen unit (release-fast). panic stays unwind.
 3. GPU passes: VIGILANTE_GPU_PASSES=1 prints a "gpu passes" table once a second; and a read-only HAGS line at start, "hags=<state>" on every
    "readings" line (always on, writes nothing).
 4. Archive: "vigilante shaders migrate create|import|verify|list" and, in the launcher's SETUP page, a "Cache archive" row that only SUGGESTS
    (read-only scan; Migrate asks first). Nothing reads the archive in the game: the runtime cache path is unchanged. Do not click Migrate
    unless you want to test it; it needs about 43 GB free for a full create on the real cache.
 5. Packed shader archive at runtime: VIGILANTE_CACHE_ARCHIVE=1 makes the game read AND write the packed archive (<cache>\archive\: shaders.*,
    blobs-<driver>.*) instead of the loose files; with it on, loose files are neither read nor written. Same keys as the loose cache, so what
    "vigilante shaders migrate create" packs from this build's loose cache is found. Off by default. Only profile X193 turns it on.
 Everything new that could cost fidelity, stability or speed is an option, off by default.

== Install ==
Copy vigilante.exe, vigilante.pdb, hints\ and shader-replace-fixes\ together into the run folder's bin\ (the folder of the current
vigilante.exe; keep the old exe as vigilante.exe.old to go back). hints\ and shader-replace-fixes\ are the 3.1.0 data zip's, unchanged.
Copy the four .ini files from profiles\ into the launcher's profiles folder. One line (PowerShell; <run dir> is your run folder):
  Copy-Item -Recurse -Force <package>\* <run dir>\bin\ -Exclude profiles,README.txt; Copy-Item <package>\profiles\*.ini <profiles folder>
(or put the two folders in your .env keys as the hub tools do). First start after the exe change: translations are made again (the package
version is in the shader cache key); the first run of each profile that changes the shader keys (X192: TILED_LANE_PAIRS and LOCAL_SHADOW_FIX)
rebuilds a few pipelines and hitches once. Play each profile twice or ignore the first minute.

== Switching profiles ==
Launcher: pick the profile "X190 measure", "X191 safe optimizations", "X192 max" or "X193 archive" in the profile list (PLAY page), then PLAY. Check the
profile's [env] rows in the launcher's Environment list. All three: base "Default - Series X - 1440p - High" (as G180-G182), frame_rate 40,
motion blur off, frame generation OFF, borderless, and the same env rows your G profiles had: FREEZE_LOG=500, READ_HANDLES=1, SAMPLER_ORDER=1
(an existing optimization of yours, kept in all three, so nothing below differs by it), UPLOAD_AHEAD=1, TRUEKEYS=1. Then, per profile:

  X190 measure          + VIGILANTE_READINGS=1, VIGILANTE_GPU_PASSES=1. No optimization option beyond your own baseline.
                        The control, with the "gpu passes" table. The table has a cost (stamps), so for a clean fps control also run
                        once with the GPU_PASSES row removed (that is G181).
  X191 safe optimizations  + READINGS=1, BARRIER_DEDUP=1, RT_COUNTERS_VRAM=1, PACE=1.
  X192 max              + everything of X191, plus ZEROED_HEAPS=1, TILED_LANE_PAIRS=1, LOCAL_SHADOW_FIX=1.
  X193 archive          X191 + VIGILANTE_CACHE_ARCHIVE=1. A startup-time risk, so it is its own profile: with an empty or old archive the
                        first start translates and compiles everything again (long, stutters). Use it only after the archive is filled (below).
  Never combined: GPU_PASSES with CARD_TIMES (CARD_TIMES wins), PACE with frame generation (PACE yields by itself, but then it measures
  nothing), and none of QUAD_ASYNC / SCRATCH_AHEAD / SCREEN_EARLY / TEXTURE_AHEAD (colour banding).

== What each option really does (code read; see the report) ==
 BARRIER_DEDUP     a global barrier repeated within one barrier call of the title is recorded once.
 RT_COUNTERS_VRAM  the ray-tracing counters buffer lives in card memory (nothing reads it in this build; diagnostics build excluded).
 PACE              a present that is ready early is held up to 0.6 frame (thread of its own) for an even beat. Yields to frame generation,
                   Streamline and Reflex. Adds up to 0.6 frame of latency on held frames. Log line every 5 s ("presents shown at an even pace").
 ZEROED_HEAPS      title memory copies and buffer copies come from 64 MB zeroed heaps; may leave up to 512 MB of heaps unused (WASTE_MB).
                   Watch VRAM.
 TILED_LANE_PAIRS  eleven tiled shadow programs translated as lane pairs. Visual: look for dark square blocks on foliage, fences, clothes
                   (larp moved six OTHER programs off lane pairs after that), and for local-light shadow blocks going away.
 LOCAL_SHADOW_FIX  two local-light shadow tracers use fixed code from shader-replace-fixes\local-shadow. Visual: street lamps, car lights at night.
                   The log says "shader fix: the fixed code is used" or "refused" / "no fixed ... found".

== The packed archive (X193): point the build at your existing archive. COPY, never move; BACK UP first ==
  The archive folder is <cache>\archive (next to <cache>\shaders and <cache>\pipelines; the folder "vigilante shaders migrate" uses by default).
  Your existing one is already there, so there is nothing to move:
   1. Back it up: copy <cache>\archive to <backup folder> (about 3.8 GB). Quit the game and the launcher's pre-warm.
   2. Dry runs first (nothing is written): vigilante.exe shaders migrate create
      and: vigilante.exe shaders migrate list <cache>\archive --name shaders
   3. Fill it from your loose cache, shaders first: vigilante.exe shaders migrate create --only shaders --apply
      (about 22 GB; the loose files are only read. Add --modified-since YYYY-MM-DD, the day you first ran 3.1.0, to leave out loose shaders of older
      builds: their keys contain their own version and are never hit). Then optionally the blobs: ... create --only blobs --apply.
   4. Check: vigilante.exe shaders migrate verify <cache>\archive\shaders.vad
   5. Start with profile X193. The log line "cache archive: opened" per file (entries, startup_ms) and the per-second "cache archive" line
      (hits, misses) tell if it works: shader hits should be high from the first second; a big miss count means keys do not match.
  What your existing archive holds: 19,524 shaders tagged 0.1.0 (made by the 2.2.8 experiment, which dropped the package version from the key) and
  77,363 blobs. The shaders are read fine (format unchanged, tested on a copy) but this build's key differs, so they are never hit; the blobs ARE
  hit (their key does not depend on the build). To try it on a copy elsewhere: set VIGILANTE_CACHE_DIR to the copy's cache folder.

== What to play (the same for each profile; X190 first, then X191, then X192) ==
  1. The heavy spot (7,000 to 9,000 draws), same save, same time of day, same view. Stand still 3 minutes.
  2. A night street with lamps and car lights, 1 minute standing (shadows, X192 vs the others).
  3. 2 minutes of driving the same route.
  4. Quit from the menu so the logs are closed.

== What to look for in the log (logs\vigilante-profile-<UTC>.log) ==
  - "hardware GPU scheduling (HAGS): ..." near the start, and hags=<state> in each "readings" line. The kernel query number (70) was written
    from memory: if the line says "unknown / kernel caps not answered" the number or bit layout is wrong; tell me what Windows' Settings >
    System > Display > Graphics > Default graphics settings says (HAGS on/off).
  - "readings" lines (gpu_busy, cpu_submit_bound windows, frame_ms, vram); then: node tools\analysis\readings.js <log>.
  - "gpu passes (VIGILANTE_GPU_PASSES=1)" lines in X190: the phase table.
  - X191/X192: "barriers: VIGILANTE_BARRIER_DEDUP on", "host ray tracing: the counters' buffer is in the card's memory", "presents shown at
    an even pace ... held back", and in X192 "shader fix:" lines, the zeroed-heap line, and no "device removed" / crash.
  - Launcher: the Basics tab (change a value there, see it in its original tab); SETUP page "Cache archive" row (suggestion text only).
  Compare at equal draws (tools\analysis\bydraws.js, windows over 1000 draws); noise is about +-4 fps.

== Send back ==
  The three profile logs and which is which, play.log, crashes.log if any, and in words: any square blocks / dark patches / flicker (X192),
  any hitch or stutter you notice (X191 PACE), launcher oddities (Basics, SETUP row).

== NOT verified ==
  The runtime archive read/write path was never run in the game (tests: synthetic entries; a 500-entry read of a COPY of your real shader archive).
  The tool was never run on the full cache. Free space: a full create needs about 43 GB (the archive drive had 58 GB).
  Nothing was played. The launcher was never clicked live. The HAGS kernel query number 70 is unchecked. The archive's runtime read path
  is unchanged (the game does not read the archive). Stability, fidelity and speed of every option are unmeasured on this build.
