# Notes

## 2026-12-09 test/scoped-copy-barrier: what to play and read (not measured, no speedup claimed)

Two opt-in switches, both off by default; with both off the recorded barriers are the old ones
(`switch_off_waits_are_the_old_ones` test). From DelusionFix 1.5.2 via DropItLikeItsHot `5a41188`.

- `VIGILANTE_SCOPED_COPY_BARRIER=1`: the layer's own waits around buffer copies on the card name buffer
  stages, not SYNC_ALL. Texture copies (`read_back`) keep the full wait. Profile: `T91 scoped copy barrier`.
- `VIGILANTE_BARRIER_DEDUP=1`: a title barrier call's repeated identical global barriers recorded once.
- No live (F8) toggle: that A/B mechanism is on `perf/structure-tests` only; porting it was left out. Flip by
  restarting with the switch on and off.

Play: same place and settings twice (switch off, switch on), a few minutes of driving through the city.

Read in the log:
1. `barriers: copy waits per frame over N frames: x scoped, y full` every 30 s (info line, in every build).
   Off: all full. On: the difference is the full waits removed per frame. Diag build also has the line
   `copy waits per frame: ... scoped ..., ... full` in the barrier stats report.
2. Frame time / fps of the two runs. Unmeasured is not a pass.
3. Picture: whitish, flickering or missing output, popping meshes or wrong constants (a scoped wait that is too
   narrow would show as stale buffer data). Any of it: switch off, report where.

If the removed waits per frame are few (the count is the fast answer), stop there: nothing to gain.

## 2026-12-09 MFG Unlocker download (branch feat/mfg-unlocker-download)

- SETUP page last row downloads MFG Unlocker v1.7.3 (dashdogy, MIT; the DLL embeds Intel XeSS data under Intel's own
  terms) into `%LOCALAPPDATA%\VIgilante\mfg\winmm.dll`. Pin in `launcher/mfg.rs`: zip 5,365,303 bytes
  `004a2274...1222`, DLL 15,880,704 bytes `ae31d1d4...db7c` (same as VODKA's pins; fetched once into a scratch folder,
  hashed, never run). The release asset is `MFGUnlocker.dll`; we install it as `winmm.dll` because that is the name
  the loader (`mods.rs`) searches. Unproven that v1.7.3 loads as `winmm.dll` through our loader (VODKA loads it by path
  as `MFGUnlocker.dll`): if it fails, accept `MFGUnlocker.dll` in `mfg_candidates` too.
- The launcher's language tables are `lang/*.tsv`; `tools/launcher-lang.mjs` no longer regenerates them faithfully (it
  drops about 25 later rows), so rows were added to the tsv by hand and to `launcher-lang-more.mjs` for the record.
  The launcher has no pt-BR table and no `.po` catalogue (`p__` is game-side).
- Not played, not run in the game. Test exe: the `test-mfg-unlocker` folder beside the release folders.
## 2026-12-09 VISE as a built-in optional mod (feat/vise-mod)

- MODS entry "VISE" (off by default, per profile), Get/Update button (click + question, pinned size and SHA-256 of
  v0.3.2), install under %LOCALAPPDATA%\VIgilante\vise (launcher/vise_install.rs), layer side in apps/larp/src/vise.rs
  (called at the end of mods::load_all: LoadLibrary vise_core.dll, vise_core_bootstrap(root), watcher logs status).
- Audit: vise-source-audit-2026-12-09.md in the vigilante-compare folder. The zip was never opened.
- fragile: VISE reads the game TLS at gs:[0x58][0]; in our process that is vigilante.exe's block. Unverified. The log
  line "VISE script ticks" one minute after the build match tells. Game never run.
- No vise-mnk, no xinput proxy installed. No pt-BR table in the launcher (fr/es/de/ru only).

## 2026-12-12 refactor/vg-rename 
- Crates larp-* -> vg-*, paths larp_* -> vg_*, apps/larp -> apps/vigilante (package vigilante) by tools/rename-larp-to-vg.mjs
  (idempotent; rerun it on another branch before merging). LARP_* env names, larp_kero_* symbols, file/thread names left.
- Added legacy_targets in vg-core logging.rs so old LARP_LOG=larp_gpu=debug filters still work.
- Shader cache key hashes source text, so it changes with this rename (it also changes with every version bump).
- Target dir: `$VIG_BUILD_TARGET_DIR` (outside the tree). Nothing run, game never started.
- Step 2 (same day): LARP_X env names -> VIGILANTE_X in code (script mode --env). envnames::adopt_legacy copies an old
  LARP_X to VIGILANTE_X at start when that is unset and logs one warn line (names only). Drop after the release that ships it plus one.
  Left on purpose: shader macros LARP_VIEW_HEAP_SIZE / LARP_VIEW_HEAP_LAYOUT_INCLUDED (shaders/replace is never edited: packs).
- Step 3 (script --names): larp_x symbols (incl. C shim/vendor externs larp_kero_*, larp_d3d12ma_*), larp-x thread/temp names,
  Larp* launcher window classes -> vg_/vg-/Vigilante*. Kept: larp-image-*.dll, larp-profile-*.log, larp-logs-N.zip (existing
  installs), host window class "larp", Larp\ folders, larp.exe, .larp-root, upstream names/URLs, prose.
- 3.0.0 (same branch): LARP_ env compat, old-profile and old-log migrations, larp\mods and larp\mfg lookups removed; larp-image-* -> vg-image-*;
  host window class vigilante/title VIgilante; .larp-root -> .vg-root; prose larp -> VIgilante (script --prose). Version 3.0.0, notes in docs/release-notes/3.0.0.md.
  Found: tools/release.mjs (-p larp) and launcher-lang.mjs (apps/larp) named the old package/dir in array form: fixed.
  Kept game-facing names (adapter "larp console GPU", Streamline engine "larp 0.1", gameinput id, dstorage magic, D3DCompile name).
- Hints: discovery is relative to the exe (<exe dir>\hints, <exe dir>, <up>\hints, <up>), no larp names: rename did not break it; docs row fixed.
  shaders_cmd now logs one tracing line with the import counts. Recording union (115,857) vs current (88,870): same 15,028 shader sets,
  +26,987 records whose blend/depth-stencil1 values come from the DropIt-test and vodka-home caches (values our build never emits).
  Test folder benchmark\test-vg-3.0.0\hints\ holds the 3.0.0-labelled union; hints-alt\ the current-only file. Analysis script: forks\scratch\hints-diff.mjs.

## 2026-12-12 first-use counter
vg-gpu make.rs: FIRST_USE counters (blob re-make, not made when asked, skipped draws), said by first_use_report from the frame line report. Test first_uses_are_summed_and_taken_once passes; release build ok.

## 2026-12-12 hints test + settings handoff
First 3.0.0 runs read: hints import ok (115,857 queued), first-use lines show 0 blob re-makes; one compile-async skip burst at 14:51:55 (1 pipeline, not in cache). Re-export hints from local cache to cover it (shaders export --from). View distance / traffic / crowd settings (draw_scale, crowd_density, traffic_density in user settings.ini) have no code here; handed to session vg3-upstream (worktree from this branch).

## 2026-12-12 vg-3.0.1
- Ported: draw_scale/crowd_density/traffic_density (zeref a55161f6), VISE pin v0.4.0 (audited), TrueKeys 0.1.10 phone + pool aiming (0.2.2/0.3.0), merged feat/honest-readings.
- Not ported: larp/Darner/vodka commits since 12-09, TrueKeys 0.2.x-0.4.2 rest, Kerosene 0.11.0-alpha, VISE main. Test exe + README: benchmark\test-vg-3.0.1. Never played.

## 2026-12-12 vg-3.0.2: TrueKeys 0.4.2, Kerosene 0.11.0-alpha
- TrueKeys: one three-way merge 0.1.9 -> 0.4.2 (c5b17500). confine_cursor and vodka off; F16-F18 natives, Linux host, devtools not ported (`host::native` stub). Pool aim: upstream pool.rs identical 0.3.0..0.4.2, no fork variant, only `pool_aim = on|off` stays.
- Kerosene: re-vendored 0.11.0-alpha (71d71d6c), still off; updates.cpp (WinHTTP) and pads.cpp (HID thread, GameInput patch) are stubs. Never run in game.
- VISE: no tag after v0.4.0, pin unchanged.
- Report: benchmark\reports\vg-3.0.2-upstreams-2026-12-12.md

