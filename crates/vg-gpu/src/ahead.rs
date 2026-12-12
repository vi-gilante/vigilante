//! (`VIGILANTE_UPLOAD_AHEAD=1`, off by default; VIGILANTE_UPLOAD_AHEAD) One thread,
//! `larp-gpu-ahead`, that makes upload memory before a thread that must not
//! wait needs it, and lets go of emptied upload heaps, whose release waits in
//! the driver.
//!
//! The upload half of larpcity/larp #3662 (Daniel Liu), which completes #2578
//! (Luislariosss). Its other half, copies of title memory placed in heaps,
//! needs code this tree lacks and is not here. One switch covers what upstream
//! has two for (one maker of an upload arena at a time, and memory made ahead).
//!
//! A caller only asks ([`want`]): it notes the time of its ask and unparks
//! the thread. No lock is taken and no thread is spawned, so it may ask under
//! any lock of the layer's. An ask is never lost: one made while its job
//! waits out a back-off is run once the back-off ends.
//!
//! Moving a driver call here does not make it free: it still takes the
//! driver's lock. The jobs exist to make fewer such calls on the threads that
//! wait (memory made once, ahead, and kept), not to move them.
//!
//! Off, no thread is started and nothing here is asked for.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::{AcqRel, Acquire, Relaxed}};
use std::time::{Duration, Instant};

/// The switch.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VIGILANTE_UPLOAD_AHEAD").is_ok_and(|v| v.trim() == "1"))
}

/// The jobs, in priority order (their numbers are their places in [`JOBS`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Job {
    /// The next upload arena of `crate::texevents`, placed in an upload heap there is.
    Arena = 0,
    /// A heap of upload memory of `crate::heaps`, made ahead.
    UploadHeap = 1,
    /// An emptied upload heap released (`crate::heaps`), one a pass.
    Release = 2,
    /// Sample the host's RAM, and trim kept upload heaps below its floor.
    Ram = 3,
}

/// What a job did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Step {
    /// All done.
    Done,
    /// More to do: asked again.
    More,
    /// A driver call failed (or the job panicked): run again after
    /// [`BACK_OFF`].
    Failed,
}

/// How long a job waits after `Step::Failed`.
const BACK_OFF: Duration = Duration::from_secs(1);
/// How many times in a row a failed job is tried again with no new ask.
const RETRIES: u32 = 3;
/// An ask older than this goes before the priority order (the oldest
/// first), so that no job waits for good behind others asked again and again.
const OVERDUE_MS: u64 = 250;
/// Free RAM under which no upload heap is made ahead or kept.
const RAM_FLOOR: u64 = 768 << 20;

const JOBS: [(Job, fn() -> Step); 4] = [
    (Job::Arena, crate::texevents::make_ahead),
    (Job::UploadHeap, crate::heaps::make_upload_ahead),
    (Job::Release, crate::heaps::release_one),
    (Job::Ram, ram_job),
];
const N: usize = JOBS.len();

/// Per job, the only "asked" mark: the ms since the start ([`now_ms`]) of
/// its first ask not yet taken up (0: not asked).
static PENDING: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
static WORKER: OnceLock<Option<std::thread::Thread>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// Whether the thread runs (it may have failed to start).
pub(crate) fn running() -> bool {
    matches!(WORKER.get(), Some(Some(_)))
}

/// Asks for `job`. Nothing without the thread.
pub(crate) fn want(job: Job) {
    let Some(Some(t)) = WORKER.get() else { return };
    if PENDING[job as usize].compare_exchange(0, now_ms(), AcqRel, Relaxed).is_ok() {
        t.unpark();
    }
}

/// Starts the thread, once, if the switch is on: called by `crate::host::host`
/// on every call after the host is published. A panic in it is caught inside
/// the `Once`, which so is never poisoned.
pub(crate) fn start_once() {
    if !on() {
        return;
    }
    static STARTED: std::sync::Once = std::sync::Once::new();
    STARTED.call_once(|| {
        let _ = catch_unwind(start);
    });
}

