//! Keeps the process's background worker threads off the performance cores, on a processor that has two kinds.
//!
//! The thread line (`threadcpu.rs`) showed three to six `D3D Background Thread N` threads, the Direct3D 12
//! runtime's and the card driver's workers, at 95 to 100% of a core for minutes while the title ran. They are
//! made inside the process, so their placement cannot be set when they start, and the layer's placement
//! (`vg-hle` `placement.rs`) binds the title's threads to the better cores and leaves every other thread free
//! on all of them, so these workers take processors from the title's threads while the efficiency cores idle.
//!
//! `VIGILANTE_BACKGROUND_ECORES=1` (off by default) moves them: once a second a thread of its own walks this
//! process's threads, and each one named `D3D Background Thread ...` or `larp-pipelines-...` that nothing has
//! placed is given the efficiency cores as its CPU set (`SetThreadSelectedCpuSets`: the scheduler prefers
//! them, and a thread is not stuck there if they are all busy). Nothing else is touched: not the title's
//! threads, the layer's frame threads, the recording threads, nor any thread that already has a CPU set or an
//! affinity narrower than the process's. A processor with one kind of core, or with fewer than
//! [`MIN_ECORES`] efficiency cores, gets one line in the log and nothing is moved.
//!
//! `VIGILANTE_BACKGROUND_LOWPRIO=1` (off by default) also puts those threads one step below normal priority, on any
//! processor.

use std::collections::HashSet;
use std::sync::Mutex;

/// Fewer efficiency cores than this and the option does nothing: too few to be worth sending work to.
pub(crate) const MIN_ECORES: usize = 4;

/// One processor of the host's CPU sets: the id `SetThreadSelectedCpuSets` takes, its number and its
/// efficiency class (a higher class is a faster core).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CpuSet {
    pub id: u32,
    pub logical: u8,
    pub class: u8,
}

/// The CPU set ids of the efficiency cores: the processors of the lowest efficiency class, where the host has
/// more than one class and at least [`MIN_ECORES`] processors of the lowest one. `None` otherwise.
pub(crate) fn efficient(sets: &[CpuSet]) -> Option<Vec<u32>> {
    let lowest = sets.iter().map(|s| s.class).min()?;
    let highest = sets.iter().map(|s| s.class).max()?;
    if lowest == highest {
        return None;
    }
    let ids: Vec<u32> = sets.iter().filter(|s| s.class == lowest).map(|s| s.id).collect();
    (ids.len() >= MIN_ECORES).then_some(ids)
}

/// The processors' numbers as ranges, "16-31".
pub(crate) fn listed(sets: &[CpuSet], ids: &[u32]) -> String {
    let mut n: Vec<u8> = sets.iter().filter(|s| ids.contains(&s.id)).map(|s| s.logical).collect();
    n.sort_unstable();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < n.len() {
        let mut j = i;
        while j + 1 < n.len() && n[j + 1] == n[j] + 1 {
            j += 1;
        }
        out.push(if j > i { format!("{}-{}", n[i], n[j]) } else { n[i].to_string() });
        i = j + 1;
    }
    out.join(", ")
}

/// Whether a thread with this name is one of the background workers this module moves.
pub(crate) fn is_background(name: &str) -> bool {
    name.starts_with("D3D Background Thread") || name.starts_with("larp-pipelines")
}

/// The CPU sets in the bytes `GetSystemCpuSetInformation` wrote: entries of a size and a type (0 is a CPU
/// set), the id at 8, the group at 12, the processor's number at 14 and the efficiency class at 18. Those of
/// another group than 0 are left out (a thread's CPU set may name any, but the numbers listed are of group 0).
pub(crate) fn parse_cpu_sets(bytes: &[u8]) -> Vec<CpuSet> {
    let le = |at: usize, n: usize| bytes[at..at + n].iter().rev().fold(0u64, |v, &b| v << 8 | u64::from(b));
    let mut out = Vec::new();
    let mut at = 0;
    while at + 8 <= bytes.len() {
        let size = le(at, 4) as usize;
        if size < 8 || at + size > bytes.len() {
            break;
        }
        if le(at + 4, 4) == 0 && size >= 20 && le(at + 12, 2) == 0 {
            out.push(CpuSet { id: le(at + 8, 4) as u32, logical: bytes[at + 14], class: bytes[at + 18] });
        }
        at += size;
    }
    out
}

