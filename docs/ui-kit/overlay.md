# Overlay kit

Tokens: [tokens-overlay.md](tokens-overlay.md) (generated from `kit/tokens.rs`). All pictures: [gallery-overlay.md](gallery-overlay.md).
The v2 cards (F3 card, loading card) are built by stacking `Pen` components (`kit/pen.rs`) in `v2::layout` / `layout_loader`; the classic
monospace panel is built with `kit/classic.rs`. Every component method returns the height it takes, so a layout is a running `y`.

Don't, for every component: write an `[u8; 3]` colour, a pixel size or a font weight in `v2.rs`, `card.rs`, `loader.rs`, `perf.rs`, `overlay.rs`
or `pipeline/make.rs` (the lint fails). Add a token or a component to the kit instead.

## Card

Purpose: the rounded plum frame with the pink-to-cyan gradient edge every v2 overlay sits in. API: `Pen::card(width)`, then components, then
`finish(h)` / `close(y)` / `finish_compact()`. States: full width (340), compact (width follows the figures).

![Card](img/overlay/card-frame.png)

Do: start every v2 overlay with `Pen::card`. Don't: draw a second frame; the loader and the F3 card used to duplicate it.

## Header

Purpose: wordmark with the build version on the left, the big figures with their small units on the right (`fps` / `ms`, or a percent).
API: `Pen::header(figures, gap, widest)`; `Pair`/`Seg` carry the text, size role and tint. The version is `vg_core::APP_VERSION`, 10.5 px grey, 5 px after
the name, dropped when it would not fit. States: fps and ms, frame generation `(46)`, no reading, percent, widest numbers.

![Header](img/overlay/header-fps-and-ms.png)

Do: pass the widest expected figures so the header does not jump. Don't: size a number yourself; use `role::BIG_NUMBER` / `BIG_UNIT`.

## Rule

Purpose: the cyan line under the header. API: `Pen::divider()`.

![Rule](img/overlay/rule-under-the-header.png)

## Label-value rows

Purpose: `label value` pairs that wrap by whole pairs and shrink (never split) when too wide. API: `Pair::new(label, value, tint)`, `Pen::flow`,
`Pen::scaling`, `Pen::footer`. Tints: `Tint::{Text, Cyan, Green, Amber, Red, ...}` map to tokens.

![Label-value rows](img/overlay/label-value-rows-status-tints.png)

Do: use a tint for a state (OK green, warning amber, critical red). Don't: colour a label.

## Bar chart

Purpose: the last 48 frame times as bars, spikes in pink. API: `Pen::bar_chart(y, samples, spike_ms)`.

![Bar chart](img/overlay/bar-chart-with-spikes.png)

## Stat tiles

Purpose: four tiles (Avg, 1% low, 0.1% low, Longest) each with fps and ms. API: `Pen::stat_tiles(y, names, cells)`; `None` shows a dash.

![Stat tiles](img/overlay/stat-tiles-readings.png)

## Meter row

Purpose: a load line (GPU, CPU, RAM, VRAM): label, fill track, percent, optional band and marker, and detail lines of pairs. API: `Pen::meter(y, label,
pct, band, tick, fill, detail)`. States: cyan, amber with a band, red with a marker, no reading.

![Meter row](img/overlay/meter-row-red-with-marker.png)

Do: choose the fill tint from the reading (cyan fine, amber warm, red critical). Don't: add a new bar style.

## Stacked bar

Purpose: VRAM by pool: one segmented bar with the budget marker and a legend. API: `Pen::pools(...)`. Pool colours are `CARD_POOL_*` tokens.

![Stacked bar](img/overlay/stacked-bar-pools-with-budget-marker.png)

## Progress bar

Purpose: the loading card's bar with title, count, percent, elapsed and remaining. API: `Pen::progress_title`, `progress_bar(line, fraction)`, `progress_notes`.

![Progress bar](img/overlay/progress-bar-filling-with-times.png)

Do: show elapsed / remaining only after the gate (4 s). Don't: draw a second bar; the classic loader bar uses the `CLASSIC_PROGRESS` token.

## Caption

Purpose: one small grey line (a hint, "compiling 3 active, 12 queued"). API: `Pen::hint(y, text)`.