fn start() {
    sample_ram();
    let _ = now_ms();
    WORKER.get_or_init(|| match std::thread::Builder::new().name("larp-gpu-ahead".into()).spawn(run) {
        Ok(h) => {
            tracing::info!("upload memory: made ahead on a thread of its own, one at a time (VIGILANTE_UPLOAD_AHEAD)");
            Some(h.thread().clone())
        }
        Err(e) => {
            tracing::warn!("upload memory: no thread to make it ahead ({e}): made where it is needed, as before");
            None
        }
    });
}

/// What runs next.
#[derive(Debug, PartialEq, Eq)]
enum Pick {
    Run(usize),
    SleepUntil(Instant),
    Sleep,
}

/// Which job runs: among the jobs asked whose back-off is over, an overdue
/// one (the oldest ask first), else the first by priority. With none ready,
/// sleep until the earliest of the asked jobs is, or until an ask.
fn next_job(asked: &[u64; N], failed_until: &[Option<Instant>; N], now: Instant, now_ms: u64) -> Pick {
    let ready = |i: usize| asked[i] != 0 && failed_until[i].is_none_or(|t| now >= t);
    let overdue = (0..N)
        .filter(|&i| ready(i) && now_ms.saturating_sub(asked[i]) >= OVERDUE_MS)
        .min_by_key(|&i| (asked[i], i));
    if let Some(i) = overdue.or_else(|| (0..N).find(|&i| ready(i))) {
        return Pick::Run(i);
    }
    match (0..N).filter(|&i| asked[i] != 0).filter_map(|i| failed_until[i]).min() {
        Some(t) => Pick::SleepUntil(t),
        None => Pick::Sleep,
    }
}

/// Puts a job of the thread's own back as asked (no unpark: it is this
/// thread).
fn rearm(i: usize) {
    let _ = PENDING[i].compare_exchange(0, now_ms(), AcqRel, Relaxed);
}

fn run() {
    let mut failed_until = [None::<Instant>; N];
    let mut failures = [0u32; N];
    loop {
        let now = Instant::now();
        let asked: [u64; N] = std::array::from_fn(|i| PENDING[i].load(Acquire));
        let i = match next_job(&asked, &failed_until, now, now_ms()) {
            Pick::Run(i) => i,
            Pick::SleepUntil(t) => {
                std::thread::park_timeout(t.saturating_duration_since(now));
                continue;
            }
            Pick::Sleep => {
                std::thread::park();
                continue;
            }
        };
        PENDING[i].swap(0, AcqRel);
        let step = catch_unwind(AssertUnwindSafe(JOBS[i].1)).unwrap_or_else(|_| {
            static SAID: [std::sync::Once; N] = [const { std::sync::Once::new() }; N];
            SAID[i].call_once(|| tracing::warn!(job = ?JOBS[i].0, "upload memory made ahead: a job panicked (said once)"));
            Step::Failed
        });
        match step {
            Step::Done => (failed_until[i], failures[i]) = (None, 0),
            Step::More => {
                failures[i] = 0;
                rearm(i);
            }
            Step::Failed => {
                failed_until[i] = Some(Instant::now() + BACK_OFF);
                failures[i] += 1;
                if failures[i] < RETRIES {
                    rearm(i);
                }
            }
        }
    }
}

// ---- The host's RAM, sampled off the lock-holding threads.

/// Whether the free RAM was above [`RAM_FLOOR`] at the last sample.
static RAM_OK: AtomicBool = AtomicBool::new(false);

/// For decisions made under a lock, where the system call is not made.
pub(crate) fn ram_ok() -> bool {
    RAM_OK.load(Relaxed)
}

/// Samples the RAM state; returns whether it went from not ok to ok.
fn sample_ram() -> bool {
    let ok = crate::host::available_physical_ram().is_none_or(|free| free >= RAM_FLOOR);
    !RAM_OK.swap(ok, Relaxed) && ok
}

fn ram_job() -> Step {
    // RAM found again: an arena waiting for an upload heap asks again.
    if sample_ram() && crate::texevents::arena_waiting() {
        want(Job::UploadHeap);
    }
    if !ram_ok() && crate::heaps::trim_one() { Step::More } else { Step::Done }
}

// ---- Counters, said in one line.

