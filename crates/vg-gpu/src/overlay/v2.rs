//! The performance panel's second look (style `v2`, the default; `classic` is the bitmap panel of 3.0.1): a
//! rounded, antialiased card in the launcher's colours, set in Inter ([`super::text`]).
//!
//! The content is a model ([`Data`]), laid out into drawing primitives ([`layout`] gives a [`Sheet`]: rounded
//! rectangles and texts, in pixels of a 96 DPI screen) and drawn on the processor ([`raster`]) into RGBA that
//! the overlay blends over the frame (`overlay.rs` `blend`). Layout is pure: no clock, no GPU, so that it is
//! tested with fixed numbers and its pictures are written to files for a look (`card.rs` `preview`).
//!
//! Rules of the layout: a label and its value are one run ([`Pair`]) and never come apart; a line that is too
//! long goes to the next line by whole pairs, and a pair that does not fit even alone is set in a smaller size,
//! never split. Everything is one line high.

use super::text::{self, Weight};

/// The card's width and the space around what is in it, in pixels at 96 DPI.
pub const WIDTH: f32 = 340.0;
pub const PAD: f32 = 14.0;
const TOP: f32 = 12.0;
const RADIUS: f32 = 12.0;
/// Samples of the frame graph: a bar five pixels wide and a gap of one and a half.
pub const GRAPH_SAMPLES: usize = 48;
const GRAPH_H: f32 = 50.0;
const CELL_H: f32 = 28.0;
const CELL_GAP: f32 = 6.0;
const LINE_H: f32 = 15.0;
/// The sizes a line of pairs is tried in, largest first.
const PAIR_SIZES: [f32; 3] = [10.5, 9.75, 9.0];
const PAIR_GAP: f32 = 11.0;

// The launcher's colours (`overlay.rs` and `launcher/theme.rs`).
const PLUM: [u8; 3] = [23, 18, 42];
/// The card's border: a 1.5 px line from pink at the top left to cyan at the bottom right, at 45 degrees.
const EDGE_FROM: [u8; 3] = [255, 61, 139];
const EDGE_TO: [u8; 3] = [77, 232, 255];
const EDGE_W: f32 = 1.5;
/// The name's size, as the original badge set it (`wordmark.rs`): its face and its colour, larger.
const MARK_NAME: &str = "VIgilante";
const MARK_FACE: &str = "Bahnschrift SemiBold Condensed";
const MARK_RGB: [u8; 3] = [232, 226, 244];
const MARK_SIZE: f32 = 31.0;
/// The gap between the name and the figures of the frames-per-second-only card.
const COMPACT_GAP: f32 = 16.0;
/// The build version beside the name: small grey like the units, set on the name's baseline.
const VERSION_SIZES: [f32; 3] = [10.5, 9.75, 9.0];
/// The gap between the name and the version, and the least room kept between the version and the figures.
const VERSION_GAP: f32 = 5.0;
const VERSION_CLEAR: f32 = 10.0;

/// The version text both cards show: the workspace version the launcher badge shows.
pub fn version_text() -> &'static str {
    vg_core::APP_VERSION
}

/// The size the version is set in when its left is at `left` and the figures start at `figures_left`: the first of
/// [`VERSION_SIZES`] that leaves [`VERSION_CLEAR`] before the figures, `None` (the version is dropped, never
/// overlapped) when even the smallest does not. `width` measures the version at a size.
pub(crate) fn version_size(width: impl Fn(f32) -> f32, left: f32, figures_left: f32) -> Option<f32> {
    VERSION_SIZES.into_iter().find(|&s| left + width(s) + VERSION_CLEAR <= figures_left)
}
const CELL: [u8; 3] = [44, 33, 70];
const TRACK: [u8; 3] = [54, 42, 82];
const CYAN: [u8; 3] = [92, 235, 255];
const PINK: [u8; 3] = [255, 79, 163];
const AMBER: [u8; 3] = [255, 184, 92];
const RED: [u8; 3] = [255, 84, 104];
const GREEN: [u8; 3] = [92, 255, 184];
const VIOLET: [u8; 3] = [168, 124, 255];
const MUTED: [u8; 3] = [146, 136, 172];
const TEXT: [u8; 3] = [226, 220, 242];
const HEADING: [u8; 3] = [244, 240, 252];

