//! Where the process's CPU time goes, by thread: one line a second in the run's log.
//!
//! The frame line says what the layer waits for (the submission lock, the frame cap, the present, the
//! card) and when none of them is the answer the time is in the title's own threads. This line says in
//! which: each thread's share of a core over the last second (user and kernel time apart), the busiest
//! first, the total in cores, and how many threads are over 5% of a core. One thread near 100% is a title
//! that is bound by that thread; many threads each at a fraction is one that is bound by the sum.
//!
//! A thread of its own ([`start`]) wakes once a second at a low priority. The list of this process's threads
//! is walked with `NtGetNextThread` every [`REFRESH`] seconds (a toolhelp snapshot would list every thread of
//! the machine, and costs about 35 ms); each second it reads `GetThreadTimes` of each thread it holds a
//! handle to, a call of under a microsecond each. `VIGILANTE_THREAD_TIMES=0` turns it off.

use std::collections::HashMap;

/// Threads listed in the line.
const TOP: usize = 8;
/// A thread over this share of a core is counted in "over 5%".
const BUSY: f64 = 0.05;
/// A thread this busy is said to hold the title to one core.
const SATURATED: f64 = 0.90;

/// One thread's times at one reading, in 100 ns units (what `GetThreadTimes` counts in).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Reading {
    pub tid: u32,
    pub name: String,
    pub user: u64,
    pub kernel: u64,
}

/// One thread's share of the last interval, in cores (1.0 is one whole core).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Share {
    pub tid: u32,
    pub name: String,
    pub user: f64,
    pub kernel: f64,
}

impl Share {
    fn total(&self) -> f64 {
        self.user + self.kernel
    }
}

/// What the readings of the interval before were, to take differences from.
#[derive(Default)]
pub(crate) struct Tracker {
    last: HashMap<u32, (u64, u64)>,
}

impl Tracker {
    /// The shares of `now` over `wall` (100 ns units since the reading before). A thread not seen before has
    /// no earlier reading, so it has no share this time; one that is gone is forgotten.
    pub(crate) fn step(&mut self, now: &[Reading], wall: u64) -> Vec<Share> {
        let wall = wall.max(1) as f64;
        let mut shares = Vec::with_capacity(now.len());
        let mut next = HashMap::with_capacity(now.len());
        for r in now {
            if let Some(&(user, kernel)) = self.last.get(&r.tid) {
                shares.push(Share {
                    tid: r.tid,
                    name: r.name.clone(),
                    user: r.user.saturating_sub(user) as f64 / wall,
                    kernel: r.kernel.saturating_sub(kernel) as f64 / wall,
                });
            }
            next.insert(r.tid, (r.user, r.kernel));
        }
        self.last = next;
        shares
    }
}

/// The one line: the busiest `TOP` threads, the total, how many are busy, and whether one thread is the limit.
pub(crate) fn line(shares: &[Share]) -> String {
    let mut order: Vec<&Share> = shares.iter().collect();
    order.sort_by(|a, b| b.total().total_cmp(&a.total()).then(a.tid.cmp(&b.tid)));
    let total: f64 = order.iter().map(|s| s.total()).sum();
    let busy = order.iter().filter(|s| s.total() >= BUSY).count();
    let shown: Vec<String> = order
        .iter()
        .take(TOP)
        .map(|s| format!("{}[{}] {:.0}% (user {:.0}, kernel {:.0})", s.name, s.tid, s.total() * 100.0, s.user * 100.0, s.kernel * 100.0))
        .collect();
    let mut out = format!("threads by CPU: {}; total {total:.1} cores, {busy} threads over 5%", shown.join(", "));
    if let Some(top) = order.first()
        && top.total() >= SATURATED
    {
        out.push_str(&format!("; {} is at {:.0}% of a core, so one thread is the limit", top.name, top.total() * 100.0));
    }
    out
}

