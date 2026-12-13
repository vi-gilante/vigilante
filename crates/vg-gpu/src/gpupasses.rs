//! The card's time by the title's render phase (`VIGILANTE_GPU_PASSES=1`): one `gpu passes` line a second in the
//! profile log, the heaviest phases as ms a frame, their share, and the draws and dispatches recorded in them.
//!
//! How. It is the timestamp mechanism of `crate::cardzones` with a coarser mark: a host list takes a timestamp
//! at its start, wherever the title's render phase changes ([`crate::cardzones::pass`], called where a draw or
//! dispatch binds its pipeline) and at its close. The phase is what the title's phase dispatcher named for the
//! recording thread (`apps/vigilante` `phase_invoke`; the names are `vg-game` `render_phases`); work recorded
//! outside one is named by its pipeline's programs. The layer's own lists keep their `layer: ...` names. When a list's flight lands
//! its stretches are added here by name and queue; once a second [`report`] prints the heaviest.
//!
//! What a stretch is: the time between two timestamps on one queue. It holds what the title recorded after the
//! phase's first draw until the next mark (clears, copies, barriers, layer work in between), and the drain of the
//! pipeline before the next stamp falls to the earlier phase. Both queues are summed as they ran, so with work on
//! both the sum can pass the busy time. Shares are of the listed total, not of the frame.
//!
//! Needs `VIGILANTE_READINGS`'s machinery (it turns it on) and is ignored when `VIGILANTE_CARD_TIMES` is on (that
//! option marks by pipeline). Off: one cached environment read.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

/// Phases a line lists before "other".
const TOP: usize = 14;

/// Whether `VIGILANTE_GPU_PASSES` asks for the table (anything but empty, 0, off, false, no).
pub(crate) fn asked() -> bool {
    static STATE: AtomicU8 = AtomicU8::new(0);
    match STATE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let want = std::env::var("VIGILANTE_GPU_PASSES")
                .is_ok_and(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"));
            STATE.store(if want { 2 } else { 1 }, Ordering::Relaxed);
            want
        }
    }
}

/// What one kind of work held since the last line.
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    pub ticks: u64,
    pub draws: u64,
    pub stretches: u64,
}

/// By name, per host queue.
pub(crate) type Sums = [HashMap<String, Row>; 2];

static SUMS: Mutex<Option<Sums>> = Mutex::new(None);

/// A landed list's stretches: `items[k]` (name, draws and dispatches) ran from `t[k]` to `t[k + 1]` on `queue`.
pub(crate) fn add<'a>(queue: usize, items: impl Iterator<Item = (&'a str, u32)>, t: &[u64]) {
    let mut guard = SUMS.lock().unwrap_or_else(|e| e.into_inner());
    let sums = guard.get_or_insert_with(Default::default);
    let map = &mut sums[queue.min(1)];
    for (k, (name, draws)) in items.enumerate() {
        let (Some(&a), Some(&b)) = (t.get(k), t.get(k + 1)) else {
            break;
        };
        let row = match map.get_mut(name) {
            Some(row) => row,
            None => map.entry(name.to_owned()).or_default(),
        };
        row.ticks += b.saturating_sub(a);
        row.draws += u64::from(draws);
        row.stretches += 1;
    }
}

/// The frame's own figures the table is read beside (per frame, ms), from the readings.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Beside {
    pub frame_ms: f64,
    pub busy_ms: f64,
    pub gap_in_ms: f64,
    pub gap_head_ms: f64,
}

