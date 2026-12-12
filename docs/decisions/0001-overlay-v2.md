# 0001 Overlay v2: the F3 panel as a card

Status: built on `feat/overlay-v2`, not played. Date 2026-12-12.

## Decision

The F3 performance panel has a second look, `v2`, now the default. `VIGILANTE_OVERLAY_STYLE=classic` draws the 3.0.1 bitmap
panel unchanged. v2 is a rounded, antialiased card (340 px wide at 96 DPI, scaled like the old panel) in the launcher's colours,
set in Inter regular and medium (SIL OFL, subset to ASCII, 77 KB each, built in; `ab_glyph` rasterizes). It is drawn on the
processor into RGBA and blended over the frame by the pass the F1 menu already uses; where that pass cannot run it is copied solid.
Without the font the classic panel is drawn.

Code: `overlay/v2.rs` (model, layout, raster), `overlay/card.rs` (figures to model), `overlay/text.rs` (font, glyph cache).
Layout is pure and tested; `cargo test -p vg-gpu overlay_v2_preview -- --ignored` with `VIGILANTE_PREVIEW_DIR` writes PNGs.

## F3 steps (v2)

name alone, level 1, 2, 3, nothing, name alone. (classic: 1, 2, 3, nothing.) F2 still shows or hides the name by itself.
While the card shows, the separate name label is not drawn (the card's header carries it).

## Where each 3.0.1 row went (readings on)

| 3.0.1 row (level) | v2 |
|---|---|
| big rate, `fps`, `(generated)`, `ms` (1) | header, right: rate large, `(shown)` in green while frame generation runs, `fps`, time, `ms` |
| frame graph (2) | graph, 48 bars, pink over 1.5 x median |
| `1% low`, `0.1% low`, `longest` (2) | cells; new `Avg` (mean of the last minute) |
| `queued N%  M MB/frame` (2) | GPU gauge detail, full level (`queued`, `copy MB/frame`); with readings off it is the `Queue` gauge |
| `GPU busy a/b ms p%` (2) | GPU bar (p%) and `busy a / b ms` (medium) |
| `limit <verdict>` (2) | verdict word, first pair of the GPU lines (medium); the bar's colour follows it |
| `busy lo/avg/hi` (3) | bar = avg, lighter band = lo..hi, `low`, `high` (medium) |
| `1% worst x ms (busy y)` (3) | `worst 1%`, `busy in them` (full) |
| `gfx/comp/copy` (3) | `gfx`, `compute`, `copy n.a.` (full) |
| `idle in/at head` (3) | `idle` = both (medium); `idle between lists`, `at head` (full) |
| `counted waits` (3) | `counted waits` (full, GPU) and `submit waits` (full, CPU) |
| `CPU p%  c cores` (2) | CPU bar and `cores` (medium) |
| `top` two threads (2) / six threads (3) | `busiest` (medium); the four busiest as pairs, two a line (full). Six became four, as approved |
| `system CPU` (3) | `system` (medium) |
| `RAM ws/total pf/s` (2) | RAM bar = share of physical memory in use; `working set` (full), `faults` (full) |
| `private`, `free`, `commit`, `hard faults`, `layer, PC` (3) | `private`, `free`, `commit`, `hard faults`, `layer, PC` (medium/full) |
| `VRAM used/budget p% WORD` (2) | VRAM bar and percent; pressure word with its reason (medium) |
| `nonlocal` (2/3) | `shared` (medium), `shared budget` (full) |
| `target/gate80`, `streamed`, `trimmed/s` (3) | tick at the 80% gate on the bar; `gate 80%`, `target`, `streamed`, `trimmed` (full) |
| pools bar and rows (3) | `VRAM by pool`, stacked bar, one column of rows with a fixed 8 px swatch |
| `shared a / b GB` (3) | `shared`, `shared budget` |
| `pipelines N` (2/3) | footer line at medium; in the pools header at full |
| `compiling a active, b queued` (2/3) | footer line, medium and full |
| (new) | `DLSS Render 1920x1080 > Scale 2560x1440`, `Frame generation DLSS x2 shown 46 fps` under the header, every level |

Level 1 is the common part only (header, scaling lines, graph, cells, gauges), no text under the bars.

## Why VRAM said CRITICAL at 86%

`readings::pressure` is critical from 92% of the budget, or when the PC's shared memory grew 128 MB in 10 s, or when the
system lowered the budget by 64 MB (held 10 s). 86% is under 92%, so it was one of the other two. The panel now says which:
`Critical: shared +120 MB/10 s`, `Critical: budget lowered by the system`, `High: used 86% >= 80%`. Thresholds are unchanged.
The earlier readings report found the budget drops around loads to be the usual cause.

## Thread names

The title's threads have no OS description, so `GetThreadDescription` returned nothing and the panel fell back to the id. The
layer already labelled those threads for Tracy (`vg_tracy::title_thread_name`), which does nothing in normal builds. The same
four call sites now note the thread in `threadcpu::title_role`: `Submit`, `Recorder N`, `Title render`, `Frame events`.
Any other thread is `thread <id>`.

## Opacity

The F3 panel had no see-through setting in 3.0.1 (it was opaque); the F1 menu's see-through choice (0-80%, default 20) applied
only to the F1 menu. v2's body follows that choice (alpha = 100% - choice); text, bars and graph stay solid. Open question for
the user: keep that, or keep the panel opaque as before.
