# Launcher kit

Tokens: [tokens-launcher.md](tokens-launcher.md) (generated from `theme.rs`: colours, `radius`, `FONTS`). All pictures:
[gallery-launcher.md](gallery-launcher.md). Components are methods of the drawing context `G` in `win_kit.rs`; they take the rectangle in
window units (the context scales) and draw with tokens only. Pictures are the real GDI painting, 100 % and 200 % (`-2x`).

Design: plum surfaces, pink (`ACCENT_FROM`) to magenta (`ACCENT_MID`) for the main accent, cyan (`ACCENT_TO`, `VALUE`) for values and fills.
General rules: pointer-over lights the outline in pink or the fill in `SELECTED_BAND`; a changed value is cyan; a disabled word is `DIM`.
Don't, for every component: write an `(r, g, b)` or hex colour, make a font, or call `g.round` / `grad_round` / `item` / `stripe` in a screen file
(`kit_lint` fails). Add a token or a component first.

## Panel

Purpose: a card holding rows. API: `g.panel(r, radius)`, `g.panel_hot(r, radius, hot)`. States: rest, hot (accent outline). Radii: `radius::PANEL` 10,
`BOX` 12, `FIELD` 6, `CONTROL` 8.

![Panel](img/launcher/panel-rest.png) ![](img/launcher/panel-hot.png)

Do: use a panel for any group of rows. Don't: pick a fill; it is always `TITLE_BAND` with a `BORDER`.

## Primary button

Purpose: the one main action of a page (LAUNCH, Apply). Pink gradient. API: `g.primary_button(r, label, hot)`; `g.button(r, label, action, accent, enabled)`
registers the hit area and draws primary or secondary.

![Primary button](img/launcher/primary-button-rest-and-hot.png)

Do: one primary per page. Don't: a second gradient button to "stand out".

## Secondary button

Purpose: every other action. API: `g.secondary_button(r, label, hot, enabled)`. States: rest, hot, disabled.

![Secondary button](img/launcher/secondary-button-rest--hot-and-disabled.png)

## Toggle

Purpose: an on/off option. API: `g.switch(sw, on, enabled) -> (left, right)` (the two halves, for the hit areas). Lit part is the pink gradient.
Used by SETTINGS and MODS (they each drew their own copy before).

![Toggle](img/launcher/toggle-off--on-and-disabled.png)

## Checkbox

