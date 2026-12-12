//! (`VIGILANTE_SLOW_FRAMES=<ms>`, off by default; VIGILANTE_SLOW_FRAMES) What the threads do in the slow
//! frames, beside what they do in the others: the threads are looked at a hundred times a second,
//! each look is put down to the frame it fell in, and every 30 seconds the log says, in lines that
//! begin "slow frames:", the places that take more time in a frame over `<ms>` (`1`: 55) than in an
//! ordinary one.
//!
//! The looking is the CPU sampler's ([`super`]): the threads on a processor at every look, the busy
//! threads that wait at every tenth.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use super::tally::{Stack, chain};
use super::{Sampler, WAIT_HZ, cpu, group, symbols};

/// Looks a second.
const HZ: f64 = 100.0;
/// Presents before frames are counted (the start is one long wait).
const WARMUP: u64 = 120;
/// Frames shorter than this are menus or loading, longer than [`LONGEST_US`] freezes (the freeze
/// log's): neither is counted.
const SHORTEST_US: u64 = 28_000;
const LONGEST_US: u64 = 300_000;
const REPORT_EVERY: Duration = Duration::from_secs(30);
/// Places said as running, and as waiting.
const TOP_RUNNING: usize = 14;
const TOP_WAITING: usize = 8;
/// Frame lengths kept until their looks are put down.
const RING: usize = 256;

static ON: AtomicBool = AtomicBool::new(false);
static LAST_US: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static LENGTHS: [AtomicU32; RING] = [const { AtomicU32::new(0) }; RING];

fn parse(raw: Option<&str>) -> Option<u64> {
    match raw?.trim().parse::<u64>().ok()? {
        0 => None,
        1 => Some(55_000),
        ms => Some(ms.clamp(35, 250) * 1000),
    }
}

/// A present returned. The first call starts the capture, if it is asked for.
pub(crate) fn presented() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if !STARTED.load(Relaxed) && !STARTED.swap(true, Relaxed) {
        start();
    }
    if ON.load(Relaxed) {
        let now = crate::host::now_us();
        let n = PRESENTS.load(Relaxed) + 1;
        let length = now.saturating_sub(LAST_US.swap(now, Relaxed));
        LENGTHS[n as usize % RING].store(length.min(u64::from(u32::MAX)) as u32, Relaxed);
        PRESENTS.store(n, std::sync::atomic::Ordering::Release);
    }
}

fn start() {
    let Some(threshold) = parse(std::env::var("VIGILANTE_SLOW_FRAMES").ok().as_deref()) else {
        return;
    };
    if std::env::var_os("VIGILANTE_STACKS").is_some_and(|v| !v.is_empty()) {
        tracing::warn!("slow frames: not started beside VIGILANTE_STACKS (two samplers could stop each other)");
        return;
    }
    LAST_US.store(crate::host::now_us(), Relaxed);
    ON.store(true, Relaxed);
    let looking = move || {
        let held = crate::pipeline::holding_input;
        run(threshold, REPORT_EVERY, held, &AtomicBool::new(false), &|line| tracing::info!("{line}"));
    };
    if let Err(e) = std::thread::Builder::new().name("larp-slow-frames".into()).spawn(looking) {
        tracing::warn!("slow frames: its thread could not start: {e}");
    }
}

/// What the looks of one frame, or of all frames of a kind, saw.
#[derive(Default)]
struct Looks {
    frames: u64,
    micros: u64,
    /// Looks, and those that took the waiting threads too.
    looks: u64,
    wait_looks: u64,
    running: HashMap<(u32, Stack), u32>,
    waiting: HashMap<(u32, Stack), u32>,
}

impl Looks {
    fn add(&mut self, other: Looks) {
        self.frames += other.frames;
        self.micros += other.micros;
        self.looks += other.looks;
        self.wait_looks += other.wait_looks;
        for (k, n) in other.running {
            *self.running.entry(k).or_default() += n;
        }
        for (k, n) in other.waiting {
            *self.waiting.entry(k).or_default() += n;
        }
    }

    fn frame_ms(&self) -> f64 {
        self.micros as f64 / 1000.0 / self.frames.max(1) as f64
    }
}

/// Which bucket a frame of `length` microseconds goes in: slow, ordinary, or none.
fn kind_of(length: u64, threshold: u64) -> Option<bool> {
    (SHORTEST_US..=LONGEST_US).contains(&length).then_some(length > threshold)
}

/// Milliseconds a frame at each place: the share of the looks it was seen at (each thread there
/// counts), of the frame's length.
fn per_frame(counts: &HashMap<String, f64>, looks: u64, frame_ms: f64, place: &str) -> f64 {
    counts.get(place).copied().unwrap_or(0.0) / looks.max(1) as f64 * frame_ms
}

