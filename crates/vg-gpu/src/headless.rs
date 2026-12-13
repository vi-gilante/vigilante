//! Headless mode (`VIGILANTE_HEADLESS=1`, off by default): the title runs with no host GPU, no swap chain and no
//! layer window, for a local test server that simulates the world beside the player's own game client.
//!
//! What it is. The layer already has a "no host device" path: `host::host()` answers `None`, submitted lists are
//! dropped, queue signals complete at once and the values a list would write at the bottom of the pipe are written
//! when the list is recorded. This mode forces that path on purpose (no adapter, no device, no queues are even
//! created), and adds what a title needs to keep simulating on it:
//! - pipelines are not queued, translated or compiled, and the start-up hold is never set (`pipeline::make`);
//! - the copy-back hooks (`copyback::buffers`) answer with memory instead of stopping the process;
//! - present is a clock tick: the title's own frame interval, or `VIGILANTE_HEADLESS_TICK_HZ=<n>` (`0`: no waiting);
//! - the title's own window is created hidden (`vg-hle` `lifecycle`);
//! - upscaler, Reflex sleep and host ray tracing are switched off unless the user set them;
//! - [`start`] places the process on cores (`VIGILANTE_HEADLESS_CORES`) and gives it a lower priority
//!   (`VIGILANTE_HEADLESS_PRIORITY`, `below` by default) before the title's threads exist, and logs a line a second.
//!
//! Every reading a GPU would have produced and the layer had to make up is counted ([`Fake`]) and shown in the
//! per-second line: a count that rises when the simulation misbehaves names the cause.
//!
//! Off by default: with the option unset every entry here is one atomic load that answers "no".

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Duration;

/// Whether `VIGILANTE_HEADLESS=1` was set at start (read once).
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| flag_on(std::env::var("VIGILANTE_HEADLESS").ok().as_deref()))
}

/// `1` (or `true`) turns an option on; anything else, or nothing, is off.
pub(crate) fn flag_on(value: Option<&str>) -> bool {
    matches!(value.map(str::trim), Some("1") | Some("true"))
}

/// A reading the layer made up for the title because there is no GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Fake {
    /// A value a list writes at the bottom of the pipe, written at record time.
    ValueWrite,
    /// A texture's CPU address asked for (water, exposure, trail maps): the texture's own memory, zeros until written.
    TextureReadbackZero,
    /// A readback item's destination block: zeroed memory, nothing copied into it.
    ItemBlockZero,
    /// A copy of a texture into an item's block that was not made.
    ItemCopySkipped,
    /// Submissions (lists) dropped unrun.
    ListsDropped,
    /// A resource object asked for at a loaded texture handle that the host had no texture for: none handed out.
    ObjectNone,
    /// A loaded texture's level image the title's CPU reader asked for, with no texture to give it: zeros.
    ImageZero,
}

const KINDS: usize = 7;
const NAMES: [&str; KINDS] = ["value_write", "tex_readback_zero", "item_block_zero", "item_copy_skipped", "lists_dropped", "object_none", "image_zero"];
static FAKED: [AtomicU64; KINDS] = [const { AtomicU64::new(0) }; KINDS];

/// Counts `n` made-up readings of `kind`. A no-op unless headless.
pub fn fake(kind: Fake, n: u64) {
    if enabled() {
        FAKED[kind as usize].fetch_add(n, Ordering::Relaxed);
    }
}

/// The counts so far, in the order of [`Fake`].
pub fn faked() -> [u64; KINDS] {
    std::array::from_fn(|i| FAKED[i].load(Ordering::Relaxed))
}

static TICKS: AtomicU64 = AtomicU64::new(0);
static TICK_NANOS: AtomicU64 = AtomicU64::new(0);

/// One title present: a tick. The time since the one before is added to the simulated-frame-time total.
pub(crate) fn presented() {
    use std::sync::Mutex;
    use std::time::Instant;
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    TICKS.fetch_add(1, Ordering::Relaxed);
    let now = Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(before) = last.replace(now) {
        TICK_NANOS.fetch_add(now.duration_since(before).as_nanos() as u64, Ordering::Relaxed);
    }
}

/// Ticks so far.
pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

/// What `VIGILANTE_HEADLESS_TICK_HZ` asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Tick {
    /// Not set: the title's own frame interval stands.
    Title,
    /// A fixed rate, ticks a second.
    Hz(f64),
    /// `0`: no waiting, as fast as the title goes.
    Uncapped,
}