Purpose: a small tick option (the PLAY page's "Skip the launcher next time"). API: `g.checkbox(bx, on, hot)`.

![Checkbox](img/launcher/checkbox-off--on-and-hot.png)

## Field

Purpose: the box behind typed or searched text. API: `g.field(r, radius, hot)`; focus draws the accent outline.

![Field](img/launcher/field-search-rest-and-focused.png)

## Drop-down value

Purpose: a closed drop-down: value, a cyan value when it differs from the default, and the little arrow. API: `g.dropdown_value(r, hot, text, changed, end)`.

![Drop-down value](img/launcher/drop-down-value-default--changed-and-hot.png)

## Drop-down list

Purpose: the open list under a drop-down (`win_popup`): plum box, pink accent edge, the chosen row marked with a dot, the lit row with a band. In a right-to-left language the field is turned over with the window and the list hangs from the field's right edge at the same width (`list_left`); its text is right aligned and the dot sits on the right, and clicks are turned back like the rest.

![Drop-down list](img/launcher/drop-down-list-open--right-to-left.png)

## Chip

Purpose: a pill filter or tab-like choice ("All options (40)", "Overrides (3)"). API: `g.chip(r, radius, lit_fill, lit_edge)`,
`g.accent_chip(r, radius, fill, hot, hot_edge)`. States: rest, chosen (fill + pink text), hot.

![Chip](img/launcher/chip-rest--chosen-and-hot.png) ![](img/launcher/chip-accent-outlined.png)

The two variants keep their original, reversed border logic so no screen changes; unifying them is a TODO (it would be a visible change).

## Icon button

Purpose: the small close / remove "x". API: `g.icon_button(r, glyph, IconStyle::{Bare, Boxed}, hot)`. Two styles exist on purpose for now: a bare round one
and a boxed square one.

![Icon button](img/launcher/icon-button-bare-and-boxed.png)

## List item

Purpose: a selectable row. API: `g.list_row(r, on, hot)` (sidebar row), `g.list_card(r, on, hot)` (card row), `g.row_card(r, lit, hot)` (long lists), `g.focus_row(r)`.

![List item](img/launcher/list-item-sidebar-row--rest--hot-and-chosen.png)
![](img/launcher/list-item-card--rest--hot-and-chosen.png)

## Progress bar

Purpose: a determinate bar (migration, pre-warm), an unknown one for "working". API: `g.progress_bar(track, frac)`, `progress_piece`, `progress_percent`.

![Progress bar](img/launcher/progress-bar-empty--half--full-and-unknown.png)

## Badge

Purpose: the small pink "NEW" pill. API: `g.new_badge(pill)`. Other tags (the version badge, tag labels in SETTINGS) are drawn inline: TODO.

![Badge](img/launcher/badge-new.png)

## Section title

Purpose: a page title and the small pink caption above a card's content. API: `g.page_title(r, text)`, `g.caption_label(r, text)`.

![Section title](img/launcher/section-title-page-title-and-caption.png)

## Value row

Purpose: an environment variable row: name, value (cyan when set), set/unset state. API: `g.row_card` plus `dropdown_value`; the SETTINGS and ADVANCED rows.

![Value row](img/launcher/value-row-set-and-unset.png)

## Status footer

Purpose: the strip at the window's foot: a status dot and line (mint when fine, amber otherwise), the title name and the LAUNCH button. API:
`g.status_footer(status, ok, title, ready)`, `status_footer_at(y, ...)`.

![Status footer](img/launcher/status-footer-ready.png)

## Window

Purpose: whole pages, as a check that the components fit together: `page-play.png`, settings, mods, profiles, saves, setup, advanced, sessions.
The window edge is `g.window_edge`; the tab bar stays in `win_chrome.rs`.

![Window](img/launcher/page-settings.png)

## Right to left

Purpose: how the launcher looks in Arabic, Persian and Hebrew (`ar`, `fa`, `he`; chosen only by the language). No component is redrawn for it: the
window is laid out left to right exactly as before and the finished face is turned over (`aa::flip_dc`), text having been drawn already flipped by
`G::text` (GDI shapes and orders the letters; right-to-left reading for text that has Arabic or Hebrew). Mouse positions and the caption hit test are
flipped back (`aa::mirror_mouse`, `mirror_x`), so every hit rectangle stays as laid out. Left-to-right languages never take this path.
Do: lay out and hit-test left to right, as always. Don't: write a screen that checks the language, or an x position measured from the right.
Stories: `right-to-left-ar|fa|he` (a panel, a title, a list row) and `page-play|settings|mods-rtl` (whole pages in Arabic).

![Right to left](img/launcher/right-to-left-ar.png)

## What the audit found and fixed

- Two copies of the switch (MODS and SETTINGS), now one. `PINK2` was a constant in `win_chrome` and a literal copy in `win_gfx`: now `ACCENT_MID`.
- White `(255, 255, 255)` literals everywhere: now `WHITE`. Fonts were built in `win_start` with sizes in the code: now `theme::FONTS`.
- Output unchanged: all 364 page shots of the test suite (single-threaded) are byte-identical before and after.

## TODO (not done, each is an allowlist line in `kit-lint-allow.txt`)

Remaining raw shape calls, each to become a component (listed by file): file-list row wash (win_files), runtime-warning card and heap button
(win_heap), message-box icon disc (win_msgbox), banner outline (win_play), drop-down popup surface and its item (win_popup), prompt field with the accent edge
(win_prompt), scroll bar groove and thumb (win_scroll), session graph track, bar and panel (win_sessions). Also: no Tooltip component (the SETTINGS help panel
plays that role), Tag is drawn inline in SETTINGS, the two icon-button and two chip variants are not merged (visible change), and the tab bar is still in
`win_chrome.rs`.
