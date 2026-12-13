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
//! `VIGILANTE_GPU_PASSES_DETAIL` (also off by default) adds a stamp wherever the pipeline changes inside a phase, so
//! the phase's stretches split by pipeline, and every ten seconds one line a heavy phase lists the pipelines by ms
//! with the programs' hashes and names (`VIGILANTE_SHADER_NAMES`). Cost: one timestamp query per run of one pipeline,
//! up to a few thousand a frame in a heavy scene (the line says how many), none when it is off. Unnamed phases carry
//! what is known of them (`vg_game::phasehints`).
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

/// By (phase, pipeline), per host queue: the detail's sums.
pub(crate) type DetailSums = [HashMap<(String, String), Row>; 2];

static SUMS: Mutex<Option<Sums>> = Mutex::new(None);

/// What `VIGILANTE_GPU_PASSES_DETAIL` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DetailCfg {
    /// Pipelines listed for each phase.
    pub per_phase: usize,
    /// Phases listed (the heaviest of the window).
    pub phases: usize,
}

/// Pipelines a phase lists when the option is just on (`1`).
const DEFAULT_PER_PHASE: usize = 8;
/// Phases listed unless `VIGILANTE_GPU_PASSES_DETAIL_PHASES` says otherwise.
const DEFAULT_PHASES: usize = 3;
/// Seconds of the readings one detail window holds (a line a phase every this many seconds).
const WINDOW_SECS: u32 = 10;

/// `VIGILANTE_GPU_PASSES_DETAIL` (`value`) and `VIGILANTE_GPU_PASSES_DETAIL_PHASES` (`phases`) read: `None` when
/// the detail is off (unset, empty, 0, off, false, no). `1` or any word that is no number is "on" with the default
/// pipelines a phase; a number N of 2 and more is N pipelines a phase (at most 40).
pub(crate) fn parse_detail(value: Option<&str>, phases: Option<&str>) -> Option<DetailCfg> {
    let v = value?.trim().to_ascii_lowercase();
    if matches!(v.as_str(), "" | "0" | "off" | "false" | "no") {
        return None;
    }
    let per_phase = match v.parse::<usize>() {
        Ok(n) if n >= 2 => n.min(40),
        _ => DEFAULT_PER_PHASE,
    };
    let phases = phases.and_then(|p| p.trim().parse::<usize>().ok()).filter(|n| *n >= 1).map_or(DEFAULT_PHASES, |n| n.min(20));
    Some(DetailCfg { per_phase, phases })
}

/// What the detail asks for, read once from the environment; `None` when it is off. Needs the phases summed
/// ([`asked`]); the readings are turned on by that.
pub(crate) fn detail() -> Option<DetailCfg> {
    static CFG: std::sync::OnceLock<Option<DetailCfg>> = std::sync::OnceLock::new();
    *CFG.get_or_init(|| {
        if !asked() {
            return None;
        }
        parse_detail(
            std::env::var("VIGILANTE_GPU_PASSES_DETAIL").ok().as_deref(),
            std::env::var("VIGILANTE_GPU_PASSES_DETAIL_PHASES").ok().as_deref(),
        )
    })
}

/// What separates the phase from the pipeline in a detail mark's name (never in a phase's or a program's name).
const SEP: char = '\u{1f}';

/// A detail mark's name: the phase, then the pipeline's programs.
pub(crate) fn detail_name(phase: &str, pipeline: &str) -> String {
    let mut o = String::with_capacity(phase.len() + pipeline.len() + 1);
    o.push_str(phase);
    o.push(SEP);
    o.push_str(pipeline);
    o
}

