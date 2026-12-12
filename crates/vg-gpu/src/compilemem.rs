//! What the driver's shader compiler takes while the title loads, and the number of compiles
//! allowed at once, which follows from it.
//!
//! Ported from Darner's `compilemem`. It sits on the one path every driver compile takes
//! (`pipeline::blobs::pipeline`) and reads the system's figures through `crate::memguard`.
//!
//! The driver compiles inside our process, on the pipeline workers' threads, and a large program
//! takes gigabytes. With a dozen workers compiling together the NVIDIA compiler can find no memory
//! and end the process (`ptxas fatal: Memory allocation failure`). A compile in a driver library
//! cannot be caught, so it must not *start* unless the memory is there: it starts only when the
//! commit the PC can still promise, less what the compiles already running are expected to take,
//! stays above the commit floor (`crate::memguard`, 4096 MB, the hard limit).
//!
//! The expected cost of a compile is learned. Each compile is measured by the process's private
//! bytes (sampled four times a second while any compile runs, so the peak is seen, not the figure
//! after the compiler has freed its scratch memory) above the baseline `max(private_at_start,
//! private_now)`, shared among the compiles that overlapped it. Until a few are measured the guess
//! is 1 GB. The floor of free physical memory (1024 MB) is soft: under it compiles go one at a
//! time and none is refused for that; at least one always runs, so loading progresses.
//!
//! A compile that is not let start waits, for the ones running to end and for the PC's memory to
//! come back (other programs come and go; Windows grows its pagefile). A pipeline worker waits up
//! to [`WAIT_WORKER`], any other thread (one the title may be waiting on) up to [`WAIT_OTHER`];
//! then the compile is refused and the pipeline is not made, which loses its draws for the run
//! but keeps the process alive. (Darner makes such a pipeline again later; larp's pipeline
//! queue records a pipeline that was not made as final, so a long wait stands in for that.)
//!
//! `VIGILANTE_COMPILE_MEMORY=0` leaves the admission out (compiles are still measured and logged).
//!
//! shortcut: the private bytes of the process are the process's, not the compile's. Persistent
//! allocations that stay committed when the compile ends are excluded by taking
//! `max(private_at_start, private_now)` as the baseline; transient allocations made and freed by
//! another thread inside the same compile window are still counted, which errs towards a dearer
//! compile, the safe side.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

use crate::memguard::{Figures, Floors, Verdict};

const MB: u64 = 1 << 20;

/// What a compile is expected to take before any is measured.
pub(crate) const FIRST_GUESS: u64 = 1 << 30;
/// The learned figure stays between these.
const LEAST: u64 = 256 * MB;
const MOST: u64 = 6 << 30;
/// Compiles measured before the guess gives way to the measured figure.
const TRUSTED_AFTER: u64 = 4;
/// How often the process's memory is looked at (milliseconds).
const SAMPLE_MS: u64 = 250;
/// The log line comes this often while compiles run or have started.
const LINE_MS: u64 = 5_000;
/// How long a compile waits to be let start before it is refused: a pipeline worker (nothing
/// waits on it but the queue), and any other thread.
const WAIT_WORKER: Duration = Duration::from_secs(60);
const WAIT_OTHER: Duration = Duration::from_secs(8);

/// Whether compiles are admitted by memory (`VIGILANTE_COMPILE_MEMORY`, on).
fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("VIGILANTE_COMPILE_MEMORY")
            .or_else(|_| std::env::var("DARNER_COMPILE_MEMORY"))
            .map_or(true, |v| v != "0");
        tracing::info!(
            on,
            "compile memory: a driver compile starts only while the PC's commit, less what the compiles running are expected to take (first guess {} MB each, then learned), stays over the commit floor; under the soft floor of free memory they go one at a time (VIGILANTE_COMPILE_MEMORY=0 turns it off)",
            FIRST_GUESS >> 20
        );
        on
    })
}