/// The places with the most time more in a slow frame than in an ordinary one.
fn table(
    what: &str,
    slow: (&HashMap<String, f64>, u64, f64),
    ordinary: (&HashMap<String, f64>, u64, f64),
    most: usize,
) -> Vec<String> {
    let mut rows: Vec<(&String, f64, f64)> = slow
        .0
        .keys()
        .map(|p| (p, per_frame(slow.0, slow.1, slow.2, p), per_frame(ordinary.0, ordinary.1, ordinary.2, p)))
        .collect();
    rows.sort_by(|a, b| (b.1 - b.2).total_cmp(&(a.1 - a.2)).then_with(|| a.0.cmp(b.0)));
    rows.iter()
        .take(most)
        .map(|(p, s, o)| format!("slow frames: {what} {p}: {s:.1} ms in a slow frame, {o:.1} in an ordinary one"))
        .collect()
}

/// Looks until `stop`, giving each report's lines to `say`; looks taken while `paused` are not
/// counted.
fn run(threshold: u64, report_every: Duration, paused: fn() -> bool, stop: &AtomicBool, say: &dyn Fn(String)) {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    // SAFETY: this thread's own priority: it must get a processor when all are busy.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut sampler = Sampler::new(HZ, crate::frame::current());
    let mut symbols = symbols::Symbols::new();
    let own = symbols.check(&sampler.modules);
    tracing::info!(
        "slow frames: on (VIGILANTE_SLOW_FRAMES), frames over {} ms beside the others, a report every {} s; symbols for this exe: {own}",
        threshold / 1000,
        REPORT_EVERY.as_secs()
    );
    let every = ((HZ / WAIT_HZ).round() as u64).max(1);
    // The looks of the frames not ended yet, by the present that ends each.
    let mut pending: VecDeque<(u64, Looks)> = VecDeque::new();
    let (mut slow, mut ordinary) = (Looks::default(), Looks::default());
    let (mut said, mut done) = (Instant::now(), 0u64);
    // SAFETY: this thread's own handle.
    let began_cpu = cpu(unsafe { GetCurrentThread() });
    let began = Instant::now();
    while !stop.load(Relaxed) {
        let ends = PRESENTS.load(std::sync::atomic::Ordering::Acquire) + 1;
        let rounds = sampler.tally.rounds;
        sampler.look();
        if ends > WARMUP && sampler.tally.rounds != rounds && !paused() {
            if pending.back().is_none_or(|(n, _)| *n != ends) {
                pending.push_back((ends, Looks::default()));
            }
            if let Some((_, looks)) = pending.back_mut() {
                looks.looks += 1;
                looks.wait_looks += u64::from(sampler.tally.rounds.is_multiple_of(every));
                for (k, n) in sampler.tally.running.drain() {
                    *looks.running.entry(k).or_default() += n;
                }
                for (k, n) in sampler.tally.waiting.drain() {
                    *looks.waiting.entry(k).or_default() += n;
                }
            }
        }
        sampler.tally.running.clear();
        sampler.tally.waiting.clear();
        // The frames that ended.
        let presented = PRESENTS.load(std::sync::atomic::Ordering::Acquire);
        // (Frames no look fell in count too: their length is part of the bucket's.)
        for n in done.max(WARMUP) + 1..=presented {
            let looks = match pending.front() {
                Some((m, _)) if *m == n => pending.pop_front().map(|(_, l)| l),
                _ => None,
            };
            if presented - n >= RING as u64 {
                continue;
            }
            let length = u64::from(LENGTHS[n as usize % RING].load(Relaxed));
            let Some(is_slow) = kind_of(length, threshold) else { continue };
            // A frame no look fell in says nothing of its places.
            let Some(mut looks) = looks else { continue };
            (looks.frames, looks.micros) = (1, length);
            if is_slow { slow.add(looks) } else { ordinary.add(looks) }
        }
        done = presented;
        if said.elapsed() < report_every ||slow.looks == 0 || ordinary.looks == 0 {
            continue;
        }
        said = Instant::now();
        // SAFETY: this thread's own handle.
        let used = cpu(unsafe { GetCurrentThread() }).saturating_sub(began_cpu) as f64 / 1e7;
        say(format!(
            "slow frames: since the start: {} slow ({:.1} ms each, {} looks), {} ordinary ({:.1} ms each, {} looks); the capture used {:.1}% of a core",
            slow.frames,
            slow.frame_ms(),
            slow.looks,
            ordinary.frames,
            ordinary.frame_ms(),
            ordinary.looks,
            100.0 * used / began.elapsed().as_secs_f64().max(1.0)
        ));
        let submitter = super::SUBMITTER.load(Relaxed);
        let groups: HashMap<u32, String> = sampler
            .known
            .iter()
            .map(|(&id, k)| {
                let at = sampler.modules.find(k.start).and_then(|m| sampler.modules.all.get(m)).map(|m| (m, k.start));
                let own = group(&k.name, at);
                (id, if id == submitter { format!("submit thread, {own}") } else { own })
            })
            .collect();
        let modules = &sampler.modules;
        let mut places = |counts: &HashMap<(u32, Stack), u32>, callers: usize| {
            let mut out: HashMap<String, f64> = HashMap::new();
            for ((id, stack), n) in counts {
                let who = groups.get(id).map_or("a thread now gone", String::as_str);
                let place = chain(&modules.all, stack, callers, &mut |m, rva| symbols.name(modules.all.get(m)?, rva));
                *out.entry(format!("[{who}] {place}")).or_default() += f64::from(*n);
            }
            out
        };
        let (a, b) = (places(&slow.running, 1), places(&ordinary.running, 1));
        let cores = |m: &HashMap<String, f64>, looks: u64| m.values().sum::<f64>() / looks.max(1) as f64;
        say(format!(
            "slow frames: threads on a processor: {:.1} in a slow frame, {:.1} in an ordinary one",
            cores(&a, slow.looks),
            cores(&b, ordinary.looks)
        ));
        for line in table("running", (&a, slow.looks, slow.frame_ms()), (&b, ordinary.looks, ordinary.frame_ms()), TOP_RUNNING) {
            say(line);
        }
        let (a, b) = (places(&slow.waiting, 3), places(&ordinary.waiting, 3));
        for line in table(
            "waiting",
            (&a, slow.wait_looks, slow.frame_ms()),
            (&b, ordinary.wait_looks, ordinary.frame_ms()),
            TOP_WAITING,
        ) {
            say(line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real looks over frames of 40 ms, one in five of 70 ms with a thread busy in them.
    #[test]
    fn the_slow_frames_are_told_apart() {
        static STOP: AtomicBool = AtomicBool::new(false);
        static IN_SLOW: AtomicBool = AtomicBool::new(false);
        ON.store(true, Relaxed);
        LAST_US.store(crate::host::now_us(), Relaxed);
        let busy = std::thread::Builder::new()
            .name("busy-when-slow".into())
            .spawn(|| {
                while !STOP.load(Relaxed) {
                    if !IN_SLOW.load(Relaxed) {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                    std::hint::spin_loop();
                }
            })
            .unwrap();
        let said = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let lines = said.clone();
        let looking = std::thread::spawn(move || {
            run(55_000, Duration::from_secs(6), || false, &STOP, &move |l| lines.lock().unwrap().push(l));
        });
        let began = Instant::now();
        let mut n = 0u32;
        while began.elapsed() < Duration::from_secs(14) {
            n += 1;
            let slow = n.is_multiple_of(5);
            IN_SLOW.store(slow, Relaxed);
            std::thread::sleep(Duration::from_millis(if slow { 70 } else { 40 }));
            // (As `presented`, which would also read the switch.)
            let now = crate::host::now_us();
            let next = PRESENTS.load(Relaxed) + 1;
            LENGTHS[next as usize % RING].store((now - LAST_US.swap(now, Relaxed)) as u32, Relaxed);
            PRESENTS.store(next, std::sync::atomic::Ordering::Release);
        }
        STOP.store(true, Relaxed);
        looking.join().unwrap();
        busy.join().unwrap();
        let said = said.lock().unwrap();
        println!("{}", said.join("\n"));
        let first = said.iter().find(|l| l.contains(" running [")).expect("no running places");
        assert!(first.contains("[busy-when-slow]"), "{first}");
    }

    #[test]
    fn off_unless_a_time_is_given() {
        assert_eq!(parse(None), None);
        assert_eq!(parse(Some("0")), None);
        assert_eq!(parse(Some("1")), Some(55_000));
        assert_eq!(parse(Some(" 70 ")), Some(70_000));
        assert_eq!(parse(Some("5")), Some(35_000));
    }

    #[test]
    fn menus_and_freezes_are_not_counted() {
        assert_eq!(kind_of(16_700, 55_000), None);
        assert_eq!(kind_of(40_000, 55_000), Some(false));
        assert_eq!(kind_of(60_000, 55_000), Some(true));
        assert_eq!(kind_of(2_000_000, 55_000), None);
    }

    #[test]
    fn the_table_puts_first_what_grows_most_in_a_slow_frame() {
        let slow = HashMap::from([("same".to_owned(), 10.0), ("grows".to_owned(), 5.0)]);
        let ordinary = HashMap::from([("same".to_owned(), 10.0)]);
        let out = table("running", (&slow, 10, 60.0), (&ordinary, 10, 40.0), 5);
        assert_eq!(out[0], "slow frames: running grows: 30.0 ms in a slow frame, 0.0 in an ordinary one");
        assert_eq!(out[1], "slow frames: running same: 60.0 ms in a slow frame, 40.0 in an ordinary one");
    }
}