pub(crate) fn parse_tick(value: Option<&str>) -> Tick {
    match value.map(str::trim) {
        None | Some("") => Tick::Title,
        Some(v) => match v.parse::<f64>() {
            Ok(h) if h == 0.0 => Tick::Uncapped,
            Ok(h) if h.is_finite() && h > 0.0 && h <= 100_000.0 => Tick::Hz(h),
            _ => Tick::Title,
        },
    }
}

/// The tick option, read once; `Title` when not headless.
pub(crate) fn tick() -> Tick {
    static T: OnceLock<Tick> = OnceLock::new();
    *T.get_or_init(|| {
        if enabled() { parse_tick(std::env::var("VIGILANTE_HEADLESS_TICK_HZ").ok().as_deref()) } else { Tick::Title }
    })
}

/// The interval the title asked for, or the one this mode puts in its place.
pub(crate) fn interval(asked: Duration) -> Duration {
    match tick() {
        Tick::Hz(h) => Duration::from_secs_f64(1.0 / h),
        _ => asked,
    }
}

/// Whether a frame wait returns without sleeping.
pub(crate) fn uncapped() -> bool {
    tick() == Tick::Uncapped
}

// ----- Cores -----

/// A set of logical processors (bits 0..63 of the process's one processor group).
pub(crate) type Mask = u64;

/// What `VIGILANTE_HEADLESS_CORES` names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Cores {
    /// The highest efficiency class (the performance cores), at most `n` of them.
    P(Option<usize>),
    /// The lowest class (the efficiency cores), at most `n`.
    E(Option<usize>),
    /// Every processor.
    All,
    /// Explicit processors.
    List(Mask),
}

/// Parses `p`, `e`, `p:8`, `e:8`, `all`, a list `0-7,16-23` or a hex mask `0xFF0000`. `none` and empty are `None`.
pub(crate) fn parse_cores(spec: &str) -> Result<Option<Cores>, String> {
    let s = spec.trim().to_ascii_lowercase();
    if s.is_empty() || s == "none" {
        return Ok(None);
    }
    if s == "all" {
        return Ok(Some(Cores::All));
    }
    if let Some(hex) = s.strip_prefix("0x") {
        let m = u64::from_str_radix(hex, 16).map_err(|_| format!("{spec:?} is not a hex mask"))?;
        return if m == 0 { Err("an empty mask".into()) } else { Ok(Some(Cores::List(m))) };
    }
    let class = |head: &str, n: Option<&str>| -> Result<Option<Cores>, String> {
        let n = match n {
            None => None,
            Some(n) => match n.parse::<usize>() {
                Ok(n) if n > 0 => Some(n),
                _ => return Err(format!("{spec:?}: the count after the colon must be a number above 0")),
            },
        };
        Ok(Some(if head == "p" { Cores::P(n) } else { Cores::E(n) }))
    };
    let (head, tail) = match s.split_once(':') {
        Some((h, t)) => (h, Some(t)),
        None => (s.as_str(), None),
    };
    if matches!(head, "p" | "e") {
        return class(head, tail);
    }
    let mut mask: Mask = 0;
    for part in s.split(',') {
        let part = part.trim();
        let (lo, hi) = match part.split_once('-') {
            Some((a, b)) => (a.trim().parse::<u32>(), b.trim().parse::<u32>()),
            None => (part.parse::<u32>(), part.parse::<u32>()),
        };
        match (lo, hi) {
            (Ok(lo), Ok(hi)) if lo <= hi && hi < 64 => {
                for i in lo..=hi {
                    mask |= 1 << i;
                }
            }
            _ => return Err(format!("{spec:?} is none of p, e, p:N, e:N, all, a list such as 0-7,16-23, or a hex mask")),
        }
    }
    Ok(Some(Cores::List(mask)))
}

