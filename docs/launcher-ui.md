# Launcher UI rules

The launcher (`apps/vigilante/src/launcher/`) draws everything itself. New UI uses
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

## Downloads and third-party files

Every download is a row of the SETUP page and starts only on its button. The launcher asks first in its own box
(what, from where, how big, which licence), shows the progress in the footer, and tells a failure in a box of its
own as well as in the footer. A download of a file that is run by the game (a DLL) is pinned: one exact address,
the SHA-256 of what is fetched and of what is unpacked, checked before the file is put in place; a mismatch or a cut
file is refused with nothing written (`mfg.rs` is the pattern). A file the person already has is never replaced
without asking. Texts of these boxes are fixed sentences in the language tables, translated whole.
MFG Unlocker's row also has a hint on the option's row on the SETTINGS page when the option is on and no file is
there.

## The SESSIONS page

`win_sessions.rs` draws it; the reading of the logs, the cache (`sessions\index.json`), the record of the profile
a start used (`sessions\<log>.profile.ini`) and the recap are in `sessions.rs` (no window code, tested).
The page's places are `wsessions::layout()`, tested for fit and overlap. Logs are read on a thread, never on the
window's.
