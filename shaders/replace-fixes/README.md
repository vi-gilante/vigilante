# Fixed replacements (options)

Each folder here is a set of replacement shaders with a fix, used only when its option is on. The
build compiles a set into `target\shader-replace-fixes\<set>\` (and `heap-2097152\` for the wide
view heap), with the includes of `..\replace`. A package puts the folder beside `vigilante.exe` as
`shader-replace-fixes\<set>\`. The layer swaps only the code of a program the usual folder already
replaces: its bindings, `.views` and `.interface` stay the usual folder's. Where the set is not found
or a file is refused, the usual file is used.

| Set | Option | Programs | From |
| --- | --- | --- | --- |
| `local-shadow` | `VIGILANTE_LOCAL_SHADOW_FIX=1` | `07c93bfb77fecebb` (CS_TraceShadowRays_Full), `4e816e1ef600ddcf` (TraceShadowRays_Fullres) | Darner 5ddd6437 (#1033), GPL-3.0-or-later; applied to our files |

`local-shadow`: the two programs run one 64-lane console wave as two 32-lane host waves; their
ballots, minimums and sums were each half's, so an 8x8 tile was judged by four rows (square blocks in
local-light shadows). The halves now meet through group-shared memory.
