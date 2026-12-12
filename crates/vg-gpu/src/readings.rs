//! Honest performance readings (`VIGILANTE_READINGS=1`): what the card, the CPU and the memory are doing,
//! as figures that can be believed, in the F3 panel and in one `readings` line a second in the profile log.
//! Nothing here runs with the option off: one cached environment read in the places that ask.
//!
//! **Why the old "GPU" number was not honest.** The panel's `GPU 83%` (and the frame line's "the card about
//! N% busy by this count") is the share of the second in which *something of ours was queued* on a host
//! queue: `1 - (time nothing of ours was sent and unfinished) / frame time` (`host.rs` `card_clock_line`).
//! It counts the time a list stood sent and not begun, a queue standing at a wait for the other queue, the
//! host's own step from list to list and the read-back behind a list as "busy", and it counts both queues as
//! one. It is queue occupancy, not work. It stays available, labelled "queued" in the panel and
//! `old_queued_pct` in the line.
//!
//! **What this measures instead.** GPU timestamps, the card's own clock: each host list takes one at its
//! start and one at its close (`crate::cardzones`, the mechanism of `VIGILANTE_CARD_TIMES` cut down to two
//! stamps a list: no marks by pipeline, no sums, no Sleep wrapping). The close copies them into a mapped
//! read-back buffer of the list; nothing waits for them: when the flight lands (the landing thread, a few
//! frames after the submission) the span `[start, close]` of that list on its queue is noted here
//! ([`span`]). Once a second ([`second`]) the spans are put on one timeline (each queue's clock against the
//! system's, `GetClockCalibration`), cut into frames at the end of each frame's present copy (the layer's last
//! list of a frame), and per frame:
//! - **busy** is the union of all spans of all queues in the frame: time any queue was running a list, overlap
//!   counted once. Per queue it is that queue's own union. The copy queue's lists take no timestamps (they
//!   stopped the card on NVIDIA, `cardzones.rs`), so the copy queue is *not measured*.
//! - **gap inside** is the card's idle time between the frame's first list start and its last list end
//!   (between lists); **idle at the head** is the time from the frame's start (the previous present copy's
//!   end) to its first list: the card waiting for the title to send. Busy + gap inside + idle at the head =
//!   frame time (on the card's clock, the same frames, no division by a different count).
//!
//! What "busy" is *not*: shader occupancy. A list is "running" from its first to its last timestamp even when
//! only a few SMs hold warps (Nsight on the heavy spot: SM 22.9% busy while the queue ran). A GPU-bound verdict
//! says the card was never waiting for us, not that the card's units were full. Timestamps in a list sit at the
//! list's start and close, so work recorded before the first stamp (none: the stamp is the list's first
//! command) or the host's gaps inside a list (barriers draining the pipeline) are in "busy".
//!
//! Everything is per frame of the same interval: the GPU numbers by the frames the card finished in the
//! interval's window (`gpu_frames`), the CPU-side counters by the presents of the second (`frames`); both are
//! in the line. The window's start and end are present copies, so a frame is whole or not in it.
//!
//! The CPU and memory readings are OS counters read once a second on the present thread (`GetProcessTimes`,
//! `GetSystemTimes`, `GetProcessMemoryInfo`, `GlobalMemoryStatusEx`, `NtQuerySystemInformation`,
//! `QueryVideoMemoryInfo`): no call per frame, no wait, no lock of the submission path.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::Instant;

/// Whether `VIGILANTE_READINGS` asks for the readings (anything but empty, 0, off, false, no).
pub(crate) fn on() -> bool {
    static STATE: AtomicU8 = AtomicU8::new(0);
    match STATE.load(Ordering::Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let want = std::env::var("VIGILANTE_READINGS")
                .is_ok_and(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"))
                || crate::gpupasses::asked();
            STATE.store(if want { 2 } else { 1 }, Ordering::Relaxed);
            want
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// The numbers: pure functions, tested.
// ---------------------------------------------------------------------------------------------------------

/// A GPU busy share at or over this of the frame is GPU-bound.
pub(crate) const GPU_BOUND: f64 = 0.90;
/// A thread that calls Present spending this share of the frame in the frame cap's sleep and inside Present
/// (while the card is not busy enough to be the limit) is pacing-bound.
pub(crate) const PACING_WAIT: f64 = 0.20;
/// A submitting thread that works (does not wait) for this share of the frame, with the card idle, is
/// CPU/submit-bound.
pub(crate) const SUBMIT_WORK: f64 = 0.60;

/// Pressure on the card's memory: over this share of the budget is high, over the second is critical.
pub(crate) const HIGH_AT: f64 = 0.80;
pub(crate) const CRITICAL_AT: f64 = 0.92;
/// The PC's shared memory in use for the card grown by this much over [`GROWTH_SECONDS`] is critical (the
/// system moves what does not fit on the card there and the card reads it over the bus).
pub(crate) const NONLOCAL_GROWTH: u64 = 128 << 20;
pub(crate) const GROWTH_SECONDS: usize = 10;
/// The system lowering the card's budget by this much between two looks is critical, for [`DROP_HOLD`] seconds.
pub(crate) const BUDGET_DROP: u64 = 64 << 20;
pub(crate) const DROP_HOLD: u32 = 10;

/// What limits the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The card was running a list for [`GPU_BOUND`] or more of the frame.
    GpuBound,
    /// The card idled while the thread that submits was working, not waiting.
    CpuBound,
    /// The card idled while the thread that presents waited in the frame cap or the swap chain.
    PacingBound,
    /// None of the three stands out.
    Mixed,
    /// No readings of the card yet.
    NoData,
}

impl Verdict {
    /// The word in the panel.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Verdict::GpuBound => "GPU-bound",
            Verdict::CpuBound => "CPU/submit-bound",
            Verdict::PacingBound => "pacing/vsync-bound",
            Verdict::Mixed => "mixed",
            Verdict::NoData => "no data",
        }
    }
    /// The token in the log line.
    pub(crate) fn token(self) -> &'static str {
        match self {
            Verdict::GpuBound => "gpu_bound",
            Verdict::CpuBound => "cpu_submit_bound",
            Verdict::PacingBound => "pacing_bound",
            Verdict::Mixed => "mixed",
            Verdict::NoData => "no_data",
        }
    }
}

