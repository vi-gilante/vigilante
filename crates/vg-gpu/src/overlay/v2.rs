//! The performance panel's second look (style `v2`, the default; `classic` is the bitmap panel of 3.0.1): a
//! rounded, antialiased card in the launcher's colours, set in Inter ([`super::text`]).
//!
//! The content is a model ([`Data`]), laid out into drawing primitives ([`layout`] gives a [`Sheet`]: rounded
//! rectangles and texts, in pixels of a 96 DPI screen) and drawn on the processor ([`raster`]) into RGBA that
//! the overlay blends over the frame (`overlay.rs` `blend`). Layout is pure: no clock, no GPU, so that it is
//! tested with fixed numbers and its pictures are written to files for a look (`card.rs` `preview`).
//!
//! **This file holds no look.** It stacks the components of the overlay kit ([`super::kit`]): every colour, size,
//! font and gap is a kit token or inside a kit component, and a lint (`kit::lint_tests`) fails on a literal here.
//! To change how something looks, change the kit and regenerate `docs/ui-kit/` (`docs/ui-kit/overlay.md`).
//!
//! Rules of the layout: a label and its value are one run ([`Pair`]) and never come apart; a line that is too
//! long goes to the next line by whole pairs, and a pair that does not fit even alone is set in a smaller size,
//! never split. Everything is one line high.

pub use super::kit::tokens::WIDTH;
pub use super::kit::{Pair, Sheet, Tint, format_bytes, ms_text, raster};
#[cfg(test)]
pub use super::kit::{Prim, tokens::PAD, version_text};
use super::kit::{FIGURE_GAP, PERCENT_GAP, PING_SPIKE_MS, Pen, Seg, role};

/// One meter of the card: its label, a bar with the average's fill (and a lighter band, and a tick), the percent at
/// its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Gauge {
    pub label: String,
    pub pct: Option<f32>,
    pub band: Option<(f32, f32)>,
    pub tick: Option<f32>,
    pub fill: Tint,
    /// Lines of pairs under the bar at the middle level and at the full level (each group flows by itself).
    pub medium: Vec<Vec<Pair>>,
    pub full: Vec<Vec<Pair>>,
}

/// One pool of the card's memory.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolRow {
    pub name: String,
    pub bytes: u64,
    pub rgb: [u8; 3],
}

/// The card's memory by pool: the stacked bar (its parts, and the scale's whole and the budget mark) and the rows.
#[derive(Debug, Clone, PartialEq)]
pub struct Pools {
    pub parts: Vec<(u64, [u8; 3])>,
    pub whole: u64,
    pub budget: u64,
    pub rows: Vec<PoolRow>,
    pub pipelines: String,
}

/// The start-up loader's content ([`super::loader`]): the same card, with a progress bar instead of the readings.
#[derive(Debug, Clone, PartialEq)]
pub struct Loader {
    /// The line above the bar: what is being done.
    pub title: String,
    /// "67,843 / 89,623".
    pub count: String,
    /// The whole percent, 0 to 100.
    pub pct: u32,
    /// How far the bar fills, 0 to 1.
    pub fraction: f32,
    /// The optional line under the bar: elapsed and remaining, as (label, value) pairs.
    pub elapsed: Option<(String, String)>,
    pub remaining: Option<(String, String)>,
}

/// Everything the card shows.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Data {
    /// Set: the start-up loader card, and nothing else of this is drawn.
    pub loader: Option<Loader>,
    /// 0 the frame rate and time alone, 1 simple, 2 medium, 3 full.
    pub level: u32,
    pub fps: Option<f32>,
    pub ms: f32,
    /// The rate frame generation presents at, while it runs.
    pub generated: Option<f32>,
    /// Lines of pairs under the header: the upscaler and its sizes, frame generation.
    pub scaling: Vec<Vec<Pair>>,
    /// Frame times, oldest first (the last kit `GRAPH_SAMPLES` are drawn), and the time over which a frame is a spike.
    pub graph: Vec<f32>,
    pub spike_ms: f32,
    /// Average, 1% low, 0.1% low, longest frame time.
    pub cells: [Option<f32>; 4],
    pub gauges: Vec<Gauge>,
    pub hint: Option<String>,
    pub pools: Option<Pools>,
    /// Pairs under everything (pipelines, what is compiling), at the middle and the full level.
    pub footer: Vec<Vec<Pair>>,
}