/// The logical processors `cores` names on a host with these CPU sets, within `allowed` (the process's current mask).
/// `Err` says why nothing can be chosen (a host of one kind of core asked for `e`, a mask outside the process's).
pub(crate) fn select(cores: &Cores, sets: &[crate::ecores::CpuSet], allowed: Mask) -> Result<Mask, String> {
    let bits = |it: &mut dyn Iterator<Item = u8>, n: Option<usize>| -> Mask {
        let mut v: Vec<u8> = it.filter(|&l| l < 64 && allowed >> l & 1 == 1).collect();
        v.sort_unstable();
        v.into_iter().take(n.unwrap_or(usize::MAX)).fold(0, |m, l| m | 1 << l)
    };
    let mask = match cores {
        Cores::All => allowed,
        Cores::List(m) => m & allowed,
        Cores::P(n) | Cores::E(n) => {
            let lo = sets.iter().map(|s| s.class).min();
            let hi = sets.iter().map(|s| s.class).max();
            let (Some(lo), Some(hi)) = (lo, hi) else {
                return Err("the host lists no CPU sets".into());
            };
            if lo == hi {
                return Err("the host's cores are all of one kind: p and e name nothing there (use all, a list or a mask)".into());
            }
            let want = if matches!(cores, Cores::P(_)) { hi } else { lo };
            bits(&mut sets.iter().filter(|s| s.class == want).map(|s| s.logical), *n)
        }
    };
    if mask == 0 { Err("no processor of that choice is in the process's allowed set".into()) } else { Ok(mask) }
}

/// The processors of a mask as ranges, "16-31".
pub(crate) fn mask_text(mask: Mask) -> String {
    let mut out = Vec::new();
    let mut i = 0u32;
    while i < 64 {
        if mask >> i & 1 == 1 {
            let mut j = i;
            while j + 1 < 64 && mask >> (j + 1) & 1 == 1 {
                j += 1;
            }
            out.push(if j > i { format!("{i}-{j}") } else { i.to_string() });
            i = j + 1;
        } else {
            i += 1;
        }
    }
    out.join(",")
}

/// A process priority class by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Priority {
    Idle,
    BelowNormal,
    Normal,
}

pub(crate) fn parse_priority(value: Option<&str>) -> Result<Priority, String> {
    match value.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") | Some("below") | Some("low") => Ok(Priority::BelowNormal),
        Some("idle") => Ok(Priority::Idle),
        Some("normal") => Ok(Priority::Normal),
        Some(other) => Err(format!("{other:?} is none of idle, below (low), normal; below is used")),
    }
}

// ----- Thread classes -----

/// The class a thread's name falls in, for the per-second CPU time.
pub(crate) fn thread_class(name: &str) -> &'static str {
    if name.starts_with("vg-pipeline") || name.starts_with("vg-compile") {
        "pipelines"
    } else if name.starts_with("D3D Background") {
        "d3d"
    } else if name.starts_with("vg-") {
        "layer"
    } else if name.starts_with("title") || name.is_empty() {
        "title"
    } else {
        "other"
    }
}

// ----- Start, per-second line, shutdown -----

#[cfg(windows)]
fn cpu_sets_and_mask() -> (Vec<crate::ecores::CpuSet>, Mask) {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessAffinityMask};
    let (mut process, mut system) = (0usize, 0usize);
    // SAFETY: two outputs for the current process.
    let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) };
    (crate::ecores::cpu_sets(), if ok == 0 { u64::MAX } else { process as u64 })
}

// ----- the title's own breakpoints (`__debugbreak` after a failed check) are stepped over -----

/// Places where the title stopped on a breakpoint and went on, by address, and how often.
const SKIP_SLOTS: usize = 64;
static SKIP_ADDR: [AtomicU64; SKIP_SLOTS] = [const { AtomicU64::new(0) }; SKIP_SLOTS];
static SKIP_COUNT: [AtomicU64; SKIP_SLOTS] = [const { AtomicU64::new(0) }; SKIP_SLOTS];
/// The same place this often is a loop, not a check: it is no longer stepped over.
const SKIP_LIMIT: u64 = 1_000_000;