/// A frame's figures for [`verdict`], per frame in milliseconds.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct VerdictIn {
    /// The frame's time on the card's clock.
    pub frame_ms: f64,
    /// The time any queue ran a list (the union).
    pub busy_ms: f64,
    /// The present thread in the frame cap's sleep and inside Present.
    pub wait_ms: f64,
    /// NOT measured CPU work: the frame time less every wait the layer counts (lock, card wait in submissions, frame cap,
    /// Present). Time the thread spends in waits the layer does not count (the title's own fences and events) is in it. It only
    /// separates "CPU/submit-bound" from "mixed" when the card is under 90% busy; in the first real log (card 95% busy) it was
    /// the whole frame, so it must not be read as a CPU figure.
    pub work_ms: f64,
}

/// The verdict for a frame (or the mean of an interval's).
pub(crate) fn verdict(v: VerdictIn) -> Verdict {
    if !(v.frame_ms > 0.0) {
        return Verdict::NoData;
    }
    if v.busy_ms / v.frame_ms >= GPU_BOUND {
        Verdict::GpuBound
    } else if v.wait_ms / v.frame_ms >= PACING_WAIT {
        Verdict::PacingBound
    } else if v.work_ms / v.frame_ms >= SUBMIT_WORK {
        Verdict::CpuBound
    } else {
        Verdict::Mixed
    }
}

/// Pressure on the card's memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Pressure {
    Ok,
    High,
    Critical,
}

impl Pressure {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Pressure::Ok => "OK",
            Pressure::High => "HIGH",
            Pressure::Critical => "CRITICAL",
        }
    }
    pub(crate) fn token(self) -> &'static str {
        match self {
            Pressure::Ok => "ok",
            Pressure::High => "high",
            Pressure::Critical => "critical",
        }
    }
}

/// Why the level is what it is (bits).
pub(crate) const WHY_USAGE: u8 = 1;
pub(crate) const WHY_NONLOCAL: u8 = 2;
pub(crate) const WHY_BUDGET_DROP: u8 = 4;

/// The level for the card's own memory `used` of `budget`, with the shared memory's growth over the window
/// and whether the system lowered the budget lately. `budget` 0: no figures (`Ok`).
pub(crate) fn pressure(used: u64, budget: u64, nonlocal_growth: u64, budget_dropped: bool) -> (Pressure, u8) {
    if budget == 0 {
        return (Pressure::Ok, 0);
    }
    let share = used as f64 / budget as f64;
    let mut why = 0;
    let mut level = Pressure::Ok;
    if share >= CRITICAL_AT {
        (level, why) = (Pressure::Critical, why | WHY_USAGE);
    } else if share >= HIGH_AT {
        level = Pressure::High;
        why |= WHY_USAGE;
    }
    if nonlocal_growth >= NONLOCAL_GROWTH {
        (level, why) = (Pressure::Critical, why | WHY_NONLOCAL);
    }
    if budget_dropped {
        (level, why) = (Pressure::Critical, why | WHY_BUDGET_DROP);
    }
    (level, why)
}

/// What the video memory looked like over the last seconds: the PC's shared memory in use for the card
/// ([`GROWTH_SECONDS`] samples) and the budget's drops.
#[derive(Default)]
pub(crate) struct VramTracker {
    nonlocal: VecDeque<u64>,
    budget: u64,
    hold: u32,
}

impl VramTracker {
    /// One look a second: the card's budget now and the shared memory in use now. Returns the shared
    /// memory's growth over the window and whether a budget drop is held.
    pub(crate) fn step(&mut self, budget: u64, nonlocal_use: u64) -> (u64, bool) {
        self.nonlocal.push_back(nonlocal_use);
        while self.nonlocal.len() > GROWTH_SECONDS + 1 {
            self.nonlocal.pop_front();
        }
        let oldest = self.nonlocal.front().copied().unwrap_or(nonlocal_use);
        let growth = nonlocal_use.saturating_sub(oldest);
        if self.budget != 0 && self.budget.saturating_sub(budget) >= BUDGET_DROP {
            self.hold = DROP_HOLD;
        } else {
            self.hold = self.hold.saturating_sub(1);
        }
        self.budget = budget;
        (growth, self.hold > 0)
    }
}

/// `sum` per frame of an interval of `frames` frames; 0 for no frames.
pub(crate) fn per_frame(sum: f64, frames: u32) -> f64 {
    if frames == 0 { 0.0 } else { sum / f64::from(frames) }
}

/// A counter that only rises, as the increase since `last` (a counter that went back counts from 0).
pub(crate) fn increase(now: u64, last: u64) -> u64 {
    if now >= last { now - last } else { now }
}

/// Cores and share of the machine from CPU time used (100 ns units) over `wall` (the same units) on
/// `logical` processors.
pub(crate) fn cpu_share(used: u64, wall: u64, logical: u32) -> (f64, f64) {
    if wall == 0 || logical == 0 {
        return (0.0, 0.0);
    }
    let cores = used as f64 / wall as f64;
    (cores, 100.0 * cores / f64::from(logical))
}

/// The machine's load from the increases of `GetSystemTimes` (idle, kernel including idle, user), percent.
pub(crate) fn system_load(idle: u64, kernel: u64, user: u64) -> f64 {
    let total = kernel + user;
    if total == 0 { 0.0 } else { (100.0 * total.saturating_sub(idle) as f64 / total as f64).clamp(0.0, 100.0) }
}