/// A name for a thread with none: `thread <id>` and where it started.
pub(crate) fn unnamed(tid: u32, start: Option<&str>) -> String {
    match start {
        Some(at) => format!("thread {tid} @{at}"),
        None => format!("thread {tid}"),
    }
}

/// Whether the line is wanted (`VIGILANTE_THREAD_TIMES=0` turns it off).
fn wanted() -> bool {
    // (The readings take the busiest threads from this line's thread: asked for, it runs.)
    crate::readings::on() || std::env::var("VIGILANTE_THREAD_TIMES").map_or(true, |v| v != "0")
}

/// Starts the thread that says the line, once.
#[cfg(windows)]
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        if !wanted() {
            return;
        }
        let _ = std::thread::Builder::new().name("vg-thread-times".into()).spawn(run);
    });
}

#[cfg(not(windows))]
pub(crate) fn start() {}

/// Seconds between walks of the thread list (a walk of this process's threads is a few microseconds).
#[cfg(windows)]
const REFRESH: u32 = 2;

#[cfg(windows)]
struct Held {
    handle: windows_sys::Win32::Foundation::HANDLE,
    name: String,
    /// Seconds since a name was last asked for, for a thread that has none yet.
    unnamed_for: u32,
    start: Option<String>,
}

#[cfg(windows)]
fn run() {
    use std::time::{Duration, Instant};
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadTimes, SetThreadPriority, THREAD_PRIORITY_LOWEST};

    // SAFETY: the current thread's pseudo handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
    let mut held: HashMap<u32, Held> = HashMap::new();
    let mut tracker = Tracker::default();
    let mut since = Instant::now();
    let mut tick = 0u32;
    let ft = |t: &FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if tick % REFRESH == 0 {
            let mut seen = std::collections::HashSet::new();
            for (tid, handle) in threads() {
                seen.insert(tid);
                if held.contains_key(&tid) {
                    // SAFETY: a handle `threads` opened, not kept.
                    unsafe { CloseHandle(handle) };
                } else {
                    held.insert(tid, Held { handle, name: String::new(), unnamed_for: REFRESH, start: start_of(handle) });
                }
            }
            held.retain(|tid, h| {
                let alive = seen.contains(tid);
                if !alive {
                    // SAFETY: a handle this thread opened.
                    unsafe { CloseHandle(h.handle) };
                }
                alive
            });
        }
        tick = tick.wrapping_add(1);
        let wall = since.elapsed();
        since = Instant::now();
        let mut now = Vec::with_capacity(held.len());
        for (&tid, h) in held.iter_mut() {
            if h.name.is_empty() && h.unnamed_for >= REFRESH {
                h.name = name_of(h.handle);
                h.unnamed_for = 0;
            }
            h.unnamed_for += 1;
            let (mut created, mut exited, mut kernel, mut user) = (FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 });
            // SAFETY: a thread handle held open; four FILETIMEs to fill.
            let ok = unsafe { GetThreadTimes(h.handle, &mut created, &mut exited, &mut kernel, &mut user) };
            if ok == 0 || ft(&exited) != 0 {
                continue;
            }
            let mut name = if !h.name.is_empty() {
                h.name.clone()
            } else {
                role_name(tid).unwrap_or_else(|| unnamed(tid, h.start.as_deref()))
            };
            if crate::ecores::moved(tid) {
                // (Moved to the efficiency cores by `VIGILANTE_BACKGROUND_ECORES`.)
                name.push_str(" (E)");
            }
            now.push(Reading { tid, name, user: ft(&user), kernel: ft(&kernel) });
        }
        let shares = tracker.step(&now, (wall.as_nanos() / 100) as u64);
        if crate::readings::on() {
            let all: Vec<(String, f64)> = shares.iter().map(|s| (s.name.clone(), s.user + s.kernel)).collect();
            crate::readings::threads(&all);
        }
        if !shares.is_empty() {
            tracing::info!("{}", line(&shares));
        }
    }
}