/// The length and kind of the `div`/`idiv` instruction at `code` (the bytes at an instruction pointer): prefixes, an
/// optional REX, `F6`/`F7` with a /6 or /7 register field, the mod-r/m, an optional SIB and the displacement.
/// `Some((length, width))` with width 8, 16, 32 or 64 (the operand's), `None` for anything else.
pub(crate) fn div_at(code: &[u8]) -> Option<(usize, u32)> {
    let mut i = 0;
    let mut word = false;
    while let Some(b) = code.get(i) {
        match b {
            0x66 => word = true,
            0x67 | 0xF2 | 0xF3 | 0x2E | 0x3E | 0x26 | 0x36 | 0x64 | 0x65 => {}
            _ => break,
        }
        i += 1;
    }
    let mut rex = 0u8;
    if let Some(b @ 0x40..=0x4F) = code.get(i).copied() {
        rex = b;
        i += 1;
    }
    let op = *code.get(i)?;
    let modrm = *code.get(i + 1)?;
    if (op != 0xF6 && op != 0xF7) || !matches!((modrm >> 3) & 7, 6 | 7) {
        return None;
    }
    let (md, rm) = (modrm >> 6, modrm & 7);
    let mut len = i + 2;
    if md != 3 {
        if rm == 4 {
            let sib = *code.get(len)?;
            len += 1;
            if md == 0 && sib & 7 == 5 {
                len += 4;
            }
        } else if md == 0 && rm == 5 {
            len += 4;
        }
        len += match md {
            1 => 1,
            2 => 4,
            _ => 0,
        };
    }
    let width = if op == 0xF6 {
        8
    } else if rex & 8 != 0 {
        64
    } else if word {
        16
    } else {
        32
    };
    Some((len, width))
}

/// Error exceptions already said, by a key of the code and the address (nonzero), for [`first_time`].
static EXC_SEEN: [AtomicU64; 128] = [const { AtomicU64::new(0) }; 128];

/// True the first time `key` is seen (false for a key seen, or when the table is full).
fn first_time(key: u64) -> bool {
    for slot in &EXC_SEEN {
        match slot.compare_exchange(0, key, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(other) if other == key => return false,
            Err(_) => {}
        }
    }
    false
}

/// Counts a breakpoint at `addr`; the count so far, or `None` when the table is full.
fn note_skipped(addr: u64) -> Option<u64> {
    for i in 0..SKIP_SLOTS {
        let seen = match SKIP_ADDR[i].compare_exchange(0, addr, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => addr,
            Err(other) => other,
        };
        if seen == addr {
            return Some(SKIP_COUNT[i].fetch_add(1, Ordering::Relaxed) + 1);
        }
    }
    None
}

/// Headless: the title checks the result of a device call and, on a failure, executes a breakpoint and then goes on
/// (`int3` followed by a jump back to the code after the check). With no debugger the breakpoint ends the title (its
/// crash handler runs). There is no GPU here to make every call the title makes succeed, so the breakpoint is
/// stepped over, and the places are counted and said once each (`headless: the title's breakpoint at ...`).
#[cfg(all(windows, target_arch = "x86_64"))]
fn forgive_breakpoints() {
    use windows_sys::Win32::Foundation::{EXCEPTION_BREAKPOINT, NTSTATUS};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        AddVectoredExceptionHandler, EXCEPTION_CONTINUE_EXECUTION, EXCEPTION_CONTINUE_SEARCH, EXCEPTION_POINTERS,
    };
    unsafe extern "system" fn on_break(info: *mut EXCEPTION_POINTERS) -> i32 {
        // SAFETY: the system passes the exception being dispatched and the thread's context; the context's Rip is the
        // address of the `int3` itself (the dump of a stopped title showed it so), which is readable as it ran.
        unsafe {
            let r = &*(*info).ExceptionRecord;
            let context = &mut *(*info).ContextRecord;
            if r.ExceptionCode != EXCEPTION_BREAKPOINT as NTSTATUS {
                // An error exception (0xC...: an access violation, an illegal instruction ...) is said once for each
                // place, on the standard error (the launcher's log shows it; the dump of a stopped run may not be
                // written again), then left to whoever handles it: the title's handler or the title's crash report.
                let code = r.ExceptionCode as u32;
                // A division by zero (or a quotient too big): the value the title divides by comes from a reading
                // the layer had to make up (headless has no GPU to ask). The instruction is stepped over with the
                // quotient and the remainder 0, said once for each place.
                if matches!(code, 0xC000_0094 | 0xC000_0095) {
                    let bytes = std::slice::from_raw_parts(context.Rip as *const u8, 16);
                    if let (Some((len, width)), Some(n)) = (div_at(bytes), note_skipped(context.Rip ^ 0x5a5a_0000_0000_0000)) {
                        if n <= SKIP_LIMIT {
                            match width {
                                8 => context.Rax &= !0xFFFF,
                                16 => {
                                    context.Rax &= !0xFFFF;
                                    context.Rdx &= !0xFFFF;
                                }
                                _ => {
                                    context.Rax = 0;
                                    context.Rdx = 0;
                                }
                            }
                            if n == 1 {
                                let (base, name) = module_of(context.Rip);
                                eprintln!(
                                    "headless: a division by zero at {:#x} ({name} + {:#x}) was stepped over (quotient and remainder 0; counted, said once)",
                                    context.Rip,
                                    context.Rip - base
                                );
                            }
                            context.Rip += len as u64;
                            return EXCEPTION_CONTINUE_EXECUTION;
                        }
                    }
                }
                if code >> 28 == 0xC && first_time((context.Rip << 8) ^ u64::from(code) | 1) {
                    let (base, name) = module_of(context.Rip);
                    eprintln!(
                        "headless: exception {code:#x} at {:#x} ({name} + {:#x}), information {:#x} {:#x} (may be one the layer or the title handles)",
                        context.Rip,
                        context.Rip - base,
                        r.ExceptionInformation[0],
                        r.ExceptionInformation[1]
                    );
                }
                return EXCEPTION_CONTINUE_SEARCH;
            }
            if (context.Rip as *const u8).read() != 0xCC {
                return EXCEPTION_CONTINUE_SEARCH;
            }
            match note_skipped(context.Rip) {
                Some(n) if n <= SKIP_LIMIT => {
                    context.Rip += 1;
                    EXCEPTION_CONTINUE_EXECUTION
                }
                _ => EXCEPTION_CONTINUE_SEARCH,
            }
        }
    }
    // SAFETY: the handler only steps a thread over an `int3` it stands on.
    unsafe {
        AddVectoredExceptionHandler(1, Some(on_break));
    }
    let _ = std::thread::Builder::new().name("vg-headless-skips".into()).spawn(|| {
        let mut said = [false; SKIP_SLOTS];
        loop {
            std::thread::sleep(Duration::from_secs(1));
            for i in 0..SKIP_SLOTS {
                let addr = SKIP_ADDR[i].load(Ordering::Relaxed);
                if addr == 0 || said[i] {
                    continue;
                }
                said[i] = true;
                let (base, name) = module_of(addr);
                tracing::warn!(
                    "headless: the title's breakpoint at {addr:#x} ({name} + {:#x}) was stepped over (the title's own check of a call that failed: counted, said once)",
                    addr - base
                );
            }
        }
    });
}