/// The value at percentile `p` (0..1, nearest rank) of `v`, which this sorts. 0 for none.
pub(crate) fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let rank = ((p * v.len() as f64).ceil() as usize).clamp(1, v.len());
    v[rank - 1]
}

/// A span of one queue on the common timeline, seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Sp {
    pub q: u8,
    pub s: f64,
    pub e: f64,
}

/// The total length of the union of `v` (sorts it).
pub(crate) fn union_len(v: &mut [(f64, f64)]) -> f64 {
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut total = 0.0;
    let mut cur: Option<(f64, f64)> = None;
    for &(s, e) in v.iter() {
        if e <= s {
            continue;
        }
        match &mut cur {
            Some((_, ce)) if s <= *ce => {
                if e > *ce {
                    *ce = e;
                }
            }
            _ => {
                if let Some((cs, ce)) = cur {
                    total += ce - cs;
                }
                cur = Some((s, e));
            }
        }
    }
    if let Some((cs, ce)) = cur {
        total += ce - cs;
    }
    total
}

/// One frame on the card, milliseconds.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FrameGpu {
    pub frame_ms: f64,
    /// The union over the queues.
    pub busy_ms: f64,
    /// Each queue's own union.
    pub queue_ms: [f64; 2],
    /// Between the first list's start and the last list's end, no queue running.
    pub gap_in_ms: f64,
    /// From the frame's start to its first list.
    pub gap_head_ms: f64,
}

/// The frames between `bounds` (`bounds[i]..=bounds[i+1]` is frame `i`, seconds, rising): each frame's
/// figures from `spans` clipped to it. What runs past the last bound comes back to be carried to the next
/// window, from the bound on; what ended before the first bound is dropped.
pub(crate) fn frame_stats(spans: &[Sp], bounds: &[f64]) -> (Vec<FrameGpu>, Vec<Sp>) {
    let n = bounds.len().saturating_sub(1);
    let mut carry = Vec::new();
    if n == 0 {
        return (Vec::new(), carry);
    }
    let mut per: Vec<Vec<(u8, f64, f64)>> = vec![Vec::new(); n];
    let (first, last) = (bounds[0], bounds[n]);
    for sp in spans {
        if sp.e <= first {
            continue;
        }
        if sp.e > last {
            carry.push(Sp { q: sp.q, s: sp.s.max(last), e: sp.e });
            if sp.s >= last {
                continue;
            }
        }
        let (s, e) = (sp.s.max(first), sp.e.min(last));
        let mut i = bounds.partition_point(|&b| b <= s).saturating_sub(1);
        while i < n && bounds[i] < e {
            let (a, b) = (s.max(bounds[i]), e.min(bounds[i + 1]));
            if b > a {
                per[i].push((sp.q, a, b));
            }
            i += 1;
        }
    }
    let frames = per
        .into_iter()
        .enumerate()
        .map(|(i, list)| {
            let frame = bounds[i + 1] - bounds[i];
            let mut all: Vec<(f64, f64)> = list.iter().map(|&(_, a, b)| (a, b)).collect();
            let busy = union_len(&mut all);
            let queue = [0u8, 1].map(|q| {
                let mut v: Vec<(f64, f64)> = list.iter().filter(|x| x.0 == q).map(|&(_, a, b)| (a, b)).collect();
                union_len(&mut v)
            });
            let (start, end) = list.iter().fold((f64::MAX, f64::MIN), |(s, e), &(_, a, b)| (s.min(a), e.max(b)));
            let (gap_in, gap_head) = if list.is_empty() {
                (0.0, frame)
            } else {
                (((end - start) - busy).max(0.0), (start - bounds[i]).max(0.0))
            };
            FrameGpu {
                frame_ms: frame * 1000.0,
                busy_ms: busy * 1000.0,
                queue_ms: queue.map(|x| x * 1000.0),
                gap_in_ms: gap_in * 1000.0,
                gap_head_ms: gap_head * 1000.0,
            }
        })
        .collect();
    (frames, carry)
}

// ---------------------------------------------------------------------------------------------------------
// The operating system's counters.
// ---------------------------------------------------------------------------------------------------------

#[cfg(windows)]
mod os {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX};
    use windows_sys::Win32::System::Threading::GetActiveProcessorCount;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};

    fn ft(t: &FILETIME) -> u64 {
        (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
    }

    /// The process's CPU time so far (kernel + user), 100 ns units.
    pub(super) fn process_time() -> Option<u64> {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut c, mut e, mut k, mut u) = (z, z, z, z);
        // SAFETY: the pseudo handle of this process and four FILETIMEs to fill.
        (unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) } != 0).then(|| ft(&k) + ft(&u))
    }

    /// The machine's idle, kernel (with idle) and user time so far, 100 ns units.
    pub(super) fn system_time() -> Option<[u64; 3]> {
        let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut i, mut k, mut u) = (z, z, z);
        // SAFETY: three FILETIMEs to fill.
        (unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } != 0).then(|| [ft(&i), ft(&k), ft(&u)])
    }

    /// The logical processors (all groups).
    pub(super) fn logical() -> u32 {
        // SAFETY: a plain query; 0xffff is ALL_PROCESSOR_GROUPS.
        unsafe { GetActiveProcessorCount(0xffff) }.max(1)
    }

    /// Working set, private (commit) bytes and page faults (soft and hard together) of the process so far.
    pub(super) fn process_memory() -> Option<[u64; 3]> {
        // SAFETY: a zeroed plain structure with its size set, filled by the call.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            c.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            (GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) != 0)
                .then(|| [c.WorkingSetSize as u64, c.PrivateUsage as u64, u64::from(c.PageFaultCount)])
        }
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtQuerySystemInformation(class: u32, buffer: *mut core::ffi::c_void, length: u32, returned: *mut u32) -> i32;
    }

    /// The system's counters (`SystemPerformanceInformation`, class 2): available pages, and the pages read
    /// from disk for faults and the reads that took (hard faults), all since boot. `None` if the call fails.
    /// The fields are at the offsets of `SYSTEM_PERFORMANCE_INFORMATION` (x64): AvailablePages u32 at 44,
    /// PageReadCount at 80, PageReadIoCount at 84 (checked against `GlobalMemoryStatusEx` in the tests).
    pub(super) fn system_paging() -> Option<[u64; 3]> {
        let mut buf = [0u64; 64];
        let mut got = 0u32;
        // SAFETY: a buffer of 512 bytes, larger than the structure; the call writes at most its length.
        let status = unsafe { NtQuerySystemInformation(2, buf.as_mut_ptr().cast(), 512, &mut got) };
        if status != 0 || got < 88 {
            return None;
        }
        let word = |at: usize| u64::from(((buf[at / 8] >> ((at % 8) * 8)) & 0xffff_ffff) as u32);
        Some([word(44), word(80), word(84)])
    }
}