![Caption](img/overlay/caption-hint-line.png)

## Badge

Purpose: a small rounded state label (`OK`, `LOW`, `FULL`) in a tint. API: `Pen::badge(x, base, text, tint)`. No screen uses it yet; it is in the kit
so the next one does not draw its own.

![Badge](img/overlay/badge-states.png)

## F3 card

Purpose: the whole F3 overlay at its four levels, composed from the components above by `v2::layout(&card::build(..))`.

![F3 card](img/overlay/f3-card-level-3--full.png)

Level 0 small: ![](img/overlay/f3-card-level-0-small.png)

## Loading card

Purpose: the start-up "Loading cached pipelines" card, `v2::layout_loader`. Visible only while the title's hold lasts.

![Loading card](img/overlay/loading-card-14-percent.png)

## Net card

Purpose: the network readings in the F3 card's look: name and version, the ping as the big figure, the ping history as bars (pink above 100 ms), and the
readings (rtt / rttd, loss, down / up, crowd) as label-value rows. API: `v2::layout_net(&v2::Net { ping, graph, rows })`; tints from `ping_tint(ms)`
(cyan, amber, red). It is the v2 counterpart of the classic net panel below. Not wired to a caller yet (the net panel's callers live on
`feat/headless-server`); when that merges, show this card by default and keep the classic panel as the classic style.

![Net card](img/overlay/net-card-readings.png)

Bad connection: ![](img/overlay/net-card-bad-connection.png)

Do: build the rows as `Pair`s with a tint. Don't: reuse the classic panel's bitmap font or its ping colours in this card.

## Mono panel

Purpose: the classic bitmap-font panel (net panel, menus). API: `kit::classic::{mono_panel, line, headline, bars, span, right}`; tones from `TONE_*`
tokens, `ping_tone(ms)` colours a ping.

![Mono panel](img/overlay/mono-panel-net-panel.png)

Do: use `ping_tone` for ping colours. Don't: hard-code the caution colour (the headless branch's net graph does; see TODO).

## Banner

Purpose: classic one-line notices ("Waiting to connect to server", "Server is full"). API: `kit::classic::banner(title, tail)`, `dots(step)`.

![Banner](img/overlay/banner-waiting.png)

## Right to left

Purpose: the in-game menu and the classic panel in Arabic, Persian and Hebrew (chosen only by the language). The F1 new look (`vg-hle/src/settings/look.rs`)
is painted left to right and flipped as a whole, its text drawn already flipped through GDI; the mouse zones are flipped with it. The classic panel
(`overlay.rs`, `raster_in`) mirrors its bands, bars and text columns. The F3 card, the loading card and banners are not mirrored (figures and ASCII labels).
Do: add a menu element the usual way and it mirrors. Don't: position anything from the right edge by hand.
The picture is made by `VIGILANTE_MENU_SHOT_RTL=<file.ppm> cargo test -p vg-hle --lib look_picture_rtl -- --ignored` (not part of `ui-kit.mjs`, which cannot reach vg-hle).

![Settings menu, right to left](img/menu-rtl.png)

## What the audit found and fixed

- The card frame was built twice (F3 layout and loader layout): now one `Pen::card`.
- Two pool palettes (classic panel and v2 card) with three shared entries: now `POOL_*` and `CARD_POOL_*` tokens.
- The loader progress colour and the wordmark face/name were inline: now `CLASSIC_PROGRESS`, `MARK_FACE`, `MARK_NAME`.
- Output is unchanged: the ten reference cards were compared before and after, sheet and pixels, identical.

## TODO (not done, listed on purpose)

- The headless-server branch (`feat/headless-server`) has the net panel, the server-link banners and menus; when merged, they must build with
  `kit::classic`. Its net graph writes the ping caution colour inline: replace with `ping_tone` / `TONE_CAUTION`.
- The in-game settings menu (`vg-hle`, `settings/look.rs`) and the classic wordmark (`overlay/wordmark.rs` bitmap) are separate surfaces, not yet in the kit.
- Classic panel grid sizes are tokens but the layout code in `overlay.rs` still owns its geometry.
