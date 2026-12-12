//! (`VIGILANTE_FREEZE_LOG=<ms>`, off by default; VIGILANTE_FREEZE_LOG) What every thread is doing while
//! no frame reaches the screen: once that has lasted `<ms>` (`1`: 500), each thread's stack is
//! looked at ten times a second until a present returns, and the log says, in lines that begin
//! "freeze log:", which threads ran and where, and where the others waited.
//!
//! The looking is the CPU sampler's ([`super`]): a thread is stopped only to copy its registers and
//! stack, never two samplers at once, and the title's code is not read, only offsets in it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

use super::tally::{NOWHERE, Stack, chain};
use super::{STOPPING, Sampler, WAIT_HZ, cycles, group, modules::Kind, stack_of, symbols, take};

/// Between looks while a freeze lasts, and the most looks at one.
const LOOK_EVERY: Duration = Duration::from_millis(100);
const LOOKS_MOST: u32 = 40;
/// Presents before the first freeze is looked at (the start is one long wait).
const WARMUP: u64 = 120;
/// Most freezes said in a run, and most lines for one.
const REPORTS_MOST: u32 = 200;
const LINES_MOST: usize = 30;

static ON: AtomicBool = AtomicBool::new(false);
/// When the last present returned (`host::now_us`), and how many have.
static LAST_US: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);

fn parse(raw: Option<&str>) -> Option<Duration> {
    let ms = raw?.trim().parse::<u64>().ok()?;
    match ms {
        0 => None,
        1 => Some(Duration::from_millis(500)),
        ms => Some(Duration::from_millis(ms.clamp(100, 10_000))),
    }
}

/// A present returned. The first call starts the log, if it is asked for.
pub(crate) fn presented() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !STARTED.load(Relaxed) && !STARTED.swap(true, Relaxed) {
        start();
    }
    if ON.load(Relaxed) {
        LAST_US.store(crate::host::now_us(), Relaxed);
        PRESENTS.fetch_add(1, Relaxed);
    }
}

fn start() {
    let Some(threshold) = parse(std::env::var("VIGILANTE_FREEZE_LOG").ok().as_deref()) else {
        return;
    };
    if std::env::var_os("VIGILANTE_STACKS").is_some_and(|v| !v.is_empty()) {
        tracing::warn!("freeze log: not started beside VIGILANTE_STACKS (two samplers could stop each other)");
        return;
    }
    LAST_US.store(crate::host::now_us(), Relaxed);
    ON.store(true, Relaxed);
    if let Err(e) = std::thread::Builder::new().name("larp-freeze-log".into()).spawn(move || run(threshold)) {
        tracing::warn!("freeze log: its thread could not start: {e}");
    }
}

fn run(threshold: Duration) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    // SAFETY: this thread's own priority: it must get a processor when all are busy.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut sampler = Sampler::new(WAIT_HZ, crate::frame::current());
    let mut symbols = symbols::Symbols::new();
    let own = symbols.check(&sampler.modules);
    tracing::info!(
        "freeze log: on (VIGILANTE_FREEZE_LOG), a frame over {} ms gets its threads' places; symbols for this exe: {own}",
        threshold.as_millis()
    );
    let (mut reports, mut idle) = (0, 0u32);
    while reports < REPORTS_MOST {
        std::thread::sleep(Duration::from_millis(20));
        // Every 5 s: the threads and modules there are, so a look can begin at once.
        idle += 1;
        if idle.is_multiple_of(250) {
            sampler.modules.refresh();
            sampler.look_for_threads(false);
            let listed = &sampler.listed;
            sampler.known.retain(|id, _| listed.contains(id));
        }
        let presents = PRESENTS.load(Relaxed);
        let last = LAST_US.load(Relaxed);
        if presents < WARMUP
            || crate::pipeline::holding_input()
            || Duration::from_micros(crate::host::now_us().saturating_sub(last)) < threshold
        {
            continue;
        }
        reports += 1;
        for line in capture(&mut sampler, &mut symbols, presents, last) {
            tracing::info!("{line}");
        }
    }
}

/// What the looks saw of one thread.
#[derive(Default)]
struct Seen {
    running: u32,
    stacks: HashMap<Stack, u32>,
}