## 2026-12-12 vg-3.0.3: TrueKeys regression of 3.0.2
- 3.0.2 play test: title Space/Enter dead, W/LMB, mouse Y. Log: TrueKeys stepped 0.2 s after start (frame_fallback, new 0.3.x) and a raw-mouse thread replaced the host's registration; then Shift+F10 off. Fix: both options off, shipped ini = 3.0.1 + new options off, previous/004, known_good.rs pins. Not tested in game. Package benchmark\test-vg-3.0.3. Report section 7.

## 2026-12-12 feat/overlay-v2 (from vg-3.0.1)
- F3 panel v2: rounded card in Inter (ab_glyph, ASCII subsets, assets/fonts, notice in THIRD-PARTY-NOTICES.md), default; `VIGILANTE_OVERLAY_STYLE=classic` keeps the 3.0.1 bitmap panel. Code: overlay/v2.rs (layout+raster), card.rs (figures to model), text.rs.
- F3 loop in v2: name alone, 1, 2, 3, off. The card carries the name, so the separate label is not drawn while it shows.
- Added `Render WxH > Scale WxH` (dlss::render_size at the last present's output size) and the frame generation line; the (shown fps) stays in the header.
- Thread names: title threads have no OS description; threadcpu::title_role at the 4 places the profiler names them. Adds one thread-local read per call (list reset, execute, present, frame wait): cost not measured.
- VRAM CRITICAL at 86% can only be shared growth (128 MB/10 s) or a budget drop (usage rule is 92%); the pressure word now says which. Thresholds unchanged.
- fragile: the card's Render size is dlss::render_size(output of the last present), the same formula the layer uses to size the title's target; if a title overrides the size elsewhere the line would be off.
- Opacity: F3 panel had none; the F1 see-through choice now sets the card body's alpha (open question for the user).
- Not run: the game. Test exe + preview PNGs: benchmark\test-overlay-v2. Report: benchmark\reports\overlay-v2-2026-12-12.md.

## 2026-12-12 vg-3.1.0: vg-3.0.3 + feat/overlay-v2
- Merge --no-ff of feat/overlay-v2 (507e6d27) into vg-3.0.3 (9530612c). Only conflict: this file (kept both entries). Cargo.lock and THIRD-PARTY-NOTICES.md merged cleanly (lock verified by cargo build).
- Version label: workspace version was still 3.0.0 through the 3.0.x line (so logs said build='3.0.0'); now 3.1.0 (Cargo.toml; vg-core logs CARGO_PKG_VERSION).
- Tests: truekeys 60, truekeys-controls 105, vg-core 20, vg-gpu 194 ok + 1 known failure (cpusample freeze lock-line), vigilante 195 ok. Never played. Test exe: benchmark\test-vg-3.1.0.

## 2026-12-12 vg-3.1.0 final: survey picks (on top of 45a8c1bd)
- Done: card fence wait in 1 s slices with device-removed check, all builds (ec5d9b8f, failure path only); heap creation retried 3x after E_OUTOFMEMORY, 50/150/400 ms (361c04e2, failure path only); `VIGILANTE_RT_COUNTERS_VRAM=1` (c392cc89, larp 1da3c203 only); `VIGILANTE_LOCAL_SHADOW_FIX=1` (darner 5ddd6437, fixed files in shaders/replace-fixes/local-shadow, swapped in by shader_replace); sampler list 25 -> 27 behind existing VIGILANTE_SAMPLER_ORDER; `VIGILANTE_TILED_LANE_PAIRS=1` (11 programs); overlay "shared" once.
- Skipped: darner ab62c477 (offset +0x2279daa not verifiable in our tree, no title-assert step-over exists); larp 91bd9f75/vodka 0.3.0 (replacements are compiled once at build time: needs two compiled sets + loader choice); 12-06 translator fixes 1f9a1a64, 9680c0b0, 16cacd1c (patches do not apply to our lower.rs/shader.rs); six-program lane-pair exclusion needs larp #432 IR (existing VIGILANTE_TILED_SHADOW_TOGETHER stays).
- Shader cache key = translator sources + package version (3.1.0, 3.0.x was 3.0.0) + per-program rules_for: lane-pairs option changes only its 11 programs' keys. Replacement DXIL swaps are not in the translation cache; pipeline blob names hash the code, so the fix gets blobs of its own.
- Tests: truekeys 60, truekeys-controls 105, vg-core 20, vg-shader 22, vg-gpu 196 ok + 1 known failure (cpusample freeze), vigilante 195.

## 2026-12-12 feat/overlay-v2.1 (on vg-3.1.0 69a3c12a)
- F3 (v2): fps/ms only (card level 0) > simple > medium > full > off; name-only step removed (`card_next`, tested). The start badge (VIGILANTE_WORDMARK, F2) is untouched; leaving the loop hides it as before.
- Wordmark in every header: the original badge face (Bahnschrift SemiBold Condensed via GDI `font::rasterize_line`, colour 232,226,244), 31 px; Inter fallback. Baseline = foot of "VI". fragile: needs the Windows font; falls back to Inter without it.
- Border: 1.5 px, r 12, gradient #ff3d8b (top left) to #4de8ff (bottom right), colour = f(x+y) (true 45 degrees), solid; body #17122a with the F1 see-through. Card height/width rounded up to whole px.
- Tests: vg-gpu overlay 23 ok. Previews: benchmark\test-vg-3.1.0-ui\preview. Not played.

## 2026-12-12 vg-3.1.0 release candidate
- Merged feat/overlay-v2.1 (merge 70b15a6d). Tests: truekeys 60, truekeys-controls 105, vg-core 20, vg-shader 22, vg-gpu 201 ok + 1 known failure (cpusample freeze), vigilante 195. Full workspace not run.
- docs/release-notes/3.1.0.md written (release.mjs needs it). Built with tools/release.mjs (publishes nothing) to benchmark\rc-vg-3.1.0\3.1.0; hints + shader-replace-fixes copied beside it (release.mjs does not ship them). Exe scan clean. Not played. Report: benchmark\reports\vg-3.1.0-rc-2026-12-12.md.

## 2026-12-12 vg-3.1.0 publish prep (nothing published)
- tools: `datazip.mjs` (pack + verify, selfcheck), `release.mjs` (data zip, `--hints`, `--reuse-build`, `hints` subcommand), `publish.mjs` (upload order exe zip, .sig, data zip; stops if the first .zip is not the exe zip; `hints` subcommand for the pipeline-hints pre-release; selfcheck). Decision 0002: hints stay outside git. No program source changed, no new exe: the played candidate's exe (87f3ea1a) was reused through `--reuse-build`.
- Release folder built with the data zip. Dry run of publish STOPPED: Gitea main (d807feb0, three README-only commits) is not in this branch; `vig.mjs scan` is not clean (old "personal drive paths" hits in history and LOGBOOK). Waiting for the user. Report: benchmark\reports\vg-3.1.0-published-2026-12-12.md.

## 2026-12-12 vg-3.1.0 published
- Gitea release v3.1.0 (tag at dc9321d2, main at df3b8bc8) with VIgilante-3.1.0.zip, its .sig and VIgilante-data-3.1.0.zip; GitHub mirror of main, tag and the exe zip + .sig only (one-off drive-path acceptance, user's word).
- Finding: Gitea lists assets alphabetically, not by upload order. VIgilante-3.1.0-data.zip sorted before the exe zip and was removed at once; the data zip is now named VIgilante-data-3.1.0.zip. publish.mjs read-back caught it.
- The pipeline-hints pre-release is built and dry-run clean but NOT published (needs the user's word).

## 2026-12-12 chore/env-paths
- The 3.1.0 scan flagged hub-folder mentions in tracked text (history keeps them). Now every personal value is in a git-ignored `.env`
  (hub root; keys in `.env.example`), read by `tools/env.mjs`; release.mjs, publish.mjs, new-signing-key.mjs and the hub's vig.mjs scan
  build their forbidden strings from it and refuse to run without the keys. Tip lines that held paths now say `$VIG_BUILD_TARGET_DIR`.
  Decision: docs/decisions/0003. Write keys (`$VIG_HUB`, <run dir>) in notes, never values. Hub `tools/env.mjs` is a copy: keep in step.

## 2026-12-13 feat/headless-server (on vg-3.1.0 521f5e69)
- Opt-in `VIGILANTE_HEADLESS=1` (off by default): no host GPU/swap chain/layer window; forces the existing `host() == None` path, pipelines never queued, copy-back answers zeros instead of aborting, present is a tick (`_HEADLESS_TICK_HZ`, 0 = no wait), `_HEADLESS_CORES` (e|p|e:N|all|list|hex mask, SetProcessAffinityMask once at start), `_HEADLESS_PRIORITY`, per-second log line with faked-read counters and CPU by thread class, Ctrl+C clean stop. New vg-gpu/src/headless.rs.
- fragile: the mode stands on the old no-host path: 74 `host()?` sites were not each read; the title was never started on it. Env defaults (upscaler/Reflex/RT off) set with set_var at start before threads.
- Tests: vg-gpu headless 10 ok, vg-gpu lib 210 + known cpusample failure, vg-hle 100, vigilante 195. Package benchmark\test-vg-3.1.1-headless (plain release build, never publish). Report benchmark\reports\headless-server-2026-12-13.md. Not played.

- First user run of the headless build: ran 90 s at 30 ticks/s, no stop; title shows its own window (fixed: WM_WINDOWPOSCHANGING hides). Stayed at first screen; world not entered. Next: input script; launcher --cli --headless later.

- Server link: VIGILANTE_SERVER_PORT/IP/MAX_PLAYERS (default cores/2), VIGILANTE_REMOTE_SERVER; headless listener, client waiting overlay (locale keys overlay.waiting_server/server_full in 9 files), zones() merge rule unused yet. Hello-only protocol; game traffic left to the user.

- Prepared (not run): benchmark test-vg-3.1.1-headless load-save.ps1, scripts/enter-world.txt, profile S302 (input script, blind).

- Server/Online (crate vg-online, mod, VIGILANTE_ONLINE=server|client, own protocol, independent of Kerosene's menu): rides on vg-kerosene's script tick (new `hook()` + `online::Driver` seam, `shim/bridge.cpp` script: TIME/WEATHER/MONEY/NOTICE/STANDIN/PUPPET/DROP/SHOW via Kerosene's wallet, weather, game::createPed). Server = hidden stand-in (the game's own player) at the biggest zone's centre, puppets per player; zones merge <100 m, split >160 m (hysteresis). Console: /set time|weather|money, /clients list, /zones, /say, /show, /help; sources: stdin and the launcher's PLAY-page command box (appends to logs\online-commands.txt, env VIGILANTE_ONLINE_COMMANDS set by the launcher for a server profile). vg-gpu overlay show_at_top/hide_top made pub. Not run in the game: whether the title's AI follows a moved hidden player, native calls in a client, puppets.

- Online console: /weather list, /stop, hint line + Tab completion under the launcher command box, footer LAUNCH becomes STOP SERVER (FORCE STOP after 8 s) while a server runs. First run: set time/weather reached the client; the server game had not entered the world (no server script yet).

- Online: puppets are visible on a client (they were hidden: SHOW is a server-only toggle); first two-client run: weather/time/money reached both, puppet made but invisible. Ambient AI/traffic/crowd not synced (not built: needs the server world + client suppression).

- Online v2 wire: player state (model, flags, speed, weapon, vehicle) -> puppets walk/arm/shoot/ride; /set pvp (HIT -> server checks zone -> HURT on the victim); /set crowd (server game emits ENT lines for peds/vehicles around its stand-in, clients mirror them and suppress their own crowd, HITENT back). bridge.cpp rewritten; all untested in game. Profile S312 = S310 + input script (package, untracked).

## 2026-12-13 launcher: Send button and log filter
- PLAY log bar: Send button (Enter still sends) and seven filter chips: levels Info/Warn/Error, sources Server/Commands/Game/Engine. First click solos a chip, more clicks add, last one off shows all. Filter applies to new lines; header shows "filter: N of M lines".
- logview.rs: classify() tags each line (level + source); LogView keeps all lines and a shown index list. Server replies now print "< " (launcher echo is "> ") so they file under Commands.
- The PLAY page test now allows 18 log rows (was 20) at 0.7 scale with the warning banner: the chip row takes the space.
- Server crash in S312 (headless, input script): the title crashes ~2 s after the intro movie is skipped, before the world loads; not the online layer. S313 (windowed server) added for testing the crowd.
## 2026-12-12 feat/basics-tab (phase 1, in progress)
- New first settings group "Basics": same Items as the home groups (one source of truth), section titles via Group.heads/place, detect.rs (auto generator, memory preset suggest-only, RAM read), Frame generation summary cell, also-in tag, NEW pill, sidebar pitch 44. Texts appended to the four lang tsv files by hand (launcher-lang.mjs has drifted from the tables: do not rerun it). Compiled, 216 launcher tests pass; report in benchmark/reports/basics-tab-p1-2026-12-12.md.

## 2026-12-12 perf/cpu-hasher-profile
- Item 1: the per-list maps already used KeyHasher (FastMap). Moved the remaining SipHash maps of the record/submit path to it (HostHeap::changed, list WAITED, memory.rs by_shadow/heaps/refused, copyback Kepts, card-fetch sets in host.rs), capacity up front for card fetch sets and Touch::of. Tests in fastmap_tests.rs; ignored timing test `fastmap_timing`.
- Item 2: profile `release-fast` (fat LTO, codegen-units 1). panic=abort NOT enabled: 10 catch_unwind sites rely on unwinding. Report: benchmark\reports\perf-cpu-2026-12-12.md. Nothing played.

## 2026-12-12 gpu passes (feat/gpu-passes, from vg-3.1.0)
Step 1a+1b of benchmark/reports/scope-gpu-breakdown-2026-12-12.md: VIGILANTE_GPU_PASSES=1 (crates/vg-gpu/src/gpupasses.rs, cardzones `pass`, phase detour now also installed when it is on) and HAGS read+log (hags.rs, hags= word in the readings line). Unit tests pass (gpupasses, hags, readings). Test build benchmark/test-gpu-passes, never run. Open: kernel query number 70 for WDDM_2_7_CAPS from memory; no script reads the new line; overhead unmeasured.

## 2026-12-12 feat/archive-migrate (on vg-3.1.0 521f5e69)
- The archive format lives only on perf/shader-archive (2.2.8 base, pre-rename, never played). Ported its pure-std module to vg-pipeline unchanged (+ `Reader` read-only, `put_tagged`/`tag_with`/`contains`/`version_mask`); the runtime read path is untouched, nothing in the game opens an archive.
- `vigilante shaders migrate create|import|verify|list` (apps/vigilante/src/archive_migrate.rs, migrate_cmd.rs). Dry run is the default, `--apply` does it. Source only read; new archive built in `<out>/.migrate`, checked, renamed in (data, then index); an existing archive is only appended to. Entries checked on the way in (blob header+hash, shader decode via `vg_gpu::shader_cache::entry_is_whole`, archive record key/len/hash). Import takes only accepted versions (`--from-version`, default this build's) and names why it refuses the rest. Refuses `--apply` while another vigilante.exe runs.
- Launcher: SETUP page "Cache archive" row (launcher/migrate.rs model, win_setup.rs row): read-only scan on first open of SETUP, proposal with counts and an estimate, Migrate (asks first, child process, progress bar), Cancel (kills the child; a re-run resumes), Check again. fr/es/de/ru rows appended to the tsv by hand (tools/launcher-lang.mjs is already out of step with the committed tables: do not regenerate).
- fragile: the estimate of rebuilding (1000 shaders/s, 30 blobs/s) is an assumed rate, not measured. Loose shader keys include the package version: a runtime whose archive mode drops it from the key will not find migrated shaders (decision 0004, open question 1).
- Tests: vg-pipeline 17, vg-gpu 203 ok + 1 known failure (cpusample freeze), vigilante 214 (18 migrate + 4 launcher model/paint). Never played, game not started.

## 2026-12-12 integ/3.1.1-test (aggregate test build)
- vg-3.1.0 + feat/basics-tab + perf/cpu-hasher-profile + feat/gpu-passes + feat/archive-migrate, four merge commits; conflicts only in LOGBOOK/notes.md and the lang/*.tsv tails (kept both sides). Profiles X190 measure, X191 safe optimizations, X192 max in `docs/test-profiles/3.1.1-all/`.
- release-fast build 5m23s; tests: vg-core 20, vg-gpu 222 (+17 ignored), vg-pipeline 17, vigilante 235 (+10 ignored), 0 failed. Nothing played. Report: benchmark/reports/aggregate-311-2026-12-12.md.

- Step 5: runtime packed archive (VIGILANTE_CACHE_ARCHIVE, opt-in) ported from perf/shader-archive onto vg_ names; key = loose key (package version inside); shader_cache build() hashes a frozen copy of the 3.1.0 text so the key stays equal to 3.1.0 (archive-migrate had changed it). Profile X193. Tests: vg-gpu 228, vigilante 237, vg-pipeline 17. Not played.

## 2026-12-13 feat/loader-v2 (on integ/3.1.1-test)
- The start-up bar "Loading cached pipelines" is now the F3 card's look (Inter, gradient border and bar, name, count with separators, percent, elapsed / remaining after 4 s). Code: `overlay/loader.rs` (formatting, `Gate`, content), `v2.rs` `Loader` + `layout_loader`, `overlay::show_card_at_top`, `pipeline/make.rs` `progress()`.
- Visibility: only while the title's hold lasts (`holding_input`); the tick it ends hides the card and the thread returns, so the bar never returns. The old bar also showed in play for batches of 10 or more; that is gone in both looks.
- Option `VIGILANTE_LOADER_STYLE=classic` (default v2, a chosen visual default); launcher table and docs/environment-variables.md updated; locale keys overlay.loader_elapsed / overlay.loader_remaining in 9 locales.
- Tests: loader 14 new; vg-core 20; vg-gpu 241 ok + 1 known failure (cpusample freeze); vigilante 237. Never played. Report: benchmark/reports/loader-v2-2026-12-13.md.

## 2026-12-13 feat/overlay-version (integ/3.1.1-test + feat/loader-v2)
- Both v2 overlay cards (loader, F3 at every level) show the build version after the VIgilante name: small grey Inter regular 10.5 px on the name baseline, 5 px gap. Text is `vg_core::APP_VERSION` (workspace version, as the launcher badge; vg-gpu own version is the shader-cache 0.1.0, so not used). `v2.rs` `version_size` (10.5/9.75/9 then dropped, 10 px clear of the figures), `Pen::version`; the compact card widens by it. Classic styles untouched (classic loader has no name; classic panel uses wordmark.rs).
- Tests: 6 new in v2::version_tests (text source, grey/baseline/clear on every level and loader 0-100, synthetic-width fit rule, drop when narrow), 42 overlay tests pass. Previews via version_preview (ignored). Package benchmark/test-vg-3.1.1-ovver. Not played.

## 2026-12-13 merge main + headless world entry
- Merged main (launcher/ui/overlay) into feat/headless-server; locales and notes kept both sides; main dropped a HashMap import that headless code used (fixed with the full path).
- S312 headless crash after the intro: the minidump shows the title executing its own int3 right after device method 0x428 (create_at_address) returned a failure. At a loaded texture handle with no host texture (no device) it answered E_OUTOFMEMORY. Now headless hands out no object and S_OK (counter object_none), like a mip texture.
- Catch-all: in headless a vectored handler steps over the title int3 after a failed check (int3 then jmp back), counts each address, logs "headless: the title breakpoint at ... was stepped over" once. Loop guard at 1e6 hits per address.
- Not done: nulling the sound output (host xaudio2_9 passthrough, host.rs policy); needs a stub XAudio2 or a policy switch, untested what the title does when XAudio2Create fails.

## 2026-12-13 headless: world reached, exception log, VIGILANTE_MUTE
- After the texture-object and CPU-reader fixes the S312 run got into the world (camera in the city, frame 690, 57 s) and then the title crashed (Breakpad) with no int3 and no mips abort; the stale T:\ dump hid the cause (the title does not overwrite it), so the old dump was moved to stale-1239.dmp.bak in data/7952987A/temp.
- headless.rs: the vectored handler now also says every new 0xC... exception once per (code, address) on stderr ("headless: exception ... at ... (module + off)").
- New VIGILANTE_MUTE=1 (mute.rs, Core Audio: this process session muted, volume 0, retried every 5 s). Server profiles S310/S312/S313 set it.

- The 14:35 crash was an integer divide by zero (0xC0000094) in the title, right after faked reads; headless now steps over a div/idiv with quotient and remainder 0 (div_at decodes the length), said once. Not run in the game.

- Client sweep (bridge.cpp suppress) now spares the player's current/last vehicle, whoever sits in it, the aimed entity and anything within 14 m (it deleted the driven car and peds near the player). A player puppet is put in HATES_PLAYER while friendly fire is on (was the player's own group: no lock-on/damage), with the group hashes logged. New 10 s line "online: crowd: ..." on server and client. Not run in the game.

- Mouse look vs the window frame (mouselook.rs frame_message/leave_alone): a click on the title bar/edge, a move or size (also keyboard) and Alt held make the look let the cursor clip go and skip the recenter warp (it pulled the cursor off the title bar every poll: windows slid down, resizes collapsed to 0 px). Not run in the game.

## 2026-12-13 net graph, auto-reconnect, wider wipe (not run in the game)
- vg-online: PING/PONG (every 0.5 s from the link thread) and RTTS (every 1 s) on the wire; netgraph.rs shows ping, rttd, loss, kB/s, crowd/s and each player's ping top right; F2 cycles off/1/2/3 only when Server/Online is on (else F2 stays the label); VIGILANTE_NETGRAPH=n starts it at a level. Client link: 6 s of silence ends it and it reconnects by itself; server drops a silent client after 20 s.
- bridge.cpp: client wipe 180 m (was 150), server reports 260 m, client makes server figures only within 180 m (+25 m slack) and 120 m of height; a ring of the last 4 vehicles the player used is never swept; 10 s crowd line shows distances and positions (to look for the wrong-coordinate events: stand-in sits at the zone centroid).
- The player's kept cars are local only; a parked car is not synced to other players (only the driven car as a same-model stand-in).

- Parked car sync: POS carries the last car (model x y z h) when the player is out of it; peers hold a same-model frozen car there (stepParked), removed on entry/move/drop; state words cap 8 -> 12. Weapon/item drop sync parked for later (user).

- Crowd id bug: netId used only handle word a, so a whole crowd shared one id (log: ~100 entries/s but 1 known figure; the single actor was retargeted: the car jumps). Now both words mixed. Client crowd: density 0 and the sweep run from the first script frame (also with no server crowd; /set crowd off gives it back). Server cars: stepCar by velocity pull (teleport only >12 m, heading eased) and no collision with the player/its vehicle.

- World sync: the server game reports its clock (CLK h m s, 1/s) and the weather it is moving to (WTH hash); the server relays CLOCK and WEATHERH to clients (and to a joiner). A client sets its clock to the server's when more than 150 game seconds off (the 10 s crowd line shows the drift), follows the server weather (SET_WEATHER_TYPE now+persistent, then the game's weather update frozen, refreshed every 5 s). /set time and /set weather still go out as before. Not run in the game.

- Riding and friendly fire: a player in another player's vehicle reports ride (owner id+1) and seat as two more POS words (12, the cap); the receivers seat that body in the owner's vehicle (the owner's own when no puppet of that id exists here) and make no second car. Friendly fire: the group change did not take in the last run (group stayed a448ef1c), so a shot of the local player aimed at a player body now sends HIT (25) when the game gave no damage; the body is also set damageable. Not run in the game.

- Friendly fire, second try: the bodies of other players go into a relationship group of ours (VG_ONLINE_FOES, made with ADD_RELATIONSHIP_GROUP) that hates the player's group both ways; the log line "a group of foes" and "a player's body: group was/wanted/now" show whether it took. Not run in the game.

## 2026-12-13 feat/ui-kit (on feat/overlay-version), in progress
- Overlay kit (`crates/vg-gpu/src/overlay/kit/`: tokens, Pen components, classic panel builders, stories, lint + allowlist): F3 card and loader pixels identical before and after.
- Launcher kit (`launcher/win_kit.rs`, tokens/fonts in `theme.rs`, `win_kit_stories.rs`, `win_kit_lint.rs` + `kit-lint-allow.txt`): most screens migrated; remaining raw sites to be allowlisted as TODOs. Pixel comparison against a single-threaded baseline pending (parallel test shots are nondeterministic).
- `tools/ui-kit.mjs` regenerates `docs/ui-kit/` (not yet run); AGENTS.md has the UI kit rule. Docs, commits and package still to do. Nothing played.

## 2026-12-13 feat/headless-server merged into vigilante-main (experimental)
- Server/Online, the headless mode, the net graph and the world sync are EXPERIMENTAL: each is opt-in and off by default, and nothing changes for a normal launch. Merge conflicts with the UI kit work: the STOP SERVER footer now goes through the kit (G::status_footer_with) and the console box uses the kit field. vigilante tests 245 passed, vg-online passed.

## 2026-12-12 feat/gpu-names (from integ/3.1.1-test ba4b3f56)
- VIGILANTE_GPU_PASSES_DETAIL=<1|N> (+ _PHASES, default 3): with GPU_PASSES, one more stamp per pipeline change inside a phase (mark limit 127 -> 511), every 10 s one log line per heavy phase listing the top pipelines (stage, hash, name via VIGILANTE_SHADER_NAMES, ms, share, draws). Off: nothing extra stamped, phase table unchanged. Code: gpupasses.rs (add_into, render_detail, parse_detail), cardzones.rs (pass, passes_detail, DETAIL_MARKS).
- Unnamed phases (67, 36, 71, 14, 13, 68, 75, 84): the real log has no hashes inside a phase, so nothing was added to hooks.rs names; vg-game/src/phasehints.rs prints neighbours and labelled guesses in the detail line only.
- fragile: stretch = first draw of a pipeline to next mark, upper bound of its own time; draws recorded off the phase scope (~3500 a frame in a heavy window) are in no detail line. Tests: vg-game phasehints 3, vg-gpu 234 + 1 known failure (cpusample freeze), vigilante 237. Not played. Report benchmark/reports/gpu-names-2026-12-12.md, package benchmark/test-vg-3.1.1-names.

## 2026-12-13 merge feat/gpu-names into vigilante-main (3.1.1 RC prep)
- Only conflict: LOGBOOK/notes.md (both sides appended); kept both entries. No code conflicts.
- ui-kit: launcher Advanced page picture regenerated (the two new env vars); `node tools/ui-kit.mjs --check` clean.
- Tests: vg-core 20, vg-gpu 277 (+19 ignored) with the known a_wait_for_a_lock_names_its_line failure, vigilante 245.

## 2026-12-13 feat/default-profiles (from integ/3.1.1-test)
- New [env] sets for the 16 default profiles: full (Series X Mid/High), lean (Series S, X Low: PREMAKE_EXTRA 10000, DRAWN_KEEP_MAX 20000, no UPLOAD_AHEAD), benchmark = full + its keys. Added READ_HANDLES, SAMPLER_ORDER, BARRIER_DEDUP, RT_COUNTERS_VRAM (all), UPLOAD_AHEAD (full). Removed COMPILE_ASYNC (1.8M skipped draws in a cold-cache run, no gain warm) and TEXTURE_AHEAD_MB (no-op without TEXTURE_AHEAD, which is barred for banding). CACHE_ARCHIVE, PACE, ZEROED_HEAPS, TILED_LANE_PAIRS, LOCAL_SHADOW_FIX, TRUEKEYS stay off.
- No engine default changed. Tests in launcher/profile.rs updated and two added. Table and evidence: benchmark/default-profiles-2026-12-13.md; short form docs/default-profile-env.md. Gains are unmeasured (no-harm only). Nothing played.

## 2026-12-13 merge feat/default-profiles into vigilante-main (3.1.1 RC prep)
- Only conflict: LOGBOOK/notes.md (both sides appended); kept both. No code conflicts; the shipped source profiles keep their "Default - ..." names, the profile.rs tests that pin names pass.
- ui-kit --check clean, no picture changes. Tests: vg-core 20, vg-gpu 277 (+ the known freeze failure), vigilante 247.
- Behaviour note (from the branch, not changed here): shipped profiles no longer set VIGILANTE_COMPILE_ASYNC; a test pins that risky options stay off.

## 2026-12-13 3.1.1-rc1 version bump
- Workspace version 3.1.1-rc1 (launcher badge, both overlay cards and log lines read it; the exe version resource splits to 3.1.1.0). No RC convention existed in the repo; chosen 3.1.1-rc1.
- Shader cache: build() hashed CARGO_PKG_VERSION, so any bump invalidated every cached translation. It now hashes KEY_VERSION = "3.1.0" (test the_key_names_a_frozen_version). vg-shader sources and shader_cache_key.txt are unchanged since vg-3.1.0, so the key equals 3.1.0's. The archive version tag (cache_archive) still follows the package version by design (tags only).
- fragile: update::newer ignores the -rc suffix (parts stops at "rc1"), so an RC copy is never offered the final 3.1.1.
- ui-kit pictures regenerated (the badge text). docs/release-notes/3.1.1-rc1.md written.
- RC string vs tests (test code only, the exe is unchanged): the compact F3 card is 293 px with "3.1.1-rc1" (bound now "< WIDTH", was WIDTH-60); the version test allows a "-rcN" suffix; the tab-words test starts its scan at x=200 (the wider launcher badge ended at ~191). Three launcher tests that read the live keyboard state (save name typed, search box, tabs) failed once on a final run and passed on rerun: environmental (Shift/Ctrl state of the PC), not from the merges.
- Final run: vg-core 20, vg-game 68, vg-online 39, vg-pipeline 17, vg-gpu 276+known freeze failure (+2 fixed above), vigilante 247. RC package benchmark/rc-3.1.1 (exe sha256 49d7e07a...fd65), built by tools/release.mjs from 26665e93; never played.

## 2026-12-13 feat/truekeys-unbound (from vigilante-main 24352b7a)
- VIGILANTE_TRUEKEYS_LOG_UNBOUND=1 (needs VIGILANTE_TRUEKEYS=1, off by default): logs `TrueKeys: action read but not bound: <NAME|#id> (state ..) [source]` once a minute per action and a summary at exit, to find the action a prompt with no key cap (the plank "PULL") asks for. Sources: a prompt token whose action has no key, a prompt icon with no key, an action read through the hold/history rows that nothing binds; `prompt shows no key cap` for a bound action whose prompt still has no picture. Plain per-frame value reads are NOT used (the game polls ~all actions every frame).
- Code: truekeys-host/src/unbound.rs (tracker + rate limiter, tests), Config::binds_action (config.rs), hist bit set in hooks.rs, drain in the per-frame step (lib.rs), prompt sightings in glyphs.rs, env + exit summary in vg-hle. The keycap code's own "keycaps: token" lines stay debug level.
- fragile: the hold/history call sites are five unnamed game addresses; which actions they see is unknown until a run. Not played. Report benchmark/truekeys-pull-2026-12-13.md, package benchmark/test-vg-3.1.1-tkpull.
- Fix (same branch): the 0.4.2 port (c5b17500) left the `toggle:` handling twice in the per-frame step (a logging copy outside `if enabled` plus the original), so every press toggled twice = no change: Q in a car (`toggle:key:F15 toggle:layer:radio`) never opened the vehicle/radio menu. One copy removed, its TOGGLE log lines kept in the other. Found from the 15:47 run log (TOGGLE Q on, never off). Step code is not unit-testable (cfg(not(test))); release-fast build compiles; not played.

## 2026-12-13 feat/dagorhir-ports (from vigilante-main b9f0960e)
- Opt-in experiments from a read of a public fork's ideas, designs ours (nothing copied), all OFF, each its own commit, one `experiments:` log line every 10 s while any is on (vg-gpu `ports.rs`): VIGILANTE_RECORD_PRIORITY (recording threads raised at first list reset), VIGILANTE_BARRIER_SUBSUME (covered global barriers of a call dropped, after DEDUP), VIGILANTE_VPROTECT_LOG (counters) and VIGILANTE_VPROTECT_COALESCE (alias runs in watch.rs), VIGILANTE_BLOB_EARLY_SCAN (start-up listing of the blob shards), cargo feature `mimalloc` + VIGILANTE_MIMALLOC (one allocator for the run, chosen at the first allocation; log "allocator: ..."; not with diagnostics).
- Not done: manifest skip (already in blobs.rs skip_if_warming_on_disk) and fed-heap source_order/prestage (no 64-way stripe lock in our feed). fragile: mimalloc choice relies on the env read at the first allocation never changing; the ui-kit ADVANCED picture was regenerated only in the last commit.
- Tests: vg-gpu 293 passed + the known cpusample freeze failure; vigilante 249; ui-kit --check clean. Not played, not measured. Report benchmark/dagorhir-ports-2026-12-13.md, package benchmark/test-vg-3.1.1-dagports.

## 2026-12-13 merge feat/dagorhir-ports into vigilante-main (3.1.1-rc2 prep)
- Conflicts: LOGBOOK/notes.md (both sides appended; kept both) and docs/ui-kit/img/launcher/page-advanced.png (generated; regenerated with node tools/ui-kit.mjs, --check clean). No code conflicts.
- Checked in code: RECORD_PRIORITY, BARRIER_SUBSUME, VPROTECT_LOG/COALESCE, BLOB_EARLY_SCAN read their variable and are off without it; none is in a default or test profile. mimalloc: cargo feature `mimalloc` is not a default feature, the release build leaves it out (so VIGILANTE_MIMALLOC cannot take effect in this build).

## 2026-12-13 3.1.1-rc2 version bump (in progress)
- Workspace version 3.1.1-rc2 (Cargo.toml, Cargo.lock), docs/release-notes/3.1.1-rc2.md (renamed from rc1, adds the dagorhir options and the TrueKeys fixes). Shader cache key still frozen at 3.1.0 (KEY_VERSION). Next: tests, ui-kit regenerate for the badge, tools/release.mjs, package benchmark/rc-3.1.1-rc2.
- rc2 built by tools/release.mjs from 1c0f1bc6 (releases/3.1.1-rc2, package benchmark/rc-3.1.1-rc2), exe sha256 c73c5bdd...1540, mimalloc feature not built in. Tests: vg-core 20, vg-gpu 292 (+known freeze failure; cpusample names flaked once), vigilante 248 (search-box keyboard test flaked once, passes alone), truekeys* ok; ui-kit --check clean. Not played. LOGBOOK note committed with the next commit.
## 2026-12-13 feat/languages-rtl (from vigilante-main 9859917b), DONE, not merged
- Languages: ar, fa, he (right to left), ru, ko, ja, it added. All MACHINE-TRANSLATED (locale JSON "review": "machine", TSV header), unreviewed by natives. Game menu tables locales/*.json (427 keys), launcher lang/*.tsv (441 rows; ru already existed). Not added: pl/tr/pt-BR/zh to the launcher (follow-up).
- vg_core::bidi: UAX #9 subset + Arabic/Persian joining + digits (fa: Persian digits; ar only with new VIGILANTE_DIGITS=native). i18n::is_rtl()/visual()/machine_translated(). LTR text comes back borrowed, untouched.
- Mirroring is by language only. F1 menu (vg-hle look.rs): painted LTR, flipped as a whole at the end, text drawn pre-flipped via GDI ExtTextOut(ETO_RTLREADING), zones and slider ends flipped. Classic panel (overlay.rs raster_in) mirrored; per-script GDI faces. Launcher: G::text draws pre-flipped text (DT_RTLREADING, alignment swapped), aa::flip_dc flips the face (main window and six popups), mouse x and NCHITTEST flipped back, PLAY banner pre-turned. F3 card unchanged on purpose.
- fragile: GDI shapes and orders text itself: give GDI logical text, never bidi::visual output (double reversal). The classic panel's per-cell Arabic is disconnected-looking. Alignment swap in G::text was found empirically from the story pictures. Launcher text fields keep LTR caret logic. Keyboard Left/Right keep meaning in a mirrored menu.
- Tests (all single-threaded where noted): vg-core 36 ok; vg-hle lib 103 ok (--test-threads=1); vg-gpu lib 280 ok + the known cpusample freeze failure; vigilante bin 249 ok (--test-threads=1). ui-kit --check clean; new RTL stories (right-to-left-ar|fa|he, page-play|settings|mods-rtl) and docs/ui-kit/img/menu-rtl.png (from vg-hle test look_picture_rtl). page-advanced.png changed (env list rows). Not run: the game, the real launcher window. Report benchmark/languages-2026-12-13.md; package benchmark/test-vg-3.1.1-lang.

## 2026-12-13 merge feat/languages-rtl into vigilante-main (not pushed)
- Merged no-ff on top of 0af7d0ec. Conflicts: LOGBOOK/notes.md (kept both), docs/ui-kit/img/launcher/page-advanced.png (regenerated).
- Kit pictures regenerated with `node tools/ui-kit.mjs`; `--check` clean (166 files).
- Tests: vg-core 36 ok; vg-hle lib 103 ok; vg-gpu lib 295 ok + 1 known failure (cpusample::freeze::tests::a_wait_for_a_lock_names_its_line); vigilante bins 251 ok.
- Drive E: hit 0 free mid-merge; git index stayed intact (checked: no empty staged files, no markers). Verification build used C:/vg-lang-target.

## 2026-12-13 3.1.1 final (prep)
- Version 3.1.1 (no rc suffix), Cargo.lock, ui-kit pictures regenerated for the badge (--check clean, 166 files). Shader cache key still frozen at 3.1.0 (KEY_VERSION). docs/release-notes/3.1.1.md written (rc2 notes renamed and rewritten: on by default / options off by default / not played).
- Mirror scan (read-only, `node tools/vig.mjs scan vigilante-main`): no secrets, tokens, user name, email, machine name or internal hosts. Personal drive paths: 5 files in HISTORY only (LOGBOOK/notes.md, docs/decisions/0002, docs/making-a-release.md, tools/publish.mjs, tools/release.mjs). Gitea host: 27 (launcher update URLs, README, docs; expected). Big files at the tip: two .bin, two ui-kit PNGs, eight saves-library zips, three replacement .hlsl.
- 3.1.1 BUILT locally by tools/release.mjs from 0add3a9d: releases/3.1.1, package benchmark/release-3.1.1. exe sha256 e0a0c43d...5cc31 (full value in the package README), signature verified with the built-in key. Tests: vg-core 36, vg-hle 103 (single-threaded), vg-online 39, vg-pipeline 17, truekeys 61, truekeys-controls 106, vg-gpu 295 + known freeze failure, vigilante 251; ui-kit --check clean. Not published, not tagged, not played. Left for the user's typed word: see the package README.

## 2026-12-13 3.1.1 published to Gitea (user's typed word, Gitea only)
- `node tools/publish.mjs "VIgilante 3.1.1" --out <releases> --publish`: main fast-forwarded 78d19bf6 -> d2c567a9, tag v3.1.1 at d2c567a9 (made by the script), assets VIgilante-3.1.1.zip, .zip.sig, VIgilante-data-3.1.1.zip uploaded in that order; script read all three back (same bytes). Checked again from the public download URLs: zip and data zip sha256 equal SHA256SUMS.txt, .sig identical, API: tag commit d2c567a9, latest release v3.1.1.
- No GitHub mirror, no README/downloads page change, no force push. exe sha256 e0a0c43d...ef3f7 (inside the zip).

## 2026-12-13 fix/rtl-popups (merged into vigilante-main, not pushed)
- Bug (Hebrew launcher): drop-down lists opened at the field's left-to-right position, so in a mirrored window they covered the sidebar / help box. `win_popup::list_left` now mirrors the field and hangs the list from its right edge; prompt edit field types from the right when rtl.
- Message/update/files boxes are centred (symmetric): no change. Kit picture "Drop-down list, open, right to left" + doc section; test `a_mirrored_list_hangs_from_the_fields_right_edge`.
- Tests: vigilante bins 252 ok (single-threaded); `ui-kit --check` clean (168 files). Not verified by hand in a live launcher.

## 2026-12-13 3.1.2 (RTL drop-down fix), prepared
- Version 3.1.2 (Cargo.toml, lock), ui-kit pictures regenerated (--check clean, 168 files), docs/release-notes/3.1.2.md, Discord post in benchmark/release-3.1.2/DISCORD.md. Cache key version still frozen at 3.1.0. Only code change since 3.1.1: fix/rtl-popups (merge 7aaa7f3e).
- Disk: D: had 360 MB free because main/target/debug (ui-kit build cache) was 15 GB; removed target/debug (regenerable cache), now ~16 GB free. fragile: ui-kit.mjs builds into main/target/debug on D: whatever CARGO_TARGET_DIR says.
- Tests (single-threaded): vg-core 36, vg-hle 103, vg-gpu 295 + the known freeze failure, vigilante 252. Not run: vg-online, vg-pipeline, truekeys* (no change since 3.1.1).

## 2026-12-13 3.1.2 published to Gitea (user confirmed in chat, Gitea only)
- publish.mjs --publish: main d2c567a9 -> 81adcad4 (fast-forward; takes the earlier local logbook commit 0ef77566 along), tag v3.1.2 at 81adcad4, zip + .sig + data zip uploaded and read back. Checked from the public URLs: zip and data zip sha256 equal SHA256SUMS.txt, .sig identical, tag commit 81adcad4, latest release v3.1.2. exe sha256 01be32ca...8458e. No GitHub mirror, no README/downloads change. This logbook note is a local commit after the publish (unpushed).

## 2026-12-13 3.1.2 GitHub mirror: STOPPED at the gate (nothing sent to GitHub)
- Read tools/vig.mjs mirror/mirror-release and ran the read-only scan on vigilante-main (81adcad4). GitHub main df3b8bc8 (3.1.0) is an ancestor, so the push would be a fast-forward of 369 changed files.
- The gate refuses unless --accept-drive-paths is given: 5 drive-path hits, all history-only (LOGBOOK/notes.md, docs/decisions/0002, docs/making-a-release.md, tools/publish.mjs, tools/release.mjs). That flag is a per-run acceptance; the earlier one was for 3.1.0.
- New at the tip since 3.1.0: docs/ui-kit/ (166 files, 163 PNGs; page-play.png and page-play-rtl.png are 1.5 MB each). No new .bin, zip, saves-library or shader files; the other big files were already in 3.1.0.
- mirror-release posts the Gitea release body (3.1.2 notes only) and uploads only the exe zip and .sig (data zip stays on Gitea by RULES.md): the GitHub text for 3.1.1 + 3.1.2 together needs a custom body, which the tool does not take.
- No token read, no push, no GitHub request made.
- 2026-12-13 green flash with VIGILANTE_SKIP_INTRO=1: the skipped intro is never decoded, so its video planes (Y, cR, cB) hold zeros, and the video write-back uploads them; Y=cR=cB=0 converts to saturated green. Fix in vg-gpu texevents (`unwritten_chroma`): an all-zero cR/cB plane is uploaded as 0x80 (neutral) so the frame is black. Not played or measured; the log line "a chroma plane no decoder wrote" says it fired. Unconfirmed from logs: the run folder was not on this PC. Branch fix/skip-intro-green-flash.

## 2026-12-13 overlay default (fix/overlay-default)

- The old start-up label of 3.1.2 is the F2 wordmark (`overlay/wordmark.rs`, Place::Label): on from the start unless `VIGILANTE_WORDMARK=0`, drawn by the bare name in the top left, and hidden only while the F3 card (which carries the name) is on. Both overlays were off at the start, so the label was all there was.
- Now: the wordmark is off by default (`VIGILANTE_WORDMARK=1`, F2 or the F1 menu bring it; the menu stores `wordmark=1`, not `=0`) and the F3 overlay is on at the start at the v2 card's first step (level 0: name, version, fps, ms; classic style: level 1). `VIGILANTE_PERF_OVERLAY=0` / the menu's off (stored `perf_overlay=0`) / the benchmark profile's 0 keep it off; `=1` is still level 3; `VIGILANTE_PERF_LEVEL` still picks the level.
- The corner card is left out of a present while the loader's card shows at the top (`LOADER_ON`), so the name is not twice during the loading bar.
- Menu/launcher option orders flipped (perf_overlay ON_OFF, wordmark OFF_ON): index 0 is the default. Not played.

## 2026-12-13 feat/strict-present (branch off vigilante-main c051de68, not merged, not pushed)
- Why: benchmark audit (benchmark/audit-bench-shortcuts-2026-12-13.md) found the forced queue release at Present (larp import 85b5b41a, `queue::release_held_at_present` -> `drain_held(true)`) has no switch. Default-profile run of 28,773 frames showed none of its warnings.
- New experimental option `VIGILANTE_STRICT_PRESENT=1`, off by default (default behaviour unchanged): the present runs only the normal pass; a queue stays at an unmet fence/memory-value wait. New module `crates/vg-gpu/src/strictpresent.rs`.
- Hang policy: nothing times out and passes the wait. Warns every 5 s while a queue stays held across presents (with `held_report`); the existing stall report (20 s) names who waits; the title's own watchdog (~30 s) then ends it. The watchdog feeder (pipeline/make.rs) is NOT extended to cover this wait: feeding it would hide the hang.
- Release-build counters (no `diagnostics` feature): presents, presents that passed an unmet fence wait, an unmet memory-value wait, either. One info line per frame-report interval: "present waits: forced N of M presents ...". Existing warnings (first 16 value waits, once "still held") unchanged.
- Docs: `docs/environment-variables.md`, launcher `envvars.rs`; `profile.rs` test `no_shipped_profile_turns_on_strict_present`.
- Tests: unit tests in strictpresent.rs (option parse, counters, line, warning interval). The drain itself needs a host and was not unit-tested. NOT played: whether strict mode runs the title at all is unknown; the title's CPU gate word may make it stall.


## 2026-12-13 feat/uw-ports: native ultrawide options (not merged, not pushed)
- Branch `feat/uw-ports` (worktree forks/uwports) = vigilante-main c051de68 + 6 commits. Four opt-in options, all OFF by default, read once at start, each a plan of byte-checked edits plus a cave in a page of ours (new `vg_loader::cave_alloc/cave_fill`; not the title's unmapped .text tail): `VIGILANTE_SAFEZONE_MIN_X/_Y` (0.1 to 0.93), `VIGILANTE_LOADING_ART=fit|fill`, `VIGILANTE_UW_PROMPT_FIX=1`, `VIGILANTE_FOV_SCALE` (0.5 to 2). Module `apps/vigilante/src/uwports.rs`; settings rows next to hud_scale; `Target::{SafeZoneMin, LoadingArt, PromptFix, FovScale}`.
- Retail addresses and structure offsets are VI-Ultrawide's (MIT, credit in THIRD-PARTY-NOTICES.md), used as facts; code is ours. Their dll was never run or built. Every expected byte is checked before any write; a mismatch = nothing of that option written and an `ultrawide      <name> stands aside ... title+0x... has X, not Y` line. The retail image is NOT on this machine: the expected bytes are checked in tests against their strings, decoded with iced, never against the real image.
- FOV finding: our native path (hooks.rs ultrawide_output) does not touch the camera aspect (`+0x73c0d0` getter calls, aspect table `+0x654fc80`, FOV factor `+0x615a1c0`); no fov control existed, so the scale was added. Whether the title already uses the real aspect: unknown, first thing to look at in play.
- Research (read-only): pause-map cursor/2D-3D sites and the SetViewport submenu cave of VI-Ultrawide are not patched in our tree; drift is plausible wherever the UI size differs from the output (default native path, virtual HUD), not shown. Stale saved output size: covered when a size is requested (apply writes it, the settings copy cave rewrites it, the SDR mode is patched). See benchmark/uw-ports-2026-12-13.md.
- Tests: vg-core 36, vg-game 70, vg-hle lib 103 (single-threaded), vigilante 266 (single-threaded; 14 in uwports), ui-kit --check clean (168 files). Builds pinned (ensure-pin), CARGO_TARGET_DIR=C:/vg-uw-target (E: had 8 GB free). Locales: 10 strings x 16; the "next start" reason is English only. Package benchmark/test-vg-3.1.2-uw (profiles U600-U605 at 3440x1440, U610-U615 at 5120x1440). Not played, not measured.
- fragile: the caves read the title's struct offsets (movie +0xf0/+0xb0..+0xd0, canvas +0x98/+0x155, owner +0xe8) taken from VI-Ultrawide; only the instruction bytes at the sites are checked.

## 2026-12-14 merge feat/uw-ports into vigilante-main (3.1.3 test build)
- feat/strict-present was already merged (95c5f0f7) when this started. Conflicts: LOGBOOK/notes.md (both kept) and docs/environment-variables.md: both sides added rows at the same place; kept the overlay-default WORDMARK/PERF_OVERLAY/PERF_LEVEL rows (WORDMARK default off, newer) and the four ultrawide rows, dropped uw-ports' older WORDMARK row (default 1). No code conflicts.
- 3.1.3 prepared locally (test build, nothing published): version 3.1.3, ui-kit --check clean (168 files), docs/release-notes/3.1.3.md draft. Cache key version still frozen at 3.1.0. Targets on C: (C:/vg-rc313-target) because E: had 2.9 GB free.
- 3.1.3 test build done: releases/3.1.3 (release.mjs, local), package benchmark/test-3.1.3 (exe, pdb, SHA256.txt, README, profiles T310/T311/T312 at 3440x1440). exe sha256 dac5189a...59b1. Tests (merged tree): vg-core 36, vg-game 70, vg-hle 104, vg-gpu 304 + known freeze failure, vigilante 267 (all single-threaded); ui-kit --check clean. First run of the overlay-default merge on the merged tree: green. Nothing pushed, tagged or published. Disk: no deletions this time; targets on C: (C:/vg-rc313-target).

## 2026-12-14 3.1.3 release (Gitea only), prep
- docs/release-notes/3.1.3.md finalised (user-facing). Only docs changed since the exe build, but release.mjs writes RELEASE-NOTES.md from it, so releases/3.1.3 is rebuilt (the earlier folder is kept as 3.1.3.before-*). The exe and zip embed no docs.

## 2026-12-14 3.1.3 published to Gitea (user confirmed in chat, Gitea only)
- publish.mjs --publish: main 81adcad4 -> e7c2f1c6 (fast-forward, 17 commits), tag v3.1.3 at e7c2f1c6, zip + .sig + data zip uploaded and read back; public downloads match SHA256SUMS, .sig identical, latest release v3.1.3. exe sha256 dac5189a...59b1 (built at 1fa8df09; later commits docs/logbook only).
- releases/3.1.3 was locked by another process (EPERM on rename), so release.mjs could not rebuild into it; RELEASE-NOTES.md was regenerated by hand in the script's format, exe/zip untouched. No GitHub mirror, no README/downloads change.

## 2026-12-14 3.1.3 on GitHub (user's words: "release 3.1.3 on github", "Accept both, release"; confirmed again in chat)
- Gate: scan clean except the accepted items: 5 history-only drive-path files (--accept-drive-paths) and two new UI-kit PNGs (docs/ui-kit/img/launcher/page-play.png, page-play-rtl.png, 1.5 MB). No new .bin, zip, shader or secret hits. Fast-forward verified (df3b8bc8 is an ancestor of e7c2f1c6).
- `node tools/vig.mjs mirror --user-asked vigilante/main --tag v3.1.3 --accept-drive-paths` (note: the ref must be vigilante/main, a SHA would be pushed as a branch named after it): pushed main (only) to e7c2f1c6 and tag v3.1.3 to https://github.com/vi-gilante/vigilante.git. The local logbook commits after e7c2f1c6 did not go.
- Release created through the API with the token read in-process (scratch script, never printed): text = 3.1.3 + 3.1.2 + 3.1.1 notes, assets = VIgilante-3.1.3.zip and .sig only. Verified from GitHub: tag and main at e7c2f1c6, zip sha256 = local SHA256SUMS, .sig identical, latest release v3.1.3.
- No README/downloads page change; no force push; data zip stays on Gitea only.

## 2026-12-14 3.1.4 test build: two fair-bench profiles (branch feat/fair-bench-profiles)
- Spec: the actiVIty bench config (benchmark/activity-bench-config-2026-12-14.md). New embedded profiles Default - Series S - 1080p - Fair Bench and Default - Series X - 2160p - Fair Bench: 89 table rows mapped to our keys, empty [env], no stream_budget/card_budget, title's own upscaler (upscaler = off), cap 60, sync 1, desired fps 60.
- Not set: Render scale 1/1 (meaning with the title's upscaler unclear), Volumetrics quality 4 and Water quality 4 (the title's 4 is custom, not in our low..ultra lists), Series S grass detail distance 0.8 and texture level bias -1.5 (not in our lists; apply() drops values an option does not list).
- Tests: the table is asserted per profile, no shortcut env line, 18 shipped profiles. Existing class tests skip the fair profiles. Version 3.1.3 -> 3.1.4, no engine change, shader-cache key still 3.1.0. Not built into a release yet at this entry; not published, not mirrored.

## 2026-12-14 fair-bench profiles: logs of the 3.1.3 exe with them showed stalls
- Logs (X fair 9-22 fps, 1844 pipelines made at first use, freeze up to 16 s; S fair: DLSS answered at 960x544 although upscaler = off, because the title's own path on Series S is FidelityFX). Your 4K DLSS profile is ~18 fps too: the 4070 at 2560x1440 internal with console X settings.
- Fix: both fair profiles now carry PREMAKE_DRAWN/EXTRA/DRAWN_KEEP_MAX, PIPE_URGENT, HEAP_ONE, READ_HANDLES, TITLE_PRIORITY_MAX, PATCH_ZERO, SAMPLER_ORDER, RT_COUNTERS_VRAM, SKIP_INTRO (+UPLOAD_AHEAD on X): work-ahead/placement only. BARRIER_DEDUP, PACE, LICM left out. Series S: upscaler = fsr, upscaler_mode = quality (2/3). Tests pin the exact env sets. Not verified in the game.

## 2026-12-14 new launcher icon (branch feat/new-icon, no release)
- apps/vigilante/assets/vigilante.ico (203 KB) replaced by the new icon (67 KB, 16-256 px, all PNG frames; source benchmark/icon-new/make-icon.ps1) and the unused assets/vigilante-256.png by the new 256 px picture. Old files backed up in benchmark/icon-old/. The icon reaches the exe through build.rs (resource 1) and the launcher window class (LoadIconW 1): no other copy in code, overlay or docs.
- ui-kit --check is stale (55 pictures, byte-level, visually identical) with the OLD icon too, so not caused by the icon: environmental, left unregenerated. The 3.1.4 test package (built at 92dc6624) still has the OLD icon; the new one lands in the next build.

## 2026-12-14 opt-in "do not cut shader or mesh work short" (branch feat/strict-work, off vigilante-main 92dc6624)
- New, off by default, every build: `VIGILANTE_STRICT_LOOPS` (1 = cap 2^20 in every stage instead of 128 pixel / 256 vertex+mesh / 4,096 compute; a number 2+ = that cap in every stage), `VIGILANTE_STRICT_MESH=1` (direct DispatchMesh runs y and z within D3D12 limits 65,535 per dimension and 2^22 in all; over that it is not run and counted), `VIGILANTE_STRICT_WORK=1` (both; STRICT_PRESENT stays separate). Code: `vg-shader` `emit::strict_loops` (+ `count_iteration`), `vg-gpu/src/strictwork.rs`, `list.rs`, `draw.rs::dispatch_mesh`.
- Shader cache: with strict loops on, the cap goes into the build hash (only then), so a cache of its own; first start translates again. A run without it keeps the key it had. But any edit to `vg-shader` sources changes the build hash (`vg_shader::sources`), so THIS build's first start with the default options also translates everything afresh, as every translator change does.
- Counters in every build, one info line in the 10 s frame report: "shader and mesh work: ..." (loops state, direct mesh dispatches, y/z dropped or run, x cut, not run, indirect DispatchMeshX dropped, indirect dispatches through the clamp in parts). Loop-cap hits are NOT counted in a release build (needs a program store into a buffer: costs early-z in pixel programs and changes every translation; stays in the diagnostics build, VIGILANTE_LOOP_REPORT). What the clamp empties runs on the GPU: not counted.
- Indirect DispatchMeshX: stays dropped, with the option on too, counted ("indirect DispatchMeshX dropped: N"). Its argument format and address space are not known from the code, so running it would be a guess. Not covered.
- Finding (audit item 4): in a release build the ExecuteIndirect clamp (`indirect.rs`) is only applied to dispatches of the programs run in parts (`bound_split`, `OVER` list: two parts of 65,535 groups; x*y*z over 2^20 runs empty). Draw and mesh ExecuteIndirect records run as the title made them (`draw.rs` `unclamped = parts.is_none()`); the 2^23-vertex, 65,535-group and 2^27 budget rules of the clamp shader are not reached for them. The header text of `indirect.rs` describes more than runs. Not changed here.
- Strict present proof: `strictpresent::report()` is called from the same frame report (`host.rs`), counts every present in both states; the reference log vigilante-profile-20261213-222507.log is a 3.1.3 build without it, so it has no such line; a log of this branch (or vigilante-main) will.
- Example profile `docs/test-profiles/benchmark-honest/` (STRICT_WORK=1, STRICT_PRESENT=1, PACE=0 on the Series S fair-bench base), not shipped; tests: no shipped profile sets the strict options, the example parses and is strict.
- Not played, not measured. Whether the title runs with the caps raised, and whether any frame hits a cap, needs a play test.
- First play of the strict-work test exe (logs vigilante-profile-20261214-080642 and -083135, STRICT_WORK + STRICT_PRESENT on, Series S): no hang. Run 1: 24,013 pipelines compiled, loading card ended 18.5 min after start (new cache key, cold cache); run 2: 0 compiled, 63 s. Proof lines present: "forced 0 of 82043 presents" / "forced 0 of 14722", 0 held; direct mesh dispatches 5.5 M / 9.6 M with y or z over 1: 0 (so the y/z shortcut cut nothing in these runs); indirect DispatchMeshX dropped 0; indirect dispatches in parts 49,633 / 89,460. Loop-cap hits still not counted (unknown whether any lane hit the 2^20 cap; none hung). Each run was about 24 and 8 minutes, so one standing area, not a full play. Correction: the round loader + check mark seen in game is most likely our pipeline loading card ("the loading bar is done for this run").

## 2026-12-14 3.1.4 release prep (in progress)

- strict-work was already merged (aa00fe29). Read: strict loops/mesh/work are off unless set; the shader-cache key only gains the strict cap when on, so default users keep their cache. Release indirect clamp covers the 9-hash OVER list only.
- Fair-bench profiles now set STRICT_WORK=1, STRICT_PRESENT=1, PACE=0; tests adapted (non-fair profiles still forbid strict). Docs and 3.1.4 notes updated.
- ui-kit: 55 launcher pictures were stale: 54 differ only by small text-antialiasing deltas (max 12 of 255, GDI on this machine), page-advanced.png really changed (the merge added three env rows). Regenerated; check clean afterwards. Not the icon.