/// The colour of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Text,
    Muted,
    Cyan,
    Pink,
    Amber,
    Red,
    Green,
    Violet,
}

pub fn rgb(t: Tint) -> [u8; 3] {
    match t {
        Tint::Text => TEXT,
        Tint::Muted => MUTED,
        Tint::Cyan => CYAN,
        Tint::Pink => PINK,
        Tint::Amber => AMBER,
        Tint::Red => RED,
        Tint::Green => GREEN,
        Tint::Violet => VIOLET,
    }
}

/// A label and its value: drawn as one run on one line, never split. An empty label is a value alone.
#[derive(Debug, Clone, PartialEq)]
pub struct Pair {
    pub label: String,
    pub value: String,
    pub tint: Tint,
}

impl Pair {
    pub fn new(label: impl Into<String>, value: impl Into<String>, tint: Tint) -> Pair {
        Pair { label: label.into(), value: value.into(), tint }
    }
}

/// A gauge: its label, a bar with the average's fill (and a lighter band, and a tick), the percent at its end.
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
    /// Frame times, oldest first (the last [`GRAPH_SAMPLES`] are drawn), and the time over which a frame is a spike.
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

/// A thing to draw, in pixels of a 96 DPI screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// A rounded rectangle; `ring` draws only its outline of that width; `clip` is a rounded rectangle it is cut to.
    /// With `grad` the colour runs from the first to the second along the rectangle's 45 degree diagonal.
    Round { x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [u8; 3], alpha: f32, ring: f32, clip: Option<[f32; 5]>, panel: bool, grad: Option<[[u8; 3]; 2]> },
    /// The VIgilante name in the badge's face, its left at `x`, its baseline at `y`, `size` pixels high.
    Mark { x: f32, y: f32, size: f32, rgb: [u8; 3] },
    /// Text with its baseline at `y`; the texts of one pair share `group`.
    Text { x: f32, y: f32, size: f32, weight: Weight, rgb: [u8; 3], s: String, group: u32 },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    pub prims: Vec<Prim>,
    /// Texts that did not fit their line even at the smallest size (a test fails on any).
    pub overflow: Vec<String>,
}

struct Pen {
    prims: Vec<Prim>,
    overflow: Vec<String>,
    group: u32,
}

impl Pen {
    fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        self.prims.push(Prim::Round { x, y, w, h, r, rgb, alpha, ring: 0.0, clip: None, panel: false, grad: None });
    }

    fn clipped(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3], alpha: f32, clip: [f32; 5]) {
        self.prims.push(Prim::Round { x, y, w, h, r: 0.0, rgb, alpha, ring: 0.0, clip: Some(clip), panel: false, grad: None });
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f32, y: f32, size: f32, weight: Weight, rgb: [u8; 3], s: &str, group: u32) {
        self.prims.push(Prim::Text { x, y, size, weight, rgb, s: s.to_owned(), group });
    }

    fn next_group(&mut self) -> u32 {
        self.group += 1;
        self.group
    }

    /// A run of texts ending at `right`, on one baseline: (text, size, weight, colour), `gap` apart.
    fn run_right(&mut self, right: f32, base: f32, gap: f32, segs: &[(String, f32, Weight, [u8; 3])]) {
        let total: f32 = segs.iter().map(|s| text::measure(&s.0, s.1, s.2)).sum::<f32>() + gap * segs.len().saturating_sub(1) as f32;
        let mut x = right - total;
        let group = self.next_group();
        for (s, size, weight, rgb) in segs {
            self.text(x, base, *size, *weight, *rgb, s, group);
            x += text::measure(s, *size, *weight) + gap;
        }
    }

    /// A pair at `x`: its label and its value on the baseline; returns the width.
    fn pair(&mut self, x: f32, base: f32, size: f32, p: &Pair) -> f32 {
        let group = self.next_group();
        let mut at = x;
        if !p.label.is_empty() {
            self.text(at, base, size, Weight::Regular, MUTED, &p.label, group);
            at += text::measure(&p.label, size, Weight::Regular) + size * 0.32;
        }
        self.text(at, base, size, Weight::Medium, rgb(p.tint), &p.value, group);
        at + text::measure(&p.value, size, Weight::Medium) - x
    }

    /// Lines of whole pairs flowing from `x` to `right` starting at `top`; returns the height they take.
    fn flow(&mut self, x: f32, right: f32, top: f32, pairs: &[Pair]) -> f32 {
        let avail = right - x;
        let width = |p: &Pair, size: f32| {
            let l = if p.label.is_empty() { 0.0 } else { text::measure(&p.label, size, Weight::Regular) + size * 0.32 };
            l + text::measure(&p.value, size, Weight::Medium)
        };
        // The largest size at which every pair fits a line alone.
        let size = PAIR_SIZES
            .into_iter()
            .find(|&s| pairs.iter().all(|p| width(p, s) <= avail))
            .unwrap_or(PAIR_SIZES[2]);
        let mut line = 0usize;
        let mut at = 0.0f32;
        for p in pairs {
            let w = width(p, size);
            if w > avail {
                self.overflow.push(format!("{} {}", p.label, p.value));
            }
            if at > 0.0 && at + w > avail {
                line += 1;
                at = 0.0;
            }
            let base = top + line as f32 * LINE_H + 11.0;
            self.pair(x + at, base, size, p);
            at += w + PAIR_GAP;
        }
        (line + 1) as f32 * LINE_H
    }
}