#[cfg(windows)]
#[link(name = "ntdll")]
unsafe extern "system" {
    /// The next thread of `process` after `thread` (null for the first), as a handle with `access`: walks
    /// this process's threads alone, where a toolhelp snapshot lists every thread of the machine (about
    /// 35 ms here). Not in the SDK's headers, but exported by ntdll since Vista.
    fn NtGetNextThread(
        process: windows_sys::Win32::Foundation::HANDLE,
        thread: windows_sys::Win32::Foundation::HANDLE,
        access: u32,
        attributes: u32,
        flags: u32,
        next: *mut windows_sys::Win32::Foundation::HANDLE,
    ) -> i32;
}

/// Every thread of this process: its id and a handle (the caller closes it) to read its times, name and
/// start address with.
#[cfg(windows)]
fn threads() -> Vec<(u32, windows_sys::Win32::Foundation::HANDLE)> {
    threads_with(windows_sys::Win32::System::Threading::THREAD_QUERY_INFORMATION)
}

/// [`threads`] with the handles opened for `access` (`ecores.rs` sets a thread's CPU set and priority).
#[cfg(windows)]
pub(crate) fn threads_with(access: u32) -> Vec<(u32, windows_sys::Win32::Foundation::HANDLE)> {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetThreadId};

    let mut out = Vec::new();
    let mut cursor: HANDLE = std::ptr::null_mut();
    loop {
        let mut next: HANDLE = std::ptr::null_mut();
        // SAFETY: the current process's pseudo handle, a cursor this loop owns, and a handle to fill.
        let status = unsafe { NtGetNextThread(GetCurrentProcess(), cursor, access, 0, 0, &mut next) };
        if !cursor.is_null() {
            // SAFETY: the handle the last step made; each is kept in `out` as a copy of its own.
            let tid = unsafe { GetThreadId(cursor) };
            out.push((tid, cursor));
        }
        if status != 0 || next.is_null() {
            break;
        }
        cursor = next;
        if out.len() > 4096 {
            // SAFETY: a handle made and not kept.
            unsafe { CloseHandle(cursor) };
            break;
        }
    }
    out
}

/// The name a thread was given (`SetThreadDescription`), or empty.
#[cfg(windows)]
pub(crate) fn name_of(handle: windows_sys::Win32::Foundation::HANDLE) -> String {
    use windows_sys::Win32::System::Threading::GetThreadDescription;
    // SAFETY: the system's string, freed with `LocalFree`.
    unsafe {
        let mut text: *mut u16 = std::ptr::null_mut();
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let mut n = 0;
        while *text.add(n) != 0 && n < 64 {
            n += 1;
        }
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
        windows_sys::Win32::Foundation::LocalFree(text.cast());
        name
    }
}