/// Looks until a present returns (`presents` had, the last at `last`), and says what was seen.
fn capture(sampler: &mut Sampler, symbols: &mut symbols::Symbols, presents: u64, last: u64) -> Vec<String> {
    sampler.look_for_threads(false);
    let listed = &sampler.listed;
    sampler.known.retain(|id, _| listed.contains(id));
    sampler.second();
    let frame = crate::frame::current();
    let mut seen: HashMap<u32, Seen> = HashMap::new();
    let mut looks = 0;
    while PRESENTS.load(Relaxed) == presents && looks < LOOKS_MOST {
        if STOPPING.compare_exchange(0, 1, std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst).is_ok() {
            for (&id, k) in &sampler.known {
                let before = cycles(k.handle);
                let running = cycles(k.handle) != before;
                if !take(k.handle, k.block, &sampler.modules.title, &mut sampler.shot) {
                    continue;
                }
                let stack = stack_of(&sampler.shot, &mut sampler.modules);
                let one = seen.entry(id).or_default();
                one.running += u32::from(running);
                *one.stacks.entry(stack).or_default() += 1;
            }
            STOPPING.store(0, std::sync::atomic::Ordering::SeqCst);
            looks += 1;
        }
        std::thread::sleep(LOOK_EVERY);
    }
    // Past the looks: wait for the present, for the freeze's whole length.
    let began = crate::host::now_us();
    while PRESENTS.load(Relaxed) == presents && crate::host::now_us().saturating_sub(began) < 60_000_000 {
        std::thread::sleep(Duration::from_millis(20));
    }
    let ended = PRESENTS.load(Relaxed) != presents;
    let until = if ended { LAST_US.load(Relaxed) } else { crate::host::now_us() };
    let submitter = super::SUBMITTER.load(Relaxed);
    let mut rows = Vec::with_capacity(seen.len());
    for (id, one) in seen {
        let Some(k) = sampler.known.get(&id) else { continue };
        let (name, start) = (if k.name.is_empty() { crate::threadcpu::name_of(k.handle) } else { k.name.clone() }, k.start);
        let at = sampler.modules.find(start).and_then(|m| sampler.modules.all.get(m)).map(|m| (m, start));
        let own = group(&name, at);
        let Some((stack, same)) = one.stacks.into_iter().max_by_key(|(_, n)| *n) else { continue };
        let modules = &sampler.modules;
        let kind = modules.all.get(usize::from(stack.module)).map(|m| m.kind);
        let in_title = stack.title != NOWHERE || kind == Some(Kind::Title);
        let in_ours = kind == Some(Kind::Ours) || stack.callers[0] != 0;
        let mut place = chain(&modules.all, &stack, 4, &mut |m, rva| symbols.name(modules.all.get(m)?, rva));
        // A wait for a lock of ours: which line took it.
        if stack.site != 0
            && place.contains("lock_contended")
            && let Some(own) = modules.all.iter().find(|m| m.kind == Kind::Ours)
        {
            let lines = symbols.lines(own, stack.site);
            if !lines.is_empty() {
                place.push_str(&format!(" {{lock taken at {lines}}}"));
            }
        }
        rows.push(Row {
            group: own,
            submitter: id == submitter,
            running: one.running,
            same,
            place,
            in_title,
            in_ours,
        });
    }
    let ms = until.saturating_sub(last) / 1000;
    let mut out = vec![format!(
        "freeze log: {ms} ms without a present{} (frame {frame}, {looks} looks at {} threads)",
        if ended { "" } else { ", still going" },
        rows.len()
    )];
    out.extend(lines(rows, looks).into_iter().map(|line| format!("freeze log: {line}")));
    out
}

struct Row {
    group: String,
    submitter: bool,
    /// Looks the thread was on a processor in.
    running: u32,
    /// Looks it was at `place` in, its most usual.
    same: u32,
    place: String,
    in_title: bool,
    in_ours: bool,
}

