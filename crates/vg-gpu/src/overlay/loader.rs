//! The start-up loader: "Loading cached pipelines  67,843 / 89,623" as the overlay's card (style `v2`, the default;
//! `VIGILANTE_LOADER_STYLE=classic` brings back the bar of the earlier builds: a dark box, a thin blue line).
//!
//! The card is the performance panel's ([`super::v2`]): Inter, the plum body, the 1.5 px pink-to-cyan border, the
//! VIgilante name, and a bar filled with the same gradient. This file holds what is not drawing: the figures as text
//! (thousands separators, the percent, the time left), the content of the card ([`data`]), and the rule of when it
//! shows ([`Gate`]). All of it is pure (no clock, no GPU) so that it is tested with fixed numbers.
//!
//! When it shows: only while the title is held at its menu (`crate::pipeline::holding_input`, from its first creation
//! of a pipeline until the queue of the listed pipelines has been empty for three seconds). The moment that ends the
//! gate closes for good: the card is taken away and nothing is shown or computed again in the run. The pipelines the
//! title creates in play are made beside it without a word (the batches of ten or more the old bar showed there
//! are no longer shown, in either style).

use super::v2::{Data, Loader};

/// Which look the loader has: `v2` (the default) or `classic`, by `VIGILANTE_LOADER_STYLE`. `v2` needs its
/// font: without it the classic look is drawn.
pub(crate) fn v2_style() -> bool {
    static STYLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STYLE.get_or_init(|| !classic_requested(std::env::var("VIGILANTE_LOADER_STYLE").ok().as_deref()) && super::text::available())
}

/// Whether the option's value asks for the old look.
pub(crate) fn classic_requested(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim().eq_ignore_ascii_case("classic"))
}

/// What the loader's thread does at a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// The title is held: the card shows (the thread updates it when a figure changed).
    Show,
    /// The hold ended just now: take the card away. Said once.
    Hide,
    /// The loader is over: nothing to show, nothing to compute.
    Idle,
}

/// When the card shows: while the hold lasts, and never again once it ended.
#[derive(Debug, Default)]
pub(crate) struct Gate {
    finished: bool,
}

impl Gate {
    pub(crate) const fn new() -> Gate {
        Gate { finished: false }
    }

    /// One tick with the title's hold as it stands: [`Step::Show`] while it holds, [`Step::Hide`] at the tick it
    /// has ended, then [`Step::Idle`] for ever, even if the hold were to come back.
    pub(crate) fn step(&mut self, hold: bool) -> Step {
        if self.finished {
            return Step::Idle;
        }
        if hold {
            return Step::Show;
        }
        self.finished = true;
        Step::Hide
    }

    pub(crate) fn finished(&self) -> bool {
        self.finished
    }
}

/// 67843 as "67,843".
pub(crate) fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// What is made, never above the whole: a count past its total is shown as the total.
fn clamped(done: u64, total: u64) -> u64 {
    if total == 0 { 0 } else { done.min(total) }
}

/// "67,843 / 89,623". An unknown total (0) is "0 / 0".
pub(crate) fn count_text(done: u64, total: u64) -> String {
    format!("{} / {}", thousands(clamped(done, total)), thousands(total))
}

/// The whole percent, rounded down: 100 only when everything is made; 0 for an unknown total.
pub(crate) fn percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        return 0;
    }
    (u128::from(clamped(done, total)) * 100 / u128::from(total)) as u32
}

/// How far the bar fills, 0 to 1; the same figure as [`percent`] before rounding.
pub(crate) fn fraction(done: u64, total: u64) -> f32 {
    if total == 0 { 0.0 } else { (clamped(done, total) as f64 / total as f64) as f32 }
}

/// Seconds as "m:ss", or "h:mm:ss" from an hour.
pub(crate) fn clock(secs: u64) -> String {
    if secs >= 3600 { format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60) } else { format!("{}:{:02}", secs / 60, secs % 60) }
}

/// The time left at the pace so far, in seconds: the whole elapsed time over what was made (the pace of the whole
/// load, not of the last moments, so it does not jump), rounded to five seconds from ten. `None` while it is not
/// to be trusted: the total is still growing (the list is being queued), under three percent is made, or the
/// run is younger than four seconds.
pub(crate) fn remaining_secs(done: u64, total: u64, elapsed_secs: f64, total_final: bool) -> Option<u64> {
    if !total_final || total == 0 || done >= total || elapsed_secs < 4.0 || done * 100 < total * 3 {
        return None;
    }
    let left = elapsed_secs * (total - done) as f64 / done as f64;
    let left = left.round().max(0.0) as u64;
    Some(if left >= 10 { (left + 2) / 5 * 5 } else { left })
}

