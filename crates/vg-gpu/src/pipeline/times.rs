//! `VIGILANTE_PIPE_TIMES=1` (off; VIGILANTE_PIPE_TIMES): where the time of the pipelines made during
//! play goes, in info lines that begin "pipeline times:". Made to explain frames of 0.5 to 3 s.
//!
//! - a line for every pipeline a draw or dispatch waited for (at most [`LINES_A_SECOND`] a second
//!   of those under the threshold, `VIGILANTE_PIPE_TIMES_MS`, default 50);
//! - a line for a pipeline no draw waited for that a draw wanted (skipped meanwhile), or whose
//!   making took the threshold or more;
//! - a line for a title frame in which two or more waits add up to the threshold;
//! - every 30 s, counts and milliseconds by how a pipeline was made and where it came from.
//!
//! The lines name the files the title opened or read through DirectStorage in the 5 s before.
//! Nothing is counted while the title is held at its menu for the start's pipelines.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Most lines a second for waits and makings under the threshold.
const LINES_A_SECOND: u32 = 20;
/// How far back a line looks for files, and how many it names.
const FILES_BACK: Duration = Duration::from_secs(5);
const FILES_NAMED: usize = 12;
const SUMMARY_EVERY: Duration = Duration::from_secs(30);

fn parse_threshold(raw: Option<&str>) -> Duration {
    Duration::from_millis(raw.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(50))
}

fn threshold() -> Duration {
    static MS: OnceLock<Duration> = OnceLock::new();
    *MS.get_or_init(|| parse_threshold(std::env::var("VIGILANTE_PIPE_TIMES_MS").ok().as_deref()))
}

/// Whether the times are taken. The first call that finds it on starts the summary thread.
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var("VIGILANTE_PIPE_TIMES").is_ok_and(|v| v.trim() == "1");
        if on {
            tracing::info!(
                threshold_ms = threshold().as_millis() as u64,
                "pipeline times: on (VIGILANTE_PIPE_TIMES), lines for the pipelines made during play"
            );
            let spawned = std::thread::Builder::new().name("larp-pipeline-times".into()).spawn(ticker);
            if let Err(e) = spawned {
                tracing::warn!(error = %e, "pipeline times: no thread for the summary");
            }
        }
        on
    })
}

/// The parts of one making, gathered on the making thread.
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Parts {
    /// Our shader translation made here, and the wait for another thread's.
    pub translate: Duration,
    pub translate_wait: Duration,
    pub blob_read: Duration,
    /// The driver's creation call with the cached blob (accepted or refused).
    pub blob_create: Duration,
    /// Waiting for room for a compile (`crate::compilemem`).
    pub permit_wait: Duration,
    /// The driver's creation call without a blob (the compile).
    pub new_create: Duration,
    pub get_blob: Duration,
    pub loaded: bool,
    pub compiled: bool,
    pub refused: bool,
    pub damaged: bool,
}

impl Parts {
    pub(crate) fn how(&self) -> &'static str {
        match (self.compiled, self.loaded) {
            (true, _) if self.refused => "blob refused, compiled",
            (true, _) if self.damaged => "blob damaged, compiled",
            (true, _) => "compiled from scratch",
            (false, true) => "from cached blob",
            (false, false) => "not created",
        }
    }
}

thread_local! {
    static PARTS: Cell<Option<Parts>> = const { Cell::new(None) };
    static MAKER: Cell<Maker> = const { Cell::new(Maker::Title) };
}

/// The kind of thread that made a pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Maker {
    Title,
    Worker,
    Urgent,
}

impl Maker {
    fn name(self) -> &'static str {
        match self {
            Maker::Title => "a title thread",
            Maker::Worker => "a worker",
            Maker::Urgent => "an urgent worker",
        }
    }
}

pub(crate) fn this_thread_is(maker: Maker) {
    MAKER.set(maker);
}

/// Adds to the parts of the making under way on this thread, if one is being timed.
pub(crate) fn part(f: impl FnOnce(&mut Parts)) {
    if let Some(mut parts) = PARTS.get() {
        f(&mut parts);
        PARTS.set(Some(parts));
    }
}

/// What a made pipeline's making was.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Record {
    pub parts: Parts,
    /// From the first ask of a draw to a thread taking it.
    pub queued: Duration,
    pub create: Duration,
    pub maker: Maker,
    pub thread: u32,
}