#[cfg(not(windows))]
mod os {
    pub(super) fn process_time() -> Option<u64> {
        None
    }
    pub(super) fn system_time() -> Option<[u64; 3]> {
        None
    }
    pub(super) fn logical() -> u32 {
        1
    }
    pub(super) fn process_memory() -> Option<[u64; 3]> {
        None
    }
    pub(super) fn system_paging() -> Option<[u64; 3]> {
        None
    }
}

// ---------------------------------------------------------------------------------------------------------
// The collector.
// ---------------------------------------------------------------------------------------------------------

/// A list's span as the card's own ticks, until the second that puts it on the timeline.
struct Raw {
    queue: u8,
    start: u64,
    end: u64,
    present: bool,
}

/// More than this many spans waiting means nothing reads them: they are dropped.
const RAW_MOST: usize = 200_000;

static RAW: Mutex<Vec<Raw>> = Mutex::new(Vec::new());

/// The layer's own list that ends every frame on the card: the present's copy (the name `crate::host`
/// gives it); its end is a frame's end.
pub(crate) const PRESENT_COPY: &str = "layer: the present's copy";

/// A list ran on host queue `queue` from card clock `start` to `end` (the queue's ticks). `present`: it is
/// the present's copy. Called by the thread that lands flights ([`crate::cardzones`]).
pub(crate) fn span(queue: usize, start: u64, end: u64, present: bool) {
    let mut raw = RAW.lock().unwrap_or_else(|e| e.into_inner());
    if raw.len() < RAW_MOST {
        raw.push(Raw { queue: queue.min(1) as u8, start, end: end.max(start), present });
    }
}

/// The busiest threads of the last second (name, share of a core), set by `crate::threadcpu`.
static THREADS: Mutex<Vec<(String, f64)>> = Mutex::new(Vec::new());

/// `crate::threadcpu` has each thread's share of the last second: kept, the busiest first.
pub(crate) fn threads(shares: &[(String, f64)]) {
    if !on() {
        return;
    }
    let mut v: Vec<(String, f64)> = shares.to_vec();
    v.sort_by(|a, b| b.1.total_cmp(&a.1));
    v.truncate(6);
    *THREADS.lock().unwrap_or_else(|e| e.into_inner()) = v;
}

/// A clock of a host queue against the system's: card ticks, `QueryPerformanceCounter` ticks at the same
/// moment, and the card's ticks a second.
#[derive(Clone, Copy)]
pub(crate) struct Cal {
    pub gpu: u64,
    pub qpc: u64,
    pub hz: u64,
}

/// What the second hands over: the host's per-second counters, per frame of the second.
pub(crate) struct Second {
    /// Presents in the second, and the frame time over them, ms.
    pub frames: u32,
    pub frame_ms: f64,
    pub draws: f64,
    /// Per frame, ms: waiting for the submission lock, for the card inside submissions, in the frame cap's
    /// sleep, inside Present, preparing submissions.
    pub lock_ms: f64,
    pub card_wait_ms: f64,
    pub cap_ms: f64,
    pub present_ms: f64,
    pub prepare_ms: f64,
    /// The old queue-occupancy number (NaN when its clock did not run).
    pub queued_pct: f64,
}

#[derive(Clone, Default)]
pub(crate) struct GpuNow {
    /// Frames the card finished in the window.
    pub frames: u32,
    pub window_ms: f64,
    pub frame_ms: f64,
    pub busy_ms: f64,
    pub queue_ms: [f64; 2],
    pub overlap_ms: f64,
    pub gap_in_ms: f64,
    pub gap_head_ms: f64,
    /// Busy share of the frame: of the interval, and the least, the most of its frames.
    pub busy_pct: f64,
    pub busy_pct_min: f64,
    pub busy_pct_max: f64,
    /// Over the last [`HISTORY`] frames: the worst hundredth's frame time and busy time.
    pub p99_frame_ms: f64,
    pub p99_busy_ms: f64,
    pub busy_ms_min: f64,
    pub busy_ms_max: f64,
}

#[derive(Clone, Default)]
pub(crate) struct CpuNow {
    pub cores: f64,
    pub pct: f64,
    pub system_pct: f64,
    pub logical: u32,
    pub top: Vec<(String, f64)>,
}

#[derive(Clone, Default)]
pub(crate) struct RamNow {
    pub working_set: u64,
    pub private: u64,
    pub total: u64,
    pub avail: u64,
    pub commit: u64,
    pub commit_limit: u64,
    pub faults_s: f64,
    pub hard_s: f64,
    /// What the layer's pools hold in the PC's memory.
    pub pools_pc: u64,
}

