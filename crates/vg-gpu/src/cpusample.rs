//! (`VIGILANTE_CPU_SAMPLE=<looks a second>`, off by default) Where the busy threads spend their time,
//! said in the run's log every few seconds, without a system profiler (which needs an administrator).
//!
//! The stack copying and walking is GIMZZY larp's `cpusample.rs` (from DropItLikeItsHot's sampler).
//! Changed here: it runs the whole run and reports every interval instead of writing one file;
//! waiting threads are looked at too, counted apart; functions are named in the process
//! ([`symbols`]); a walk goes on to the title's frame that led there.
//!
//! # Switches
//!
//! - `VIGILANTE_CPU_SAMPLE=100`: looks a second (10 to 1000; `1` is 100; `0` or unset: off).
//! - `VIGILANTE_CPU_SAMPLE_EVERY=10`: seconds between reports (2 to 600).
//!
//! It does not start beside `VIGILANTE_STACKS`, and the stall report's stack dump goes between its looks
//! ([`alone`]): two threads that stop each other could both stay stopped.
//!
//! # What is sampled
//!
//! At each look every thread's cycle count (`QueryThreadCycleTime`) is asked twice in a row: if it
//! moves between the two questions the thread is on a processor now, and it is a **running** sample.
//! Ten times a second the threads that used at least about 1% of a core in the last second and are
//! not on a processor are looked at too: **waiting** samples, kept apart so that waits do not drown
//! the work. (A thread pushed off its processor at that moment counts as waiting.)
//!
//! Of a sample: the module and the function it is in, the first [`tally::CALLERS`] functions of ours above
//! it, and the place in the title that led there. Threads are grouped by name (a trailing number
//! becomes `*`); the title's have none and are grouped by where they began. The thread that last
//! executed command lists is a group of its own.
//!
//! **The title's code is not read**: of a place in the title's images only the offset from the
//! image's base is recorded, which is arithmetic on the instruction pointer, and a walk ends there.
//!
//! # Why stopping threads cannot hang the process
//!
//! A stopped thread may hold any lock: a heap's, the loader's, one of ours, the driver's. So between
//! `SuspendThread` and `ResumeThread` ([`take`]) the sampler does nothing but read the context and
//! read memory (`ReadProcessMemory`, which fails where a plain read would fault): no allocation, no
//! logging, no formatting, no panic, no `RtlLookupFunctionEntry` (it takes the loader's function
//! table lock). The walk and the naming are done after the thread runs again. One thread is stopped
//! at a time, for some tens of microseconds. Each report says what the sampler cost.

pub(crate) mod freeze;
mod modules;
pub(crate) mod slow;
mod symbols;
mod tally;
#[cfg(test)]
mod tests;
mod unwind;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_CONTROL_AMD64, CONTEXT_INTEGER_AMD64, GetThreadContext,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, GetThreadTimes, ResumeThread, SetThreadPriority,
    SuspendThread, THREAD_GET_CONTEXT, THREAD_PRIORITY_HIGHEST, THREAD_QUERY_INFORMATION,
    THREAD_SUSPEND_RESUME,
};
use windows_sys::Win32::System::WindowsProgramming::QueryThreadCycleTime;

use modules::{Kind, Modules, peek, peek_into};
use tally::{End, NOWHERE, Stack, Tally, ThreadLine};
use unwind::Place;

/// Bytes of the stack copied, at most.
const COPIED: usize = 32 << 10;
/// Frames walked, at most.
const FRAMES: usize = 64;
/// Cycles in a second from which a thread's waits are looked at (about 1% of a core).
const ACTIVE_CYCLES: u64 = 30_000_000;
/// Looks at waiting threads a second.
const WAIT_HZ: f64 = 10.0;

/// What was asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Asked {
    hz: f64,
    every: Duration,
}

fn asked(get: &dyn Fn(&str) -> Option<String>) -> Option<Asked> {
    let number = |name: &str| {
        get(name)
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite() && *v >= 0.0)
    };
    let hz = number("VIGILANTE_CPU_SAMPLE").filter(|hz| *hz > 0.0)?;
    Some(Asked {
        hz: if hz == 1.0 { 100.0 } else { hz.clamp(10.0, 1000.0) },
        every: Duration::from_secs_f64(number("VIGILANTE_CPU_SAMPLE_EVERY").unwrap_or(10.0).clamp(2.0, 600.0)),
    })
}