/// What is kept with each pipeline for the lines.
#[derive(Default)]
pub(crate) struct Trace {
    /// Named by the list of earlier runs.
    pub from_list: AtomicBool,
    /// Not created at the start, its blob being on disk ("not_needed_this_run").
    pub passed_over: AtomicBool,
    /// Created at the start and released, nothing having asked.
    pub released: AtomicBool,
    /// When a draw first asked for it and it was not made (`host::now_us`, 0: none).
    asked_us: AtomicU64,
    /// Title threads waiting for it now.
    waiters: AtomicU32,
    record: Mutex<Option<Box<Record>>>,
}

impl Trace {
    fn origin(&self) -> &'static str {
        if !self.from_list.load(Relaxed) {
            "not on the list"
        } else if self.passed_over.load(Relaxed) {
            "listed, passed over at start"
        } else if self.released.load(Relaxed) {
            "listed, made at start and released"
        } else {
            "listed, not reached at start"
        }
    }

    fn record(&self) -> Option<Record> {
        self.record.lock().unwrap_or_else(|e| e.into_inner()).as_deref().copied()
    }
}

/// What the lines say of a pipeline.
pub(crate) struct Named<'a> {
    pub key: &'a str,
    pub quad: bool,
    pub compute: bool,
    pub shaders: &'a dyn std::fmt::Debug,
    pub trace: &'a Trace,
}

/// A making under way ([`begin`] to [`made`]).
pub(crate) struct Making {
    began: Instant,
    began_us: u64,
}

pub(crate) fn begin() -> Option<Making> {
    on().then(|| {
        PARTS.set(Some(Parts::default()));
        Making { began: Instant::now(), began_us: crate::host::now_us() }
    })
}

/// The making begun by [`begin`] has its pipeline: kept with it before any waiter is woken.
pub(crate) fn made(making: Option<Making>, p: &Named<'_>, asked: bool, in_play: bool) {
    let Some(making) = making else { return };
    let parts = PARTS.take().unwrap_or_default();
    let asked_us = p.trace.asked_us.swap(0, Relaxed);
    let record = Record {
        parts,
        queued: if asked_us == 0 { Duration::ZERO } else { Duration::from_micros(making.began_us.saturating_sub(asked_us)) },
        create: making.began.elapsed(),
        maker: MAKER.get(),
        thread: crate::host::thread_id(),
    };
    *p.trace.record.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(record));
    if !in_play {
        return;
    }
    let slow = record.create >= threshold();
    {
        let mut sums = sums();
        let ms = record.create;
        sums.add("made: how", parts.how(), ms);
        sums.add("made: origin", p.trace.origin(), ms);
        sums.add("made: by", record.maker.name(), ms);
        if p.quad {
            sums.add("made: kind", "quad variant", ms);
        } else if p.compute {
            sums.add("made: kind", "compute", ms);
        } else {
            sums.add("made: kind", "graphics or mesh", ms);
        }
    }
    // A waiter writes its own line.
    if p.trace.waiters.load(Relaxed) != 0 || !(slow || asked) || !allow(slow || record.queued >= threshold()) {
        return;
    }
    tracing::info!(
        what = if asked { "wanted by a draw that did not wait" } else { "slow, nothing asked for it" },
        made_by = record.maker.name(),
        thread = record.thread,
        queue_ms = ms(record.queued),
        create_ms = ms(record.create),
        source = parts.how(),
        origin = p.trace.origin(),
        quad_variant = p.quad,
        compute = p.compute,
        translate_ms = ms(parts.translate),
        translate_wait_ms = ms(parts.translate_wait),
        blob_read_ms = ms(parts.blob_read),
        driver_blob_ms = ms(parts.blob_create),
        compile_room_wait_ms = ms(parts.permit_wait),
        driver_compile_ms = ms(parts.new_create),
        get_blob_ms = ms(parts.get_blob),
        pipeline = p.key,
        shaders = ?p.shaders,
        files_5s = %files_now(),
        "pipeline times: made"
    );
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 1e4).round() / 10.0
}

/// A draw or dispatch found its pipeline not made.
pub(crate) struct Ask {
    began: Instant,
    /// A worker had already taken it.
    being_made: bool,
}

pub(crate) fn ask(trace: &Trace, being_made: bool) -> Option<Ask> {
    on().then(|| {
        let _ = trace.asked_us.compare_exchange(0, crate::host::now_us().max(1), Relaxed, Relaxed);
        Ask { began: Instant::now(), being_made }
    })
}

