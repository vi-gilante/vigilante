//! Opt-in experiments (all off by default) and the counters that let a play log say what each did.
//!
//! Every option here is a plain environment switch read once. With none set nothing in this module does
//! anything: each call site asks its own switch (one cached read) and takes the old path when it is off, and
//! [`second`] writes nothing. With one set, one `experiments:` line is written every [`LINE_SECONDS`] seconds
//! with what the options did in that interval, so a run with an option on and a run with it off can be
//! compared from their logs (together with the `readings` line, `VIGILANTE_READINGS=1`).
//!
//! The ideas come from reading a public fork's notes (see `docs/` of the repository for the account); the
//! designs and the code here are this repository's own.

// Each experiment's call site arrives in its own commit.
#![allow(dead_code)]

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Seconds between `experiments:` lines.
const LINE_SECONDS: u64 = 10;

/// A switch read once: `1`, `on`, `true` or `yes` is on, anything else off.
pub(crate) fn parse_on(v: &str) -> bool {
    matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes")
}

fn switch(name: &str, at: &OnceLock<bool>) -> bool {
    *at.get_or_init(|| {
        let on = std::env::var(name).is_ok_and(|v| parse_on(&v));
        if on {
            tracing::info!("experiments: {name} on");
        }
        on
    })
}

/// `VIGILANTE_VPROTECT_LOG=1`: count and time the write watch's `VirtualProtect` calls.
pub(crate) fn vprotect_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_VPROTECT_LOG", &ON) || vprotect_coalesce()
}

/// `VIGILANTE_VPROTECT_COALESCE=1`: the write watch changes the protection of adjoining blocks of aliases with
/// one call per run (`crate::watch`).
pub(crate) fn vprotect_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_VPROTECT_COALESCE", &ON)
}

/// `VIGILANTE_BARRIER_SUBSUME=1`: [`crate::barriers`] drops a global barrier of a call that another global
/// barrier of the same call covers.
pub(crate) fn barrier_subsume() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_BARRIER_SUBSUME", &ON)
}

/// `VIGILANTE_PIPELINE_MANIFEST_SKIP=1`: start-up pipelines whose blob is on disk are not described again.
pub(crate) fn manifest_skip() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_PIPELINE_MANIFEST_SKIP", &ON)
}

/// `VIGILANTE_BLOB_EARLY_SCAN=1`: the blob folder is listed on a thread of its own while the device is made.
pub(crate) fn blob_early_scan() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_BLOB_EARLY_SCAN", &ON)
}

/// `VIGILANTE_FED_SOURCE_ORDER=1`: the fed heap's copies lock the source pages they touch.
pub(crate) fn fed_source_order() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    switch("VIGILANTE_FED_SOURCE_ORDER", &ON)
}

/// What `VIGILANTE_RECORD_PRIORITY` asks for: the Windows thread priority value (`SetThreadPriority`'s) the
/// title's recording threads are given, `None` when off.
///
/// `1`, `on`, `true`, `yes` and `time-critical` are 15 (TIME_CRITICAL); `highest` is 2; `above` is 1; anything
/// else, including `0` and unset, is off.
pub(crate) fn priority_for(value: &str) -> Option<i32> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" | "time-critical" | "timecritical" => Some(15),
        "highest" => Some(2),
        "above" | "above-normal" => Some(1),
        _ => None,
    }
}

/// The recording threads' priority, read once.
pub(crate) fn record_priority() -> Option<i32> {
    static PRIORITY: OnceLock<Option<i32>> = OnceLock::new();
    *PRIORITY.get_or_init(|| {
        let p = std::env::var("VIGILANTE_RECORD_PRIORITY").ok().and_then(|v| priority_for(&v));
        if let Some(p) = p {
            tracing::info!("experiments: VIGILANTE_RECORD_PRIORITY on (thread priority {p})");
        }
        p
    })
}

/// A thread's priority raised through `set` (the call that changes it; a fake in tests): `(applied, before)`.
/// Nothing is done when `wanted` is `None` or the thread already has that priority or a higher one.
pub(crate) fn raise_with(
    wanted: Option<i32>,
    get: impl FnOnce() -> i32,
    set: impl FnOnce(i32) -> bool,
) -> Option<(bool, i32)> {
    let wanted = wanted?;
    let before = get();
    if before >= wanted {
        return None;
    }
    Some((set(wanted), before))
}