/// Threads moved so far, by id.
static MOVED: Mutex<Option<HashSet<u32>>> = Mutex::new(None);

/// Whether the thread was moved to the efficiency cores by this module (the thread line marks it).
pub(crate) fn moved(tid: u32) -> bool {
    MOVED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains(&tid))
}

fn mark_moved(tid: u32) {
    MOVED.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashSet::new).insert(tid);
}

fn flag(name: &str) -> bool {
    std::env::var(name).is_ok_and(|v| v == "1")
}

/// Starts the thread that moves the workers, once, if either option is set.
#[cfg(windows)]
pub(crate) fn start() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let (cores, low) = (flag("VIGILANTE_BACKGROUND_ECORES"), flag("VIGILANTE_BACKGROUND_LOWPRIO"));
        if !cores && !low {
            return;
        }
        let _ = std::thread::Builder::new().name("larp-background-cores".into()).spawn(move || run(cores, low));
    });
}

#[cfg(not(windows))]
pub(crate) fn start() {}

/// The host's CPU sets.
#[cfg(windows)]
fn cpu_sets() -> Vec<CpuSet> {
    use windows_sys::Win32::System::SystemInformation::GetSystemCpuSetInformation;
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut len = 0u32;
    // SAFETY: asks for the size; nothing is written.
    unsafe { GetSystemCpuSetInformation(std::ptr::null_mut(), 0, &mut len, GetCurrentProcess(), 0) };
    if len == 0 {
        return Vec::new();
    }
    // (In 8-byte words: the entries hold 8-byte fields.)
    let mut words = vec![0u64; (len as usize).div_ceil(8)];
    // SAFETY: a buffer of `len` bytes at least, and the length passed.
    let ok = unsafe { GetSystemCpuSetInformation(words.as_mut_ptr().cast(), len, &mut len, GetCurrentProcess(), 0) };
    if ok == 0 {
        return Vec::new();
    }
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).take(len as usize).collect();
    parse_cpu_sets(&bytes)
}