/// The detail's window: the sums since its last line and the presents they cover.
#[derive(Default)]
struct Window {
    sums: DetailSums,
    frames: f64,
    seconds: u32,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

/// Notes the title's phase table gives no name for, by the phase's own text ("phase 67"), from the host.
static HINTS: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();

/// Registers what is known of the phases the title's table leaves unnamed (`vg_game::phasehints::hints`).
pub fn set_hints(hints: Vec<(String, String)>) {
    let _ = HINTS.set(hints.into_iter().collect());
}

/// A phase's name for the detail line: itself, and for an unnamed one what is known of it.
pub(crate) fn label(phase: &str, hints: Option<&HashMap<String, String>>) -> String {
    match hints.and_then(|h| h.get(phase)) {
        Some(note) => format!("{phase} ({note})"),
        None => phase.to_owned(),
    }
}

/// [`add`] on given sums: the phase's row (the phase part of a detail name, or the whole name), and with `detail`
/// the (phase, pipeline) row of a detail name.
fn add_into<'a>(
    sums: &mut Sums,
    mut detail: Option<&mut DetailSums>,
    queue: usize,
    items: impl Iterator<Item = (&'a str, u32)>,
    t: &[u64],
) {
    let q = queue.min(1);
    for (k, (name, draws)) in items.enumerate() {
        let (Some(&a), Some(&b)) = (t.get(k), t.get(k + 1)) else {
            break;
        };
        let ticks = b.saturating_sub(a);
        let (phase, pipe) = match name.split_once(SEP) {
            Some((phase, pipe)) => (phase, Some(pipe)),
            None => (name, None),
        };
        let map = &mut sums[q];
        let row = match map.get_mut(phase) {
            Some(row) => row,
            None => map.entry(phase.to_owned()).or_default(),
        };
        row.ticks += ticks;
        row.draws += u64::from(draws);
        // With the detail on a stretch is one run of one pipeline, so a phase's stretches are the stamps it took.
        row.stretches += 1;
        if let (Some(pipe), Some(d)) = (pipe, detail.as_deref_mut()) {
            let row = d[q].entry((phase.to_owned(), pipe.to_owned())).or_default();
            row.ticks += ticks;
            row.draws += u64::from(draws);
            row.stretches += 1;
        }
    }
}

/// A landed list's stretches: `items[k]` (name, draws and dispatches) ran from `t[k]` to `t[k + 1]` on `queue`.
/// A name made by [`detail_name`] is summed under its phase, and under its pipeline too when the detail is on.
pub(crate) fn add<'a>(queue: usize, items: impl Iterator<Item = (&'a str, u32)>, t: &[u64]) {
    let mut guard = SUMS.lock().unwrap_or_else(|e| e.into_inner());
    let sums = guard.get_or_insert_with(Default::default);
    if detail().is_some() {
        let mut window = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        let window = window.get_or_insert_with(Default::default);
        add_into(sums, Some(&mut window.sums), queue, items, t);
    } else {
        add_into(sums, None, queue, items, t);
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
    let Some(cfg) = detail() else {
        return;
    };
    let done = {
        let mut guard = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
        let window = guard.get_or_insert_with(Default::default);
        window.frames += f64::from(frames);
        window.seconds += 1;
        if window.seconds >= WINDOW_SECS { guard.take() } else { None }
    };
    if let Some(window) = done {
        let full = crate::cardzones::take_full();
        for line in render_detail(&window.sums, hz, window.frames, cfg, HINTS.get(), full) {
            tracing::info!("{line}");
        }
    }
}

/// The detail lines for `sums` over `frames` presents: one for each of the `cfg.phases` heaviest phases, each
/// with its `cfg.per_phase` heaviest pipelines as ms a frame (share of the phase, draws and dispatches, stretches
/// a frame), the rest as "other". `hz` as for [`render`]; `hints` name the unnamed phases; `full`: stamps lists
/// were too full to take since the last window (their work is in the last stretch of the list).
pub(crate) fn render_detail(
    sums: &DetailSums,
    hz: [u64; 2],
    frames: f64,
    cfg: DetailCfg,
    hints: Option<&HashMap<String, String>>,
    full: u64,
) -> Vec<String> {
    use std::fmt::Write;
    let frames = frames.max(1.0);
    // phase (with the queue's tag) -> its pipelines as (name, ms, row).
    let mut phases: HashMap<String, Vec<(String, f64, Row)>> = HashMap::new();
    for (queue, map) in sums.iter().enumerate() {
        if hz[queue] == 0 {
            continue;
        }
        let tag = ["", " (compute queue)"][queue];
        for ((phase, pipe), row) in map {
            let ms = row.ticks as f64 * 1e3 / hz[queue] as f64 / frames;
            phases.entry(format!("{phase}{tag}")).or_default().push((pipe.clone(), ms, *row));
        }
    }
    let mut order: Vec<(String, f64)> = phases.iter().map(|(k, v)| (k.clone(), v.iter().map(|p| p.1).sum())).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut lines = Vec::new();
    for (n, (key, total)) in order.iter().take(cfg.phases).enumerate() {
        let mut pipes = phases.remove(key).unwrap_or_default();
        pipes.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        // The label of an unnamed phase is looked up by its own text, without the queue's tag.
        let (bare, tag) = key.strip_suffix(" (compute queue)").map_or((key.as_str(), ""), |b| (b, " (compute queue)"));
        let stamps: f64 = pipes.iter().map(|p| p.2.stretches as f64).sum::<f64>() / frames;
        let mut o = String::with_capacity(900);
        let _ = write!(
            o,
            "gpu passes detail (VIGILANTE_GPU_PASSES_DETAIL) per frame over {frames:.0} frames: {}{tag} {total:.2} ms in {} \
             pipelines, {stamps:.0} stamps a frame there",
            label(bare, hints),
            pipes.len()
        );
        if n == 0 && full > 0 {
            let _ = write!(o, "; {full} stamps not taken (a list was full)");
        }
        let _ = write!(o, "; top {} by ms (share of the phase, draws+dispatches, stretches):", cfg.per_phase.min(pipes.len()));
        let share = |ms: f64| if *total > 0.0 { 100.0 * ms / *total } else { 0.0 };
        for (name, ms, row) in pipes.iter().take(cfg.per_phase) {
            let _ = write!(
                o,
                " {name} {ms:.2} ({:.0}%, {:.0}, {:.1});",
                share(*ms),
                row.draws as f64 / frames,
                row.stretches as f64 / frames
            );
        }
        if pipes.len() > cfg.per_phase {
            let rest = &pipes[cfg.per_phase..];
            let ms: f64 = rest.iter().map(|r| r.1).sum();
            let draws: f64 = rest.iter().map(|r| r.2.draws as f64).sum::<f64>() / frames;
            let _ = write!(o, " other, {} pipelines {ms:.2} ({:.0}%, {draws:.0});", rest.len(), share(ms));
        }
        lines.push(o);
    }
    lines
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

    const HZ: [u64; 2] = [1_000_000_000, 1_000_000_000];
    const CFG: DetailCfg = DetailCfg { per_phase: 2, phases: 2 };

    /// A detail window from (queue, phase, pipeline, draws, ticks) stretches, through `add_into` as a landing would.
    fn detail_of(parts: &[(usize, &str, &str, u32, u64)]) -> (Sums, DetailSums) {
        let mut sums = Sums::default();
        let mut detail = DetailSums::default();
        for &(q, phase, pipe, draws, ticks) in parts {
            let name = detail_name(phase, pipe);
            add_into(&mut sums, Some(&mut detail), q, [(name.as_str(), draws)].into_iter(), &[0, ticks]);
        }
        (sums, detail)
    }

    #[test]
    fn detail_marks_sum_under_their_phase_and_under_their_pipeline() {
        let (sums, detail) = detail_of(&[
            (0, "phase 1: lighting", "draws: vertex aa + pixel bb", 10, 3_000_000),
            (0, "phase 1: lighting", "draws: vertex aa + pixel bb", 5, 1_000_000),
            (0, "phase 1: lighting", "compute cc", 1, 2_000_000),
        ]);
        // The phase table is the same as without the detail: one row by the phase's own name.
        assert_eq!(sums[0]["phase 1: lighting"], Row { ticks: 6_000_000, draws: 16, stretches: 3 });
        assert_eq!(detail[0][&("phase 1: lighting".to_owned(), "draws: vertex aa + pixel bb".to_owned())].ticks, 4_000_000);
        assert_eq!(detail[0].len(), 2);
        // The plain table line still prints the phase alone, with no separator in it.
        let line = render(&sums, HZ, 1.0, None).unwrap();
        assert!(line.contains("phase 1: lighting 6.00 (100%"), "{line}");
        assert!(!line.contains(SEP), "{line}");
    }

    #[test]
    fn a_name_without_a_separator_never_enters_the_detail() {
        let mut sums = Sums::default();
        let mut detail = DetailSums::default();
        add_into(&mut sums, Some(&mut detail), 0, [("layer: the present's copy", 0u32)].into_iter(), &[0, 5]);
        assert_eq!(sums[0]["layer: the present's copy"].ticks, 5);
        assert!(detail[0].is_empty());
        // And with the detail off nothing is kept for it even from a detail name.
        let name = detail_name("phase 2", "p");
        add_into(&mut sums, None, 0, [(name.as_str(), 1u32)].into_iter(), &[0, 7]);
        assert_eq!(sums[0]["phase 2"].ticks, 7);
    }

    #[test]
    fn detail_lines_order_phases_and_pipelines_by_ms_with_shares_and_other() {
        let (_, d) = detail_of(&[
            (0, "phase 1: lighting", "A", 100, 6_000_000),
            (0, "phase 1: lighting", "B", 40, 3_000_000),
            (0, "phase 1: lighting", "C", 10, 1_000_000),
            (0, "phase 11: scene, water", "W", 20, 3_000_000),
            (0, "phase 21: paraboloid shadows", "S", 5, 1_000_000),
        ]);
        // Two frames: ms a frame are half the ticks in ms.
        let lines = render_detail(&d, HZ, 2.0, CFG, None, 0);
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("phase 1: lighting 5.00 ms in 3 pipelines, 2 stamps a frame there"), "{}", lines[0]);
        assert!(lines[0].contains("top 2 by ms"), "{}", lines[0]);
        assert!(lines[0].find(" A 3.00 (60%, 50, 0.5);").unwrap() < lines[0].find(" B 1.50 (30%, 20, 0.5);").unwrap(), "{}", lines[0]);
        assert!(lines[0].contains("other, 1 pipelines 0.50 (10%, 5);"), "{}", lines[0]);
        assert!(lines[1].contains("phase 11: scene, water 1.50 ms in 1 pipelines"), "{}", lines[1]);
        assert!(!lines[1].contains("other"), "{}", lines[1]);
        // The third phase is not listed.
        assert!(!lines.iter().any(|l| l.contains("paraboloid")));
    }

    #[test]
    fn an_unnamed_phase_is_listed_with_what_is_known_of_it_and_a_guess_is_called_one() {
        let (_, d) = detail_of(&[(0, "phase 67", "draws: vertex 11 + pixel 22", 9, 4_000_000), (0, "phase 5", "x", 1, 1_000)]);
        let names: &[(u32, &str)] = &[(66, "g-buffer, first"), (69, "g-buffer, batch lod")];
        let hints: HashMap<String, String> = [("phase 67".to_owned(), "unnamed, between 66: g-buffer, first and 69: g-buffer, batch lod; guess: x".to_owned())]
            .into_iter()
            .collect();
        let _ = names;
        let lines = render_detail(&d, HZ, 1.0, CFG, Some(&hints), 0);
        assert!(lines[0].contains("phase 67 (unnamed, between 66: g-buffer, first and 69: g-buffer, batch lod; guess: x) 4.00 ms"), "{}", lines[0]);
        // Without a hint the plain text stays, and a phase with no note gets nothing added.
        assert!(lines[1].contains(": phase 5 0.00 ms") || lines[1].contains("phase 5 0.00"), "{}", lines[1]);
        assert_eq!(label("phase 67", None), "phase 67");
    }

    #[test]
    fn the_compute_queue_phase_is_listed_apart_unknown_clock_left_out_and_full_lists_are_told() {
        let (_, d) = detail_of(&[(0, "phase 1", "A", 1, 2_000_000), (1, "phase 1", "A", 1, 1_000_000)]);
        let lines = render_detail(&d, HZ, 1.0, DetailCfg { per_phase: 3, phases: 5 }, None, 12);
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("gpu passes detail"), "{}", lines[0]);
        assert!(lines[0].contains("12 stamps not taken (a list was full)"), "{}", lines[0]);
        assert!(lines[1].contains("phase 1 (compute queue) 1.00 ms"), "{}", lines[1]);
        assert!(!lines[1].contains("not taken"));
        assert_eq!(render_detail(&d, [HZ[0], 0], 1.0, CFG, None, 0).len(), 1);
        assert!(render_detail(&DetailSums::default(), HZ, 1.0, CFG, None, 0).is_empty());
    }

    #[test]
    fn the_option_reads_one_as_the_default_a_number_as_the_count_and_off_as_none() {
        let d = |v: Option<&str>, p: Option<&str>| parse_detail(v, p);
        assert_eq!(d(None, None), None);
        for off in ["", "0", "off", "False", " no "] {
            assert_eq!(d(Some(off), None), None, "{off}");
        }
        assert_eq!(d(Some("1"), None), Some(DetailCfg { per_phase: 8, phases: 3 }));
        assert_eq!(d(Some("yes"), None), Some(DetailCfg { per_phase: 8, phases: 3 }));
        assert_eq!(d(Some("12"), Some("5")), Some(DetailCfg { per_phase: 12, phases: 5 }));
        assert_eq!(d(Some("500"), Some("0")), Some(DetailCfg { per_phase: 40, phases: 3 }));
    }

    #[test]
    fn with_the_option_off_no_detail_stamp_is_asked_for_and_the_list_keeps_its_phase_limit() {
        // The test run has none of the options set: the detail is off, so `pass` marks by phase only
        // (cardzones::passes_detail() is false) and no query heap is sized for the detail's marks.
        if std::env::var_os("VIGILANTE_GPU_PASSES_DETAIL").is_some() || std::env::var_os("VIGILANTE_GPU_PASSES").is_some() {
            return;
        }
        assert!(detail().is_none());
        assert!(!crate::cardzones::passes_detail());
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