/// Where a thread started, as `module+offset`.
#[cfg(windows)]
fn start_of(handle: windows_sys::Win32::Foundation::HANDLE) -> Option<String> {
    use windows_sys::Wdk::System::Threading::{NtQueryInformationThread, ThreadQuerySetWin32StartAddress};
    use windows_sys::Win32::Foundation::HMODULE;
    use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW};

    let mut start: usize = 0;
    // SAFETY: writes one pointer-sized start address.
    let status = unsafe { NtQueryInformationThread(handle, ThreadQuerySetWin32StartAddress, (&raw mut start).cast(), size_of::<usize>() as u32, std::ptr::null_mut()) };
    if status != 0 || start == 0 {
        return None;
    }
    let mut module: HMODULE = std::ptr::null_mut();
    // SAFETY: looks up the module holding `start`; no reference taken.
    let found = unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, start as *const u16, &mut module) };
    if found == 0 {
        return Some(format!("{start:#x}"));
    }
    let mut path = [0u16; 260];
    // SAFETY: `module` is loaded; the buffer length is passed.
    let len = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) };
    let path = String::from_utf16_lossy(&path[..len as usize]);
    let file = path.rsplit('\\').next().unwrap_or(&path);
    Some(format!("{file}+{:#x}", start - module as usize))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(tid: u32, name: &str, user: u64, kernel: u64) -> Reading {
        Reading { tid, name: name.into(), user, kernel }
    }

    const SEC: u64 = 10_000_000;

    #[test]
    fn a_thread_has_no_share_until_it_was_read_twice() {
        let mut t = Tracker::default();
        assert!(t.step(&[r(1, "a", 0, 0)], SEC).is_empty());
        let s = t.step(&[r(1, "a", SEC / 2, SEC / 10)], SEC);
        assert_eq!(s.len(), 1);
        assert!((s[0].user - 0.5).abs() < 1e-9 && (s[0].kernel - 0.1).abs() < 1e-9);
    }

    #[test]
    fn the_share_is_taken_over_the_wall_time_not_a_second() {
        let mut t = Tracker::default();
        t.step(&[r(1, "a", 0, 0)], SEC);
        let s = t.step(&[r(1, "a", SEC, 0)], 2 * SEC);
        assert!((s[0].user - 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_thread_that_is_gone_is_forgotten_and_a_new_one_waits() {
        let mut t = Tracker::default();
        t.step(&[r(1, "a", 0, 0), r(2, "b", 0, 0)], SEC);
        let s = t.step(&[r(2, "b", SEC, 0), r(3, "c", SEC, 0)], SEC);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].tid, 2);
    }

    #[test]
    fn a_counter_that_went_back_is_a_zero_not_a_wrap() {
        let mut t = Tracker::default();
        t.step(&[r(1, "a", 100, 100)], SEC);
        let s = t.step(&[r(1, "a", 50, 50)], SEC);
        assert_eq!(s[0].total(), 0.0);
    }

    fn sh(tid: u32, name: &str, user: f64, kernel: f64) -> Share {
        Share { tid, name: name.into(), user, kernel }
    }

    #[test]
    fn the_line_is_sorted_busiest_first_with_the_total_and_the_busy_count() {
        let shares = [sh(1, "idle", 0.01, 0.0), sh(2, "record-3", 0.40, 0.01), sh(3, "GameMain", 0.60, 0.20), sh(4, "xma", 0.04, 0.02)];
        let l = line(&shares);
        assert_eq!(l, "threads by CPU: GameMain[3] 80% (user 60, kernel 20), record-3[2] 41% (user 40, kernel 1), xma[4] 6% (user 4, kernel 2), idle[1] 1% (user 1, kernel 0); total 1.3 cores, 3 threads over 5%");
    }

    #[test]
    fn a_thread_near_a_whole_core_is_named_as_the_limit() {
        let l = line(&[sh(7, "GameMain", 0.71, 0.25), sh(8, "other", 0.1, 0.0)]);
        assert!(l.ends_with("; GameMain is at 96% of a core, so one thread is the limit"), "{l}");
        assert!(!line(&[sh(7, "GameMain", 0.5, 0.0)]).contains("limit"));
    }

    #[test]
    fn only_the_top_eight_are_listed_but_all_are_counted() {
        let shares: Vec<Share> = (0..12).map(|i| sh(i, &format!("t{i}"), 0.10, 0.0)).collect();
        let l = line(&shares);
        assert_eq!(l.matches("% (user").count(), TOP);
        assert!(l.contains("total 1.2 cores, 12 threads over 5%"), "{l}");
    }

    #[test]
    fn an_unnamed_thread_is_said_by_its_id_and_start() {
        assert_eq!(unnamed(9, Some("game.exe+0x1234")), "thread 9 @game.exe+0x1234");
        assert_eq!(unnamed(9, None), "thread 9");
    }

    /// `cargo test --release -p vg-gpu cost_of_a_pass -- --ignored --nocapture`: what a walk and a read of every thread cost.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn cost_of_a_pass() {
        use windows_sys::Win32::Foundation::FILETIME;
        use windows_sys::Win32::System::Threading::GetThreadTimes;
        let spawned: Vec<_> = (0..60).map(|_| std::thread::spawn(|| std::thread::sleep(std::time::Duration::from_secs(2)))).collect();
        let first = std::time::Instant::now();
        for (_, h) in threads() {
            // SAFETY: handles `threads` made.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
        }
        let first = first.elapsed();
        let t = std::time::Instant::now();
        let handles: Vec<_> = threads().into_iter().map(|(_, h)| h).collect();
        let snap = (first, t.elapsed());
        let t = std::time::Instant::now();
        for _ in 0..100 {
            for &h in &handles {
                let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
                let (mut a, mut b, mut c, mut d) = (z, z, z, z);
                // SAFETY: handles opened above; four FILETIMEs to fill.
                unsafe { GetThreadTimes(h, &mut a, &mut b, &mut c, &mut d) };
            }
        }
        println!("walk {snap:?}; one read of {} threads {:?}", handles.len(), t.elapsed() / 100);
        drop(spawned);
    }

    #[cfg(windows)]
    #[test]
    fn this_process_has_threads_and_a_start_address_can_be_read() {
        let found = threads();
        assert!(!found.is_empty());
        // SAFETY: the calling thread's id.
        let me = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let (_, h) = *found.iter().find(|(tid, _)| *tid == me).expect("this thread is among them");
        let _ = name_of(h);
        let start = start_of(h);
        assert!(start.is_some(), "a start address and its module");
        for (_, h) in found {
            // SAFETY: handles `threads` made.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(h) };
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// The title's threads by what they do.
// ---------------------------------------------------------------------------------------------------------

/// The title's threads the layer's calls run on, by the first role each was seen in: thread id, the role's
/// name as the profiler is given it (`vg_tracy::title_thread_name`), and the number of that role.
static ROLES: std::sync::Mutex<Vec<(u32, &'static str, u32)>> = std::sync::Mutex::new(Vec::new());

/// Called by a title thread at each of the layer's calls that has a role (the calls the profiler names the
/// thread by): the first call on a thread notes it, the rest read one thread-local flag. The title's threads
/// carry no description of their own, so without this the panel could only say `thread <id>`.
#[inline]
pub(crate) fn title_role(role: &'static str) {
    #[cfg(windows)]
    {
        thread_local! {
            static NOTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if NOTED.with(|n| n.replace(true)) {
            return;
        }
        // SAFETY: a plain query.
        let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        let mut roles = ROLES.lock().unwrap_or_else(|e| e.into_inner());
        let number = roles.iter().filter(|r| r.1 == role).count() as u32 + 1;
        roles.push((tid, role, number));
    }
    #[cfg(not(windows))]
    let _ = role;
}

/// The short name of a role for the panel, and whether several threads can have it (`Recorder 2`).
pub(crate) fn role_label(role: &str, number: u32) -> String {
    match role {
        "title: submits" => "Submit".to_owned(),
        "title: records lists" => format!("Recorder {number}"),
        "title: presents" => "Title render".to_owned(),
        "title: waits for frame events" => "Frame events".to_owned(),
        other => other.trim_start_matches("title: ").to_owned(),
    }
}

/// The name of the title's thread `tid` by its role, if the layer saw it in one.
pub(crate) fn role_name(tid: u32) -> Option<String> {
    let roles = ROLES.lock().unwrap_or_else(|e| e.into_inner());
    roles.iter().find(|r| r.0 == tid).map(|r| role_label(r.1, r.2))
}

#[cfg(test)]
mod role_tests {
    use super::*;

    #[test]
    fn roles_get_short_names_and_recorders_are_numbered() {
        assert_eq!(role_label("title: submits", 1), "Submit");
        assert_eq!(role_label("title: records lists", 2), "Recorder 2");
        assert_eq!(role_label("title: presents", 1), "Title render");
    }

    #[test]
    fn a_thread_is_named_after_the_first_role_it_is_seen_in() {
        let t = std::thread::spawn(|| {
            title_role("title: records lists");
            title_role("title: submits");
            unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() }
        });
        let tid = t.join().unwrap();
        assert!(role_name(tid).is_some_and(|n| n.starts_with("Recorder ")));
    }
}