/// The module holding `addr`: its base and file name.
#[cfg(all(windows, target_arch = "x86_64"))]
fn module_of(addr: u64) -> (u64, String) {
    use windows_sys::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    };
    // SAFETY: both calls take our own buffers; the handle is not counted.
    unsafe {
        let mut module = std::mem::zeroed();
        if GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, addr as *const u16, &mut module) == 0 {
            return (0, "no module".to_owned());
        }
        let mut buf = [0u16; 260];
        let n = GetModuleFileNameW(module, buf.as_mut_ptr(), buf.len() as u32) as usize;
        let name = String::from_utf16_lossy(&buf[..n.min(buf.len())]);
        (module as usize as u64, name.rsplit('\\').next().unwrap_or("").to_owned())
    }
}

#[cfg(not(all(windows, target_arch = "x86_64")))]
fn forgive_breakpoints() {}

/// Set once at start, before the title's threads exist: environment defaults for this mode, cores and priority,
/// the per-second line and the console-close handler. Does nothing unless `VIGILANTE_HEADLESS=1`.
#[cfg(windows)]
pub fn start() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, IDLE_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, SetPriorityClass,
        SetProcessAffinityMask,
    };
    if !enabled() {
        return;
    }
    forgive_breakpoints();
    // Nothing of the card is wanted: the title's upscaler, Reflex's sleep and the host's ray tracing stay off
    // unless the user set them (each is the layer's own existing option).
    for (name, value) in [("VIGILANTE_UPSCALER", "off"), ("VIGILANTE_REFLEX_SLEEP", "0"), ("VIGILANTE_RT", "0")] {
        if std::env::var_os(name).is_none() {
            // SAFETY: at start, before the title's threads and the layer's own exist.
            unsafe { std::env::set_var(name, value) };
        }
    }
    let spec = std::env::var("VIGILANTE_HEADLESS_CORES").unwrap_or_default();
    let cores = match parse_cores(&spec) {
        Ok(c) => c,
        Err(why) => {
            tracing::warn!("headless: VIGILANTE_HEADLESS_CORES: {why}; no cores set");
            None
        }
    };
    let mut cores_text = "not set (all the process's cores)".to_string();
    if let Some(cores) = cores {
        let (sets, allowed) = cpu_sets_and_mask();
        match select(&cores, &sets, allowed) {
            Ok(mask) => {
                // SAFETY: a subset of the process's own mask, which the call requires.
                if unsafe { SetProcessAffinityMask(GetCurrentProcess(), mask as usize) } != 0 {
                    cores_text = format!("{spec} = processors {}", mask_text(mask));
                } else {
                    tracing::warn!("headless: the process's cores could not be set (processors {})", mask_text(mask));
                }
            }
            Err(why) => tracing::warn!("headless: VIGILANTE_HEADLESS_CORES={spec}: {why}; no cores set"),
        }
    }
    let priority = match parse_priority(std::env::var("VIGILANTE_HEADLESS_PRIORITY").ok().as_deref()) {
        Ok(p) => p,
        Err(why) => {
            tracing::warn!("headless: VIGILANTE_HEADLESS_PRIORITY: {why}");
            Priority::BelowNormal
        }
    };
    let class = match priority {
        Priority::Idle => IDLE_PRIORITY_CLASS,
        Priority::BelowNormal => BELOW_NORMAL_PRIORITY_CLASS,
        Priority::Normal => NORMAL_PRIORITY_CLASS,
    };
    // SAFETY: the current process.
    unsafe { SetPriorityClass(GetCurrentProcess(), class) };
    let tick = match tick() {
        Tick::Title => "the title's own frame interval".to_string(),
        Tick::Hz(h) => format!("{h} ticks a second"),
        Tick::Uncapped => "as fast as possible (no waiting)".to_string(),
    };
    tracing::info!(
        "headless: ON. No host GPU, no swap chain, no layer window. Experimental: nothing here was played. \
         tick: {tick}; cores: {cores_text}; priority: {priority:?}"
    );
    eprintln!("headless: ON (no GPU, no window); cores {cores_text}; priority {priority:?}; tick {tick}");
    // SAFETY: a handler routine of this module, run on a thread the system makes.
    unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(on_console_end), 1) };
    let _ = std::thread::Builder::new().name("vg-headless-report".into()).spawn(report_loop);
}