/// Who stops other threads now: 0 no one, 1 the sampler (one look), 2 [`alone`]'s caller.
static STOPPING: AtomicU8 = AtomicU8::new(0);
/// The sampler runs.
static ON: AtomicBool = AtomicBool::new(false);
/// The thread that last executed command lists.
static SUBMITTER: AtomicU32 = AtomicU32::new(0);

/// Runs `f`, which stops other threads (a stack dump), between the sampler's looks.
pub(crate) fn alone(f: fn()) {
    while STOPPING.compare_exchange(0, 2, Ordering::SeqCst, Ordering::SeqCst).is_err() {
        std::thread::sleep(Duration::from_millis(1));
    }
    f();
    STOPPING.store(0, Ordering::SeqCst);
}

/// Called by the thread that executes command lists: its samples are a group of their own. One
/// relaxed load when the sampler is off.
pub(crate) fn note_submitter() {
    if ON.load(Ordering::Relaxed) {
        // SAFETY: a plain query.
        SUBMITTER.store(unsafe { GetCurrentThreadId() }, Ordering::Relaxed);
    }
}

/// Called as each frame begins: the first call starts the sampler, if it is asked for.
pub(crate) fn start() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.load(Ordering::Relaxed) || STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(asked) = asked(&|name| std::env::var(name).ok()) else {
        return;
    };
    if std::env::var_os("VIGILANTE_STACKS").is_some_and(|v| !v.is_empty()) {
        tracing::warn!("cpu sample: not started beside VIGILANTE_STACKS (two samplers could stop each other)");
        return;
    }
    if let Err(e) = std::thread::Builder::new().name("larp-cpu-sample".into()).spawn(move || run(asked)) {
        tracing::warn!("cpu sample: the sampling thread could not start: {e}");
    }
}

fn run(asked: Asked) {
    // SAFETY: this thread's own priority: it must get a processor when all are busy.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    ON.store(true, Ordering::Relaxed);
    let mut sampler = Sampler::new(asked.hz, crate::frame::current());
    let mut symbols = symbols::Symbols::new();
    let own = symbols.check(&sampler.modules);
    tracing::info!(
        "cpu sample: on, {} looks a second, a report every {:.0} s; symbols for this exe: {own}",
        asked.hz,
        asked.every.as_secs_f64()
    );
    loop {
        sampler.run_for(asked.every);
        let tally = sampler.window(crate::frame::current());
        let modules = &sampler.modules;
        for line in tally.lines(&modules.all, &mut |m, rva| symbols.name(modules.all.get(m)?, rva)) {
            tracing::info!("{line}");
        }
    }
}

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

const NO_TIME: FILETIME = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };

/// A thread's processor time (100 ns).
fn cpu(handle: HANDLE) -> u64 {
    let [mut created, mut exited, mut kernel, mut user] = [NO_TIME; 4];
    // SAFETY: a thread's handle and four out pointers.
    unsafe { GetThreadTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
    ticks(kernel) + ticks(user)
}

fn cycles(handle: HANDLE) -> u64 {
    let mut n = 0;
    // SAFETY: a thread's handle and an out pointer.
    unsafe { QueryThreadCycleTime(handle, &mut n) };
    n
}

/// A thread's block in memory (its stack's ends are in it), and where it began.
fn block_and_start(handle: HANDLE) -> (u64, u64) {
    use windows_sys::Wdk::System::Threading::{
        NtQueryInformationThread, ThreadBasicInformation, ThreadQuerySetWin32StartAddress,
    };
    // THREAD_BASIC_INFORMATION: the second of its six words is the block's address.
    let (mut basic, mut start) = ([0u64; 6], 0u64);
    let none = std::ptr::null_mut;
    // SAFETY: buffers of the sizes given.
    unsafe {
        NtQueryInformationThread(handle, ThreadBasicInformation, basic.as_mut_ptr().cast(), 48, none());
        NtQueryInformationThread(handle, ThreadQuerySetWin32StartAddress, (&raw mut start).cast(), 8, none());
    }
    (basic[1], start)
}

/// A thread's group: its name, a trailing number as `*` (`larp-pipelines-3`: `larp-pipelines-*`);
/// unnamed, where it began (`start`: the module and the offset in it).
fn group(name: &str, start: Option<(&modules::Module, u64)>) -> String {
    if !name.is_empty() {
        let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
        return if stem.len() < name.len() && !stem.is_empty() { format!("{stem}*") } else { name.to_owned() };
    }
    match start {
        Some((m, at)) if m.kind == Kind::Title => format!("title threads begun at +{:#x}", at - m.base),
        Some((m, _)) if m.kind == Kind::Ours => "unnamed of ours".to_owned(),
        Some((m, _)) => format!("unnamed, begun in {}", m.name),
        None => "unnamed".to_owned(),
    }
}

/// A thread that is looked at.
struct Known {
    handle: HANDLE,
    name: String,
    block: u64,
    /// Where it began.
    start: u64,
    /// Cycles and processor time when this report's interval began (0 for a thread begun later).
    first: u64,
    first_cpu: u64,
    /// Cycles at the last look, and a second ago.
    last: u64,
    second: u64,
    /// It used enough in the last second for its waits to be looked at.
    active: bool,
}

impl Drop for Known {
    fn drop(&mut self) {
        // SAFETY: opened by `look_for_threads`.
        unsafe { CloseHandle(self.handle) };
    }
}

/// `GetThreadContext` wants a 16-byte aligned context.
#[repr(C, align(16))]
struct Aligned(CONTEXT);

/// What is read of a stopped thread. Made once, before anything is stopped.
struct Shot {
    context: Aligned,
    /// The stack from `rsp` on, `copied` bytes of it.
    stack: [u64; COPIED / 8],
    copied: usize,
}

impl Shot {
    fn new() -> Box<Shot> {
        // SAFETY: plain data, for which zero is a value.
        unsafe { Box::new(std::mem::zeroed()) }
    }

    fn place(&self) -> Place {
        let c = &self.context.0;
        Place {
            rip: c.Rip,
            regs: [
                c.Rax, c.Rcx, c.Rdx, c.Rbx, c.Rsp, c.Rbp, c.Rsi, c.Rdi, c.R8, c.R9, c.R10, c.R11, c.R12, c.R13,
                c.R14, c.R15,
            ],
        }
    }

    /// The 8 bytes of the stack at an address, if they were copied.
    fn word(&self, address: u64) -> Option<u64> {
        let at = address.checked_sub(self.context.0.Rsp)? as usize;
        if !at.is_multiple_of(8) || at.checked_add(8)? > self.copied {
            return None;
        }
        self.stack.get(at / 8).copied()
    }
}

/// Stops a thread, copies its registers and the top of its stack, and lets it go on. In the title's
/// own code (`title`: its images' ranges) the stack is not read. False: nothing was read.
///
/// While the thread is stopped nothing may allocate, lock, log, fault or panic: the module's doc.
fn take(thread: HANDLE, block: u64, title: &[(u64, u64)], shot: &mut Shot) -> bool {
    shot.copied = 0;
    shot.context.0.ContextFlags = CONTEXT_CONTROL_AMD64 | CONTEXT_INTEGER_AMD64;
    let mut ends = [0u64; 2];
    // SAFETY: a handle opened for this; the buffers are of the sizes given; every suspend that
    // worked is followed by its resume, and nothing between them can leave the function.
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return false;
        }
        let known = GetThreadContext(thread, &mut shot.context.0) != 0;
        if known {
            let (rip, rsp) = (shot.context.0.Rip, shot.context.0.Rsp);
            if !title.iter().any(|t| t.0 <= rip && rip < t.1) {
                // The stack's ends: 8 and 16 bytes into the thread's block.
                let got = peek(block.wrapping_add(8), ends.as_mut_ptr().cast(), 16);
                let [top, bottom] = ends;
                let inside = got == 16 && bottom <= rsp && rsp < top;
                // (On a stack of its own making, a fiber's say: to the end of the page.)
                let end = if inside { top } else { (rsp | 0xfff).wrapping_add(1) };
                let bytes = (end.wrapping_sub(rsp) as usize).min(COPIED) & !7;
                shot.copied = peek(rsp, shot.stack.as_mut_ptr().cast(), bytes);
            }
        }
        ResumeThread(thread);
        known
    }
}