thread_local! {
    static RAISED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Called by the title's threads at each list reset: the first time on a thread, with
/// `VIGILANTE_RECORD_PRIORITY` set, raises that thread's priority.
#[inline]
pub(crate) fn recorder_thread() {
    let Some(wanted) = record_priority() else { return };
    if RAISED.with(|r| r.replace(true)) {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, SetThreadPriority};
        // SAFETY: the pseudo handle of the calling thread.
        let me = unsafe { GetCurrentThread() };
        // SAFETY: as above.
        let done = raise_with(Some(wanted), || unsafe { GetThreadPriority(me) }, |p| unsafe { SetThreadPriority(me, p) != 0 });
        match done {
            Some((true, before)) => {
                add(Counter::RecorderRaised, 1);
                tracing::info!("experiments: recording thread raised from priority {before} to {wanted}");
            }
            Some((false, _)) => add(Counter::RecorderFailed, 1),
            None => add(Counter::RecorderKept, 1),
        }
    }
}

/// One `VirtualProtect` call of the write watch (VIGILANTE_VPROTECT_LOG): to read-only or read-write, over
/// `blocks` blocks, taking `micros`.
pub(crate) fn vprotect_call(read_only: bool, blocks: usize, micros: u64) {
    add(Counter::VpCalls, 1);
    add(Counter::VpBlocks, blocks as u64);
    add(Counter::VpMicros, micros);
    add(if read_only { Counter::VpRo } else { Counter::VpRw }, 1);
}

/// The runs of adjoining numbers in `sorted` (ascending, no repeats) as `(first, end)`, end exclusive.
pub(crate) fn runs(sorted: &[usize]) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &n in sorted {
        match out.last_mut() {
            Some((_, end)) if *end == n => *end = n + 1,
            _ => out.push((n, n + 1)),
        }
    }
    out
}

/// What the lines count.
#[derive(Clone, Copy)]
#[repr(usize)]
pub(crate) enum Counter {
    RecorderRaised,
    RecorderFailed,
    RecorderKept,
    BarrierCalls,
    BarrierEntries,
    BarrierSubsumed,
    VpCalls,
    VpBlocks,
    VpMicros,
    VpRo,
    VpRw,
    VpAliasRuns,
    VpAliasCoalesced,
    ManifestSeen,
    ManifestSkipped,
    BlobScanMicros,
    BlobScanFiles,
    FedLocks,
    FedLockMicros,
}
const COUNTERS: usize = 19;
static TOTAL: [AtomicU64; COUNTERS] = [const { AtomicU64::new(0) }; COUNTERS];

#[inline]
pub(crate) fn add(c: Counter, n: u64) {
    TOTAL[c as usize].fetch_add(n, Relaxed);
}

fn get(c: Counter) -> u64 {
    TOTAL[c as usize].load(Relaxed)
}

/// Whether any option of this module is on.
pub(crate) fn any_on() -> bool {
    record_priority().is_some()
        || barrier_subsume()
        || vprotect_log()
        || manifest_skip()
        || blob_early_scan()
        || fed_source_order()
}

/// The text of one line from counter values `now` and the values `last` at the previous line, for the options
/// that are on (`on`: recorder, barrier, vprotect, vprotect coalesce, manifest, blob, fed).
fn describe(now: &[u64; COUNTERS], last: &[u64; COUNTERS], on: [bool; 7], frames: u64) -> String {
    use Counter::*;
    let d = |c: Counter| now[c as usize].saturating_sub(last[c as usize]);
    let mut parts = vec![format!("{frames} frames")];
    if on[0] {
        parts.push(format!(
            "record priority: {} threads raised in all, {} failed, {} already at or above",
            now[RecorderRaised as usize], now[RecorderFailed as usize], now[RecorderKept as usize],
        ));
    }
    if on[1] {
        parts.push(format!(
            "barrier subsume: {} calls, {} entries, {} dropped",
            d(BarrierCalls),
            d(BarrierEntries),
            d(BarrierSubsumed),
        ));
    }
    if on[2] {
        let calls = d(VpCalls);
        parts.push(format!(
            "VirtualProtect: {calls} calls ({} read-only, {} read-write), {} blocks, {:.1} ms in all, {:.1} us a call",
            d(VpRo),
            d(VpRw),
            d(VpBlocks),
            d(VpMicros) as f64 / 1000.0,
            d(VpMicros) as f64 / calls.max(1) as f64,
        ));
    }
    if on[3] {
        parts.push(format!(
            "alias coalesce: {} runs made one call each for {} blocks",
            d(VpAliasRuns),
            d(VpAliasCoalesced),
        ));
    }
    if on[4] {
        parts.push(format!(
            "manifest: {} entries seen, {} skipped (blob on disk) in all",
            now[ManifestSeen as usize], now[ManifestSkipped as usize],
        ));
    }
    if on[5] {
        parts.push(format!(
            "blob scan: {} files in {:.1} ms (once)",
            now[BlobScanFiles as usize],
            now[BlobScanMicros as usize] as f64 / 1000.0,
        ));
    }
    if on[6] {
        parts.push(format!("fed heap: {} source locks, {:.1} ms waiting", d(FedLocks), d(FedLockMicros) as f64 / 1000.0));
    }
    format!("experiments: {}", parts.join("; "))
}