/// Lays `d` out.
pub fn layout(d: &Data) -> Sheet {
    if let Some(l) = &d.loader {
        return layout_loader(l);
    }
    // The headline: a rate and a time. The frame rate and time alone (level 0) is a small card.
    let mut figures: Vec<Seg> = Vec::new();
    match d.fps {
        Some(f) => {
            figures.push(role::BIG_NUMBER.seg(format!("{f:.0}")));
            if let Some(g) = d.generated {
                figures.push(role::GENERATED.seg(format!("({g:.0})")));
            }
            figures.push(role::UNIT.seg("fps"));
            figures.push(role::SECOND_NUMBER.seg(ms_text(d.ms)));
            figures.push(role::UNIT.seg("ms"));
        }
        None => figures.push(role::BIG_EMPTY.seg("-")),
    }
    let width = if d.level == 0 { Pen::compact_width(&figures, FIGURE_GAP) } else { WIDTH };
    let mut pen = Pen::card(width);
    pen.header(&figures, FIGURE_GAP, None);
    if d.level == 0 {
        return pen.finish_compact();
    }
    let mut y = pen.divider();
    y += pen.scaling(y, &d.scaling);
    y += pen.bar_chart(y, &d.graph, d.spike_ms);
    y += pen.stat_tiles(y, ["Avg", "1% low", "0.1% low", "Longest"], d.cells);
    for g in &d.gauges {
        let detail: Vec<&Vec<Pair>> = match d.level {
            0 | 1 => Vec::new(),
            2 => g.medium.iter().collect(),
            _ => g.medium.iter().chain(g.full.iter()).collect(),
        };
        y += pen.meter(y, &g.label, g.pct, g.band, g.tick, g.fill, &detail);
    }
    if d.level >= 2
        && let Some(h) = &d.hint
    {
        y += pen.hint(y, h);
    }
    // The card's memory by pool.
    if d.level >= 3
        && let Some(p) = &d.pools
    {
        let side = Pair::new("pipelines", p.pipelines.clone(), Tint::Cyan);
        let rows: Vec<(String, String, [u8; 3])> = p.rows.iter().map(|r| (r.name.clone(), format_bytes(r.bytes), r.rgb)).collect();
        y += pen.pools(y, "VRAM by pool", &side, &p.parts, p.whole, p.budget, &rows);
    }
    if d.level >= 2 {
        y += pen.footer(y, &d.footer);
    }
    pen.close(y)
}

/// The loader card: the name and the percent in the header, the title and the count, the bar, and under it
/// the optional elapsed and remaining times.
fn layout_loader(l: &Loader) -> Sheet {
    let mut pen = Pen::card(WIDTH);
    let figures = [role::BIG_NUMBER.seg(l.pct.to_string()), role::BIG_UNIT.seg("%")];
    // The version is decided against the widest the figures get (100 %), so it does not come and go while counting.
    let widest = [role::BIG_NUMBER.seg("100"), role::BIG_UNIT.seg("%")];
    let base = pen.header(&figures, PERCENT_GAP, Some(&widest));
    let line = pen.progress_title(base, &l.title, &l.count);
    let bar = pen.progress_bar(line, l.fraction);
    let bottom = pen.progress_notes(bar, l.elapsed.as_ref(), l.remaining.as_ref());
    pen.finish(bottom)
}

/// The net card's content: the F3 card's look for the network readings (not wired to a caller yet: the net panel's
/// callers live on the headless-server branch).
#[derive(Debug, Clone, PartialEq)]
pub struct Net {
    /// The ping in ms, `None` before the first reading.
    pub ping: Option<f32>,
    /// The ping history in ms, oldest first (the bar chart).
    pub graph: Vec<f32>,
    /// The readings as label-value pairs (`rtt / rttd`, `loss`, `down / up`, `crowd`).
    pub rows: Vec<Pair>,
}

