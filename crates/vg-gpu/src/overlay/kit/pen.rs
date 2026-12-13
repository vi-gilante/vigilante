//! The kit's components: what a card is built from. A [`Pen`] collects drawing primitives; each component is one
//! method that draws itself and returns the height it takes, so a layout (`v2.rs`) only stacks components and
//! never holds a colour, a font size or a spacing of its own. To change how an element looks, change it here (or in
//! `tokens.rs`), run `node tools/ui-kit.mjs` and commit the regenerated `docs/ui-kit/`.
//!
//! | Component | Method |
//! | --- | --- |
//! | Card (plum fill, gradient border) | [`Pen::card`] |
//! | Wordmark + version + big numbers with unit labels | [`Pen::header`] |
//! | Rule | [`Pen::divider`] |
//! | Label-value rows | [`Pen::flow`], [`Pen::scaling`], [`Pen::footer`] |
//! | Bar chart (frame times) | [`Pen::bar_chart`] |
//! | Stat tiles | [`Pen::stat_tiles`] |
//! | Meter row (bar, band, marker, value) | [`Pen::meter`] |
//! | Stacked bar + legend rows | [`Pen::pools`] |
//! | Progress bar | [`Pen::progress_title`], [`Pen::progress_bar`], [`Pen::progress_notes`] |
//! | Caption | [`Pen::hint`] |
//! | Badge | [`Pen::badge`] |

use super::raster::{Prim, Sheet, mark_width};
use super::tokens::*;
use crate::overlay::text::{self, Weight};

/// The gap between the figures of the headline run (a rate and a time).
pub const FIGURE_GAP: f32 = 3.5;
/// The gap between a big number and its percent sign.
pub const PERCENT_GAP: f32 = 1.5;
/// The small card's height below the header's baseline.
const COMPACT_FOOT: f32 = 13.0;

/// The version text every card shows: the workspace version the launcher badge shows.
pub fn version_text() -> &'static str {
    vg_core::APP_VERSION
}