/// The draw waits ([`waited`] follows).
pub(crate) fn waiting(ask: &Option<Ask>, trace: &Trace) {
    if ask.is_some() {
        trace.waiters.fetch_add(1, Relaxed);
    }
}

/// The draw is skipped instead of waiting.
pub(crate) fn skipped(ask: &Option<Ask>, why: &'static str, in_play: bool) {
    if ask.is_some() && in_play {
        sums().add("draws not waiting", why, Duration::ZERO);
    }
}

/// The draw's wait ended, `ready` or not.
pub(crate) fn waited(ask: Option<Ask>, p: &Named<'_>, frame: u64, ready: bool, in_play: bool, busy: u64, queued: u64) {
    let Some(ask) = ask else { return };
    p.trace.waiters.fetch_sub(1, Relaxed);
    if !in_play {
        return;
    }
    let waited = ask.began.elapsed();
    let record = if ready { p.trace.record() } else { None };
    let parts = record.map(|r| r.parts).unwrap_or_default();
    let how = if ready { parts.how() } else { "still being made" };
    let thread = crate::host::thread_id();
    let by = match record {
        Some(r) if r.maker == Maker::Title && r.thread == thread => "this thread",
        Some(r) if r.maker == Maker::Title => "another title thread",
        Some(r) => r.maker.name(),
        None => "not made yet",
    };
    {
        let mut sums = sums();
        sums.add("waited: all", "waits", waited);
        sums.add("waited: how", how, waited);
        sums.add("waited: origin", p.trace.origin(), waited);
        sums.add("waited: made by", by, waited);
        if p.quad {
            sums.add("waited: kind", "quad variant", waited);
        }
        if ask.being_made {
            sums.add("waited: already being made when asked", by, waited);
        }
        sums.longest = sums.longest.max(waited);
    }
    burst_add(frame, waited);
    if !allow(waited >= threshold()) {
        return;
    }
    let r = record.unwrap_or(Record { parts, queued: Duration::ZERO, create: Duration::ZERO, maker: Maker::Worker, thread: 0 });
    tracing::info!(
        waited_ms = ms(waited),
        waiting_thread = thread,
        made_by = by,
        was_being_made_when_asked = ask.being_made,
        queue_ms = ms(r.queued),
        create_ms = ms(r.create),
        source = how,
        origin = p.trace.origin(),
        quad_variant = p.quad,
        compute = p.compute,
        translate_ms = ms(parts.translate),
        translate_wait_ms = ms(parts.translate_wait),
        blob_read_ms = ms(parts.blob_read),
        driver_blob_ms = ms(parts.blob_create),
        compile_room_wait_ms = ms(parts.permit_wait),
        driver_compile_ms = ms(parts.new_create),
        get_blob_ms = ms(parts.get_blob),
        frame,
        being_made = busy,
        queued,
        pipeline = p.key,
        shaders = ?p.shaders,
        files_5s = %files_now(),
        "pipeline times: a draw or dispatch waited"
    );
}

/// The waits of one title frame.
#[derive(Default, Debug)]
struct Burst {
    frame: u64,
    waits: u64,
    /// Added up over the waiting threads.
    sum: Duration,
    /// From the first wait's start to the last one's end.
    first: Option<Instant>,
    last: Option<Instant>,
}

impl Burst {
    /// Takes a wait that ended at `now`; returns the previous frame's waits if this one begins another.
    fn add(&mut self, frame: u64, waited: Duration, now: Instant) -> Option<Burst> {
        let done = (self.waits > 0 && self.frame != frame).then(|| std::mem::take(self));
        self.frame = frame;
        self.waits += 1;
        self.sum += waited;
        let start = now.checked_sub(waited).unwrap_or(now);
        self.first = Some(self.first.map_or(start, |f| f.min(start)));
        self.last = Some(now);
        done
    }

    fn span(&self) -> Duration {
        match (self.first, self.last) {
            (Some(first), Some(last)) => last.saturating_duration_since(first),
            _ => Duration::ZERO,
        }
    }

    fn worth_a_line(&self, threshold: Duration) -> bool {
        self.waits >= 2 && self.sum >= threshold
    }
}

static BURST: Mutex<Option<Burst>> = Mutex::new(None);

fn burst_add(frame: u64, waited: Duration) {
    let done = BURST.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Burst::default).add(frame, waited, Instant::now());
    if let Some(burst) = done {
        say_burst(&burst);
    }
}