/// A frame time as the figure at the left of "ms": a decimal under 100 ms.
pub fn ms_text(ms: f32) -> String {
    if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") }
}

/// The frame rate figure of a frame time.
pub fn fps_text(ms: f32) -> String {
    format!("{:.0}", 1000.0 / ms.max(0.001))
}

/// The gauge's percent in its colour.
fn pct_text(p: Option<f32>) -> String {
    p.map_or("-".to_owned(), |p| format!("{p:.0}%"))
}

/// Lays `d` out.
pub fn layout(d: &Data) -> Sheet {
    if let Some(l) = &d.loader {
        return layout_loader(l);
    }
    let mut pen = Pen { prims: Vec::new(), overflow: Vec::new(), group: 0 };
    // The frame rate and time alone (level 0) is a small card: the name, a gap and the figures.
    let mut segs: Vec<(String, f32, Weight, [u8; 3])> = Vec::new();
    match d.fps {
        Some(f) => {
            segs.push((format!("{f:.0}"), 24.0, Weight::Medium, HEADING));
            if let Some(g) = d.generated {
                segs.push((format!("({g:.0})"), 12.0, Weight::Medium, GREEN));
            }
            segs.push(("fps".into(), 10.5, Weight::Regular, MUTED));
            segs.push((ms_text(d.ms), 15.0, Weight::Medium, TEXT));
            segs.push(("ms".into(), 10.5, Weight::Regular, MUTED));
        }
        None => segs.push(("-".into(), 24.0, Weight::Medium, MUTED)),
    }
    let figures: f32 = segs.iter().map(|s| text::measure(&s.0, s.1, s.2)).sum::<f32>() + 3.5 * segs.len().saturating_sub(1) as f32;
    let version_w = VERSION_GAP + text::measure(version_text(), VERSION_SIZES[0], Weight::Regular);
    let width = if d.level == 0 { (PAD + mark_width(MARK_SIZE) + version_w + COMPACT_GAP + figures + PAD).ceil() } else { WIDTH };
    let right = width - PAD;
    let content = width - 2.0 * PAD;
    // The panel's body is added last in the list but drawn first: it is the first primitive.
    pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: width, h: 0.0, r: RADIUS, rgb: PLUM, alpha: 1.0, ring: 0.0, clip: None, panel: true, grad: None });
    // The border: on top of the body's edge, pink at the top left to cyan at the bottom right.
    pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: width, h: 0.0, r: RADIUS, rgb: EDGE_FROM, alpha: 1.0, ring: EDGE_W, clip: None, panel: false, grad: Some([EDGE_FROM, EDGE_TO]) });

    // The header: the name at the left, the frame rate large and the frame time at the right.
    let base = TOP + 25.0;
    pen.prims.push(Prim::Mark { x: PAD, y: base, size: MARK_SIZE, rgb: MARK_RGB });
    pen.version(PAD + mark_width(MARK_SIZE), base, right - figures);
    // The figures of a pair of units are close; a gap between the rate and the time.
    pen.run_right(right, base, 3.5, &segs);
    if d.level == 0 {
        return finish(pen, width, base + 13.0);
    }
    let mut y = TOP + 36.0;
    pen.round(PAD, y, content, 2.0, 1.0, CYAN, 0.9);
    y += 10.0;

    for group in &d.scaling {
        y += pen.flow(PAD, right, y, group);
    }
    if !d.scaling.is_empty() {
        y += 4.0;
    }

    // The graph: a bar for each of the last frames, the top the longest (at least 33.3 ms).
    let pitch = content / GRAPH_SAMPLES as f32;
    let bar = pitch - 1.5;
    let top_ms = d.graph.iter().rev().take(GRAPH_SAMPLES).copied().fold(1000.0 / 30.0, f32::max);
    pen.round(PAD, y + GRAPH_H, content, 1.0, 0.5, TRACK, 1.0);
    let shown: Vec<f32> = d.graph.iter().rev().take(GRAPH_SAMPLES).copied().collect();
    for (i, &ms) in shown.iter().enumerate() {
        // The newest at the right edge.
        let x = right - (i as f32 + 1.0) * pitch + 1.5;
        let h = (ms / top_ms * (GRAPH_H - 2.0)).clamp(1.5, GRAPH_H - 2.0);
        let colour = if ms > d.spike_ms { PINK } else { CYAN };
        pen.round(x, y + GRAPH_H - h, bar, h, (bar / 2.5).min(1.4), colour, 0.95);
    }
    y += GRAPH_H + 10.0;

    // Four cells: average, the lows, the longest frame.
    let names = ["Avg", "1% low", "0.1% low", "Longest"];
    let cw = (content - CELL_GAP) / 2.0;
    for (i, name) in names.iter().enumerate() {
        let (cx, cy) = (PAD + (i % 2) as f32 * (cw + CELL_GAP), y + (i / 2) as f32 * (CELL_H + CELL_GAP));
        pen.round(cx, cy, cw, CELL_H, 7.0, CELL, 0.75);
        let base = cy + 18.5;
        let group = pen.next_group();
        pen.text(cx + 9.0, base, 11.0, Weight::Regular, MUTED, name, group);
        let label_w = text::measure(name, 11.0, Weight::Regular);
        let segs = |size: f32, small: f32| -> Vec<(String, f32, Weight, [u8; 3])> {
            match d.cells[i] {
                Some(ms) => vec![
                    (fps_text(ms), size, Weight::Medium, TEXT),
                    ("fps".into(), small, Weight::Regular, MUTED),
                    (ms_text(ms), size, Weight::Medium, TEXT),
                    ("ms".into(), small, Weight::Regular, MUTED),
                ],
                None => vec![("-".into(), size, Weight::Medium, MUTED)],
            }
        };
        let room = cw - 18.0 - label_w - 8.0;
        let width_of = |s: &[(String, f32, Weight, [u8; 3])]| -> f32 {
            s.iter().map(|t| text::measure(&t.0, t.1, t.2)).sum::<f32>() + 3.0 * s.len().saturating_sub(1) as f32
        };
        let chosen = [(12.5, 9.5), (11.5, 9.0), (10.5, 8.5)]
            .into_iter()
            .map(|(a, b)| segs(a, b))
            .find(|s| width_of(s) <= room);
        let chosen = chosen.unwrap_or_else(|| {
            pen.overflow.push(format!("cell {name}"));
            segs(10.5, 8.5)
        });
        pen.run_right(cx + cw - 9.0, base, 3.0, &chosen);
    }
    y += 2.0 * CELL_H + CELL_GAP + 12.0;

    // Gauges.
    let bar_x = PAD + 46.0;
    let bar_right = right - 46.0;
    for g in &d.gauges {
        let base = y + 14.5;
        let group = pen.next_group();
        pen.text(PAD, base, 11.5, Weight::Medium, MUTED, &g.label, group);
        let (by, bh) = (y + 6.0, 8.0);
        let bw = bar_right - bar_x;
        pen.round(bar_x, by, bw, bh, bh / 2.0, TRACK, 1.0);
        let clip = [bar_x, by, bw, bh, bh / 2.0];
        let part = |a: f32, b: f32| (bar_x + bw * a.clamp(0.0, 1.0), (b - a).clamp(0.0, 1.0) * bw);
        let colour = rgb(g.fill);
        if let Some((lo, hi)) = g.band {
            let (bx, w) = part(lo / 100.0, hi / 100.0);
            pen.clipped(bx, by, w.max(1.0), bh, colour, 0.40, clip);
        }
        if let Some(p) = g.pct {
            let (_, w) = part(0.0, p / 100.0);
            pen.clipped(bar_x, by, w.max(if p > 0.0 { 2.0 } else { 0.0 }), bh, colour, 1.0, clip);
        }
        if let Some(t) = g.tick {
            let (tx, _) = part(t / 100.0, 0.0);
            pen.round(tx - 0.75, by - 2.5, 1.5, bh + 5.0, 0.7, HEADING, 0.9);
        }
        let group = pen.next_group();
        let pct = pct_text(g.pct);
        let pct_rgb = if g.pct.is_some() { colour } else { MUTED };
        let w = text::measure(&pct, 12.5, Weight::Medium);
        pen.text(right - w, base, 12.5, Weight::Medium, pct_rgb, &pct, group);
        y += 24.0;
        let groups: Vec<&Vec<Pair>> = match d.level {
            0 | 1 => Vec::new(),
            2 => g.medium.iter().collect(),
            _ => g.medium.iter().chain(g.full.iter()).collect(),
        };
        for lines in groups {
            y += pen.flow(bar_x, right, y, lines);
        }
        y += 7.0;
    }
    if d.level >= 2
        && let Some(h) = &d.hint
    {
        let group = pen.next_group();
        pen.text(PAD, y + 10.0, 10.0, Weight::Regular, MUTED, h, group);
        y += 18.0;
    }

    // The card's memory by pool.
    if d.level >= 3
        && let Some(p) = &d.pools
    {
        y += 2.0;
        let group = pen.next_group();
        pen.text(PAD, y + 11.0, 10.0, Weight::Medium, MUTED, "VRAM by pool", group);
        pen.pair_right(right, y + 11.0, 10.5, &Pair::new("pipelines", p.pipelines.clone(), Tint::Cyan));
        y += 20.0;
        let whole = p.whole.max(1) as f64;
        let clip = [PAD, y, content, 10.0, 5.0];
        pen.round(PAD, y, content, 10.0, 5.0, TRACK, 1.0);
        let mut at = 0.0f64;
        for &(bytes, c) in &p.parts {
            let w = (bytes as f64 / whole) as f32 * content;
            if w > 0.0 {
                pen.clipped(PAD + at as f32, y, w, 10.0, c, 1.0, clip);
            }
            at += f64::from(w);
        }
        if p.budget > 0 {
            let x = PAD + (p.budget as f64 / whole) as f32 * content;
            pen.round(x - 0.75, y - 2.0, 1.5, 14.0, 0.7, HEADING, 0.9);
        }
        y += 18.0;
        for r in &p.rows {
            let base = y + 11.5;
            // The swatch's column is fixed: 8 pixels at the card's padding.
            pen.round(PAD, y + 3.5, 8.0, 8.0, 2.5, r.rgb, 1.0);
            let group = pen.next_group();
            pen.text(PAD + 16.0, base, 11.0, Weight::Regular, TEXT, &r.name, group);
            let v = format_bytes(r.bytes);
            let w = text::measure(&v, 11.0, Weight::Medium);
            let name_end = PAD + 16.0 + text::measure(&r.name, 11.0, Weight::Regular);
            if name_end + 8.0 > right - w {
                pen.overflow.push(format!("{} {}", r.name, v));
            }
            pen.text(right - w, base, 11.0, Weight::Medium, TEXT, &v, group);
            y += 17.0;
        }
        y += 3.0;
    }

    if d.level >= 2 {
        for lines in &d.footer {
            y += pen.flow(PAD, right, y, lines);
        }
    }
    finish(pen, width, y + 10.0)
}