/// What compiles are expected to take, from what they took.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Estimator {
    samples: u64,
    /// Running average of the measured figures.
    mean: f64,
    /// The biggest lately: it falls by a twentieth with each new sample.
    peak: f64,
}

impl Estimator {
    pub(crate) fn record(&mut self, bytes: u64) {
        let b = bytes as f64;
        self.samples += 1;
        self.mean = if self.samples == 1 { b } else { self.mean * 0.8 + b * 0.2 };
        self.peak = (self.peak * 0.95).max(b);
    }

    /// Bytes one compile is expected to take.
    pub(crate) fn expected(&self) -> u64 {
        if self.samples < TRUSTED_AFTER {
            // Not trusted yet: the guess, or a bigger one already seen.
            return FIRST_GUESS.max(self.peak as u64).min(MOST);
        }
        ((self.mean * 1.5).max(self.peak * 0.5) as u64).clamp(LEAST, MOST)
    }
}

/// Whether one more compile may start. `running` compiles are in progress, each expected to take
/// `expected` bytes that the system's free figures may not show yet: they are taken off before
/// the floors are applied. With none running only the floors are asked, so a compile always goes
/// ahead where the PC itself has room.
pub(crate) fn admit(figures: Option<Figures>, floors: Floors, running: usize, expected: u64) -> Verdict {
    crate::memguard::decide((running as u64).saturating_mul(expected), figures, floors)
}

/// One compile in progress.
struct Running {
    id: u64,
    name: String,
    private_at_start: u64,
    peak_private: u64,
    /// The most compiles that ran with this one (itself included).
    overlap: u64,
}

#[derive(Default)]
struct State {
    running: Vec<Running>,
    next_id: u64,
    estimator: Estimator,
    started: u64,
    finished: u64,
    most_at_once: u64,
    /// Compiles that had to wait to be let start, and for how long.
    waited: u64,
    waited_ms: u64,
    /// Compiles refused after waiting.
    refused: u64,
    /// The biggest compiles measured: (bytes, program name).
    biggest: Vec<(u64, String)>,
    started_since_line: u64,
}

impl State {
    /// Admits a compile if the rule says so; the figures are the system's now. Returns the
    /// verdict and, if admitted, the compile's id.
    fn try_start(
        &mut self,
        name: &str,
        figures: Option<Figures>,
        floors: Floors,
        private: u64,
        gated: bool,
    ) -> (Verdict, u64) {
        let mut verdict =
            if gated { admit(figures, floors, self.running.len(), self.estimator.expected()) } else { Verdict::Allow };
        // Short of free physical memory (a soft floor): compiles go one at a time, never refused
        // for that alone.
        if verdict == Verdict::Throttle && self.running.is_empty() {
            verdict = Verdict::Allow;
        }
        let id = self.next_id;
        if verdict == Verdict::Allow {
            self.next_id += 1;
            self.started += 1;
            self.started_since_line += 1;
            self.running.push(Running { id, name: name.to_owned(), private_at_start: private, peak_private: private, overlap: 1 });
            let n = self.running.len() as u64;
            self.most_at_once = self.most_at_once.max(n);
            for r in &mut self.running {
                r.overlap = r.overlap.max(n);
            }
        }
        (verdict, id)
    }

    /// A compile ended: what it took is measured and learned. Returns it.
    fn finish(&mut self, id: u64, private_now: u64) -> Option<u64> {
        let at = self.running.iter().position(|r| r.id == id)?;
        let r = self.running.swap_remove(at);
        self.finished += 1;
        let peak = r.peak_private.max(private_now);
        // Compiler scratch memory is transient and released when the driver returns, whereas
        // concurrent persistent allocations remain committed at `private_now`. Measuring above
        // `max(private_at_start, private_now)` isolates the transient spike without billing
        // persistent growth or overcounting unrelated frees below `private_at_start`.
        let baseline = r.private_at_start.max(private_now);
        let took = peak.saturating_sub(baseline) / r.overlap.max(1);
        self.estimator.record(took);
        self.biggest.push((took, r.name));
        self.biggest.sort_by_key(|b| std::cmp::Reverse(b.0));
        self.biggest.truncate(3);
        Some(took)
    }