fn say_burst(burst: &Burst) {
    if burst.worth_a_line(threshold()) {
        tracing::info!(
            frame = burst.frame,
            waits = burst.waits,
            added_up_ms = ms(burst.sum),
            first_to_last_ms = ms(burst.span()),
            files_5s = %files_now(),
            "pipeline times: one frame's waits"
        );
    }
}

/// Counts and time by group and name.
#[derive(Default)]
struct Sums {
    by: BTreeMap<(&'static str, &'static str), (u64, Duration)>,
    longest: Duration,
    changed: bool,
}

impl Sums {
    fn add(&mut self, group: &'static str, name: &'static str, took: Duration) {
        let entry = self.by.entry((group, name)).or_default();
        entry.0 += 1;
        entry.1 += took;
        self.changed = true;
    }

    /// "group [name n/ms, ...]; ..." since the start.
    fn text(&self) -> String {
        let mut out = String::new();
        let mut group = "";
        for ((g, name), (n, took)) in &self.by {
            if *g != group {
                if !group.is_empty() {
                    out.push_str("]; ");
                }
                out.push_str(g);
                out.push_str(" [");
                group = g;
            } else {
                out.push_str(", ");
            }
            out.push_str(&format!("{name}: {n} in {} ms", took.as_millis()));
        }
        if !group.is_empty() {
            out.push(']');
        }
        out
    }
}

fn sums() -> std::sync::MutexGuard<'static, Sums> {
    static SUMS: OnceLock<Mutex<Sums>> = OnceLock::new();
    SUMS.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A cap on the lines under the threshold.
#[derive(Default)]
struct Cap {
    second: u64,
    said: u32,
    left_out: u64,
}

impl Cap {
    fn allow(&mut self, second: u64, over_threshold: bool) -> bool {
        if over_threshold {
            return true;
        }
        if self.second != second {
            (self.second, self.said) = (second, 0);
        }
        if self.said < LINES_A_SECOND {
            self.said += 1;
            return true;
        }
        self.left_out += 1;
        false
    }
}

static CAP: Mutex<Cap> = Mutex::new(Cap { second: 0, said: 0, left_out: 0 });

fn allow(over_threshold: bool) -> bool {
    CAP.lock().unwrap_or_else(|e| e.into_inner()).allow(crate::host::now_us() / 1_000_000, over_threshold)
}

/// The files lately opened or read: each name's last time.
#[derive(Default)]
struct Files(HashMap<String, Instant>);

impl Files {
    fn note(&mut self, name: &str, now: Instant) {
        if let Some(at) = self.0.get_mut(name) {
            *at = now;
            return;
        }
        if self.0.len() >= 512 {
            self.0.retain(|_, at| now.saturating_duration_since(*at) <= FILES_BACK);
            if self.0.len() >= 512 {
                self.0.clear();
            }
        }
        self.0.insert(name.to_owned(), now);
    }

    /// The names of the last [`FILES_BACK`], newest first, at most [`FILES_NAMED`].
    fn text(&self, now: Instant) -> String {
        let mut lately: Vec<(&String, &Instant)> =
            self.0.iter().filter(|(_, at)| now.saturating_duration_since(**at) <= FILES_BACK).collect();
        lately.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        let mut text = lately.iter().take(FILES_NAMED).map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
        if lately.len() > FILES_NAMED {
            text.push_str(&format!(", +{} more", lately.len() - FILES_NAMED));
        }
        if text.is_empty() {
            text.push_str("none");
        }
        text
    }
}

fn files() -> std::sync::MutexGuard<'static, Files> {
    static FILES: OnceLock<Mutex<Files>> = OnceLock::new();
    FILES.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner())
}

fn files_now() -> String {
    files().text(Instant::now())
}

/// The last two parts of a path.
fn short(path: &str) -> &str {
    let mut cuts = path.rmatch_indices(['\\', '/']);
    cuts.next();
    cuts.next().map_or(path, |(at, _)| &path[at + 1..])
}

/// The title opened or read the file at `path`.
pub(crate) fn note_file(path: &str) {
    if on() {
        files().note(short(path), Instant::now());
    }
}