/// The loader card: the name and the percent in the header, the title and the count, the bar, and under it
/// the optional elapsed and remaining times. The bar's gradient is fixed to the whole track (the fill
/// reveals it), so a colour never moves while it fills.
fn layout_loader(l: &Loader) -> Sheet {
    let mut pen = Pen { prims: Vec::new(), overflow: Vec::new(), group: 0 };
    let right = WIDTH - PAD;
    let content = WIDTH - 2.0 * PAD;
    pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: WIDTH, h: 0.0, r: RADIUS, rgb: PLUM, alpha: 1.0, ring: 0.0, clip: None, panel: true, grad: None });
    pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: WIDTH, h: 0.0, r: RADIUS, rgb: EDGE_FROM, alpha: 1.0, ring: EDGE_W, clip: None, panel: false, grad: Some([EDGE_FROM, EDGE_TO]) });
    let base = TOP + 25.0;
    pen.prims.push(Prim::Mark { x: PAD, y: base, size: MARK_SIZE, rgb: MARK_RGB });
    let segs = vec![
        (l.pct.to_string(), 24.0, Weight::Medium, HEADING),
        ("%".to_owned(), 12.0, Weight::Regular, MUTED),
    ];
    // The version is decided against the widest the figures get (100 %), so it does not come and go while counting.
    let widest = text::measure("100", 24.0, Weight::Medium) + 1.5 + text::measure("%", 12.0, Weight::Regular);
    pen.version(PAD + mark_width(MARK_SIZE), base, right - widest);
    pen.run_right(right, base, 1.5, &segs);
    // The title at the left and the count at the right of one line. The count is the widest it gets in a run when
    // its digits are tabular, so it does not move; the title is set smaller, never cut, if it would run into it.
    let line = base + 22.0;
    let sizes = [11.5f32, 10.5, 9.75, 9.0];
    let size = sizes
        .into_iter()
        .find(|&s| {
            text::measure(&l.title, s, Weight::Regular) + 12.0 + text::measure(&l.count, s, Weight::Medium) <= content
        })
        .unwrap_or(sizes[3]);
    let group = pen.next_group();
    pen.text(PAD, line, size, Weight::Regular, MUTED, &l.title, group);
    let group = pen.next_group();
    let cw = text::measure(&l.count, size, Weight::Medium);
    pen.text(right - cw, line, size, Weight::Medium, TEXT, &l.count, group);
    if text::measure(&l.title, size, Weight::Regular) + 12.0 + cw > content {
        pen.overflow.push(format!("{} {}", l.title, l.count));
    }
    // The bar: a track, and the gradient drawn over the whole track and cut to the fill's rounded rectangle.
    let (by, bh) = (line + 8.0, 8.0);
    pen.round(PAD, by, content, bh, bh / 2.0, TRACK, 1.0);
    let fill = (content * l.fraction.clamp(0.0, 1.0)).min(content);
    if fill > 0.0 {
        // At least the bar's height, or its rounded ends would not both show.
        let fill = fill.max(bh);
        pen.prims.push(Prim::Round {
            x: PAD,
            y: by,
            w: content,
            h: bh,
            r: bh / 2.0,
            rgb: EDGE_FROM,
            alpha: 1.0,
            ring: 0.0,
            clip: Some([PAD, by, fill, bh, bh / 2.0]),
            panel: false,
            grad: Some([EDGE_FROM, EDGE_TO]),
        });
    }
    let mut bottom = by + bh + 12.0;
    if l.elapsed.is_some() || l.remaining.is_some() {
        let nb = by + bh + 16.0;
        if let Some((label, value)) = &l.elapsed {
            pen.pair(PAD, nb, 10.0, &Pair::new(label.clone(), value.clone(), Tint::Text));
        }
        if let Some((label, value)) = &l.remaining {
            pen.pair_right(right, nb, 10.0, &Pair::new(label.clone(), value.clone(), Tint::Text));
        }
        bottom = nb + 11.0;
    }
    finish(pen, WIDTH, bottom)
}