/// What the loader knows at a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Progress {
    pub done: u64,
    pub total: u64,
    pub elapsed_secs: f64,
    /// Whether the list of earlier runs is all queued, so the total no longer grows.
    pub total_final: bool,
    /// Loaded from the cache (the title), else compiled.
    pub from_cache: bool,
}

/// The title's text: the translated one if Inter has all its letters, else the English one.
fn title(from_cache: bool) -> String {
    let (key, english) =
        if from_cache { ("overlay.loading_pipelines", "Loading cached pipelines") } else { ("overlay.compiling_pipelines", "Compiling pipelines") };
    super::card::ascii_name(vg_core::i18n::text(key), english)
}

fn label(key: &str, english: &str) -> String {
    super::card::ascii_name(vg_core::i18n::text(key), english)
}

/// The card's content. The line under the bar (time elapsed, time left) is there once the run is a few seconds old.
pub(crate) fn data(p: &Progress) -> Data {
    let elapsed = (p.elapsed_secs >= 4.0).then(|| (label("overlay.loader_elapsed", "Elapsed"), clock(p.elapsed_secs as u64)));
    let remaining = remaining_secs(p.done, p.total, p.elapsed_secs, p.total_final)
        .map(|s| (label("overlay.loader_remaining", "Remaining"), format!("~{}", clock(s))));
    Data {
        loader: Some(Loader {
            title: title(p.from_cache),
            count: count_text(p.done, p.total),
            pct: percent(p.done, p.total),
            fraction: fraction(p.done, p.total),
            elapsed,
            remaining,
        }),
        ..Default::default()
    }
}

/// What a change of the card is worth: the card is laid out again only when one of these changed, so the bar
/// does not flicker and nothing is redrawn for nothing. The time is in whole seconds.
pub(crate) fn key(p: &Progress) -> (u64, u64, bool, u64, Option<u64>) {
    (
        clamped(p.done, p.total),
        p.total,
        p.from_cache,
        p.elapsed_secs as u64,
        remaining_secs(p.done, p.total, p.elapsed_secs, p.total_final),
    )
}