/// The net card: the name and version, the ping as the big figure, the ping history as bars, the readings under it.
pub fn layout_net(n: &Net) -> Sheet {
    let mut pen = Pen::card(WIDTH);
    let figures = match n.ping {
        Some(p) => vec![role::BIG_NUMBER.seg(format!("{p:.0}")), role::UNIT.seg("ms ping")],
        None => vec![role::BIG_EMPTY.seg("-")],
    };
    let widest = [role::BIG_NUMBER.seg("999"), role::UNIT.seg("ms ping")];
    pen.header(&figures, FIGURE_GAP, Some(&widest));
    let mut y = pen.divider();
    y += pen.bar_chart(y, &n.graph, PING_SPIKE_MS);
    y += pen.flow(super::kit::tokens::PAD, WIDTH - super::kit::tokens::PAD, y, &n.rows);
    pen.close(y)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::kit::tokens::*;
    use crate::overlay::text;

    fn pair(l: &str, v: &str) -> Pair {
        Pair::new(l, v, Tint::Text)
    }

    #[test]
    fn a_long_line_moves_whole_pairs_to_the_next_line_and_never_splits_one() {
        let pairs = vec![
            pair("", "GPU-bound"),
            pair("low", "90%"),
            pair("high", "98%"),
            pair("busy", "41.2 / 43.0 ms"),
            pair("idle", "1.7 ms"),
        ];
        let mut pen = Pen::bare();
        let h = pen.flow(60.0, WIDTH - PAD, 0.0, &pairs);
        assert!(h >= 2.0 * LINE_H, "five pairs do not fit one line: {h}");
        assert!(pen.overflow.is_empty());
        // The texts of one pair share a baseline and a group.
        let mut by_group: std::collections::BTreeMap<u32, Vec<f32>> = Default::default();
        for p in &pen.prims {
            if let Prim::Text { y, group, x, size, weight, s, .. } = p {
                by_group.entry(*group).or_default().push(*y);
                assert!(x + text::measure(s, *size, *weight) <= WIDTH - PAD + 0.01, "{s} runs out");
            }
        }
        for (g, ys) in by_group {
            assert!(ys.windows(2).all(|w| w[0] == w[1]), "pair {g} is split over lines");
        }
    }

    #[test]
    fn a_pair_wider_than_the_line_is_set_smaller_not_split() {
        let wide = pair("commit", "40.9 / 43.8 GB and a very long tail of words that is wide");
        let mut pen = Pen::bare();
        pen.flow(60.0, 200.0, 0.0, std::slice::from_ref(&wide));
        let sizes: Vec<f32> = pen.prims.iter().filter_map(|p| if let Prim::Text { size, .. } = p { Some(*size) } else { None }).collect();
        assert!(sizes.iter().all(|s| *s == 9.0), "{sizes:?}");
        assert_eq!(pen.overflow.len(), 1, "still too wide at the smallest size: reported, not cut");
    }

    #[test]
    fn the_empty_card_is_laid_out_and_drawn() {
        let sheet = layout(&Data { level: 1, ..Default::default() });
        assert!(sheet.height > 100.0 && sheet.overflow.is_empty());
        let (w, h, px) = raster(&sheet, 1.0, 0.8);
        assert_eq!(px.len(), (w * h) as usize);
        // The body is 80% solid in the middle and clear outside the rounded corner.
        assert_eq!(px[(h / 2 * w + 3) as usize][3], (0.8f32 * 255.0).round() as u8);
        assert_eq!(px[0][3], 0);
    }

    #[test]
    fn the_font_draws_text_into_the_card() {
        let sheet = layout(&Data { level: 1, fps: Some(23.0), ms: 43.0, ..Default::default() });
        let (_, _, px) = raster(&sheet, 1.0, 1.0);
        assert!(px.iter().filter(|p| p[0] > 200 && p[1] > 200).count() > 80, "the figures are drawn");
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    use crate::overlay::kit::tokens::*;

    fn near(a: [u8; 3], b: [u8; 3], by: i32) -> bool {
        (0..3).all(|n| (i32::from(a[n]) - i32::from(b[n])).abs() <= by)
    }

    fn data(level: u32) -> Data {
        Data { level, fps: Some(60.0), ms: 16.7, ..Default::default() }
    }

    #[test]
    fn the_fps_ms_card_is_small_and_has_no_graph_gauges_or_lines() {
        let s0 = layout(&data(0));
        let s1 = layout(&data(1));
        // The version after the name widens the card (a release candidate's "-rc1" by about 13 px): narrower than the full card, not by a fixed margin.
        assert!(s0.width < WIDTH && s0.height < 60.0, "{} x {}", s0.width, s0.height);
        assert!(s0.height < s1.height / 2.0);
        let texts: Vec<&str> = s0.prims.iter().filter_map(|p| if let Prim::Text { s, .. } = p { Some(s.as_str()) } else { None }).collect();
        assert_eq!(texts, [version_text(), "60", "fps", "16.7", "ms"]);
        assert!(s0.prims.iter().any(|p| matches!(p, Prim::Mark { .. })), "the name is in it");
        assert!(s0.overflow.is_empty());
        // The name on the left of the figures, fps big and ms smaller.
        let sizes: Vec<f32> = s0.prims.iter().filter_map(|p| if let Prim::Text { size, .. } = p { Some(*size) } else { None }).skip(1).collect();
        assert!(sizes[0] > sizes[2] && sizes[2] > sizes[1]);
    }

    /// The border's own pixels: the nearest to the top left corner are pink, the nearest to the bottom right cyan,
    /// at every level (heights differ), and they sit at the card's real corners.
    #[test]
    fn the_border_runs_from_pink_at_the_top_left_to_cyan_at_the_bottom_right_at_every_level() {
        for level in 0..=3 {
            let sheet = layout(&data(level));
            let ui = 2.0;
            let (w, h, px) = raster(&sheet, ui, 0.8);
            assert_eq!((w as f32 / ui).ceil(), sheet.width.ceil(), "level {level}");
            assert_eq!((h as f32 / ui).ceil(), sheet.height.ceil(), "level {level}");
            // The ring's pixels: opaque ones in the outer 2 pixels.
            let edge = |x: u32, y: u32| x < 3 || y < 3 || x + 3 >= w || y + 3 >= h;
            let mut first = None;
            let mut last = None;
            for y in 0..h {
                for x in 0..w {
                    let p = px[(y * w + x) as usize];
                    if edge(x, y) && p[3] == 255 {
                        if first.is_none() {
                            first = Some(p);
                        }
                        last = Some(p);
                    }
                }
            }
            let (first, last) = (first.expect("a border pixel"), last.expect("a border pixel"));
            let (f, l) = ([first[0], first[1], first[2]], [last[0], last[1], last[2]]);
            assert!(near(f, EDGE_FROM, 40), "level {level}: top left {f:?} is not pink");
            assert!(near(l, EDGE_TO, 40), "level {level}: bottom right {l:?} is not cyan");
            // Every corner of the card has its edge: the middle of each side is covered.
            let at = |x: u32, y: u32| px[(y * w + x) as usize][3];
            assert!(at(w / 2, 0) > 200 && at(w / 2, h - 1) > 200 && at(0, h / 2) > 200 && at(w - 1, h / 2) > 200, "level {level}: a side is open");
            // The corner is rounded: its very pixel is clear.
            assert_eq!(at(0, 0), 0);
            assert_eq!(at(w - 1, h - 1), 0);
        }
    }

    #[test]
    fn the_border_changes_smoothly_along_the_diagonal() {
        let sheet = layout(&data(2));
        let (w, h, px) = raster(&sheet, 1.0, 1.0);
        // Along the top edge, from the corner to the right: the blue share never falls and steps are small.
        let row = 0;
        let mut prev = None;
        for x in 14..(w - 14) {
            let p = px[(row * w + x) as usize];
            if p[3] < 250 {
                continue;
            }
            if let Some(q) = prev {
                assert!(i32::from(p[2]) - i32::from(q) >= -1 && (i32::from(p[2]) - i32::from(q)).abs() <= 3, "x {x}");
            }
            prev = Some(p[2]);
        }
        assert!(prev.is_some() && h > 100);
    }

    #[test]
    fn the_body_is_the_plum_and_follows_the_see_through() {
        let sheet = layout(&data(1));
        let (w, h, px) = raster(&sheet, 1.0, 0.5);
        let mid = px[(h / 2 * w + 8) as usize];
        assert_eq!([mid[0], mid[1], mid[2]], PLUM);
        assert_eq!(mid[3], 128);
    }
}

#[cfg(test)]
mod version_tests {
    use super::*;
    use crate::overlay::kit::tokens::*;
    use crate::overlay::kit::{mark_width, version_size};
    use crate::overlay::text::{self, Weight};

    fn texts(s: &Sheet) -> Vec<(f32, f32, f32, [u8; 3], &str)> {
        s.prims.iter().filter_map(|p| if let Prim::Text { x, y, size, rgb, s, .. } = p { Some((*x, *y, *size, *rgb, s.as_str())) } else { None }).collect()
    }

    fn loader(pct: u32) -> Data {
        let l = Loader { title: "Compiling pipelines".into(), count: "94,623 / 94,623".into(), pct, fraction: pct as f32 / 100.0, elapsed: None, remaining: None };
        Data { loader: Some(l), ..Default::default() }
    }

    /// Every card has the version once, small grey, on the name's baseline, after the name and clear of the figures.
    fn check(sheet: &Sheet, what: &str) {
        assert!(sheet.overflow.is_empty(), "{what}");
        let t = texts(sheet);
        let ver: Vec<_> = t.iter().filter(|x| x.4 == version_text()).collect();
        assert_eq!(ver.len(), 1, "{what}: the version once");
        let (x, y, size, rgb, _) = *ver[0];
        assert_eq!(rgb, MUTED, "{what}: grey");
        assert!(VERSION_SIZES.contains(&size), "{what}");
        let Some(Prim::Mark { x: mx, y: my, size: ms, .. }) = sheet.prims.iter().find(|p| matches!(p, Prim::Mark { .. })) else { panic!("{what}: no name") };
        assert_eq!(y, *my, "{what}: the name's baseline");
        assert!(x >= mx + mark_width(*ms) + 1.0, "{what}: after the name");
        let right = x + text::measure(version_text(), size, Weight::Regular);
        // The figures: the large texts (rate or percent) and what follows them on the header's baseline.
        for f in t.iter().filter(|f| f.1 == y && f.4 != version_text()) {
            assert!(right + 4.0 <= f.0, "{what}: version ends {right}, '{}' starts {}", f.4, f.0);
        }
    }

    #[test]
    fn the_version_is_the_workspace_version_the_launcher_shows() {
        assert_eq!(version_text(), vg_core::APP_VERSION);
        // Digits and dots, then at most a release candidate's "-rcN".
        let number = version_text().split('-').next().unwrap();
        assert!(number.chars().all(|c| c.is_ascii_digit() || c == '.') && number.matches('.').count() >= 2, "{}", version_text());
        // Not the shader-cache crate's own version.
        assert_ne!(version_text(), "0.1.0");
    }

    #[test]
    fn both_cards_show_it_beside_the_name_in_small_grey() {
        for level in 0..=3 {
            let d = Data { level, fps: Some(60.0), ms: 16.7, ..Default::default() };
            check(&layout(&d), &format!("level {level}"));
            // The widest figures: three digits of rate, generated rate, a long time.
            let d = Data { level, fps: Some(999.0), generated: Some(999.0), ms: 999.9, ..Default::default() };
            check(&layout(&d), &format!("level {level}, widest"));
            let d = Data { level, fps: None, ..Default::default() };
            check(&layout(&d), &format!("level {level}, no rate"));
        }
        for pct in [0, 7, 75, 100] {
            check(&layout(&loader(pct)), &format!("loader {pct}"));
        }
        // The same text on both.
        let a = layout(&Data { level: 1, fps: Some(60.0), ms: 16.7, ..Default::default() });
        let b = layout(&loader(50));
        let v = |s: &Sheet| texts(s).iter().find(|x| x.4 == version_text()).map(|x| x.4.to_owned());
        assert_eq!(v(&a), v(&b));
    }

    #[test]
    fn the_name_and_version_card_widths_and_scale() {
        // The small card grows to hold the version: the name, the version, a gap and the figures all fit.
        let s = layout(&Data { level: 0, fps: Some(999.0), generated: Some(999.0), ms: 999.9, ..Default::default() });
        check(&s, "compact");
        // The overlay scales the layout; the text's width scales with it (at the smallest and the largest scale),
        // so what clears at 1.0 clears at every scale.
        for ui in [0.5f32, 0.75, 1.0, 1.6, 2.0, 3.0] {
            for size in VERSION_SIZES {
                let at_ui = text::measure(version_text(), size * ui, Weight::Regular) / ui;
                let base = text::measure(version_text(), size, Weight::Regular);
                assert!((at_ui - base).abs() <= base * 0.12 + 1.0, "ui {ui} size {size}: {at_ui} vs {base}");
            }
        }
        // Drawn at the largest scale, the card still holds everything inside its edge.
        let (w, h, px) = raster(&s, 3.0, 1.0);
        assert_eq!((w, h), ((s.width * 3.0).ceil() as u32, (s.height * 3.0).ceil() as u32));
        assert!(px.iter().any(|p| p[3] > 0));
    }

    #[test]
    fn the_version_is_made_smaller_then_dropped_never_overlapped() {
        let wide = |s: f32| s * 3.0; // synthetic: three pixels of width per point of size
        // Room for the largest size.
        assert_eq!(version_size(wide, 100.0, 200.0), Some(VERSION_SIZES[0]));
        // Just short for the largest: the next one.
        let need0 = 100.0 + wide(VERSION_SIZES[0]) + VERSION_CLEAR;
        assert_eq!(version_size(wide, 100.0, need0 - 0.5), Some(VERSION_SIZES[1]));
        // Just short for the second: the smallest. Exactly enough counts.
        let need1 = 100.0 + wide(VERSION_SIZES[1]) + VERSION_CLEAR;
        assert_eq!(version_size(wide, 100.0, need1 - 0.5), Some(VERSION_SIZES[2]));
        let need2 = 100.0 + wide(VERSION_SIZES[2]) + VERSION_CLEAR;
        assert_eq!(version_size(wide, 100.0, need2), Some(VERSION_SIZES[2]));
        // Not enough for the smallest: dropped.
        assert_eq!(version_size(wide, 100.0, need2 - 0.5), None);
        assert_eq!(version_size(wide, 100.0, 90.0), None);
        // Whatever is chosen leaves the clearance.
        for figures_left in (100..260).step_by(3) {
            let f = figures_left as f32;
            if let Some(s) = version_size(wide, 100.0, f) {
                assert!(100.0 + wide(s) + VERSION_CLEAR <= f);
            }
        }
    }

    #[test]
    fn a_card_too_narrow_for_the_version_drops_it() {
        let mut pen = Pen::bare();
        pen.version(40.0, 37.0, 60.0);
        assert!(pen.prims.is_empty(), "no room: nothing drawn, so nothing overlaps");
        pen.version(40.0, 37.0, 300.0);
        assert_eq!(pen.prims.len(), 1);
    }

    /// Pictures of both cards at several scales: `VIGILANTE_PREVIEW_DIR=<dir> cargo test -p vg-gpu version_preview -- --ignored`.
    #[test]
    #[ignore = "writes preview files"]
    fn version_preview() {
        let Ok(dir) = std::env::var("VIGILANTE_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let cards: Vec<(&str, Data)> = vec![
            ("f3-level0", Data { level: 0, fps: Some(32.0), ms: 31.5, ..Default::default() }),
            ("f3-level1", Data { level: 1, fps: Some(60.0), ms: 16.7, ..Default::default() }),
            ("f3-level1-widest", Data { level: 1, fps: Some(999.0), generated: Some(999.0), ms: 999.9, ..Default::default() }),
            ("loader-75", loader(75)),
            ("loader-100", loader(100)),
        ];
        for ui in [0.75f32, 1.6, 3.0] {
            for (name, d) in &cards {
                let sheet = layout(d);
                let (w, h, px) = raster(&sheet, ui, 0.9);
                let (bw, bh) = (w + 40, h + 40);
                let mut out = vec![0u8; (bw * bh * 3) as usize];
                for y in 0..bh {
                    for x in 0..bw {
                        let at = ((y * bw + x) * 3) as usize;
                        out[at..at + 3].copy_from_slice(&[30, 31, 38]);
                    }
                }
                for y in 0..h {
                    for x in 0..w {
                        let s = px[(y * w + x) as usize];
                        let at = (((y + 20) * bw + x + 20) * 3) as usize;
                        let a = f32::from(s[3]) / 255.0;
                        for n in 0..3 {
                            out[at + n] = (f32::from(s[n]) * a + f32::from(out[at + n]) * (1.0 - a)).round() as u8;
                        }
                    }
                }
                std::fs::write(format!("{dir}/{name}-x{ui}.png"), crate::overlay::card::tests::png(bw, bh, &out)).unwrap();
            }
        }
    }
}