/// The sheet with the body and the border given the card's height.
fn finish(mut pen: Pen, width: f32, height: f32) -> Sheet {
    let height = height.ceil();
    for prim in &mut pen.prims {
        if let Prim::Round { h, panel, ring, .. } = prim
            && *h == 0.0
            && (*panel || *ring > 0.0)
        {
            *h = height;
        }
    }
    Sheet { width, height, prims: pen.prims, overflow: pen.overflow }
}

/// The name's ink in the badge's face at `px` pixels: its width, its height, its mask, and the row of its baseline
/// (the foot of the capitals, which the g's tail does not reach), and the columns and rows the ink spans. `None`
/// where the face cannot be drawn.
struct Ink {
    w: u32,
    mask: Vec<u8>,
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
    base: u32,
}

fn mark_ink(px: u32) -> Option<Ink> {
    let (w, h, mask) = super::font::rasterize_line(MARK_NAME, MARK_FACE, px)?;
    let (wc, hc, caps) = super::font::rasterize_line("VI", MARK_FACE, px)?;
    let bounds = |m: &[u8], w: u32, h: u32| {
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        for y in 0..h {
            for x in 0..w {
                if m[(y * w + x) as usize] > 24 {
                    (x0, x1, y0, y1) = (x0.min(x), x1.max(x + 1), y0.min(y), y1.max(y + 1));
                }
            }
        }
        (x1 > x0).then_some((x0, x1, y0, y1))
    };
    let (x0, x1, y0, y1) = bounds(&mask, w, h)?;
    let (_, _, _, base) = bounds(&caps, wc, hc)?;
    Some(Ink { w, mask, x0, x1, y0, y1, base })
}