fn ticker() {
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        // A frame's waits with no later wait to end them.
        let done = {
            let mut burst = BURST.lock().unwrap_or_else(|e| e.into_inner());
            if burst.as_ref().is_some_and(|b| b.last.is_some_and(|at| at.elapsed() >= Duration::from_secs(1))) {
                burst.take()
            } else {
                None
            }
        };
        if let Some(burst) = done {
            say_burst(&burst);
        }
        if last.elapsed() < SUMMARY_EVERY {
            continue;
        }
        last = Instant::now();
        let left_out = CAP.lock().unwrap_or_else(|e| e.into_inner()).left_out;
        let (text, longest) = {
            let mut sums = sums();
            if !std::mem::take(&mut sums.changed) {
                continue;
            }
            (sums.text(), sums.longest)
        };
        tracing::info!(
            longest_wait_ms = ms(longest),
            lines_left_out = left_out,
            totals = %text,
            "pipeline times: summary since the start (of play)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_defaults_to_fifty_ms() {
        assert_eq!(parse_threshold(None), Duration::from_millis(50));
        assert_eq!(parse_threshold(Some("x")), Duration::from_millis(50));
        assert_eq!(parse_threshold(Some(" 10 ")), Duration::from_millis(10));
    }

    #[test]
    fn how_names_the_source() {
        let parts = |loaded, compiled, refused, damaged| Parts { loaded, compiled, refused, damaged, ..Parts::default() };
        assert_eq!(parts(true, false, false, false).how(), "from cached blob");
        assert_eq!(parts(false, true, true, false).how(), "blob refused, compiled");
        assert_eq!(parts(false, true, false, true).how(), "blob damaged, compiled");
        assert_eq!(parts(false, true, false, false).how(), "compiled from scratch");
        assert_eq!(parts(false, false, false, false).how(), "not created");
    }

    #[test]
    fn origin_tells_listed_from_not() {
        let t = Trace::default();
        assert_eq!(t.origin(), "not on the list");
        t.from_list.store(true, Relaxed);
        assert_eq!(t.origin(), "listed, not reached at start");
        t.released.store(true, Relaxed);
        assert_eq!(t.origin(), "listed, made at start and released");
        t.passed_over.store(true, Relaxed);
        assert_eq!(t.origin(), "listed, passed over at start");
    }

    #[test]
    fn sums_add_up_by_group_and_name() {
        let mut s = Sums::default();
        s.add("waited: how", "from cached blob", Duration::from_millis(3));
        s.add("waited: how", "from cached blob", Duration::from_millis(4));
        s.add("waited: how", "compiled from scratch", Duration::from_millis(900));
        s.add("made: by", "a worker", Duration::from_millis(1));
        assert_eq!(
            s.text(),
            "made: by [a worker: 1 in 1 ms]; waited: how [compiled from scratch: 1 in 900 ms, from cached blob: 2 in 7 ms]"
        );
        assert_eq!(Sums::default().text(), "");
    }

    #[test]
    fn a_frames_waits_are_taken_together() {
        let mut b = Burst::default();
        let t = Instant::now();
        assert!(b.add(7, Duration::from_millis(30), t + Duration::from_millis(30)).is_none());
        assert!(b.add(7, Duration::from_millis(30), t + Duration::from_millis(40)).is_none());
        let done = b.add(8, Duration::from_millis(1), t + Duration::from_millis(100)).expect("the frame changed");
        assert_eq!((done.frame, done.waits, done.sum), (7, 2, Duration::from_millis(60)));
        assert_eq!(done.span(), Duration::from_millis(40));
        assert!(done.worth_a_line(Duration::from_millis(50)));
        assert!(!b.worth_a_line(Duration::from_millis(0)), "one wait has its own line");
    }

    #[test]
    fn lines_under_the_threshold_are_capped_each_second() {
        let mut cap = Cap::default();
        for _ in 0..LINES_A_SECOND {
            assert!(cap.allow(1, false));
        }
        assert!(!cap.allow(1, false));
        assert!(cap.allow(1, true));
        assert!(cap.allow(2, false));
        assert_eq!(cap.left_out, 1);
    }

    #[test]
    fn files_of_the_last_seconds_newest_first_and_capped() {
        let mut files = Files::default();
        let t = Instant::now();
        assert_eq!(files.text(t), "none");
        files.note("old", t);
        for i in 0..FILES_NAMED + 2 {
            files.note(&format!("f{i:02}"), t + Duration::from_secs(10) + Duration::from_millis(i as u64));
        }
        let text = files.text(t + Duration::from_secs(11));
        assert!(text.starts_with("f13, f12, "), "{text}");
        assert!(text.ends_with(", +2 more"), "{text}");
        assert!(!text.contains("old"));
        assert_eq!(short(r"G:\game\x64\level.rpf"), r"x64\level.rpf");
        assert_eq!(short("level.rpf"), "level.rpf");
    }
}