    fn sample(&mut self, private: u64) {
        for r in &mut self.running {
            r.peak_private = r.peak_private.max(private);
        }
    }
}

struct Gate {
    state: Mutex<State>,
    changed: Condvar,
}

fn gate() -> &'static Gate {
    static GATE: OnceLock<Gate> = OnceLock::new();
    static SAMPLER: Once = Once::new();
    let g = GATE.get_or_init(|| Gate { state: Mutex::new(State::default()), changed: Condvar::new() });
    SAMPLER.call_once(|| {
        if let Err(e) = std::thread::Builder::new().name("larp-compile-memory".into()).spawn(sampler) {
            tracing::warn!(error = %e, "no compile memory sampler");
        }
    });
    g
}

/// A compile that may run; dropping it (the compile is over, made or not) measures it and lets a
/// waiting one start.
pub(crate) struct Permit {
    id: u64,
}

impl Drop for Permit {
    fn drop(&mut self) {
        let g = gate();
        let private = process_memory().private;
        g.state.lock().unwrap_or_else(|e| e.into_inner()).finish(self.id, private);
        g.changed.notify_all();
    }
}

/// Whether the current thread is one of the pipeline workers (`larp-pipelines-<n>`), not the
/// listing or progress threads that share the prefix.
fn on_worker() -> bool {
    std::thread::current().name().and_then(|n| n.strip_prefix("larp-pipelines-")).is_some_and(|rest| {
        !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Asks to start a driver compile of the program `name`. `Some`: go ahead, and hold the permit
/// for the compile's length. `None`: refused for the PC's memory after waiting (the maker is
/// told through `crate::memguard`).
pub(crate) fn begin(name: &str) -> Option<Permit> {
    let g = gate();
    let floors = crate::memguard::floors();
    let gated = on();
    let patience = if on_worker() { WAIT_WORKER } else { WAIT_OTHER };
    let began = Instant::now();
    let mut waited = false;
    let mut state = g.state.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        let figures = crate::memguard::figures_now();
        let private = process_memory().private;
        let (verdict, id) = state.try_start(name, figures, floors, private, gated);
        if verdict == Verdict::Allow {
            if waited {
                state.waited += 1;
                state.waited_ms += began.elapsed().as_millis() as u64;
            }
            return Some(Permit { id });
        }
        if began.elapsed() >= patience && verdict.refuses() {
            // Out of patience and the commit is still short: the compile would end the process
            // if the driver found no memory, so it is not made. (Short of free physical memory
            // only, it goes on at its turn, one at a time, as above.)
            state.waited += 1;
            state.waited_ms += began.elapsed().as_millis() as u64;
            state.refused += 1;
            drop(state);
            crate::memguard::refuse_compile(name, verdict, figures);
            return None;
        }
        waited = true;
        // Woken when a compile ends; looked at again after a short while in any case (other
        // programs on the PC come and go, and Windows grows its pagefile).
        state = g.changed.wait_timeout(state, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
    }
}

/// The process's memory: private bytes (committed, ours alone) and the working set.
#[derive(Clone, Copy, Default)]
pub(crate) struct Process {
    pub(crate) private: u64,
    pub(crate) working: u64,
}

pub(crate) fn process_memory() -> Process {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain data the call fills in.
    let mut c: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
    c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: our own process and a sized structure (the extended one starts with the plain one,
    // which the call takes by pointer and size).
    let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) } != 0;
    if ok { Process { private: c.PrivateUsage as u64, working: c.WorkingSetSize as u64 } } else { Process::default() }
}

/// Looks at the process's memory while compiles run, and says in the log what the compiles take.
fn sampler() {
    let mut last_line = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(SAMPLE_MS));
        let g = gate();
        let active = !g.state.lock().unwrap_or_else(|e| e.into_inner()).running.is_empty();
        if active {
            let private = process_memory().private;
            g.state.lock().unwrap_or_else(|e| e.into_inner()).sample(private);
        }
        if last_line.elapsed() >= Duration::from_millis(LINE_MS) {
            last_line = Instant::now();
            line(g);
        }
    }
}