/// Counted where it happens, read by [`line`]; cumulative from the start.
pub(crate) mod counter {
    /// Upload arenas made ahead, taken by a cut, dropped as surplus; an arena
    /// job that found no room and asked for a heap.
    pub(crate) const ARENA_AHEAD: usize = 0;
    pub(crate) const ARENA_TAKEN: usize = 1;
    pub(crate) const ARENA_SURPLUS: usize = 2;
    pub(crate) const ARENA_WAITED: usize = 3;
    /// Upload arenas made by a storage thread itself, and upload buffers of
    /// their own.
    pub(crate) const ARENA_INLINE: usize = 4;
    pub(crate) const OWN_UPLOAD: usize = 5;
    /// Heaps of upload memory made ahead, made by a take that found no room,
    /// kept empty, released, released by the worker, trimmed for RAM.
    pub(crate) const UPLOAD_HEAP_AHEAD: usize = 6;
    pub(crate) const UPLOAD_HEAP_INLINE: usize = 7;
    pub(crate) const UPLOAD_KEPT: usize = 8;
    pub(crate) const UPLOAD_RELEASED: usize = 9;
    pub(crate) const UPLOAD_RELEASED_AHEAD: usize = 10;
    pub(crate) const UPLOAD_TRIMMED: usize = 11;
    pub(crate) const COUNT: usize = 12;
}

static COUNTS: [AtomicU64; counter::COUNT] = [const { AtomicU64::new(0) }; counter::COUNT];
/// Lines said, so that one in a few presents' lines is enough.
static SAID: AtomicU32 = AtomicU32::new(0);

/// Counts one of [`counter`].
pub(crate) fn count(what: usize) {
    COUNTS[what].fetch_add(1, Relaxed);
}

/// With the presenting thread's line of times between presents (every few
/// seconds): atomics only, and the next RAM sample is asked for.
pub(crate) fn line() {
    if !running() {
        return;
    }
    want(Job::Ram);
    SAID.fetch_add(1, Relaxed);
    let c = |i: usize| COUNTS[i].load(Relaxed);
    use counter::*;
    tracing::info!(
        "upload memory made ahead (since the start): arenas ahead {} (taken {}, surplus {}, waited for a heap {}) \
         inline {}, own buffers {}; heaps ahead {} inline {} kept empty {} released {} (by the worker {}, trimmed {}); \
         RAM {}",
        c(ARENA_AHEAD), c(ARENA_TAKEN), c(ARENA_SURPLUS), c(ARENA_WAITED), c(ARENA_INLINE), c(OWN_UPLOAD),
        c(UPLOAD_HEAP_AHEAD), c(UPLOAD_HEAP_INLINE), c(UPLOAD_KEPT), c(UPLOAD_RELEASED), c(UPLOAD_RELEASED_AHEAD),
        c(UPLOAD_TRIMMED),
        if ram_ok() { "above its floor" } else { "below its floor" },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jobs_are_in_their_numbers_places() {
        for (i, (job, _)) in JOBS.iter().enumerate() {
            assert_eq!(*job as usize, i);
        }
    }

    #[test]
    fn nothing_asked_sleeps_and_an_asked_job_runs() {
        let now = Instant::now();
        assert_eq!(next_job(&[0; N], &[None; N], now, 1000), Pick::Sleep);
        assert_eq!(next_job(&[900; N], &[None; N], now, 1000), Pick::Run(0));
    }

    #[test]
    fn a_job_backing_off_keeps_its_ask_and_runs_when_it_ends() {
        let now = Instant::now();
        let until = now + Duration::from_millis(500);
        let failed = [Some(until); N];
        assert_eq!(next_job(&[900; N], &failed, now, 1000), Pick::SleepUntil(until));
        assert_eq!(next_job(&[900; N], &failed, until, 1500), Pick::Run(0));
    }

    #[test]
    fn an_overdue_ask_goes_first_the_oldest_first() {
        let now = Instant::now();
        let mut asked = [0; N];
        asked[0] = 1990;
        asked[N - 2] = 1500;
        asked[N - 1] = 1200;
        assert_eq!(next_job(&asked, &[None; N], now, 2000), Pick::Run(N - 1));
        asked[N - 2] = 0;
        asked[N - 1] = 1995;
        assert_eq!(next_job(&asked, &[None; N], now, 2000), Pick::Run(0));
    }
}
