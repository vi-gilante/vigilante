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