#[derive(Clone, Default)]
pub(crate) struct VramNow {
    /// Budget, use, available for reservation, reserved: the card's own memory, then the PC's shared.
    pub local: [u64; 4],
    pub nonlocal: [u64; 4],
    pub target: u64,
    pub gate: u64,
    pub growth: u64,
    pub level: Option<Pressure>,
    pub why: u8,
    pub streamed: u64,
    /// Since the last second: looks over the target, kept textures dropped, textures placed in a heap made
    /// past the target, textures given a heap of their own.
    pub over_target: u64,
    pub trimmed: u64,
    pub past_target: u64,
    pub own_heap: u64,
}

/// The newest reading, for the panel.
#[derive(Clone, Default)]
pub(crate) struct Snapshot {
    pub gpu: Option<GpuNow>,
    pub verdict: Option<Verdict>,
    pub cpu: CpuNow,
    pub ram: RamNow,
    pub vram: Option<VramNow>,
    pub queued_pct: f64,
    pub work_ms: f64,
    pub wait_ms: f64,
}

static SNAPSHOT: Mutex<Option<Snapshot>> = Mutex::new(None);

/// The frames the worst hundredth is taken over.
const HISTORY: usize = 600;

#[derive(Default)]
struct State {
    base_qpc: Option<u64>,
    prev_bound: Option<f64>,
    carry: Vec<Sp>,
    history: VecDeque<(f64, f64)>,
    last_wall: Option<Instant>,
    last_proc: u64,
    last_sys: [u64; 3],
    last_faults: u64,
    last_paging: [u64; 3],
    vram: VramTracker,
    last_counts: [u64; 5],
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn to_s(base: u64, qpc_hz: f64, cal: Cal, ticks: u64) -> f64 {
    ((i128::from(cal.qpc) - i128::from(base)) as f64) / qpc_hz + ((i128::from(ticks) - i128::from(cal.gpu)) as f64) / cal.hz.max(1) as f64
}

/// Once a second, at the frame line, on the thread that presents: puts the card's spans of the second on a
/// timeline, reads the CPU and memory counters, keeps the snapshot and writes the `readings` line.
pub(crate) fn second(s: &Second) {
    if !on() {
        return;
    }
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(State::default);
    let now = Instant::now();
    let wall = st.last_wall.replace(now).map(|t| now.duration_since(t));
    let host = crate::host::host();

    // The card.
    let raw = std::mem::take(&mut *RAW.lock().unwrap_or_else(|e| e.into_inner()));
    let cal = [0usize, 1].map(|q| host.and_then(|h| h.queue_calibration(q)));
    let mut gpu = None;
    if let (Some(c0), true) = (cal[0], !raw.is_empty() || !st.carry.is_empty()) {
        let qpc_hz = qpc_frequency();
        let base = *st.base_qpc.get_or_insert(c0.qpc);
        let mut spans = std::mem::take(&mut st.carry);
        let mut bounds: Vec<f64> = Vec::new();
        for r in &raw {
            let Some(c) = cal[usize::from(r.queue)] else {
                continue;
            };
            let (a, b) = (to_s(base, qpc_hz, c, r.start), to_s(base, qpc_hz, c, r.end));
            spans.push(Sp { q: r.queue, s: a, e: b });
            if r.present {
                bounds.push(b);
            }
        }
        bounds.sort_by(f64::total_cmp);
        bounds.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
        if let Some(prev) = st.prev_bound {
            bounds.insert(0, prev);
        }
        if bounds.len() >= 2 {
            let (frames, carry) = frame_stats(&spans, &bounds);
            st.carry = carry;
            st.prev_bound = bounds.last().copied();
            gpu = Some(summary(&frames, st));
        } else {
            if let Some(&b) = bounds.last() {
                st.prev_bound = Some(b);
            }
            // Keep what is not older than a few seconds for the window to come.
            let newest = spans.iter().map(|x| x.e).fold(f64::MIN, f64::max);
            spans.retain(|x| x.e > newest - 3.0);
            st.carry = spans;
        }
    }

    // The thread that presents: working and waiting, per frame.
    let wait_ms = s.cap_ms + s.present_ms;
    let work_ms = (s.frame_ms - s.lock_ms - s.card_wait_ms - s.cap_ms - s.present_ms).max(0.0);
    let verdict_now = gpu.as_ref().map(|g| {
        verdict(VerdictIn { frame_ms: g.frame_ms, busy_ms: g.busy_ms, wait_ms, work_ms })
    });

    // The CPU.
    let logical = os::logical();
    let mut cpu = CpuNow { logical, ..CpuNow::default() };
    if let (Some(t), Some(w)) = (os::process_time(), wall) {
        let used = increase(t, st.last_proc);
        (cpu.cores, cpu.pct) = cpu_share(used, (w.as_nanos() / 100) as u64, logical);
        st.last_proc = t;
    } else if let Some(t) = os::process_time() {
        st.last_proc = t;
    }
    if let Some(t) = os::system_time() {
        if wall.is_some() {
            cpu.system_pct = system_load(increase(t[0], st.last_sys[0]), increase(t[1], st.last_sys[1]), increase(t[2], st.last_sys[2]));
        }
        st.last_sys = t;
    }
    cpu.top = THREADS.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(n, c)| (n.clone(), c * 100.0)).collect();