/// Shows the card at the top from the next present on.
pub(crate) fn show(p: &Progress) {
    super::show_card_at_top(data(p));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::v2;

    #[test]
    fn thousands_separators() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(67_843), "67,843");
        assert_eq!(thousands(89_623), "89,623");
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(u64::MAX), "18,446,744,073,709,551,615");
    }

    #[test]
    fn the_count_and_the_percent() {
        assert_eq!(count_text(67_843, 89_623), "67,843 / 89,623");
        assert_eq!(percent(67_843, 89_623), 75);
        assert_eq!(percent(0, 89_623), 0);
        assert_eq!(percent(89_623, 89_623), 100);
        // Rounded down: one short of the end is not 100.
        assert_eq!(percent(89_622, 89_623), 99);
        assert_eq!(percent(1, 1000), 0);
        assert!((fraction(67_843, 89_623) - 0.757).abs() < 0.001);
    }

    #[test]
    fn a_zero_total_is_zero_and_never_divides() {
        assert_eq!(count_text(0, 0), "0 / 0");
        assert_eq!(count_text(5, 0), "0 / 0");
        assert_eq!(percent(0, 0), 0);
        assert_eq!(percent(5, 0), 0);
        assert_eq!(fraction(5, 0), 0.0);
        assert_eq!(remaining_secs(5, 0, 60.0, true), None);
    }

    #[test]
    fn more_done_than_the_total_is_the_total() {
        assert_eq!(count_text(120, 100), "100 / 100");
        assert_eq!(percent(120, 100), 100);
        assert_eq!(fraction(120, 100), 1.0);
        assert_eq!(percent(u64::MAX, 3), 100);
    }

    #[test]
    fn the_clock() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(70), "1:10");
        assert_eq!(clock(3599), "59:59");
        assert_eq!(clock(3600), "1:00:00");
    }

    #[test]
    fn the_time_left_is_only_given_when_it_can_be_trusted() {
        // Not final, too early, too little made, finished: none.
        assert_eq!(remaining_secs(50, 100, 60.0, false), None);
        assert_eq!(remaining_secs(50, 100, 3.0, true), None);
        assert_eq!(remaining_secs(2, 100, 60.0, true), None);
        assert_eq!(remaining_secs(100, 100, 60.0, true), None);
        // Half made in 60 s: 60 s left.
        assert_eq!(remaining_secs(50, 100, 60.0, true), Some(60));
        // A quarter in 30 s: 90 s left, rounded to five.
        assert_eq!(remaining_secs(25, 100, 30.0, true), Some(90));
        assert_eq!(remaining_secs(25, 100, 31.0, true), Some(95));
        // Under ten seconds, as it is.
        assert_eq!(remaining_secs(95, 100, 19.0, true), Some(1));
    }

    #[test]
    fn the_gate_shows_while_held_hides_once_and_never_shows_again() {
        let mut g = Gate::new();
        assert_eq!(g.step(true), Step::Show);
        assert_eq!(g.step(true), Step::Show);
        assert!(!g.finished());
        // The hold ends (gameplay): hidden once.
        assert_eq!(g.step(false), Step::Hide);
        assert!(g.finished());
        assert_eq!(g.step(false), Step::Idle);
        // Even a hold that came back, or a queue that grows again, does not show it.
        for _ in 0..10 {
            assert_eq!(g.step(true), Step::Idle);
            assert_eq!(g.step(false), Step::Idle);
        }
    }

    #[test]
    fn a_hold_that_never_began_hides_and_stays_hidden() {
        let mut g = Gate::new();
        assert_eq!(g.step(false), Step::Hide);
        assert_eq!(g.step(true), Step::Idle);
    }

    #[test]
    fn the_classic_switch() {
        assert!(classic_requested(Some("classic")));
        assert!(classic_requested(Some(" Classic ")));
        assert!(classic_requested(Some("CLASSIC")));
        assert!(!classic_requested(Some("v2")));
        assert!(!classic_requested(Some("")));
        assert!(!classic_requested(Some("0")));
        assert!(!classic_requested(None));
    }

    fn progress(done: u64, total: u64, elapsed_secs: f64) -> Progress {
        Progress { done, total, elapsed_secs, total_final: true, from_cache: true }
    }

    #[test]
    fn the_card_is_laid_out_in_the_width_of_the_overlay_card_and_fits() {
        for (done, total, secs) in [(0, 0, 0.0), (0, 89_623, 1.0), (22_405, 89_623, 20.0), (67_843, 89_623, 61.0), (89_623, 89_623, 90.0), (5, 3, 0.0)] {
            let d = data(&progress(done, total, secs));
            let sheet = v2::layout(&d);
            assert_eq!(sheet.width, v2::WIDTH);
            assert!(sheet.overflow.is_empty(), "{done}/{total}: {:?}", sheet.overflow);
            assert!(sheet.height > 60.0 && sheet.height < 110.0, "{}", sheet.height);
            let (w, h, px) = v2::raster(&sheet, 1.0, 0.8);
            assert_eq!(px.len(), (w * h) as usize);
        }
    }

    #[test]
    fn the_card_says_the_title_the_count_and_the_percent() {
        let sheet = v2::layout(&data(&progress(67_843, 89_623, 61.0)));
        let texts: Vec<&str> = sheet.prims.iter().filter_map(|p| if let v2::Prim::Text { s, .. } = p { Some(s.as_str()) } else { None }).collect();
        assert!(texts.contains(&"Loading cached pipelines"), "{texts:?}");
        assert!(texts.contains(&"67,843 / 89,623"));
        assert!(texts.contains(&"75"));
        assert!(texts.contains(&"%"));
        assert!(sheet.prims.iter().any(|p| matches!(p, v2::Prim::Mark { .. })), "the name is in it");
        // The border is the overlay's: a gradient ring.
        assert!(sheet.prims.iter().any(|p| matches!(p, v2::Prim::Round { ring, grad: Some(_), .. } if *ring == 1.5)));
    }

    #[test]
    fn the_count_stands_still_while_it_counts() {
        // Digits are tabular, so the count's width is the same for any figures of equal length, and its right edge is fixed.
        let right = |done: u64| {
            let sheet = v2::layout(&data(&progress(done, 89_623, 10.0)));
            sheet
                .prims
                .iter()
                .find_map(|p| match p {
                    v2::Prim::Text { s, x, size, weight, .. } if s.contains(" / ") => Some(x + super::super::text::measure(s, *size, *weight)),
                    _ => None,
                })
                .unwrap()
        };
        let a = right(11_111);
        assert!((a - right(88_888)).abs() < 0.01 && (a - right(22_222)).abs() < 0.01);
    }

    #[test]
    fn the_fill_follows_the_figure_and_the_card_has_a_time_line_only_when_it_can() {
        let fill_w = |d: &Data| {
            let sheet = v2::layout(d);
            sheet.prims.iter().find_map(|p| match p {
                v2::Prim::Round { clip: Some(c), grad: Some(_), ring, .. } if *ring == 0.0 => Some(c[2]),
                _ => None,
            })
        };
        assert_eq!(fill_w(&data(&progress(0, 100, 0.0))), None, "nothing made: no fill");
        let half = fill_w(&data(&progress(50, 100, 10.0))).unwrap();
        let full = fill_w(&data(&progress(100, 100, 10.0))).unwrap();
        assert!((full - (v2::WIDTH - 2.0 * v2::PAD)).abs() < 0.01);
        assert!((half * 2.0 - full).abs() < 0.01);
        // A tiny fill is as wide as the bar is high, so that both ends are round.
        assert_eq!(fill_w(&data(&progress(1, 10_000, 10.0))), Some(8.0));
        let young = v2::layout(&data(&progress(50, 100, 1.0)));
        let old = v2::layout(&data(&progress(50, 100, 60.0)));
        assert!(old.height > young.height, "the line of times is under the bar from four seconds");
        let texts: Vec<String> = old.prims.iter().filter_map(|p| if let v2::Prim::Text { s, .. } = p { Some(s.clone()) } else { None }).collect();
        assert!(texts.iter().any(|t| t == "1:00") && texts.iter().any(|t| t == "~1:00"), "{texts:?}");
    }

    #[test]
    fn the_gradient_fill_runs_from_pink_to_cyan_across_the_whole_track() {
        // The colour at the fill's tip, in the middle of the bar: half-way colours at half, cyan at the end.
        let tip = |done: u64| {
            let sheet = v2::layout(&data(&progress(done, 100, 10.0)));
            let (w, _, px) = v2::raster(&sheet, 1.0, 1.0);
            let fill = (v2::WIDTH - 2.0 * v2::PAD) * done as f32 / 100.0;
            // The bar: 67 px from the top, 8 high; its middle row.
            let p = px[(71 * w + (v2::PAD + fill - 6.0) as u32) as usize];
            [p[0], p[1], p[2]]
        };
        let (half, full) = (tip(50), tip(100));
        assert!((140..=200).contains(&half[0]) && half[2] > 150 && half[2] < 230, "{half:?}");
        assert!(full[0] < 110 && full[2] > 230, "{full:?}");
        // The fill's start is pink.
        let sheet = v2::layout(&data(&progress(100, 100, 10.0)));
        let (w, _, px) = v2::raster(&sheet, 1.0, 1.0);
        let p = px[(71 * w + 20) as usize];
        assert!(p[0] > 230 && p[2] < 170, "{p:?}");
    }

    /// Four pictures to look at (0, 25, 75 and 100 percent, and a first second), the same way the overlay's were:
    /// `VIGILANTE_PREVIEW_DIR=<dir> cargo test -p vg-gpu loader_v2_preview -- --ignored`.
    #[test]
    #[ignore = "writes preview files"]
    fn loader_v2_preview() {
        let Ok(dir) = std::env::var("VIGILANTE_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        let total = 89_623u64;
        for (name, pct, secs) in [("loader-0", 0u64, 2.0f64), ("loader-25", 25, 21.0), ("loader-75", 75, 63.0), ("loader-100", 100, 84.0)] {
            let done = (total * pct).div_ceil(100);
            let sheet = v2::layout(&data(&progress(done, total, secs)));
            let ui = 1.6f32;
            let (w, h, px) = v2::raster(&sheet, ui, 0.8);
            // Over a stand-in for the game's picture, as the card's own previews are.
            let (bw, bh) = (w + 60, h + 60);
            let mut out = vec![0u8; (bw * bh * 3) as usize];
            for y in 0..bh {
                for x in 0..bw {
                    let g = 40 + ((x / 24 + y / 24) % 2) * 10 + y * 20 / bh;
                    let at = ((y * bw + x) * 3) as usize;
                    out[at..at + 3].copy_from_slice(&[(g * 8 / 10) as u8, (g * 9 / 10) as u8, (g * 11 / 10) as u8]);
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let s = px[(y * w + x) as usize];
                    let at = (((y + 30) * bw + x + 30) * 3) as usize;
                    let a = f32::from(s[3]) / 255.0;
                    for n in 0..3 {
                        out[at + n] = (f32::from(s[n]) * a + f32::from(out[at + n]) * (1.0 - a)).round() as u8;
                    }
                }
            }
            std::fs::write(format!("{dir}/{name}.png"), super::super::card::tests::png(bw, bh, &out)).unwrap();
        }
    }
}