#[cfg(windows)]
fn run(cores: bool, low: bool) {
    use std::collections::HashMap;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, GetThreadSelectedCpuSets, SetThreadPriority, SetThreadSelectedCpuSets, THREAD_PRIORITY_BELOW_NORMAL,
        THREAD_PRIORITY_NORMAL, THREAD_QUERY_INFORMATION, THREAD_SET_INFORMATION,
    };

    // SAFETY: the current thread's pseudo handle.
    unsafe { SetThreadPriority(GetCurrentThread(), windows_sys::Win32::System::Threading::THREAD_PRIORITY_LOWEST) };
    let sets = cpu_sets();
    let target = if cores {
        match efficient(&sets) {
            Some(ids) => {
                tracing::info!(
                    "background cores: VIGILANTE_BACKGROUND_ECORES=1; {} efficiency cores found (processors {}): the D3D background threads and the layer's pipeline workers are given them as their CPU set",
                    ids.len(),
                    listed(&sets, &ids)
                );
                Some(ids)
            }
            None => {
                tracing::info!("background cores: this CPU has no efficiency cores (or fewer than {MIN_ECORES}); VIGILANTE_BACKGROUND_ECORES is ignored");
                None
            }
        }
    } else {
        None
    };
    if target.is_none() && !low {
        return;
    }
    // Per thread: how many times it was found unnamed (a thread named late is asked again), or done with.
    let mut seen: HashMap<u32, u8> = HashMap::new();
    let (mut on_cores, mut d3d, mut pipes, mut said) = (0usize, 0usize, 0usize, (usize::MAX, 0usize, 0usize));
    let mut tick = 0u32;
    loop {
        std::thread::sleep(Duration::from_secs(1));
        tick += 1;
        let mut alive = HashSet::new();
        for (tid, handle) in crate::threadcpu::threads_with(THREAD_QUERY_INFORMATION | THREAD_SET_INFORMATION) {
            alive.insert(tid);
            let tries = seen.get(&tid).copied().unwrap_or(0);
            if tries == u8::MAX {
                // SAFETY: a handle `threads_with` opened.
                unsafe { CloseHandle(handle) };
                continue;
            }
            let name = crate::threadcpu::name_of(handle);
            if name.is_empty() {
                // (A thread without a name yet: asked again for a few seconds, then left alone.)
                seen.insert(tid, if tries >= 8 { u8::MAX } else { tries + 1 });
            } else {
                seen.insert(tid, u8::MAX);
                if is_background(&name) {
                    // Left alone when anything placed it: a CPU set of its own.
                    let mut needed = 0u32;
                    // SAFETY: asks how many ids the thread has; nothing is written.
                    unsafe { GetThreadSelectedCpuSets(handle, std::ptr::null_mut(), 0, &mut needed) };
                    if let Some(ids) = target.as_ref().filter(|_| needed == 0) {
                        // SAFETY: the ids of this host's own CPU sets, and a handle with the access.
                        if unsafe { SetThreadSelectedCpuSets(handle, ids.as_ptr(), ids.len() as u32) } != 0 {
                            mark_moved(tid);
                            on_cores += 1;
                            if name.starts_with("D3D") {
                                d3d += 1;
                            } else {
                                pipes += 1;
                            }
                        }
                    }
                    // SAFETY: a handle with the access; priority read and set.
                    if low && unsafe { GetThreadPriority(handle) } == THREAD_PRIORITY_NORMAL {
                        unsafe { SetThreadPriority(handle, THREAD_PRIORITY_BELOW_NORMAL) };
                    }
                }
            }
            // SAFETY: a handle `threads_with` opened.
            unsafe { CloseHandle(handle) };
        }
        seen.retain(|tid, _| alive.contains(tid));
        if tick % 10 == 0 && target.is_some() && said != (on_cores, d3d, pipes) {
            said = (on_cores, d3d, pipes);
            tracing::info!("background cores: {on_cores} background threads given the efficiency cores so far ({d3d} D3D background, {pipes} pipeline workers)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(id: u32, logical: u8, class: u8) -> CpuSet {
        CpuSet { id, logical, class }
    }

    /// A 13900K: 8 P cores with two threads each (class 1, processors 0-15), 16 E cores (class 0, 16-31).
    fn hybrid() -> Vec<CpuSet> {
        (0..32u8).map(|i| set(256 + u32::from(i), i, u8::from(i < 16))).collect()
    }

    #[test]
    fn the_efficiency_cores_are_the_lowest_class_of_a_processor_with_two() {
        let ids = efficient(&hybrid()).unwrap();
        assert_eq!(ids.len(), 16);
        assert_eq!(ids[0], 256 + 16);
        assert_eq!(listed(&hybrid(), &ids), "16-31");
    }

    #[test]
    fn a_processor_of_one_kind_has_no_efficiency_cores() {
        let all: Vec<CpuSet> = (0..16u8).map(|i| set(u32::from(i), i, 0)).collect();
        assert_eq!(efficient(&all), None);
        assert_eq!(efficient(&[]), None);
    }

    #[test]
    fn too_few_efficiency_cores_are_not_used() {
        let mut few: Vec<CpuSet> = (0..8u8).map(|i| set(u32::from(i), i, 1)).collect();
        few.extend((8..11u8).map(|i| set(u32::from(i), i, 0)));
        assert_eq!(efficient(&few), None);
        few.push(set(11, 11, 0));
        assert_eq!(efficient(&few).unwrap().len(), 4);
    }

    #[test]
    fn ranges_are_said_in_runs() {
        let s = hybrid();
        let ids: Vec<u32> = [0u8, 1, 2, 5, 16, 17].iter().map(|&i| 256 + u32::from(i)).collect();
        assert_eq!(listed(&s, &ids), "0-2, 5, 16-17");
    }

    #[test]
    fn only_the_background_workers_are_named() {
        assert!(is_background("D3D Background Thread 6"));
        assert!(is_background("larp-pipelines-4"));
        assert!(!is_background("larp-thread-times"));
        assert!(!is_background("larp-texture-ahead"));
        assert!(!is_background("thread 29544 @larp-image-b99f876b74d4a77f.dll+0x2215ea0"));
        assert!(!is_background(""));
    }

    #[test]
    fn the_buffer_of_cpu_sets_is_read_by_its_entry_sizes() {
        // Two entries of 32 bytes: size, type 0, id, group 0, processor, core, cache, node, class, flags.
        let entry = |id: u32, logical: u8, class: u8, group: u16| {
            let mut e = vec![0u8; 32];
            e[0..4].copy_from_slice(&32u32.to_le_bytes());
            e[8..12].copy_from_slice(&id.to_le_bytes());
            e[12..14].copy_from_slice(&group.to_le_bytes());
            e[14] = logical;
            e[18] = class;
            e
        };
        let mut bytes = entry(256, 0, 1, 0);
        bytes.extend(entry(272, 16, 0, 0));
        bytes.extend(entry(300, 40, 0, 1));
        assert_eq!(parse_cpu_sets(&bytes), vec![set(256, 0, 1), set(272, 16, 0)]);
        // A truncated last entry is dropped, not read past the end.
        bytes.truncate(bytes.len() - 5);
        assert_eq!(parse_cpu_sets(&bytes).len(), 2);
    }

    /// `cargo test --release -p vg-gpu this_host -- --nocapture`: what this machine's CPU sets say.
    #[cfg(windows)]
    #[test]
    fn this_host_describes_its_cpu_sets() {
        let sets = cpu_sets();
        assert!(!sets.is_empty(), "the host lists its CPU sets");
        let eff = efficient(&sets);
        println!("{} processors; efficiency cores: {:?}", sets.len(), eff.as_ref().map(|ids| (ids.len(), listed(&sets, ids))));
    }

    /// The whole mechanism on this host, without the game: a thread named like a pipeline worker is moved to
    /// the efficiency cores within a few seconds, and one with another name is not.
    #[cfg(windows)]
    #[test]
    fn a_pipeline_worker_is_moved_and_another_thread_is_not() {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        if efficient(&cpu_sets()).is_none() {
            return; // (not a hybrid host: nothing to move to)
        }
        // SAFETY: the test sets the variables before any other thread reads them.
        unsafe { std::env::set_var("VIGILANTE_BACKGROUND_ECORES", "1") };
        let (tx, rx) = std::sync::mpsc::channel();
        let worker = {
            let tx = tx.clone();
            std::thread::Builder::new()
                .name("larp-pipelines-test".into())
                .spawn(move || {
                    // SAFETY: the calling thread's id.
                    tx.send((true, unsafe { GetCurrentThreadId() })).unwrap();
                    std::thread::sleep(std::time::Duration::from_secs(4));
                })
                .unwrap()
        };
        let other = std::thread::Builder::new()
            .name("some-other-thread".into())
            .spawn(move || {
                // SAFETY: the calling thread's id.
                tx.send((false, unsafe { GetCurrentThreadId() })).unwrap();
                std::thread::sleep(std::time::Duration::from_secs(4));
            })
            .unwrap();
        let ids: Vec<(bool, u32)> = vec![rx.recv().unwrap(), rx.recv().unwrap()];
        start();
        std::thread::sleep(std::time::Duration::from_millis(2600));
        for (is_pipeline, tid) in ids {
            assert_eq!(moved(tid), is_pipeline, "thread {tid}, a pipeline worker: {is_pipeline}");
        }
        worker.join().unwrap();
        other.join().unwrap();
    }

    #[test]
    fn nothing_is_marked_moved_until_it_is() {
        assert!(!moved(4_000_000_001));
        mark_moved(4_000_000_001);
        assert!(moved(4_000_000_001));
    }
}