#[cfg(not(windows))]
pub fn start() {}

/// Ctrl+C, Ctrl+Break or the console window closing: a last line, then a clean exit.
#[cfg(windows)]
unsafe extern "system" fn on_console_end(_event: u32) -> i32 {
    final_line();
    std::process::exit(0);
}

fn final_line() {
    let f = faked();
    let list: Vec<String> = NAMES.iter().zip(f).map(|(n, c)| format!("{n}={c}")).collect();
    tracing::info!("headless: stopped after {} ticks; faked reads: {}", ticks(), list.join(" "));
    eprintln!("headless: stopped after {} ticks", ticks());
}

#[cfg(windows)]
fn report_loop() {
    use std::collections::HashMap;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetThreadTimes, THREAD_QUERY_INFORMATION};

    let ft = |t: &FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    let (mut last_ticks, mut last_nanos, mut last_faked) = (0u64, 0u64, [0u64; KINDS]);
    let mut seen: HashMap<u32, u64> = HashMap::new();
    let mut since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let wall = since.elapsed().as_secs_f64().max(0.001);
        since = Instant::now();
        let mut by_class: HashMap<&'static str, u64> = HashMap::new();
        for (tid, handle) in crate::threadcpu::threads_with(THREAD_QUERY_INFORMATION) {
            let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
            let (mut c, mut e, mut k, mut u) = (zero, zero, zero, zero);
            // SAFETY: a thread handle `threads_with` opened; four FILETIMEs to fill.
            let ok = unsafe { GetThreadTimes(handle, &mut c, &mut e, &mut k, &mut u) };
            if ok != 0 {
                let total = ft(&k) + ft(&u);
                let before = seen.insert(tid, total).unwrap_or(total);
                let delta = total.saturating_sub(before);
                if delta > 0 {
                    let class = thread_class(&crate::threadcpu::name_of(handle));
                    *by_class.entry(class).or_default() += delta;
                }
            }
            // SAFETY: a handle `threads_with` opened.
            unsafe { CloseHandle(handle) };
        }
        let (t, n, f) = (ticks(), TICK_NANOS.load(Ordering::Relaxed), faked());
        let dt = t - last_ticks;
        let frame_ms = if dt > 0 { (n - last_nanos) as f64 / dt as f64 / 1e6 } else { 0.0 };
        let faked_text: Vec<String> =
            NAMES.iter().zip(f.iter().zip(last_faked)).map(|(name, (now, was))| format!("{name}+{}", now - was)).collect();
        let mut cpu: Vec<(&str, f64)> = by_class.into_iter().map(|(c, v)| (c, v as f64 / 1e4 / wall)).collect();
        cpu.sort_by(|a, b| a.0.cmp(b.0));
        let cpu_text: Vec<String> = cpu.iter().map(|(c, ms)| format!("{c}={ms:.0}ms/s")).collect();
        let players = crate::server::players_text().map(|p| format!("; {p}")).unwrap_or_default();
        tracing::info!(
            "headless: {:.1} ticks/s, sim frame {:.2} ms, total {} ticks; faked reads {}; cpu {}{players}",
            dt as f64 / wall,
            frame_ms,
            t,
            faked_text.join(" "),
            cpu_text.join(" "),
        );
        (last_ticks, last_nanos, last_faked) = (t, n, f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ecores::CpuSet;

    #[test]
    fn the_division_at_the_crash_has_its_length() {
        // div dword ptr [rdi+10Ch]: F7 B7 0C 01 00 00 (mod 2, reg 6, rm 7), disp32.
        assert_eq!(div_at(&[0xF7, 0xB7, 0x0C, 0x01, 0x00, 0x00, 0x48, 0x63]), Some((6, 32)));
        // div ecx: F7 F1.
        assert_eq!(div_at(&[0xF7, 0xF1, 0x90]), Some((2, 32)));
        // idiv r9 (REX.WB): 49 F7 F9.
        assert_eq!(div_at(&[0x49, 0xF7, 0xF9, 0x90]), Some((3, 64)));
        // div byte ptr [rsp+8]: F6 74 24 08 (SIB, disp8).
        assert_eq!(div_at(&[0xF6, 0x74, 0x24, 0x08, 0x90]), Some((4, 8)));
        // div dword ptr [rip+disp32]: F7 35 xx xx xx xx.
        assert_eq!(div_at(&[0xF7, 0x35, 1, 2, 3, 4, 0x90]), Some((6, 32)));
        // div word ptr [rax]: 66 F7 30.
        assert_eq!(div_at(&[0x66, 0xF7, 0x30, 0x90]), Some((3, 16)));
        // not a division: mul (F7 /4), a mov.
        assert_eq!(div_at(&[0xF7, 0xE1]), None);
        assert_eq!(div_at(&[0x8B, 0x07]), None);
    }

    #[test]
    fn a_breakpoint_place_is_counted_by_its_address() {
        // (Addresses no other test uses: the table is the process's.)
        assert_eq!(note_skipped(0xdead_0001), Some(1));
        assert_eq!(note_skipped(0xdead_0002), Some(1));
        assert_eq!(note_skipped(0xdead_0001), Some(2));
        assert_eq!(note_skipped(0xdead_0001), Some(3));
    }

    fn set(logical: u8, class: u8) -> CpuSet {
        CpuSet { id: 256 + u32::from(logical), logical, class }
    }

    /// 8 P cores with two threads each (class 1, processors 0-15) and 16 E cores (class 0, 16-31).
    fn hybrid() -> Vec<CpuSet> {
        (0..32u8).map(|i| set(i, u8::from(i < 16))).collect()
    }

    #[test]
    fn the_option_is_off_unless_it_is_one() {
        assert!(!flag_on(None));
        assert!(!flag_on(Some("")));
        assert!(!flag_on(Some("0")));
        assert!(!flag_on(Some("yes")));
        assert!(flag_on(Some("1")));
        assert!(flag_on(Some(" 1 ")));
    }

    #[test]
    fn nothing_is_counted_and_nothing_waits_when_the_option_is_off() {
        // (This test process does not set VIGILANTE_HEADLESS.)
        assert!(!enabled());
        fake(Fake::ValueWrite, 5);
        assert_eq!(faked(), [0; KINDS]);
        assert!(!uncapped());
        assert_eq!(interval(Duration::from_millis(33)), Duration::from_millis(33));
    }

    #[test]
    fn tick_rates() {
        assert_eq!(parse_tick(None), Tick::Title);
        assert_eq!(parse_tick(Some("0")), Tick::Uncapped);
        assert_eq!(parse_tick(Some("30")), Tick::Hz(30.0));
        assert_eq!(parse_tick(Some("-5")), Tick::Title);
        assert_eq!(parse_tick(Some("fast")), Tick::Title);
    }

    #[test]
    fn core_specs_parse() {
        assert_eq!(parse_cores(""), Ok(None));
        assert_eq!(parse_cores("none"), Ok(None));
        assert_eq!(parse_cores("E"), Ok(Some(Cores::E(None))));
        assert_eq!(parse_cores("p:4"), Ok(Some(Cores::P(Some(4)))));
        assert_eq!(parse_cores("all"), Ok(Some(Cores::All)));
        assert_eq!(parse_cores("0-3,8"), Ok(Some(Cores::List(0b1_0000_1111))));
        assert_eq!(parse_cores("0xFF0000"), Ok(Some(Cores::List(0xFF0000))));
        assert!(parse_cores("e:0").is_err());
        assert!(parse_cores("0xZZ").is_err());
        assert!(parse_cores("5-2").is_err());
        assert!(parse_cores("64").is_err());
        assert!(parse_cores("banana").is_err());
    }

    #[test]
    fn efficiency_cores_of_a_hybrid_host() {
        let all = u64::from(u32::MAX);
        assert_eq!(select(&Cores::E(None), &hybrid(), all), Ok(0xFFFF_0000));
        assert_eq!(select(&Cores::P(None), &hybrid(), all), Ok(0x0000_FFFF));
        assert_eq!(select(&Cores::E(Some(8)), &hybrid(), all), Ok(0x00FF_0000));
        assert_eq!(mask_text(0xFFFF_0000), "16-31");
        assert_eq!(mask_text(0b1_0000_1111), "0-3,8");
    }

    #[test]
    fn a_choice_stays_inside_the_process_mask() {
        // The process may use only 0-23: the E cores are 16-23.
        assert_eq!(select(&Cores::E(None), &hybrid(), 0x00FF_FFFF), Ok(0x00FF_0000));
        assert_eq!(select(&Cores::List(0xFF00_0000), &hybrid(), 0x00FF_FFFF), Err("no processor of that choice is in the process's allowed set".into()));
        assert_eq!(select(&Cores::All, &hybrid(), 0xF0), Ok(0xF0));
    }

    #[test]
    fn a_host_of_one_kind_of_core_has_no_p_or_e() {
        let flat: Vec<CpuSet> = (0..16u8).map(|i| set(i, 0)).collect();
        assert!(select(&Cores::E(None), &flat, 0xFFFF).is_err());
        assert!(select(&Cores::P(None), &flat, 0xFFFF).is_err());
        assert_eq!(select(&Cores::All, &flat, 0xFFFF), Ok(0xFFFF));
        assert!(select(&Cores::E(None), &[], 0xFFFF).is_err());
    }

    #[test]
    fn priorities() {
        assert_eq!(parse_priority(None), Ok(Priority::BelowNormal));
        assert_eq!(parse_priority(Some("IDLE")), Ok(Priority::Idle));
        assert_eq!(parse_priority(Some("normal")), Ok(Priority::Normal));
        assert!(parse_priority(Some("high")).is_err());
    }

    /// The contract a headless run stands on, with no device at all (this test process has none): a fence the title
    /// makes signals at once, its value is what the title reads, a signal that finds no queue holding anything
    /// needs no host, and an event the title waits with is set when the value is reached.
    #[test]
    fn with_no_host_device_a_fence_signals_at_once() {
        let mut fence: crate::object::This = std::ptr::null_mut();
        let hr = crate::fence::create(std::ptr::null_mut(), 0, 0, &crate::fence::FENCE_IIDS[0], &mut fence);
        assert!(hr >= 0 && !fence.is_null());
        assert_eq!(crate::fence::value(fence), 0);
        crate::fence::set(fence, 7);
        assert_eq!(crate::fence::value(fence), 7);
        assert_eq!(crate::fence::signal(fence, 9), 0);
        assert_eq!(crate::fence::value(fence), 9);
    }

    #[test]
    fn thread_classes() {
        assert_eq!(thread_class("vg-pipelines-3"), "pipelines");
        assert_eq!(thread_class("vg-compile-memory"), "pipelines");
        assert_eq!(thread_class("D3D Background Thread 1"), "d3d");
        assert_eq!(thread_class("vg-relay"), "layer");
        assert_eq!(thread_class("title: submits"), "title");
        assert_eq!(thread_class(""), "title");
        assert_eq!(thread_class("worker"), "other");
    }
}