/// The line for `sums` over `frames` presents, `hz` the ticks a second of each queue (0: unknown, that queue is
/// left out). `None` when nothing was summed.
pub(crate) fn render(sums: &Sums, hz: [u64; 2], frames: f64, beside: Option<Beside>) -> Option<String> {
    use std::fmt::Write;
    let frames = frames.max(1.0);
    let mut rows: Vec<(String, f64, Row)> = Vec::new();
    for (queue, map) in sums.iter().enumerate() {
        if hz[queue] == 0 {
            continue;
        }
        let tag = ["", " (compute queue)"][queue];
        for (name, row) in map {
            rows.push((format!("{name}{tag}"), row.ticks as f64 * 1e3 / hz[queue] as f64 / frames, *row));
        }
    }
    if rows.is_empty() {
        return None;
    }
    rows.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let total: f64 = rows.iter().map(|r| r.1).sum();
    let mut o = String::with_capacity(1200);
    let _ = write!(o, "gpu passes (VIGILANTE_GPU_PASSES=1) per frame over {frames:.0} frames");
    if let Some(b) = beside {
        let _ = write!(
            o,
            ": frame {:.2} ms, card busy {:.2}, idle between lists {:.2}, idle at the head {:.2}",
            b.frame_ms, b.busy_ms, b.gap_in_ms, b.gap_head_ms
        );
    }
    let _ = write!(o, "; listed {total:.2} ms in {} kinds; ms (share, draws+dispatches, stretches):", rows.len());
    let share = |ms: f64| if total > 0.0 { 100.0 * ms / total } else { 0.0 };
    for (name, ms, row) in rows.iter().take(TOP) {
        let _ = write!(
            o,
            " {name} {ms:.2} ({:.0}%, {:.0}, {:.1});",
            share(*ms),
            row.draws as f64 / frames,
            row.stretches as f64 / frames
        );
    }
    if rows.len() > TOP {
        let rest = &rows[TOP..];
        let ms: f64 = rest.iter().map(|r| r.1).sum();
        let draws: f64 = rest.iter().map(|r| r.2.draws as f64).sum::<f64>() / frames;
        let stretches: f64 = rest.iter().map(|r| r.2.stretches as f64).sum::<f64>() / frames;
        let _ = write!(o, " other, {} kinds {ms:.2} ({:.0}%, {draws:.0}, {stretches:.1});", rest.len(), share(ms));
    }
    Some(o)
}