    // The PC's memory.
    let mut ram = RamNow::default();
    if let Some([ws, private, faults]) = os::process_memory() {
        (ram.working_set, ram.private) = (ws, private);
        if let Some(w) = wall {
            ram.faults_s = increase(faults, st.last_faults) as f64 / w.as_secs_f64().max(1e-3);
        }
        st.last_faults = faults;
    }
    if let Some(m) = crate::memguard::memory_status() {
        ram.total = m.ullTotalPhys;
        ram.avail = m.ullAvailPhys;
        ram.commit_limit = m.ullTotalPageFile;
        ram.commit = m.ullTotalPageFile.saturating_sub(m.ullAvailPageFile);
    }
    if let Some(p) = os::system_paging() {
        if let Some(w) = wall {
            ram.hard_s = increase(p[2], st.last_paging[2]) as f64 / w.as_secs_f64().max(1e-3);
        }
        st.last_paging = p;
    }
    ram.pools_pc = crate::hostmem::now().total(crate::hostmem::Place::Pc);

    // The card's memory.
    let vram = host.and_then(|h| h.video_memory_groups()).map(|[local, nonlocal]| {
        let (growth, dropped) = st.vram.step(local[0], nonlocal[1]);
        let (level, why) = pressure(local[1], local[0], growth, dropped);
        let totals = crate::cardmem::totals();
        let delta = |i: usize| increase(totals[i], st.last_counts[i]);
        let counts = [delta(0), delta(1), delta(2), delta(3), delta(4)];
        st.last_counts = totals;
        let acc = crate::hostmem::now();
        VramNow {
            local,
            nonlocal,
            target: crate::cardmem::figures().map_or(local[0], |f| f.target()),
            gate: local[0] / 10 * 8,
            growth,
            level: Some(level),
            why,
            streamed: acc.pools[crate::hostmem::Pool::Streamed as usize][crate::hostmem::Place::Card as usize],
            over_target: counts[1],
            trimmed: counts[2],
            past_target: counts[3],
            own_heap: counts[4],
        }
    });

    let snap = Snapshot {
        gpu,
        verdict: verdict_now,
        cpu,
        ram,
        vram,
        queued_pct: s.queued_pct,
        work_ms,
        wait_ms: s.lock_ms + s.card_wait_ms + wait_ms,
    };
    drop(guard);
    tracing::info!("{}", line(&snap, s));
    crate::gpupasses::report(snap.gpu.as_ref(), s.frames);
    *SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(snap);
}

/// The interval's frames as one reading; the frames also go to the history of the worst hundredth.
fn summary(frames: &[FrameGpu], st: &mut State) -> GpuNow {
    let n = frames.len() as u32;
    let mean = |f: fn(&FrameGpu) -> f64| per_frame(frames.iter().map(f).sum(), n);
    let pct = |f: &FrameGpu| if f.frame_ms > 0.0 { 100.0 * f.busy_ms / f.frame_ms } else { 0.0 };
    for f in frames {
        st.history.push_back((f.frame_ms, f.busy_ms));
        if st.history.len() > HISTORY {
            st.history.pop_front();
        }
    }
    let mut ft: Vec<f64> = st.history.iter().map(|h| h.0).collect();
    let mut bt: Vec<f64> = st.history.iter().map(|h| h.1).collect();
    let (frame_ms, busy_ms) = (mean(|f| f.frame_ms), mean(|f| f.busy_ms));
    let sum_q = mean(|f| f.queue_ms[0]) + mean(|f| f.queue_ms[1]);
    GpuNow {
        frames: n,
        window_ms: frames.iter().map(|f| f.frame_ms).sum(),
        frame_ms,
        busy_ms,
        queue_ms: [mean(|f| f.queue_ms[0]), mean(|f| f.queue_ms[1])],
        overlap_ms: (sum_q - busy_ms).max(0.0),
        gap_in_ms: mean(|f| f.gap_in_ms),
        gap_head_ms: mean(|f| f.gap_head_ms),
        busy_pct: if frame_ms > 0.0 { 100.0 * busy_ms / frame_ms } else { 0.0 },
        busy_pct_min: frames.iter().map(pct).fold(f64::MAX, f64::min),
        busy_pct_max: frames.iter().map(pct).fold(0.0, f64::max),
        p99_frame_ms: percentile(&mut ft, 0.99),
        p99_busy_ms: percentile(&mut bt, 0.99),
        busy_ms_min: frames.iter().map(|f| f.busy_ms).fold(f64::MAX, f64::min),
        busy_ms_max: frames.iter().map(|f| f.busy_ms).fold(0.0, f64::max),
    }
}

#[cfg(windows)]
fn qpc_frequency() -> f64 {
    use windows_sys::Win32::System::Performance::QueryPerformanceFrequency;
    let mut hz = 0i64;
    // SAFETY: one out value.
    unsafe { QueryPerformanceFrequency(&mut hz) };
    hz.max(1) as f64
}

#[cfg(not(windows))]
fn qpc_frequency() -> f64 {
    1e7
}

// ---------------------------------------------------------------------------------------------------------
// The log line.
// ---------------------------------------------------------------------------------------------------------

fn token(name: &str) -> String {
    name.chars().map(|c| if c.is_whitespace() || matches!(c, ',' | ';' | ':' | '=') { '_' } else { c }).collect()
}

