# Launcher UI rules

The launcher (`apps/larp/src/launcher/`) draws everything itself. New UI uses
the shared pieces below; do not draw a second copy of one.

| What | Use | Code |
| --- | --- | --- |
| Any rounded shape, border, dot or window outline | `G::round`, `G::grad_round`, `G::item` | `win_aa.rs` |
| A modal box | `wframe::draw`, `wframe::message`, `wframe::place` | `win_frame.rs` |
| A scrollbar | `wscroll::draw` (main window: `wscroll::main_bar`) | `win_scroll.rs`, `scroll.rs` |
| A one-line text field | `wfield::Input` | `win_field.rs`, `textfield.rs` |

## Antialiasing is the default

Every rounded edge is antialiased. `win_aa.rs` is the only file that may call
`RoundRect`, make a rounded or polygon region, or set a window region: those
have stair-stepped edges, and are kept there only for a system without GDI+.
The test `no_other_file_draws_stair_stepped_shapes` fails otherwise.

A layered window with rounded corners is cut by `aa::present` along the outer
edge of its outer pixels. Fill its face with the border's colour first, so the
outline alone smooths the corner.

## Boxes and lists

Modal boxes have the launcher window's frame: square corners, the title band
that drags the box, the close button where closing is safe. Drop-down lists
are not boxes. No system dialog look (`MessageBoxW`, common file dialogs).

No window is shown by a test: pages and boxes are painted into bitmaps
(`VIGILANTE_TEST_SHOTS=<folder>` keeps them) and input is sent to hidden
windows.

## The SESSIONS page

`win_sessions.rs` draws it; the reading of the logs, the cache (`sessions\index.json`), the record of the profile
a start used (`sessions\<log>.profile.ini`) and the recap are in `sessions.rs` (no window code, tested).
The page's places are `wsessions::layout()`, tested for fit and overlap. Logs are read on a thread, never on the
window's.
