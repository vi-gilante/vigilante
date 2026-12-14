Example launcher profile "Benchmark honest - strict" (not a shipped default; nothing in the build reads this folder).
It sits on the fair-bench default of Series S 1080p and adds three env lines:

  VIGILANTE_STRICT_WORK=1     both of: VIGILANTE_STRICT_LOOPS=1 (every translated loop is cut at 2^20 iterations in every
                              stage, not 128 pixel / 256 vertex and mesh / 4,096 compute) and VIGILANTE_STRICT_MESH=1
                              (a direct DispatchMesh runs its y and z groups).
  VIGILANTE_STRICT_PRESENT=1  a present does not run what a queue holds past an unmet wait.
  VIGILANTE_PACE=0            no frame pacing (explicit; it is off by default).

NOT PLAYED. Risks: the first start with it translates the shaders with loops again (a cache of its own), and a pixel loop that
reads data the host has not mirrored yet can run to the cap in every lane and hang the card until Windows resets it (the
opening cutscene did that with the old, higher caps). With strict present the title can stall for good at a wait nothing meets
(its own watchdog ends it after about 30 s). If the card hangs, try VIGILANTE_STRICT_LOOPS=4096 (a number is the cap in every
stage) instead of VIGILANTE_STRICT_WORK; it still removes the per-stage caps for loops under it.

Not covered by any option, and counted in the log instead: an indirect DispatchMeshX stays dropped; the loop-cap hits are not
counted in a release build; what the indirect clamp empties on the GPU is not counted.

Log lines that prove a run (every 10 s frame report, search the log for them):
  "strict loops is ON ... cut at 1048576 iterations"          said once at the start
  "strict mesh is ON"                                          said once at the start
  "shader and mesh work: strict loops ON (every loop cut at 1048576 iterations); loop-cap hits: not counted in a release build;
   direct mesh dispatches N (strict mesh ON (y and z run: A of B, C over D3D12's limits not run)); ...
   indirect DispatchMeshX dropped: D (dropped with the option on or off)"
  "present waits: forced 0 of M presents ... strict present ON: no wait passed"
A run is honest only if "forced 0 of M", "strict loops ON", "strict mesh ON" and "indirect DispatchMeshX dropped: 0" all show.