/// What the compiles and the PC's memory were at a slow frame ([`crate::host`]'s "slow frame"
/// line): the compiles running, the PC's free memory, and the process's working set against its
/// private memory (a working set far under it means the OS has paged the process out).
pub(crate) fn spike_context() -> String {
    let running = gate().state.try_lock().map_or(0, |s| s.running.len());
    let p = process_memory();
    let free = crate::memguard::memory_status().map_or(0, |m| m.ullAvailPhys >> 20);
    format!(
        "{running} driver compiles running, PC free {free} MB, process working set {} MB of {} MB private",
        p.working >> 20,
        p.private >> 20,
    )
}

/// The live frame stream's sample ([`crate::livelog`]): compiles running, the PC's free memory
/// (MB), the process's working set and private memory (MB).
pub(crate) fn live_sample() -> (usize, u64, u64, u64) {
    let running = gate().state.try_lock().map_or(0, |s| s.running.len());
    let p = process_memory();
    let free = crate::memguard::memory_status().map_or(0, |m| m.ullAvailPhys >> 20);
    (running, free, p.working >> 20, p.private >> 20)
}

static LINES: AtomicU64 = AtomicU64::new(0);

fn line(g: &Gate) {
    let text = {
        let mut s = g.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.running.is_empty() && s.started_since_line == 0 {
            return;
        }
        s.started_since_line = 0;
        let biggest: Vec<String> = s.biggest.iter().map(|(b, n)| format!("{n} {} MB", b >> 20)).collect();
        format!(
            "{} running (most at once {}), {} started, {} finished, {} waited to start ({} ms in all), {} refused after waiting; \
             one is expected to take {} MB (first guess {} MB; learned from {}: the mean {} MB, the biggest lately {} MB); \
             biggest measured: {}",
            s.running.len(),
            s.most_at_once,
            s.started,
            s.finished,
            s.waited,
            s.waited_ms,
            s.refused,
            s.estimator.expected() >> 20,
            FIRST_GUESS >> 20,
            s.estimator.samples,
            (s.estimator.mean as u64) >> 20,
            (s.estimator.peak as u64) >> 20,
            if biggest.is_empty() { "none yet".to_owned() } else { biggest.join(", ") },
        )
    };
    let p = process_memory();
    let sys = crate::memguard::figures_now();
    let mb = |b: u64| b >> 20;
    let n = LINES.fetch_add(1, Ordering::Relaxed) + 1;
    tracing::info!(
        n,
        "compile memory: process {} MB private, {} MB in memory; the PC has {} MB free and {} MB left to commit; compiles: {text}",
        mb(p.private),
        mb(p.working),
        sys.map_or(0, |f| mb(f.free_physical)),
        sys.map_or(0, |f| mb(f.free_commit)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    fn figures(free_physical: u64, free_commit: u64) -> Option<Figures> {
        Some(Figures { physical: 31 * GB, free_physical, free_commit })
    }

    fn floors() -> Floors {
        crate::memguard::floors_of(None, None)
    }

    fn start(s: &mut State, name: &str, f: Option<Figures>, private: u64) -> Verdict {
        s.try_start(name, f, floors(), private, true).0
    }

    #[test]
    fn the_first_guess_is_one_gb_until_four_are_measured() {
        let mut e = Estimator::default();
        assert_eq!(e.expected(), GB);
        for _ in 0..3 {
            e.record(100 * MB);
        }
        assert_eq!(e.expected(), GB, "three small ones do not lower a guess");
        e.record(100 * MB);
        assert_eq!(e.expected(), LEAST, "measured, and not under the least");
        let mut big = Estimator::default();
        for _ in 0..4 {
            big.record(2 * GB);
        }
        assert_eq!(big.expected(), 3 * GB, "the mean and a half");
    }

    #[test]
    fn a_big_compile_raises_the_expectation_at_once() {
        let mut e = Estimator::default();
        e.record(3 * GB);
        assert_eq!(e.expected(), 3 * GB);
        e.record(100 * GB);
        assert_eq!(e.expected(), MOST, "never past the most");
    }

    #[test]
    fn the_running_compiles_are_counted_against_the_commit_floor() {
        let mut s = State::default();
        // Commit 7 GB left, floor 4 GB, a compile expected at 1 GB.
        let f = figures(20 * GB, 7 * GB);
        assert_eq!(start(&mut s, "a", f, 0), Verdict::Allow);
        assert_eq!(start(&mut s, "b", f, 0), Verdict::Allow, "7 - 1 = 6, over the floor");
        assert_eq!(start(&mut s, "c", f, 0), Verdict::Allow, "7 - 2 = 5");
        assert_eq!(start(&mut s, "d", f, 0), Verdict::Allow, "7 - 3 = 4, on the floor");
        assert_eq!(start(&mut s, "e", f, 0), Verdict::Commit, "7 - 4 = 3, under it");
        assert_eq!(s.running.len(), 4);
    }

    #[test]
    fn with_none_running_the_floors_alone_decide() {
        let mut s = State::default();
        assert_eq!(start(&mut s, "a", figures(20 * GB, 3 * GB), 0), Verdict::Commit, "the PC is short itself");
        assert!(s.running.is_empty());
        assert_eq!(start(&mut s, "a", figures(20 * GB, 5 * GB), 0), Verdict::Allow);
    }

    #[test]
    fn short_of_free_memory_compiles_go_one_at_a_time_and_none_is_refused() {
        let mut s = State::default();
        let f = figures(GB / 2, 40 * GB);
        assert_eq!(start(&mut s, "a", f, 0), Verdict::Allow, "the first always goes");
        let second = start(&mut s, "b", f, 0);
        assert_eq!(second, Verdict::Throttle, "the second waits for the first");
        assert!(!second.refuses());
    }

    #[test]
    fn a_finished_compile_is_measured_above_its_baseline_and_shared_by_those_it_overlapped() {
        let mut s = State::default();
        let f = figures(20 * GB, 40 * GB);
        start(&mut s, "a", f, 10 * GB);
        start(&mut s, "b", f, 10 * GB);
        s.sample(14 * GB);
        // Two overlapped, 4 GB above the baseline: 2 GB each.
        assert_eq!(s.finish(0, 10 * GB), Some(2 * GB));
        assert_eq!(s.finish(1, 10 * GB), Some(2 * GB));
        assert_eq!(s.finish(7, 0), None, "an unknown compile");
        assert_eq!(s.estimator.samples, 2);
    }

    #[test]
    fn only_pipeline_workers_are_workers() {
        let named = |name: &str| {
            std::thread::Builder::new().name(name.into()).spawn(on_worker).unwrap().join().unwrap()
        };
        assert!(named("larp-pipelines-0"));
        assert!(named("larp-pipelines-17"));
        assert!(!named("larp-pipelines-listed"));
        assert!(!named("larp-pipelines-progress"));
        assert!(!named("something-else"));
    }

    #[test]
    fn begin_lets_a_compile_through_where_the_pc_has_room() {
        // Real figures: a test PC has the commit floor free, or the wait would end this test.
        if crate::memguard::figures_now().is_none_or(|f| f.free_commit < 8 * GB) {
            return;
        }
        let a = begin("test a").expect("room");
        let b = begin("test b").expect("room for two");
        drop((a, b));
    }
}