/// The `readings` line: `key=value` words, every number per frame of its own interval (`frames` presents of
/// the second for the CPU-side counters, `gpu_frames` frames the card finished in its window for the card's).
/// `tools/analysis/readings.js` reads it.
pub(crate) fn line(snap: &Snapshot, s: &Second) -> String {
    use std::fmt::Write;
    let mut o = String::with_capacity(900);
    let _ = write!(
        o,
        "readings (VIGILANTE_READINGS=1) frames={} frame_ms={:.2} draws={:.0} hags={}",
        s.frames,
        s.frame_ms,
        s.draws,
        crate::hags::token()
    );
    match &snap.gpu {
        Some(g) => {
            let _ = write!(
                o,
                " gpu_frames={} gpu_window_ms={:.1} gpu_frame_ms={:.2} gpu_busy_ms={:.2} gpu_busy_pct={:.1} \
                 gpu_busy_pct_min={:.1} gpu_busy_pct_max={:.1} gpu_busy_ms_min={:.2} gpu_busy_ms_max={:.2} \
                 gfx_busy_ms={:.2} compute_busy_ms={:.2} copy_busy_ms=na overlap_ms={:.2} gap_in_ms={:.2} gap_head_ms={:.2} \
                 p99_frame_ms={:.2} p99_busy_ms={:.2} verdict={}",
                g.frames,
                g.window_ms,
                g.frame_ms,
                g.busy_ms,
                g.busy_pct,
                g.busy_pct_min,
                g.busy_pct_max,
                g.busy_ms_min,
                g.busy_ms_max,
                g.queue_ms[0],
                g.queue_ms[1],
                g.overlap_ms,
                g.gap_in_ms,
                g.gap_head_ms,
                g.p99_frame_ms,
                g.p99_busy_ms,
                snap.verdict.unwrap_or(Verdict::NoData).token()
            );
        }
        None => {
            let _ = write!(o, " gpu_frames=0 verdict=no_data");
        }
    }
    let _ = write!(
        o,
        " old_queued_pct={} present_uncounted_ms={:.2} present_counted_waits_ms={:.2} lock_ms={:.2} card_wait_ms={:.2} cap_ms={:.2} present_ms={:.2} prepare_ms={:.2}",
        if snap.queued_pct.is_nan() { "na".to_owned() } else { format!("{:.1}", snap.queued_pct) },
        snap.work_ms,
        snap.wait_ms,
        s.lock_ms,
        s.card_wait_ms,
        s.cap_ms,
        s.present_ms,
        s.prepare_ms
    );
    let c = &snap.cpu;
    let top: Vec<String> = c.top.iter().map(|(n, p)| format!("{}:{p:.0}", token(n))).collect();
    let _ = write!(
        o,
        " cpu_pct={:.1} cpu_cores={:.2} cpu_logical={} cpu_system_pct={:.1} cpu_top={}",
        c.pct,
        c.cores,
        c.logical,
        c.system_pct,
        if top.is_empty() { "na".to_owned() } else { top.join(";") }
    );
    let r = &snap.ram;
    let mb = |b: u64| b >> 20;
    let _ = write!(
        o,
        " ram_ws_mb={} ram_private_mb={} ram_total_mb={} ram_avail_mb={} commit_mb={} commit_limit_mb={} page_faults_s={:.0} hard_faults_s={:.1} layer_pc_mb={}",
        mb(r.working_set),
        mb(r.private),
        mb(r.total),
        mb(r.avail),
        mb(r.commit),
        mb(r.commit_limit),
        r.faults_s,
        r.hard_s,
        mb(r.pools_pc)
    );
    match &snap.vram {
        Some(v) => {
            let level = v.level.unwrap_or(Pressure::Ok);
            let pct = if v.local[0] > 0 { 100.0 * v.local[1] as f64 / v.local[0] as f64 } else { 0.0 };
            let _ = write!(
                o,
                " vram_use_mb={} vram_budget_mb={} vram_pct={:.1} vram_avail_res_mb={} vram_reserved_mb={} vram_target_mb={} vram_gate80_mb={} \
                 nonlocal_use_mb={} nonlocal_budget_mb={} nonlocal_growth_mb={} pressure={} why={}{}{} streamed_mb={} \
                 over_target={} textures_trimmed={} heaps_past_target={} heaps_own={} residency_churn=na",
                mb(v.local[1]),
                mb(v.local[0]),
                pct,
                mb(v.local[2]),
                mb(v.local[3]),
                mb(v.target),
                mb(v.gate),
                mb(v.nonlocal[1]),
                mb(v.nonlocal[0]),
                mb(v.growth),
                level.token(),
                if v.why & WHY_USAGE != 0 { "usage" } else { "" },
                if v.why & WHY_NONLOCAL != 0 { "+nonlocal_growth" } else { "" },
                if v.why & WHY_BUDGET_DROP != 0 { "+budget_drop" } else { "" },
                mb(v.streamed),
                v.over_target,
                v.trimmed,
                v.past_target,
                v.own_heap
            );
            if v.why == 0 {
                o.push_str("none");
            }
        }
        None => o.push_str(" pressure=na"),
    }
    o
}

// ---------------------------------------------------------------------------------------------------------
// The panel.
// ---------------------------------------------------------------------------------------------------------

/// How a row's value is toned in the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tint {
    Dim,
    Value,
    Warn,
    Bad,
}

/// A row of the extra block: label at the left, value at the right.
pub(crate) struct Row3 {
    pub label: String,
    pub value: String,
    pub tint: Tint,
}

fn row(label: &str, value: String, tint: Tint) -> Row3 {
    Row3 { label: label.to_owned(), value, tint }
}

fn gb(b: u64) -> f64 {
    b as f64 / f64::from(1u32 << 30)
}

/// The extra rows for panel `level` (2 or 3): the card and the CPU (to follow the old `GPU` row), and the
/// memory (to follow the old `VRAM` row). Empty before the first second's reading.
pub(crate) fn rows(level: u32) -> (Vec<Row3>, Vec<Row3>) {
    let Some(s) = SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()).clone() else {
        return (Vec::new(), Vec::new());
    };
    rows_from(&s, level)
}