/// The size the version is set in when its left is at `left` and the figures start at `figures_left`: the first of
/// [`VERSION_SIZES`] that leaves [`VERSION_CLEAR`] before the figures, `None` (the version is dropped, never
/// overlapped) when even the smallest does not. `width` measures the version at a size.
pub(crate) fn version_size(width: impl Fn(f32) -> f32, left: f32, figures_left: f32) -> Option<f32> {
    VERSION_SIZES.into_iter().find(|&s| left + width(s) + VERSION_CLEAR <= figures_left)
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

/// One piece of a run of text on a shared baseline: a figure or a unit label.
#[derive(Debug, Clone, PartialEq)]
pub struct Seg {
    pub s: String,
    pub size: f32,
    pub weight: Weight,
    pub rgb: [u8; 3],
}

impl Role {
    /// The role's text as a run piece.
    pub fn seg(&self, s: impl Into<String>) -> Seg {
        Seg { s: s.into(), size: self.size, weight: self.weight, rgb: self.rgb }
    }
}

impl Seg {
    pub(crate) fn width(&self) -> f32 {
        text::measure(&self.s, self.size, self.weight)
    }
}

/// The width of a run: its pieces and a `gap` between each two.
pub fn run_width(segs: &[Seg], gap: f32) -> f32 {
    segs.iter().map(Seg::width).sum::<f32>() + gap * segs.len().saturating_sub(1) as f32
}

/// A frame time as the figure at the left of "ms": a decimal under 100 ms.
pub fn ms_text(ms: f32) -> String {
    if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") }
}

/// The frame rate figure of a frame time.
pub fn fps_text(ms: f32) -> String {
    format!("{:.0}", 1000.0 / ms.max(0.001))
}

/// A percent as a meter shows it.
pub fn pct_text(p: Option<f32>) -> String {
    p.map_or("-".to_owned(), |p| format!("{p:.0}%"))
}

/// A size as the pool rows give it: GB with a decimal from 1 GB on, else MB.
pub fn format_bytes(bytes: u64) -> String {
    if bytes >= 1 << 30 { format!("{:.1} GB", bytes as f64 / f64::from(1u32 << 30)) } else { format!("{} MB", bytes >> 20) }
}

/// The pen: primitives collected for one card.
pub struct Pen {
    pub(crate) prims: Vec<Prim>,
    pub(crate) overflow: Vec<String>,
    pub(crate) group: u32,
    width: f32,
}

impl Pen {
    /// A pen with no card around it (for a component on its own).
    pub(crate) fn bare() -> Pen {
        Pen { prims: Vec::new(), overflow: Vec::new(), group: 0, width: WIDTH }
    }

    /// **Card**: the plum body and the 1.5 px border from pink at the top left to cyan at the bottom right, `width`
    /// wide. The body and the border get their height from [`Pen::finish`].
    pub fn card(width: f32) -> Pen {
        let mut pen = Pen { width, ..Pen::bare() };
        pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: width, h: 0.0, r: RADIUS, rgb: PLUM, alpha: 1.0, ring: 0.0, clip: None, panel: true, grad: None });
        pen.prims.push(Prim::Round { x: 0.0, y: 0.0, w: width, h: 0.0, r: RADIUS, rgb: EDGE_FROM, alpha: 1.0, ring: EDGE_W, clip: None, panel: false, grad: Some([EDGE_FROM, EDGE_TO]) });
        pen
    }

    /// The card's right content edge.
    pub fn right(&self) -> f32 {
        self.width - PAD
    }

    /// The content's width.
    pub fn content(&self) -> f32 {
        self.width - 2.0 * PAD
    }

    /// The sheet with the body and the border given the card's height.
    pub fn finish(mut self, height: f32) -> Sheet {
        let height = height.ceil();
        for prim in &mut self.prims {
            if let Prim::Round { h, panel, ring, .. } = prim
                && *h == 0.0
                && (*panel || *ring > 0.0)
            {
                *h = height;
            }
        }
        Sheet { width: self.width, height, prims: self.prims, overflow: self.overflow }
    }

    /// The card closed below the last component at `y`.
    pub fn close(self, y: f32) -> Sheet {
        self.finish(y + 10.0)
    }

    /// The compact card (the header alone) finished at its own height.
    pub fn finish_compact(self) -> Sheet {
        self.finish(TOP + HEADER_BASE + COMPACT_FOOT)
    }

    pub(crate) fn round(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [u8; 3], alpha: f32) {
        self.prims.push(Prim::Round { x, y, w, h, r, rgb, alpha, ring: 0.0, clip: None, panel: false, grad: None });
    }

    pub(crate) fn clipped(&mut self, x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3], alpha: f32, clip: [f32; 5]) {
        self.prims.push(Prim::Round { x, y, w, h, r: 0.0, rgb, alpha, ring: 0.0, clip: Some(clip), panel: false, grad: None });
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn text(&mut self, x: f32, y: f32, size: f32, weight: Weight, rgb: [u8; 3], s: &str, group: u32) {
        self.prims.push(Prim::Text { x, y, size, weight, rgb, s: s.to_owned(), group });
    }

    pub(crate) fn next_group(&mut self) -> u32 {
        self.group += 1;
        self.group
    }

    /// A run of pieces ending at `right`, on one baseline, `gap` apart.
    pub(crate) fn run_right(&mut self, right: f32, base: f32, gap: f32, segs: &[Seg]) {
        let total = run_width(segs, gap);
        let mut x = right - total;
        let group = self.next_group();
        for seg in segs {
            self.text(x, base, seg.size, seg.weight, seg.rgb, &seg.s, group);
            x += seg.width() + gap;
        }
    }

    /// **Wordmark + version + big numbers with unit labels**: the name at the left, the version after it (small grey,
    /// on the name's baseline), the `figures` run at the right. The version is decided against `widest` (the figures
    /// at their widest) when given, so it does not come and go while a number counts. Returns the baseline.
    pub fn header(&mut self, figures: &[Seg], gap: f32, widest: Option<&[Seg]>) -> f32 {
        let right = self.right();
        let base = TOP + HEADER_BASE;
        self.prims.push(Prim::Mark { x: PAD, y: base, size: MARK_SIZE, rgb: MARK });
        let reserve = run_width(widest.unwrap_or(figures), gap);
        self.version(PAD + mark_width(MARK_SIZE), base, right - reserve);
        self.run_right(right, base, gap, figures);
        base
    }

    /// The width of the compact card (the header alone) that holds `figures`.
    pub fn compact_width(figures: &[Seg], gap: f32) -> f32 {
        let version_w = VERSION_GAP + text::measure(version_text(), VERSION_SIZES[0], Weight::Regular);
        (PAD + mark_width(MARK_SIZE) + version_w + COMPACT_GAP + run_width(figures, gap) + PAD).ceil()
    }

    /// The version after the name (which ends at `name_right`), on the name's `base`, if it fits before
    /// `figures_left`.
    pub(crate) fn version(&mut self, name_right: f32, base: f32, figures_left: f32) {
        let left = name_right + VERSION_GAP;
        let v = version_text();
        if let Some(size) = version_size(|s| text::measure(v, s, Weight::Regular), left, figures_left) {
            let group = self.next_group();
            self.text(left, base, size, Weight::Regular, MUTED, v, group);
        }
    }

    /// **Rule**: the cyan line under the header. Returns where the content below it starts.
    pub fn divider(&mut self) -> f32 {
        let y = TOP + HEADER_RULE;
        let content = self.content();
        self.round(PAD, y, content, 2.0, 1.0, CYAN, 0.9);
        y + 10.0
    }

    /// A pair at `x`: its label and its value on the baseline; returns the width.
    pub(crate) fn pair(&mut self, x: f32, base: f32, size: f32, p: &Pair) -> f32 {
        let group = self.next_group();
        let mut at = x;
        if !p.label.is_empty() {
            self.text(at, base, size, Weight::Regular, MUTED, &p.label, group);
            at += text::measure(&p.label, size, Weight::Regular) + size * 0.32;
        }
        self.text(at, base, size, Weight::Medium, rgb(p.tint), &p.value, group);
        at + text::measure(&p.value, size, Weight::Medium) - x
    }

    /// A pair ending at `right`.
    pub(crate) fn pair_right(&mut self, right: f32, base: f32, size: f32, p: &Pair) {
        let w = (if p.label.is_empty() { 0.0 } else { text::measure(&p.label, size, Weight::Regular) + size * 0.32 })
            + text::measure(&p.value, size, Weight::Medium);
        self.pair(right - w, base, size, p);
    }

    /// **Label-value rows**: lines of whole pairs flowing from `x` to `right` starting at `top`; returns the height
    /// they take. A pair that does not fit its line goes to the next; one that does not fit alone makes the whole
    /// block smaller ([`PAIR_SIZES`]), never split.
    pub fn flow(&mut self, x: f32, right: f32, top: f32, pairs: &[Pair]) -> f32 {
        let avail = right - x;
        let width = |p: &Pair, size: f32| {
            let l = if p.label.is_empty() { 0.0 } else { text::measure(&p.label, size, Weight::Regular) + size * 0.32 };
            l + text::measure(&p.value, size, Weight::Medium)
        };
        // The largest size at which every pair fits a line alone.
        let size = PAIR_SIZES.into_iter().find(|&s| pairs.iter().all(|p| width(p, s) <= avail)).unwrap_or(PAIR_SIZES[2]);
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

    /// Groups of label-value rows across the card under the header (the upscaler and its sizes). Returns the height.
    pub fn scaling(&mut self, y: f32, groups: &[Vec<Pair>]) -> f32 {
        let right = self.right();
        let mut h = 0.0;
        for group in groups {
            h += self.flow(PAD, right, y + h, group);
        }
        if !groups.is_empty() {
            h += 4.0;
        }
        h
    }

    /// Groups of label-value rows at the foot of the card. Returns the height.
    pub fn footer(&mut self, y: f32, groups: &[Vec<Pair>]) -> f32 {
        let right = self.right();
        let mut h = 0.0;
        for group in groups {
            h += self.flow(PAD, right, y + h, group);
        }
        h
    }

    /// **Bar chart**: a bar for each of the last [`GRAPH_SAMPLES`] frame times (ms, oldest first), the newest at the
    /// right edge, the top the longest (at least 33.3 ms); a bar over `spike_ms` is pink, the others cyan.
    /// Returns the height.
    pub fn bar_chart(&mut self, y: f32, samples: &[f32], spike_ms: f32) -> f32 {
        let (content, right) = (self.content(), self.right());
        let pitch = content / GRAPH_SAMPLES as f32;
        let bar = pitch - 1.5;
        let shown: Vec<f32> = samples.iter().rev().take(GRAPH_SAMPLES).copied().collect();
        let top_ms = shown.iter().copied().fold(1000.0 / 30.0, f32::max);
        self.round(PAD, y + GRAPH_H, content, 1.0, 0.5, TRACK, 1.0);
        for (i, &ms) in shown.iter().enumerate() {
            let x = right - (i as f32 + 1.0) * pitch + 1.5;
            let h = (ms / top_ms * (GRAPH_H - 2.0)).clamp(1.5, GRAPH_H - 2.0);
            let colour = if ms > spike_ms { PINK } else { CYAN };
            self.round(x, y + GRAPH_H - h, bar, h, (bar / 2.5).min(1.4), colour, 0.95);
        }
        GRAPH_H + 10.0
    }

    /// **Stat tiles**: four tiles in two rows, each a name at the left and `fps ms` readings (or a dash) at the right.
    /// `cells` are frame times in ms. Returns the height.
    pub fn stat_tiles(&mut self, y: f32, names: [&str; 4], cells: [Option<f32>; 4]) -> f32 {
        let content = self.content();
        let cw = (content - CELL_GAP) / 2.0;
        for (i, name) in names.iter().enumerate() {
            let (cx, cy) = (PAD + (i % 2) as f32 * (cw + CELL_GAP), y + (i / 2) as f32 * (CELL_H + CELL_GAP));
            self.round(cx, cy, cw, CELL_H, CELL_RADIUS, CELL, 0.75);
            let base = cy + 18.5;
            let group = self.next_group();
            let label = role::TILE_LABEL;
            self.text(cx + 9.0, base, label.size, label.weight, label.rgb, name, group);
            let label_w = text::measure(name, label.size, label.weight);
            let segs = |size: f32, small: f32| -> Vec<Seg> {
                match cells[i] {
                    Some(ms) => vec![
                        Seg { s: fps_text(ms), size, weight: Weight::Medium, rgb: TEXT },
                        role::UNIT.seg("fps").sized(small),
                        Seg { s: ms_text(ms), size, weight: Weight::Medium, rgb: TEXT },
                        role::UNIT.seg("ms").sized(small),
                    ],
                    None => vec![Seg { s: "-".into(), size, weight: Weight::Medium, rgb: MUTED }],
                }
            };
            let room = cw - 18.0 - label_w - 8.0;
            let chosen = TILE_SIZES.into_iter().map(|(a, b)| segs(a, b)).find(|s| run_width(s, 3.0) <= room);
            let chosen = chosen.unwrap_or_else(|| {
                self.overflow.push(format!("cell {name}"));
                segs(TILE_SIZES[2].0, TILE_SIZES[2].1)
            });
            self.run_right(cx + cw - 9.0, base, 3.0, &chosen);
        }
        2.0 * CELL_H + CELL_GAP + 12.0
    }

    /// **Meter row**: the label, a bar with the average's fill (`pct`, 0 to 100), a lighter `band` (low, high), a
    /// `tick` marker, and the percent at its end; then the `detail` lines of pairs under the bar. Returns the height.
    pub fn meter(&mut self, y: f32, label: &str, pct: Option<f32>, band: Option<(f32, f32)>, tick: Option<f32>, fill: Tint, detail: &[&Vec<Pair>]) -> f32 {
        let right = self.right();
        let bar_x = PAD + METER_LABEL_W;
        let bar_right = right - METER_LABEL_W;
        let base = y + 14.5;
        let group = self.next_group();
        let lab = role::METER_LABEL;
        self.text(PAD, base, lab.size, lab.weight, lab.rgb, label, group);
        let (by, bh) = (y + 6.0, 8.0);
        let bw = bar_right - bar_x;
        self.round(bar_x, by, bw, bh, bh / 2.0, TRACK, 1.0);
        let clip = [bar_x, by, bw, bh, bh / 2.0];
        let part = |a: f32, b: f32| (bar_x + bw * a.clamp(0.0, 1.0), (b - a).clamp(0.0, 1.0) * bw);
        let colour = rgb(fill);
        if let Some((lo, hi)) = band {
            let (bx, w) = part(lo / 100.0, hi / 100.0);
            self.clipped(bx, by, w.max(1.0), bh, colour, 0.40, clip);
        }
        if let Some(p) = pct {
            let (_, w) = part(0.0, p / 100.0);
            self.clipped(bar_x, by, w.max(if p > 0.0 { 2.0 } else { 0.0 }), bh, colour, 1.0, clip);
        }
        if let Some(t) = tick {
            let (tx, _) = part(t / 100.0, 0.0);
            self.round(tx - 0.75, by - 2.5, 1.5, bh + 5.0, 0.7, HEADING, 0.9);
        }
        let group = self.next_group();
        let text_pct = pct_text(pct);
        let pct_rgb = if pct.is_some() { colour } else { MUTED };
        let val = role::METER_VALUE;
        let w = text::measure(&text_pct, val.size, val.weight);
        self.text(right - w, base, val.size, val.weight, pct_rgb, &text_pct, group);
        let mut h = 24.0;
        for lines in detail {
            h += self.flow(bar_x, right, y + h, lines);
        }
        h + 7.0
    }

    /// **Caption**: a hint line. Returns the height.
    pub fn hint(&mut self, y: f32, s: &str) -> f32 {
        let group = self.next_group();
        let r = role::CAPTION;
        self.text(PAD, y + 10.0, r.size, r.weight, r.rgb, s, group);
        18.0
    }

    /// **Stacked bar + legend rows**: a section `title` with a `side` pair at its right, the stacked bar of `parts`
    /// (bytes, colour) against `whole` with a `budget` marker, and a swatch row for each of `rows` (name, value
    /// text, colour). Returns the height.
    #[allow(clippy::too_many_arguments)]
    pub fn pools(&mut self, y: f32, title: &str, side: &Pair, parts: &[(u64, [u8; 3])], whole: u64, budget: u64, rows: &[(String, String, [u8; 3])]) -> f32 {
        let (content, right) = (self.content(), self.right());
        let y0 = y;
        let mut y = y + 2.0;
        let group = self.next_group();
        let sec = role::SECTION;
        self.text(PAD, y + 11.0, sec.size, sec.weight, sec.rgb, title, group);
        self.pair_right(right, y + 11.0, 10.5, side);
        y += 20.0;
        let whole = whole.max(1) as f64;
        let clip = [PAD, y, content, 10.0, 5.0];
        self.round(PAD, y, content, 10.0, 5.0, TRACK, 1.0);
        let mut at = 0.0f64;
        for &(bytes, c) in parts {
            let w = (bytes as f64 / whole) as f32 * content;
            if w > 0.0 {
                self.clipped(PAD + at as f32, y, w, 10.0, c, 1.0, clip);
            }
            at += f64::from(w);
        }
        if budget > 0 {
            let x = PAD + (budget as f64 / whole) as f32 * content;
            self.round(x - 0.75, y - 2.0, 1.5, 14.0, 0.7, HEADING, 0.9);
        }
        y += 18.0;
        for (name, value, swatch) in rows {
            let base = y + 11.5;
            // The swatch's column is fixed: 8 pixels at the card's padding.
            self.round(PAD, y + 3.5, 8.0, 8.0, 2.5, *swatch, 1.0);
            let group = self.next_group();
            let leg = role::LEGEND;
            self.text(PAD + 16.0, base, leg.size, leg.weight, leg.rgb, name, group);
            let w = text::measure(value, leg.size, Weight::Medium);
            let name_end = PAD + 16.0 + text::measure(name, leg.size, leg.weight);
            if name_end + 8.0 > right - w {
                self.overflow.push(format!("{name} {value}"));
            }
            self.text(right - w, base, leg.size, Weight::Medium, leg.rgb, value, group);
            y += 17.0;
        }
        y += 3.0;
        y - y0
    }

    /// **Progress bar, title line**: the title at the left and the count at the right of one line under the header
    /// (`base` is the header's baseline). The title is set smaller ([`TITLE_SIZES`]), never cut, if it would run into
    /// the count. Returns the line's baseline.
    pub fn progress_title(&mut self, base: f32, title: &str, count: &str) -> f32 {
        let (content, right) = (self.content(), self.right());
        let line = base + 22.0;
        let size = TITLE_SIZES.into_iter().find(|&s| text::measure(title, s, Weight::Regular) + 12.0 + text::measure(count, s, Weight::Medium) <= content).unwrap_or(TITLE_SIZES[3]);
        let group = self.next_group();
        self.text(PAD, line, size, Weight::Regular, MUTED, title, group);
        let group = self.next_group();
        let cw = text::measure(count, size, Weight::Medium);
        self.text(right - cw, line, size, Weight::Medium, TEXT, count, group);
        if text::measure(title, size, Weight::Regular) + 12.0 + cw > content {
            self.overflow.push(format!("{title} {count}"));
        }
        line
    }

    /// **Progress bar**: a track, and the gradient drawn over the whole track and cut to the fill (0 to 1), so a
    /// colour never moves while it fills. `line` is the title line's baseline. Returns the bar's bottom.
    pub fn progress_bar(&mut self, line: f32, fraction: f32) -> f32 {
        let content = self.content();
        let (by, bh) = (line + 8.0, 8.0);
        self.round(PAD, by, content, bh, bh / 2.0, TRACK, 1.0);
        let fill = (content * fraction.clamp(0.0, 1.0)).min(content);
        if fill > 0.0 {
            // At least the bar's height, or its rounded ends would not both show.
            let fill = fill.max(bh);
            self.prims.push(Prim::Round {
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
        by + bh
    }

    /// **Progress bar, notes**: the optional elapsed (left) and remaining (right) pairs under the bar. Returns the
    /// card's bottom.
    pub fn progress_notes(&mut self, bar_bottom: f32, elapsed: Option<&(String, String)>, remaining: Option<&(String, String)>) -> f32 {
        if elapsed.is_none() && remaining.is_none() {
            return bar_bottom + 12.0;
        }
        let right = self.right();
        let nb = bar_bottom + 16.0;
        let note = role::NOTE;
        if let Some((label, value)) = elapsed {
            self.pair(PAD, nb, note.size, &Pair::new(label.clone(), value.clone(), Tint::Text));
        }
        if let Some((label, value)) = remaining {
            self.pair_right(right, nb, note.size, &Pair::new(label.clone(), value.clone(), Tint::Text));
        }
        nb + 11.0
    }

    /// **Badge**: a small rounded label in a tint (a state: `OK`, `LOW`, `FULL`) with its left at `x` on the
    /// baseline `base`. Returns its width.
    #[allow(dead_code)]
    pub fn badge(&mut self, x: f32, base: f32, s: &str, tint: Tint) -> f32 {
        let size = 9.0;
        let tw = text::measure(s, size, Weight::Medium);
        let (w, h) = (tw + 12.0, 14.0);
        let c = rgb(tint);
        self.round(x, base - 10.5, w, h, h / 2.0, c, 0.22);
        let group = self.next_group();
        self.text(x + 6.0, base, size, Weight::Medium, c, s, group);
        w
    }
}

impl Seg {
    /// The same piece in another size.
    pub fn sized(mut self, size: f32) -> Seg {
        self.size = size;
        self
    }
}

/// A ping above this (ms) is a spike in the net card's bar chart (pink), like a slow frame in the F3 card's.
pub const PING_SPIKE_MS: f32 = 100.0;

/// **Ping tint**: cyan while fine, amber while noticeable, red when bad. The v2 counterpart of the classic panel's `ping_tone`.
pub fn ping_tint(ms: f32) -> Tint {
    if ms < 60.0 {
        Tint::Cyan
    } else if ms < 150.0 {
        Tint::Amber
    } else {
        Tint::Red
    }
}