/// The name's width at `size`: measured once in the face (it is a straight scale), else Inter's.
fn mark_width(size: f32) -> f32 {
    static RATIO: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    match RATIO.get_or_init(|| mark_ink(96).map(|i| (i.x1 - i.x0) as f32 / 96.0)) {
        Some(r) => r * size,
        None => text::measure(MARK_NAME, size * 0.8, Weight::Medium),
    }
}

impl Pen {
    /// The version after the name (which ends at `name_right`), on the name's `base`, if it fits before
    /// `figures_left`.
    fn version(&mut self, name_right: f32, base: f32, figures_left: f32) {
        let left = name_right + VERSION_GAP;
        let v = version_text();
        if let Some(size) = version_size(|s| text::measure(v, s, Weight::Regular), left, figures_left) {
            let group = self.next_group();
            self.text(left, base, size, Weight::Regular, MUTED, v, group);
        }
    }

    /// A pair ending at `right`.
    fn pair_right(&mut self, right: f32, base: f32, size: f32, p: &Pair) {
        let w = (if p.label.is_empty() { 0.0 } else { text::measure(&p.label, size, Weight::Regular) + size * 0.32 })
            + text::measure(&p.value, size, Weight::Medium);
        self.pair(right - w, base, size, p);
    }
}

/// A size as the pool rows give it: GB with a decimal from 1 GB on, else MB.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.1} GB", bytes as f64 / f64::from(1u32 << 30)) } else { format!("{} MB", bytes >> 20) }
}