/// [`rows`] of a snapshot.
pub(crate) fn rows_from(s: &Snapshot, level: u32) -> (Vec<Row3>, Vec<Row3>) {
    let mut top = Vec::new();
    match (&s.gpu, s.verdict) {
        (Some(g), Some(v)) => {
            top.push(row("GPU busy", format!("{:.1}/{:.1} ms {:.0}%", g.busy_ms, g.frame_ms, g.busy_pct), Tint::Value));
            top.push(row("limit", v.word().to_owned(), if v == Verdict::GpuBound { Tint::Warn } else { Tint::Value }));
            if level >= 3 {
                top.push(row("busy lo/avg/hi", format!("{:.0}/{:.0}/{:.0}%", g.busy_pct_min, g.busy_pct, g.busy_pct_max), Tint::Value));
                top.push(row("1% worst", format!("{:.1} ms (busy {:.1})", g.p99_frame_ms, g.p99_busy_ms), Tint::Value));
                top.push(row("gfx/comp/copy", format!("{:.1}/{:.1}/n.a. ms", g.queue_ms[0], g.queue_ms[1]), Tint::Dim));
                top.push(row("idle in/at head", format!("{:.1}/{:.1} ms", g.gap_in_ms, g.gap_head_ms), Tint::Dim));
                // (Not the "working" figure: it is only what no counted wait explains, not CPU work.)
                top.push(row("counted waits", format!("{:.1} ms", s.wait_ms), Tint::Dim));
            }
        }
        _ => top.push(row("GPU busy", "-".to_owned(), Tint::Dim)),
    }
    let c = &s.cpu;
    top.push(row("CPU", format!("{:.0}%  {:.1} cores", c.pct, c.cores), Tint::Value));
    let short = |n: &str| -> String { n.trim_start_matches("vg-").chars().take(11).collect() };
    let shown = if level >= 3 { 6 } else { 2 };
    if level >= 3 {
        for (n, p) in c.top.iter().take(shown) {
            top.push(row(&format!(" {}", short(n)), format!("{p:.0}%"), if *p >= 90.0 { Tint::Warn } else { Tint::Value }));
        }
        top.push(row("system CPU", format!("{:.0}%", c.system_pct), Tint::Dim));
    } else if !c.top.is_empty() {
        let v: Vec<String> = c.top.iter().take(shown).map(|(n, p)| format!("{} {p:.0}%", short(n).chars().take(7).collect::<String>())).collect();
        top.push(row("top", v.join(" "), Tint::Value));
    }
    let mut mem = Vec::new();
    let r = &s.ram;
    let tint = if r.total > 0 && r.avail < r.total / 10 { Tint::Bad } else { Tint::Value };
    mem.push(row("RAM", format!("{:.1}/{:.1} GB {:.0} pf/s", gb(r.working_set), gb(r.total), r.faults_s), tint));
    if level >= 3 {
        mem.push(row(" private", format!("{:.1} GB", gb(r.private)), Tint::Dim));
        mem.push(row(" free", format!("{:.1} GB", gb(r.avail)), Tint::Dim));
        mem.push(row(" commit", format!("{:.1}/{:.1} GB", gb(r.commit), gb(r.commit_limit)), Tint::Dim));
        mem.push(row(" hard faults", format!("{:.0}/s", r.hard_s), if r.hard_s >= 50.0 { Tint::Warn } else { Tint::Dim }));
        mem.push(row(" layer, PC", format!("{:.1} GB", gb(r.pools_pc)), Tint::Dim));
    }
    if let Some(v) = &s.vram {
        let level_now = v.level.unwrap_or(Pressure::Ok);
        let pct = if v.local[0] > 0 { 100.0 * v.local[1] as f64 / v.local[0] as f64 } else { 0.0 };
        let tint = match level_now {
            Pressure::Ok => Tint::Value,
            Pressure::High => Tint::Warn,
            Pressure::Critical => Tint::Bad,
        };
        mem.push(row("VRAM", format!("{:.1}/{:.1} GB {:.0}% {}", gb(v.local[1]), gb(v.local[0]), pct, level_now.word()), tint));
        if v.nonlocal[1] >= 64 << 20 || level >= 3 {
            mem.push(row("nonlocal", format!("{:.1} GB (+{} MB/10 s)", gb(v.nonlocal[1]), v.growth >> 20), if v.growth >= NONLOCAL_GROWTH { Tint::Bad } else { Tint::Dim }));
        }
        if level >= 3 {
            mem.push(row(" target/gate80", format!("{:.1}/{:.1} GB", gb(v.target), gb(v.gate)), Tint::Dim));
            mem.push(row(" streamed", format!("{:.1} GB", gb(v.streamed)), Tint::Dim));
            mem.push(row(" trimmed/s", format!("{} over {}", v.trimmed, v.over_target), Tint::Dim));
        }
    }
    (top, mem)
}

/// The newest reading (what the panel is made from), if a second has passed with the readings on.
pub(crate) fn snapshot() -> Option<Snapshot> {
    SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What the pressure word of the panel says: the level and WHY it is that level, so that a critical
/// level at 86% of the budget is not a riddle. `used_pct` is the card's memory in use over its budget,
/// `growth` the shared memory's growth over [`GROWTH_SECONDS`] seconds.
pub(crate) fn pressure_text(level: Pressure, why: u8, used_pct: f64, growth: u64) -> String {
    let word = match level {
        Pressure::Ok => "OK",
        Pressure::High => "High",
        Pressure::Critical => "Critical",
    };
    let mut reasons: Vec<String> = Vec::new();
    if why & WHY_USAGE != 0 {
        let at = if level == Pressure::Critical && used_pct >= CRITICAL_AT * 100.0 { CRITICAL_AT } else { HIGH_AT };
        reasons.push(format!("used {used_pct:.0}% >= {:.0}%", at * 100.0));
    }
    if why & WHY_NONLOCAL != 0 {
        reasons.push(format!("shared +{} MB/{GROWTH_SECONDS} s", growth >> 20));
    }
    if why & WHY_BUDGET_DROP != 0 {
        reasons.push("budget lowered by the system".to_owned());
    }
    if reasons.is_empty() { word.to_owned() } else { format!("{word}: {}", reasons.join(", ")) }
}

#[cfg(test)]
mod tests;