/// A shot as it is counted.
fn stack_of(shot: &Shot, modules: &mut Modules) -> Stack {
    let mut place = shot.place();
    let mut out = Stack { module: NOWHERE, title: NOWHERE, end: End::Lost, ..Stack::default() };
    let word = |a: u64| shot.word(a);
    let mut callers = 0;
    for frame in 0..FRAMES {
        // A return address may be the first byte of the next function: the call is before it.
        let at = if frame == 0 { place.rip } else { place.rip.wrapping_sub(1) };
        let index = modules.find(at);
        let Some(module) = index.and_then(|i| modules.all.get_mut(i)) else {
            // Code without a module, a small jump to a function of ours most likely: the caller is
            // on top of the stack. Further out, the walk is lost.
            if frame > 0 || !unwind::step(&mut place, None, 0, &word) {
                return out;
            }
            continue;
        };
        let here = index.map_or(NOWHERE, |m| m as u16);
        if matches!(module.kind, Kind::Title | Kind::Closed) {
            // (Arithmetic on the instruction pointer: nothing of the module is read.)
            let rva = (at - module.base) as u32;
            if frame == 0 {
                out.module = here;
                out.rva = rva;
            } else if module.kind == Kind::Title {
                out.title = here;
                out.title_rva = rva;
            }
            if module.kind == Kind::Title {
                out.end = End::Title;
            }
            return out;
        }
        let rva = (at - module.base) as u32;
        let function = module.function(rva);
        let start = function.map_or(rva, |f| f[0]);
        if frame == 0 {
            out.module = here;
            out.rva = if module.kind == Kind::Ours { rva } else { start };
        } else if module.kind == Kind::Ours
            && let Some(c) = out.callers.get_mut(callers)
        {
            *c = start;
            // The second of ours: whoever called into the innermost, to the instruction.
            if callers == 1 {
                out.site = rva;
            }
            callers += 1;
            out.end = End::Enough;
        }
        let Some([begin, end, information]) = function else {
            // A function that leaves the stack alone.
            if !unwind::step(&mut place, None, 0, &word) {
                return out;
            }
            continue;
        };
        if frame == 0 {
            let mut code = [0u8; 48];
            let range = module.base + u64::from(begin)..module.base + u64::from(end);
            let leaves = |by: i64| !range.contains(&at.wrapping_add_signed(by));
            if peek_into(at, &mut code) && unwind::epilogue(&mut place, &code, &word, &leaves) {
                continue;
            }
        }
        // How far into the function (its prologue may not be done).
        let offset = rva - begin + u32::from(frame > 0);
        let Some(steps) = module.unwind(information) else {
            return out;
        };
        if !unwind::step(&mut place, Some(&steps), offset, &word) {
            return out;
        }
    }
    out
}

/// The sampling thread's own state.
struct Sampler {
    hz: f64,
    modules: Modules,
    known: HashMap<u32, Known>,
    /// The threads seen at the last walk of the thread list.
    listed: HashSet<u32>,
    shot: Box<Shot>,
    tally: Tally,
    looked: Instant,
    seconds_looked: u32,
    began: Instant,
    first_frame: u64,
    own_cpu: u64,
    stopped: Duration,
    random: u64,
}

impl Sampler {
    fn new(hz: f64, frame: u64) -> Sampler {
        let mut s = Sampler {
            hz,
            modules: Modules::new(),
            known: HashMap::new(),
            listed: HashSet::new(),
            shot: Shot::new(),
            tally: Tally::default(),
            looked: Instant::now(),
            seconds_looked: 0,
            began: Instant::now(),
            first_frame: frame,
            // SAFETY: this thread's own handle.
            own_cpu: cpu(unsafe { GetCurrentThread() }),
            stopped: Duration::ZERO,
            // A plain generator of numbers: looks at even times could keep step with the frame.
            random: 0x9e37_79b9_7f4a_7c15,
        };
        s.look_for_threads(true);
        s
    }

    /// Opens the threads that are new (`first`: the interval begins, so what they used is not its)
    /// and says which of the known used enough for their waits to count.
    fn look_for_threads(&mut self, first: bool) {
        // SAFETY: a plain query.
        let me = unsafe { GetCurrentThreadId() };
        let access = THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION;
        self.listed.clear();
        for (id, handle) in crate::threadcpu::threads_with(access) {
            self.listed.insert(id);
            if id == me || self.known.contains_key(&id) {
                // SAFETY: a handle just opened and not kept.
                unsafe { CloseHandle(handle) };
                continue;
            }
            let (block, start) = block_and_start(handle);
            let now = cycles(handle);
            self.known.insert(
                id,
                Known {
                    handle,
                    name: crate::threadcpu::name_of(handle),
                    block,
                    start,
                    first: if first { now } else { 0 },
                    first_cpu: if first { cpu(handle) } else { 0 },
                    last: now,
                    second: now,
                    active: false,
                },
            );
        }
    }