/// Once a second from the frame report: every [`LINE_SECONDS`] seconds, a line with what the options did.
pub(crate) fn second(frames: u64) {
    static LAST: std::sync::Mutex<Option<(std::time::Instant, [u64; COUNTERS])>> = std::sync::Mutex::new(None);
    if !any_on() {
        return;
    }
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let (at, before) = last.get_or_insert((now, [0; COUNTERS]));
    if now.duration_since(*at).as_secs() < LINE_SECONDS {
        return;
    }
    let values: [u64; COUNTERS] = std::array::from_fn(|i| TOTAL[i].load(Relaxed));
    let on = [
        record_priority().is_some(),
        barrier_subsume(),
        vprotect_log(),
        vprotect_coalesce(),
        manifest_skip(),
        blob_early_scan(),
        fed_source_order(),
    ];
    tracing::info!("{}", describe(&values, before, on, frames));
    *last = Some((now, values));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priorities_by_name() {
        for off in ["", "0", "off", "no", "false", "junk", " "] {
            assert_eq!(priority_for(off), None, "{off:?}");
        }
        for on in ["1", "on", "TRUE", " yes ", "time-critical"] {
            assert_eq!(priority_for(on), Some(15), "{on:?}");
        }
        assert_eq!(priority_for("highest"), Some(2));
        assert_eq!(priority_for("above"), Some(1));
    }

    #[test]
    fn raising_uses_the_fake_calls_only_when_it_helps() {
        use std::cell::Cell;
        // Off: neither call is made.
        let called = Cell::new(0);
        assert_eq!(
            raise_with(None, || { called.set(called.get() + 1); 0 }, |_| { called.set(called.get() + 1); true }),
            None
        );
        assert_eq!(called.get(), 0);
        // A normal thread is raised, and the old value reported.
        let set_to = Cell::new(None);
        let r = raise_with(Some(15), || 0, |p| { set_to.set(Some(p)); true });
        assert_eq!(r, Some((true, 0)));
        assert_eq!(set_to.get(), Some(15));
        // A failed change is reported as failed.
        assert_eq!(raise_with(Some(15), || 0, |_| false), Some((false, 0)));
        // A thread already as high is left alone (the set call is not made).
        let touched = Cell::new(false);
        assert_eq!(raise_with(Some(2), || 15, |_| { touched.set(true); true }), None);
        assert!(!touched.get());
    }

    #[test]
    fn runs_merge_only_adjoining_numbers() {
        assert_eq!(runs(&[]), []);
        assert_eq!(runs(&[5]), [(5, 6)]);
        assert_eq!(runs(&[1, 2, 3, 5, 6, 9]), [(1, 4), (5, 7), (9, 10)]);
        // A gap of one is a gap: nothing between is asked for.
        assert_eq!(runs(&[10, 12]), [(10, 11), (12, 13)]);
        // Every number is in exactly one run.
        let all: Vec<usize> = (0..50).filter(|n| n % 7 != 3).collect();
        let covered: Vec<usize> = runs(&all).into_iter().flat_map(|(a, b)| a..b).collect();
        assert_eq!(covered, all);
    }

    #[test]
    fn the_vprotect_line_gives_calls_blocks_and_time() {
        let mut now = [0u64; COUNTERS];
        now[Counter::VpCalls as usize] = 1000;
        now[Counter::VpBlocks as usize] = 1600;
        now[Counter::VpMicros as usize] = 25_000;
        now[Counter::VpRo as usize] = 400;
        now[Counter::VpRw as usize] = 600;
        let line = describe(&now, &[0; COUNTERS], [false, false, true, false, false, false, false], 10);
        assert!(line.contains("1000 calls (400 read-only, 600 read-write), 1600 blocks, 25.0 ms in all, 25.0 us a call"), "{line}");
    }

    #[test]
    fn the_line_names_only_what_is_on() {
        let mut now = [0u64; COUNTERS];
        now[Counter::BarrierCalls as usize] = 100;
        now[Counter::BarrierEntries as usize] = 400;
        now[Counter::BarrierSubsumed as usize] = 25;
        let line = describe(&now, &[0; COUNTERS], [false, true, false, false, false, false, false], 600);
        assert!(line.contains("25 dropped") && line.contains("600 frames"), "{line}");
        assert!(!line.contains("VirtualProtect") && !line.contains("manifest"), "{line}");
    }

    #[test]
    fn nothing_is_on_without_the_switches() {
        // (The test process sets none of them.)
        if std::env::var_os("VIGILANTE_RECORD_PRIORITY").is_none() && std::env::var_os("VIGILANTE_BARRIER_SUBSUME").is_none() {
            assert!(record_priority().is_none());
            assert!(!barrier_subsume());
        }
    }
}