// ---------------------------------------------------------------------------------------------------------
// Drawing.
// ---------------------------------------------------------------------------------------------------------

/// Premultiplied pixels.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn blend(&mut self, x: i32, y: i32, rgb: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0.0 {
            return;
        }
        let p = &mut self.px[y as usize * self.w + x as usize];
        let keep = 1.0 - a;
        for n in 0..3 {
            p[n] = f32::from(rgb[n]) / 255.0 * a + p[n] * keep;
        }
        p[3] = a + p[3] * keep;
    }
}

/// The signed distance from `(px, py)` to the rounded rectangle (negative inside).
fn sdf(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0);
    let (qx, qy) = ((px - cx).abs() - (w / 2.0 - r), (py - cy).abs() - (h / 2.0 - r));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// The sheet drawn at `ui` pixels for one of its own: its size, and its pixels as straight RGBA. The panel's
/// body has `bg_alpha` (the share of it that covers the frame); the texts and the bars are solid.
pub fn raster(sheet: &Sheet, ui: f32, bg_alpha: f32) -> (u32, u32, Vec<[u8; 4]>) {
    let (w, h) = ((sheet.width * ui).ceil().max(1.0) as usize, (sheet.height * ui).ceil().max(1.0) as usize);
    let mut c = Canvas { w, h, px: vec![[0.0; 4]; w * h] };
    for prim in &sheet.prims {
        match prim {
            Prim::Mark { x, y, size, rgb } => {
                let px = (size * ui).round().max(8.0) as u32;
                match mark_ink(px) {
                    Some(ink) => {
                        // The ink's left edge at `x`, the capitals' foot on the baseline `y`.
                        let (left, top) = ((x * ui).round() as i32 - ink.x0 as i32, (y * ui).round() as i32 - ink.base as i32);
                        let h = (ink.mask.len() as u32) / ink.w;
                        for gy in ink.y0.min(h)..ink.y1.min(h) {
                            for gx in ink.x0..ink.x1 {
                                let v = f32::from(ink.mask[(gy * ink.w + gx) as usize]) / 255.0;
                                c.blend(left + gx as i32, top + gy as i32, *rgb, v);
                            }
                        }
                    }
                    // Without the face: Inter, medium.
                    None => text::draw(MARK_NAME, x * ui, y * ui, size * 0.8 * ui, Weight::Medium, |gx, gy, v| c.blend(gx, gy, *rgb, v)),
                }
            }
            Prim::Round { x, y, w: pw, h: ph, r, rgb, alpha, ring, clip, panel, grad } => {
                let (x, y, pw, ph, r) = (x * ui, y * ui, pw * ui, ph * ui, r * ui);
                let ring = ring * ui;
                let a0 = if *panel { bg_alpha } else { *alpha };
                let (x0, x1) = ((x - 1.0).floor().max(0.0) as i32, ((x + pw + 1.0).ceil() as i32).min(w as i32));
                let (y0, y1) = ((y - 1.0).floor().max(0.0) as i32, ((y + ph + 1.0).ceil() as i32).min(h as i32));
                for py in y0..y1 {
                    for pxl in x0..x1 {
                        let (fx, fy) = (pxl as f32 + 0.5, py as f32 + 0.5);
                        let d = sdf(fx, fy, x, y, pw, ph, r);
                        let mut a = if ring > 0.0 { cover(d) * (d + ring + 0.5).clamp(0.0, 1.0) } else { cover(d) };
                        if let Some(k) = clip {
                            a *= cover(sdf(fx, fy, k[0] * ui, k[1] * ui, k[2] * ui, k[3] * ui, k[4] * ui));
                        }
                        if a > 0.0 {
                            let colour = match grad {
                                // 45 degrees: the colour is a function of x + y, from the top left corner to the bottom right.
                                Some([from, to]) => {
                                    let t = ((fx - x + fy - y) / (pw + ph)).clamp(0.0, 1.0);
                                    std::array::from_fn(|n| (f32::from(from[n]) + (f32::from(to[n]) - f32::from(from[n])) * t).round() as u8)
                                }
                                None => *rgb,
                            };
                            c.blend(pxl, py, colour, a * a0);
                        }
                    }
                }
            }
            Prim::Text { x, y, size, weight, rgb, s, .. } => {
                text::draw(s, x * ui, y * ui, size * ui, *weight, |gx, gy, v| c.blend(gx, gy, *rgb, v));
            }
        }
    }
    let out = c
        .px
        .iter()
        .map(|p| {
            let a = p[3];
            if a <= 0.0 {
                return [0, 0, 0, 0];
            }
            let to = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8;
            [to(p[0]), to(p[1]), to(p[2]), (a.clamp(0.0, 1.0) * 255.0).round() as u8]
        })
        .collect();
    (w as u32, h as u32, out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut pen = Pen { prims: Vec::new(), overflow: Vec::new(), group: 0 };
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
        let mut pen = Pen { prims: Vec::new(), overflow: Vec::new(), group: 0 };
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
        assert!(s0.width < WIDTH - 60.0 && s0.height < 60.0, "{} x {}", s0.width, s0.height);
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
        assert!(version_text().chars().all(|c| c.is_ascii_digit() || c == '.') && version_text().matches('.').count() >= 2, "{}", version_text());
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
        let mut pen = Pen { prims: Vec::new(), overflow: Vec::new(), group: 0 };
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