    /// Once a second: names that came late, and which threads are busy enough for their waits.
    fn second(&mut self) {
        for k in self.known.values_mut() {
            if k.name.is_empty() {
                // (A thread names itself once it runs.)
                k.name = crate::threadcpu::name_of(k.handle);
            }
            let now = cycles(k.handle);
            k.active = now.saturating_sub(k.second) >= ACTIVE_CYCLES;
            k.second = now;
        }
    }

    /// One look at every thread, after a pause of about one interval.
    fn look(&mut self) {
        self.random ^= self.random << 13;
        self.random ^= self.random >> 7;
        self.random ^= self.random << 17;
        // From three quarters to five quarters of the interval.
        std::thread::sleep(Duration::from_secs_f64((0.75 + (self.random >> 48) as f64 / 131_072.0) / self.hz));
        if self.looked.elapsed() >= Duration::from_secs(1) {
            self.seconds_looked += 1;
            if self.seconds_looked.is_multiple_of(5) {
                self.modules.refresh();
            }
            self.look_for_threads(false);
            self.second();
            self.looked = Instant::now();
        }
        if STOPPING.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return;
        }
        self.tally.rounds += 1;
        let every = ((self.hz / WAIT_HZ).round() as u64).max(1);
        let waits = self.tally.rounds.is_multiple_of(every);
        for (&id, k) in &mut self.known {
            let before = cycles(k.handle);
            let mut running = false;
            if before != k.last {
                k.last = cycles(k.handle);
                running = k.last != before;
            }
            if !running && !(waits && k.active) {
                continue;
            }
            let held = Instant::now();
            let taken = take(k.handle, k.block, &self.modules.title, &mut self.shot);
            self.stopped += held.elapsed();
            if !taken {
                continue;
            }
            let stack = stack_of(&self.shot, &mut self.modules);
            let counts = if running { &mut self.tally.running } else { &mut self.tally.waiting };
            *counts.entry((id, stack)).or_default() += 1;
        }
        STOPPING.store(0, Ordering::SeqCst);
    }

    fn run_for(&mut self, length: Duration) {
        let began = Instant::now();
        while began.elapsed() < length {
            self.look();
        }
    }

    /// What the interval gave; the next one begins.
    fn window(&mut self, frame: u64) -> Tally {
        self.look_for_threads(false);
        let now: HashMap<u32, (u64, u64)> =
            self.known.iter().map(|(&id, k)| (id, (cycles(k.handle), cpu(k.handle)))).collect();
        let (mut used, mut times) = (0u64, 0u64);
        for (id, k) in &self.known {
            let (c, t) = now[id];
            used += c.saturating_sub(k.first);
            times += t.saturating_sub(k.first_cpu);
        }
        // Milliseconds a cycle, by all threads together: one thread's time moves in steps of 15.6 ms.
        let rate = times as f64 / 1e4 / used.max(1) as f64;
        let submitter = SUBMITTER.load(Ordering::Relaxed);
        let mut tally = std::mem::take(&mut self.tally);
        for (&id, k) in &mut self.known {
            let (c, t) = now[&id];
            let at = self.modules.find(k.start).and_then(|m| self.modules.all.get(m)).map(|m| (m, k.start));
            let own = group(&k.name, at);
            tally.threads.push(ThreadLine {
                id,
                group: if id == submitter { format!("submit thread ({own})") } else { own },
                ms: c.saturating_sub(k.first) as f64 * rate,
                submitter: id == submitter,
            });
            (k.first, k.first_cpu) = (c, t);
        }
        let listed = &self.listed;
        self.known.retain(|id, _| listed.contains(id));
        tally.seconds = self.began.elapsed().as_secs_f64();
        tally.frames = frame.saturating_sub(self.first_frame);
        // SAFETY: this thread's own handle.
        let own = cpu(unsafe { GetCurrentThread() });
        tally.own_ms = own.saturating_sub(self.own_cpu) as f64 / 1e4;
        tally.stopped_ms = self.stopped.as_secs_f64() * 1e3;
        (self.began, self.first_frame, self.own_cpu, self.stopped) = (Instant::now(), frame, own, Duration::ZERO);
        tally
    }
}