/// The report: the submit thread, then those that ran, then those waiting for the title's or our
/// code; threads of one group at one place are one line. Others waiting are only counted.
fn lines(rows: Vec<Row>, looks: u32) -> Vec<String> {
    struct Line {
        rank: u8,
        running: u32,
        threads: u32,
        same: u32,
        text: String,
    }
    let mut merged: HashMap<(String, String, bool, bool), Line> = HashMap::new();
    let mut others = 0;
    for r in rows {
        // Running: on a processor in a quarter of the looks or more.
        let ran = r.running * 4 >= looks.max(1);
        let rank = match (r.submitter, ran, r.in_title, r.in_ours) {
            (true, ..) => 0,
            (_, true, ..) => 1,
            (_, _, true, _) => 2,
            (_, _, _, true) => 3,
            _ => {
                others += 1;
                continue;
            }
        };
        let who = if r.submitter { format!("submit thread, {}", r.group) } else { r.group.clone() };
        let line = merged.entry((who.clone(), r.place.clone(), ran, r.submitter)).or_insert_with(|| Line {
            rank,
            running: 0,
            threads: 0,
            same: 0,
            text: format!("[{who}] {} at {}", if ran { "running" } else { "waiting" }, r.place),
        });
        line.threads += 1;
        line.running += r.running;
        line.same += r.same;
    }
    let mut all: Vec<Line> = merged.into_values().collect();
    all.sort_by(|a, b| {
        a.rank.cmp(&b.rank).then(b.running.cmp(&a.running)).then(b.threads.cmp(&a.threads)).then_with(|| a.text.cmp(&b.text))
    });
    let cut = all.len().saturating_sub(LINES_MOST);
    let mut out: Vec<String> = all
        .iter()
        .take(LINES_MOST)
        .map(|l| {
            let each = l.threads.max(1);
            format!(
                "{} ({} thread{}, on a processor in {} of {looks} looks, there in {})",
                l.text,
                l.threads,
                if l.threads == 1 { "" } else { "s" },
                l.running / each,
                l.same / each
            )
        })
        .collect();
    if cut > 0 || others > 0 {
        out.push(format!("{cut} more lines left out; {others} other threads waiting outside the title's and our code"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real look at this process's threads, with a present after 400 ms.
    #[test]
    fn a_freeze_is_looked_at_until_a_present() {
        let mut sampler = Sampler::new(WAIT_HZ, 0);
        let mut symbols = symbols::Symbols::new();
        let presents = PRESENTS.load(Relaxed);
        let last = crate::host::now_us();
        let present = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(400));
            LAST_US.store(crate::host::now_us(), Relaxed);
            PRESENTS.fetch_add(1, Relaxed);
        });
        let out = capture(&mut sampler, &mut symbols, presents, last);
        present.join().unwrap();
        println!("{}", out.join("\n"));
        assert!(out[0].contains("ms without a present (frame"), "{out:?}");
        assert!(!out[0].contains("still going"), "{out:?}");
        assert!(out.len() > 1, "no thread was seen: {out:?}");
    }

    /// A thread held at a lock is said with the line that took it.
    #[test]
    fn a_wait_for_a_lock_names_its_line() {
        static HELD: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let held = HELD.lock().unwrap();
        let waiter = std::thread::Builder::new()
            .name("waits-for-a-lock".into())
            .spawn(|| drop(HELD.lock().unwrap()))
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let mut sampler = Sampler::new(WAIT_HZ, 0);
        let mut symbols = symbols::Symbols::new();
        let presents = PRESENTS.load(Relaxed);
        let present = std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            LAST_US.store(crate::host::now_us(), Relaxed);
            PRESENTS.fetch_add(1, Relaxed);
        });
        let out = capture(&mut sampler, &mut symbols, presents, crate::host::now_us());
        present.join().unwrap();
        drop(held);
        waiter.join().unwrap();
        let line = out.iter().find(|l| l.contains("[waits-for-a-lock]")).unwrap_or_else(|| panic!("{out:#?}"));
        println!("{line}");
        assert!(line.contains("lock taken at") && line.contains("freeze.rs:"), "{line}");
    }

    #[test]
    fn off_unless_a_time_is_given() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("no")), None);
        assert_eq!(parse(Some("1")), Some(Duration::from_millis(500)));
        assert_eq!(parse(Some(" 800 ")), Some(Duration::from_millis(800)));
        assert_eq!(parse(Some("5")), Some(Duration::from_millis(100)));
        assert_eq!(parse(Some("99999")), Some(Duration::from_millis(10_000)));
    }

    fn row(group: &str, running: u32, place: &str, in_title: bool, in_ours: bool, submitter: bool) -> Row {
        Row { group: group.into(), submitter, running, same: 4, place: place.into(), in_title, in_ours }
    }

    #[test]
    fn the_report_puts_the_submitter_and_the_running_first_and_merges_like_threads() {
        let out = lines(
            vec![
                row("pool", 0, "wait <- ours", false, true, false),
                row("title", 0, "wait <- title+0x100", true, false, false),
                row("title", 0, "wait <- title+0x100", true, false, false),
                row("worker", 4, "title+0x200", true, false, false),
                row("title", 0, "wait <- title+0x300", true, false, true),
                row("system", 0, "ntdll!wait", false, false, false),
            ],
            4,
        );
        assert!(out[0].starts_with("[submit thread, title] waiting at wait <- title+0x300"), "{out:?}");
        assert!(out[1].starts_with("[worker] running at title+0x200"), "{out:?}");
        assert!(out[2].starts_with("[title] waiting at wait <- title+0x100 (2 threads"), "{out:?}");
        assert!(out[3].starts_with("[pool] waiting"), "{out:?}");
        assert_eq!(out[4], "0 more lines left out; 1 other threads waiting outside the title's and our code");
    }
}