/// Once a second, at the readings line: the line of the phases landed since the last one, over `frames` presents.
pub(crate) fn report(gpu: Option<&crate::readings::GpuNow>, frames: u32) {
    if !asked() {
        return;
    }
    let Some(sums) = SUMS.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return;
    };
    let hz = [0usize, 1].map(|q| crate::host::host().and_then(|h| h.queue_clock(q)).map_or(0, |(_, hz)| hz));
    let beside = gpu.map(|g| Beside { frame_ms: g.frame_ms, busy_ms: g.busy_ms, gap_in_ms: g.gap_in_ms, gap_head_ms: g.gap_head_ms });
    if let Some(line) = render(&sums, hz, f64::from(frames), beside) {
        tracing::info!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests that touch the global sums take turns.
    static TURN: Mutex<()> = Mutex::new(());

    fn sums_of(parts: &[(usize, &str, u32, u64, u64)]) -> Sums {
        // (queue, name, draws, from, to): one stretch each.
        let mut guard: Sums = Default::default();
        for &(q, name, draws, a, b) in parts {
            let row = guard[q].entry(name.to_owned()).or_default();
            row.ticks += b - a;
            row.draws += u64::from(draws);
            row.stretches += 1;
        }
        guard
    }

    #[test]
    fn ticks_become_ms_a_frame_and_shares_close_to_the_listed_total() {
        // 1 GHz clock: 6,000,000 ticks over 2 frames = 3 ms a frame; 2,000,000 = 1 ms a frame.
        let s = sums_of(&[(0, "cascade shadows", 100, 0, 6_000_000), (0, "g-buffer", 40, 0, 2_000_000)]);
        let line = render(&s, [1_000_000_000, 1_000_000_000], 2.0, None).unwrap();
        assert!(line.contains("over 2 frames"), "{line}");
        assert!(line.contains("listed 4.00 ms in 2 kinds"), "{line}");
        assert!(line.contains("cascade shadows 3.00 (75%, 50, 0.5);"), "{line}");
        assert!(line.contains("g-buffer 1.00 (25%, 20, 0.5);"), "{line}");
        // The heaviest first.
        assert!(line.find("cascade").unwrap() < line.find("g-buffer").unwrap());
    }

    #[test]
    fn the_compute_queue_is_told_apart_and_an_unknown_clock_is_left_out() {
        let s = sums_of(&[(0, "scene", 1, 0, 1_000_000), (1, "scene", 1, 0, 2_000_000)]);
        let line = render(&s, [1_000_000_000, 1_000_000_000], 1.0, None).unwrap();
        assert!(line.contains("scene (compute queue) 2.00"), "{line}");
        let line = render(&s, [1_000_000_000, 0], 1.0, None).unwrap();
        assert!(!line.contains("compute queue"), "{line}");
        assert!(render(&s, [0, 0], 1.0, None).is_none());
    }

    #[test]
    fn more_than_the_top_are_summed_as_other() {
        let names: Vec<String> = (0..20).map(|i| format!("p{i:02}")).collect();
        let parts: Vec<(usize, &str, u32, u64, u64)> =
            names.iter().enumerate().map(|(i, n)| (0usize, n.as_str(), 1u32, 0u64, 1_000_000 * (20 - i as u64))).collect();
        let line = render(&sums_of(&parts), [1_000_000_000, 1_000_000_000], 1.0, None).unwrap();
        assert!(line.contains("in 20 kinds"), "{line}");
        assert!(line.contains("other, 6 kinds"), "{line}");
        assert!(line.contains("p00 20.00"), "{line}");
        assert!(!line.contains("p14 "), "{line}");
    }

    #[test]
    fn the_frames_own_figures_come_first() {
        let s = sums_of(&[(0, "scene", 1, 0, 1_000_000)]);
        let b = Beside { frame_ms: 37.7, busy_ms: 34.2, gap_in_ms: 2.5, gap_head_ms: 1.0 };
        let line = render(&s, [1_000_000_000, 1_000_000_000], 1.0, Some(b)).unwrap();
        assert!(line.contains("frame 37.70 ms, card busy 34.20, idle between lists 2.50, idle at the head 1.00;"), "{line}");
    }

    #[test]
    fn off_by_default_nothing_is_stamped_summed_or_reported() {
        // The test run has neither option set: no list takes a timestamp (no query heap is ever made),
        // the phases are not summed and the report has nothing to take.
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        if std::env::var_os("VIGILANTE_GPU_PASSES").is_some() || std::env::var_os("VIGILANTE_READINGS").is_some() {
            return;
        }
        assert!(!asked());
        assert!(!crate::cardzones::passes());
        assert!(!crate::readings::on());
        report(None, 30);
        assert!(SUMS.lock().unwrap().is_none());
    }

    #[test]
    fn nothing_summed_gives_no_line_and_a_zero_frame_count_does_not_divide_by_zero() {
        assert!(render(&Sums::default(), [1, 1], 5.0, None).is_none());
        let s = sums_of(&[(0, "scene", 1, 0, 1_000_000)]);
        assert!(render(&s, [1_000_000_000, 1_000_000_000], 0.0, None).unwrap().contains("scene 1.00"));
    }

    #[test]
    fn add_sums_stretches_between_neighbouring_stamps_and_ignores_short_tails() {
        let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
        // Three marks, four stamps; the last mark is cut short by a missing stamp.
        let t = [100, 300, 700];
        let items = [("a", 3u32), ("b", 5), ("c", 7)];
        {
            *SUMS.lock().unwrap() = None;
        }
        add(0, items.iter().copied(), &t);
        add(1, items.iter().copied().take(1), &t);
        let sums = SUMS.lock().unwrap().take().unwrap();
        assert_eq!(sums[0]["a"], Row { ticks: 200, draws: 3, stretches: 1 });
        assert_eq!(sums[0]["b"], Row { ticks: 400, draws: 5, stretches: 1 });
        assert!(!sums[0].contains_key("c"));
        assert_eq!(sums[1]["a"].ticks, 200);
    }
}
