//! The performance panel, in the output's top left corner
//! ([`super::show_in_corner`]): the title's frame rate and frame time over
//! the last second (with the rate frame generation presents at, while it
//! runs, in brackets after the title's) and a graph of the last frames'
//! times, the same pair
//! for the slowest hundredth and thousandth of the last minute's frames and
//! for its longest frame, how busy the card is and what a frame copies, the
//! process's and the card's memory (the card's as use / the limit of the
//! kept textures / budget), what of the card's memory each of the layer's
//! pools holds (`crate::hostmem`), and the host pipelines made and being
//! made. Toggled with F3 (`vg_hle`'s
//! gameinput), shown from the start (at the first step of F3's loop) unless `VIGILANTE_PERF_OVERLAY` says no. The
//! settings menu, in the middle, shows beside it.
//!
//! Hidden, a present reads one atomic here. Shown, each of the title's
//! frames at the host's present notes its time ([`frame`]), and four times a
//! second the panel is made anew from counts kept elsewhere: atomics, the
//! frame line's per-second figures ([`second`]) and the system's memory
//! queries; no lock of the submission path is taken.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Toggles of the panel so far, odd while it shows; [`UNREAD`] until the
/// environment was read.
static TOGGLES: AtomicU32 = AtomicU32::new(UNREAD);
const UNREAD: u32 = u32::MAX;

/// [`TOGGLES`], read from the environment the first time.
fn toggles() -> u32 {
    let t = TOGGLES.load(Ordering::Acquire);
    if t != UNREAD {
        return t;
    }
    let (on, level) = start_choice(std::env::var("VIGILANTE_PERF_OVERLAY").ok().as_deref(), std::env::var("VIGILANTE_PERF_LEVEL").ok().as_deref());
    LEVEL.store(level, Ordering::Relaxed);
    let _ = TOGGLES.compare_exchange(UNREAD, u32::from(on), Ordering::AcqRel, Ordering::Acquire);
    TOGGLES.load(Ordering::Acquire)
}

/// Whether the panel shows at the start, and at which level, from the two variables (None: not set).
///
/// With no `VIGILANTE_PERF_OVERLAY` the panel is on at the first step of F3's loop: the v2 card's frame rate and
/// time (level 0; the classic panel, which has no such step, starts at its level 1). A word that asks for it
/// (`1`) shows it at level 3, as before. 0, off, false, no (any case) or nothing is off. `VIGILANTE_PERF_LEVEL`
/// (1 to 3) chooses the level in either case.
fn start_choice(overlay: Option<&str>, level: Option<&str>) -> (bool, u32) {
    let (on, first) = match overlay {
        None => (true, 0),
        Some(v) => (!matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no"), 3),
    };
    let level = level.and_then(|v| v.trim().parse::<u32>().ok()).map_or(first, |l| l.clamp(1, 3));
    (on, level)
}

/// Shows the panel if it is hidden, hides it if it shows.
pub fn toggle() {
    toggles();
    // Under the sampler's lock, so that a panel being made as it is hidden
    // is not shown after.
    let _sampler = sampler::lock();
    if TOGGLES.fetch_add(1, Ordering::AcqRel).wrapping_add(1) % 2 == 0 {
        super::hide_corner();
    }
}

/// How much the panel shows: 1 the frame rate (and the rate frame generation presents at, while
/// it runs); 2 that with the frame graph, the lows and the basic figures (card busy, RAM, VRAM,
/// pipelines); 3 everything, with the card's memory by pool. Shown from the start by default it is 0 (the v2
/// card's frame rate and time; 1 in the classic look), with `VIGILANTE_PERF_OVERLAY=1` it is 3, or
/// `VIGILANTE_PERF_LEVEL` (see [`start_choice`]).
static LEVEL: AtomicU32 = AtomicU32::new(3);

fn level() -> u32 {
    LEVEL.load(Ordering::Relaxed).clamp(1, 3)
}

/// The card's level: 0 the frame rate and time alone, then 1 simple, 2 medium, 3 full.
fn card_level() -> u32 {
    LEVEL.load(Ordering::Relaxed).min(3)
}

/// The level the next F3 gives the v2 card: hidden -> 0, then 1, 2, 3, then `None` (hide it).
fn card_next(shown: bool, level: u32) -> Option<u32> {
    if !shown { Some(0) } else if level >= 3 { None } else { Some(level + 1) }
}

/// Which look the panel has: `v2` (the default) or `classic` (the bitmap panel of 3.0.1), by
/// `VIGILANTE_OVERLAY_STYLE`. `v2` needs its font: without it the classic look is drawn.
pub fn v2_style() -> bool {
    static STYLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *STYLE.get_or_init(|| {
        let classic = std::env::var("VIGILANTE_OVERLAY_STYLE").is_ok_and(|v| v.trim().eq_ignore_ascii_case("classic"));
        !classic && super::text::available()
    })
}

/// The F3 key: shows the panel at level 1 if it is hidden, else goes to the next level, 1, 2, 3,
/// then hides it after 3 (so 1, 2, 3, hidden, 1 again).
///
/// With the `v2` look the loop starts one step lower: the frame rate and time alone (card level 0), then the
/// card's simple, middle and full levels, then nothing. There is no step of the name alone any more (F2 and the
/// F1 menu still show or hide the badge by themselves; going off here also takes it away).
pub fn cycle() {
    let shown = toggles() % 2 == 1;
    if v2_style() {
        match card_next(shown, card_level()) {
            Some(next) => {
                LEVEL.store(next, Ordering::Relaxed);
                if !shown {
                    toggle();
                }
            }
            None => {
                toggle();
                super::wordmark::set(false);
            }
        }
        return;
    }
    if shown {
        if level() >= 3 {
            // After the last level the panel goes away.
            toggle();
        } else {
            // The next present makes the panel anew.
            LEVEL.store(level() + 1, Ordering::Relaxed);
        }
    } else {
        LEVEL.store(1, Ordering::Relaxed);
        toggle();
    }
}

/// Swap chain presents so far, on either path (the title's frames, and
/// frame generation's own with them).
static PRESENTS: AtomicU64 = AtomicU64::new(0);

/// A swap chain present was made.
pub(crate) fn presented() {
    PRESENTS.fetch_add(1, Ordering::Relaxed);
}

/// The frame line's figures of its last second, as f32 bits (NaN before
/// the first): the card's busy share in percent, and the megabytes of title
/// memory a frame copied.
static BUSY: AtomicU32 = AtomicU32::new(u32::MAX);
static COPIED: AtomicU32 = AtomicU32::new(u32::MAX);

/// The frame line's figures of the second just counted (`host`'s meter).
pub(crate) fn second(busy_percent: f64, copied_mb: f64) {
    BUSY.store((busy_percent as f32).to_bits(), Ordering::Relaxed);
    COPIED.store((copied_mb as f32).to_bits(), Ordering::Relaxed);
}

pub(crate) use sampler::frame;

mod sampler {
    use std::collections::VecDeque;
    use std::sync::{Mutex, MutexGuard};
    use std::time::{Duration, Instant};

    use super::super::{Band, Panel, Row, Span, Tone, kit};
    use crate::hostmem::{Place, Pool};
    use super::{BUSY, COPIED, Ordering, PRESENTS, TOGGLES, toggles};

    /// The panel's width in characters. The graph has a bar for each three
    /// pixels of it before scaling ([`GRAPH`] frames).
    const COLUMNS: u16 = 30;
    const GRAPH: usize = COLUMNS as usize * 4;
    /// How often the panel is made anew.
    const REFRESH: Duration = Duration::from_millis(250);
    /// The frames the rate and the time are of: the last second's.
    const RATE_OVER_MS: f32 = 1000.0;
    /// The frames the lows and the longest frame are of: the last minute's.
    const LOWS_OVER_MS: f32 = 60_000.0;
    /// The lows have a figure from this many frames on.
    const LOWS_LEAST: usize = 100;
    /// The samples of the presents' count the presented rate is over (the
    /// last second's, at [`REFRESH`]).
    const PRESENT_SAMPLES: usize = 5;

    /// What the panel is made from, kept while it shows.
    pub(super) struct Sampler {
        /// The [`TOGGLES`] it was started at: shown again, it starts anew.
        toggles: u32,
        last: Instant,
        /// The last frames' times, milliseconds, oldest first.
        times: VecDeque<f32>,
        /// The times of the last [`LOWS_OVER_MS`] of frames, oldest first,
        /// and their sum.
        minute: VecDeque<f32>,
        minute_ms: f32,
        refreshed: Option<Instant>,
        /// The level the panel was last made at.
        level: u32,
        /// The presents' count at the last refreshes, oldest first.
        presents: VecDeque<(Instant, u64)>,
        /// Reusable scratch buffers for quantile selection in [`Sampler::panel`].
        times_scratch: Vec<f32>,
        minute_scratch: Vec<f32>,
    }

    static SAMPLER: Mutex<Option<Sampler>> = Mutex::new(None);

    pub(super) fn lock() -> MutexGuard<'static, Option<Sampler>> {
        SAMPLER.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// One of the title's frames reached the host's present (on either
    /// path).
    pub(crate) fn frame() {
        if toggles() % 2 == 0 {
            return;
        }
        let mut held = lock();
        let t = TOGGLES.load(Ordering::Acquire);
        if t % 2 == 0 {
            return;
        }
        let now = Instant::now();
        if held.as_ref().is_none_or(|s| s.toggles != t) {
            *held = Some(Sampler {
                toggles: t,
                last: now,
                times: VecDeque::with_capacity(GRAPH + 1),
                minute: VecDeque::new(),
                minute_ms: 0.0,
                refreshed: None,
                level: super::card_level(),
                presents: VecDeque::with_capacity(PRESENT_SAMPLES + 1),
                times_scratch: Vec::with_capacity(GRAPH + 1),
                minute_scratch: Vec::new(),
            });
        }
        let s = held.as_mut().expect("made above");
        if s.refreshed.is_some() {
            let ms = now.duration_since(s.last).as_secs_f32() * 1000.0;
            s.times.push_back(ms);
            if s.times.len() > GRAPH {
                s.times.pop_front();
            }
            s.minute.push_back(ms);
            s.minute_ms += ms;
            while s.minute.len() > 1 && s.minute_ms - s.minute[0] >= LOWS_OVER_MS {
                s.minute_ms -= s.minute.pop_front().unwrap_or(0.0);
            }
        }
        s.last = now;
        let level_changed = s.level != super::card_level();
        if !level_changed && s.refreshed.is_some_and(|at| now.duration_since(at) < REFRESH) {
            return;
        }
        s.level = super::card_level();
        s.refreshed = Some(now);
        s.presents.push_back((now, PRESENTS.load(Ordering::Relaxed)));
        if s.presents.len() > PRESENT_SAMPLES {
            s.presents.pop_front();
        }
        if super::v2_style() {
            let card = super::super::card::build(&s.inputs());
            super::super::show_card_in_corner(card);
        } else {
            super::super::show_in_corner(s.panel());
        }
    }

    fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
        Span {
            column,
            text: text.into(),
            tone,
        }
    }

    /// A span that ends at the panel's right edge.
    fn right(text: impl Into<String>, tone: Tone) -> Span {
        let text = text.into();
        span(COLUMNS.saturating_sub(vg_core::i18n::display_width(&text) as u16), text, tone)
    }

    /// A row of a label at the left and its value at the right.
    fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
        Row {
            band: Band::Plain,
            spans: vec![span(0, label, Tone::Dim), right(value, tone)],
        }
    }

    /// A frame time as the rate it makes and itself, in the columns every
    /// such row shares: "<rate> fps  <time> ms", the time with a decimal
    /// under 100 ms.
    fn rate_and_time(ms: f32) -> String {
        let time = if ms < 99.95 { format!("{ms:.1}") } else { format!("{ms:.0}") };
        format!("{:>3.0} fps {time:>6} ms", 1000.0 / ms.max(0.001))
    }

    fn gb(bytes: u64) -> f64 {
        bytes as f64 / f64::from(1u32 << 30)
    }

    /// A size as the pools' rows give it: GB with a decimal from 1 GB on,
    /// else MB.
    fn size(bytes: u64) -> String {
        if bytes >= 1 << 30 { format!("{:.1} GB", gb(bytes)) } else { format!("{} MB", bytes >> 20) }
    }

    /// A pool's colour, distinct from the others' on the panel's dark
    /// ground.
    fn colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => kit::tokens::POOL_STREAMED,
            Pool::Textures => kit::tokens::POOL_TEXTURES,
            Pool::Copies => kit::tokens::POOL_COPIES,
            Pool::FedHeap => kit::tokens::POOL_FED_HEAP,
            Pool::Geometry => kit::tokens::POOL_GEOMETRY,
            Pool::RayTracing => kit::tokens::POOL_RAY_TRACING,
            Pool::Bind => kit::tokens::POOL_BIND,
            Pool::FrameGen => kit::tokens::POOL_FRAME_GEN,
            Pool::Sharpen => kit::tokens::POOL_SHARPEN,
            Pool::Upload => kit::tokens::POOL_UPLOAD,
            Pool::ReadBack => kit::tokens::POOL_READ_BACK,
            Pool::Diagnostics => kit::tokens::POOL_DIAGNOSTICS,
            Pool::AliasPool => kit::tokens::POOL_ALIAS,
        }
    }

    /// The rate frame generation presents at, in the head.
    const GENERATED: [u8; 3] = kit::tokens::GREEN;

    /// The free space of the layer's heaps, what is under [`ROW_LEAST`]
    /// together, and the card's memory no pool names.
    const FREE: [u8; 3] = kit::tokens::POOL_FREE;
    const OTHER: [u8; 3] = kit::tokens::POOL_OTHER;
    const UNNAMED: [u8; 3] = kit::tokens::POOL_UNNAMED;

    /// A pool with less than this on the card has no row of its own.
    const ROW_LEAST: u64 = 64 << 20;

    /// The card's memory by the layer's pools, under the `VRAM` row: a bar
    /// of the pools and the free space of the layer's heaps stacked,
    /// largest first, and the memory no pool names after them, on a scale
    /// whose whole width is the larger of `budget` and `used` (or of what
    /// the pools hold), with a mark at the budget; then, largest first, a
    /// row for each of these of [`ROW_LEAST`] or more, its name in its
    /// colour and its size, with a bar of its share of the same scale
    /// under it; the smaller ones, whatever they are, in one row.
    fn memory(rows: &mut Vec<Row>, budget: u64, used: u64) {
        let a = crate::hostmem::now();
        let mut parts: Vec<(&str, u64, [u8; 3])> =
            a.largest(Place::Card).into_iter().map(|(p, bytes)| (p.name(), bytes, colour(p))).collect();
        if a.free[Place::Card as usize] > 0 {
            parts.push((vg_core::i18n::text("perf.heaps_free"), a.free[Place::Card as usize], FREE));
        }
        parts.sort_by_key(|&(_, bytes, _)| std::cmp::Reverse(bytes));
        let named = a.total(Place::Card);
        let unnamed = used.saturating_sub(named);
        let scale = budget.max(used).max(named).max(1);
        let share = |bytes: u64| (u128::from(bytes) * u128::from(u16::MAX) / u128::from(scale)) as u16;
        let meter = |parts: Vec<(u16, [u8; 3])>, mark: Option<u16>, thick: u8| Row {
            band: Band::Meter { parts, mark, thick },
            spans: Vec::new(),
        };
        let stacked = parts.iter().map(|&(_, bytes, c)| (share(bytes), c)).chain([(share(unnamed), UNNAMED)]).collect();
        rows.push(meter(stacked, Some(share(budget)), 4));
        if unnamed > 0 {
            let at = parts.iter().position(|p| p.1 < unnamed).unwrap_or(parts.len());
            parts.insert(at, (vg_core::i18n::text("perf.unnamed_vram"), unnamed, UNNAMED));
        }
        let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
        parts.retain(|p| p.1 >= ROW_LEAST);
        if small > 0 {
            parts.push((vg_core::i18n::text("perf.smaller_pools"), small, OTHER));
        }
        for (name, bytes, c) in parts {
            // The remainder's name in the panel's dim tone: its colour is
            // dimmer, as its bar's place is.
            let tone = if c == UNNAMED { Tone::Dim } else { Tone::Rgb(c) };
            let spans = vec![span(0, name, tone), right(size(bytes), Tone::Text)];
            rows.push(Row { band: Band::Plain, spans });
            rows.push(meter(vec![(share(bytes), c)], None, 2));
        }
    }

    /// A row of the readings' block (`crate::readings`).
    fn readings_row(r: &crate::readings::Row3) -> Row {
        use crate::readings::Tint;
        let tone = match r.tint {
            Tint::Dim => Tone::Dim,
            Tint::Value => Tone::Value,
            Tint::Warn => Tone::Rgb(kit::tokens::TONE_CAUTION),
            Tint::Bad => Tone::Fixed,
        };
        line(&r.label, r.value.clone(), tone)
    }

    /// A pool's name in English, for a language Inter has not the letters of.
    fn english(pool: Pool) -> &'static str {
        match pool {
            Pool::Streamed => "streamed textures",
            Pool::Textures => "texture objects",
            Pool::Copies => "title memory copies",
            Pool::FedHeap => "fed graphics heap",
            Pool::Geometry => "geometry pieces",
            Pool::RayTracing => "ray tracing",
            Pool::Bind => "Bind scratch, tables",
            Pool::FrameGen => "frame generation",
            Pool::Sharpen => "sharpening",
            Pool::Upload => "upload, staging",
            Pool::ReadBack => "read-backs",
            Pool::Diagnostics => "diagnostics",
            Pool::AliasPool => "alias pool, shared",
        }
    }

    /// A pool's swatch on the card: the launcher's colours, the ones the stacked bar and its rows share.
    fn card_colour(pool: Pool) -> [u8; 3] {
        match pool {
            Pool::Streamed => kit::tokens::CARD_POOL_STREAMED,
            Pool::Textures => kit::tokens::CARD_POOL_TEXTURES,
            Pool::Copies => kit::tokens::CARD_POOL_COPIES,
            Pool::Geometry => kit::tokens::CARD_POOL_GEOMETRY,
            Pool::FedHeap => kit::tokens::CARD_POOL_FED_HEAP,
            Pool::RayTracing => kit::tokens::CARD_POOL_RAY_TRACING,
            Pool::Bind => kit::tokens::CARD_POOL_BIND,
            Pool::FrameGen => kit::tokens::CARD_POOL_FRAME_GEN,
            Pool::Sharpen => kit::tokens::CARD_POOL_SHARPEN,
            Pool::Upload => kit::tokens::CARD_POOL_UPLOAD,
            Pool::ReadBack => kit::tokens::CARD_POOL_READ_BACK,
            Pool::Diagnostics => kit::tokens::CARD_POOL_DIAGNOSTICS,
            Pool::AliasPool => kit::tokens::CARD_POOL_ALIAS,
        }
    }

    impl Sampler {
        /// The card's figures: what [`Sampler::panel`] draws as text, as numbers.
        fn inputs(&mut self) -> super::super::card::Inputs {
            use super::super::card::{FrameGen, Inputs, PoolsIn, Upscale, ascii_name};
            let mut i = Inputs { level: super::card_level(), ..Default::default() };
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            if n > 0 {
                i.rate = Some((n as f32 * 1000.0 / sum, sum / n as f32));
            }
            let each = crate::dlssfg::generated_each();
            if let (true, Some(g)) = (each > 0, crate::dlssfg::running()) {
                let shown = match (self.presents.front(), self.presents.back()) {
                    (Some(&(t0, c0)), Some(&(t1, c1))) if t1 > t0 => Some(((c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64()) as f32),
                    _ => None,
                };
                i.frame_gen = Some(FrameGen { name: g.name().to_owned(), each, shown });
            }
            if crate::dlss::on() {
                let (w, h) = super::super::output_size();
                if w > 0 && h > 0 {
                    let (rw, rh) = crate::dlss::render_size(w as i32, h as i32);
                    i.upscale = Some(Upscale { name: crate::dlss::upscaler_name(), render: (rw as u32, rh as u32), output: (w, h) });
                }
            }
            self.times_scratch.clear();
            self.times_scratch.extend(self.times.iter().copied());
            let median = if self.times_scratch.is_empty() {
                0.0
            } else {
                let mid = self.times_scratch.len() / 2;
                *self.times_scratch.select_nth_unstable_by(mid, f32::total_cmp).1
            };
            i.spike_ms = 1.5 * median;
            i.times = self.times.iter().rev().take(super::super::kit::tokens::GRAPH_SAMPLES).rev().copied().collect();
            // The last minute: the average over any count of frames, the lows from [`LOWS_LEAST`] on.
            if !self.minute.is_empty() {
                i.minute[0] = Some(self.minute_ms / self.minute.len() as f32);
                i.minute[3] = Some(self.minute.iter().copied().fold(0.0, f32::max));
            }
            if self.minute.len() >= LOWS_LEAST {
                self.minute_scratch.clear();
                self.minute_scratch.extend(self.minute.iter().copied());
                let len = self.minute_scratch.len();
                self.minute_scratch.sort_by(|a, b| b.total_cmp(a));
                let low = |share: f32| {
                    let k = ((len as f32 * share).ceil() as usize).clamp(1, len);
                    self.minute_scratch[..k].iter().sum::<f32>() / k as f32
                };
                i.minute[1] = Some(low(0.01));
                i.minute[2] = Some(low(0.001));
            }
            if crate::readings::on() {
                i.readings = crate::readings::snapshot();
            }
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            if !busy.is_nan() {
                i.queued = Some((busy, if copied.is_nan() { 0.0 } else { copied }));
            }
            i.private_ram = crate::host::private_resident();
            if let Some(g) = crate::host::host().and_then(|h| h.video_memory_groups()) {
                i.vram = Some(g);
                i.target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
                let a = crate::hostmem::now();
                let name = |translated: &str, english: &str| ascii_name(translated, english);
                let mut parts: Vec<(String, u64, [u8; 3])> = a
                    .largest(Place::Card)
                    .into_iter()
                    .map(|(p, bytes)| (name(p.name(), english(p)), bytes, card_colour(p)))
                    .collect();
                if a.free[Place::Card as usize] > 0 {
                    parts.push((name(vg_core::i18n::text("perf.heaps_free"), "heaps' free space"), a.free[Place::Card as usize], FREE));
                }
                let unnamed = g[0][1].saturating_sub(a.total(Place::Card));
                if unnamed > 0 {
                    parts.push((name(vg_core::i18n::text("perf.unnamed_vram"), "named by no pool"), unnamed, UNNAMED));
                }
                i.pools = Some(PoolsIn { parts, budget: g[0][0], used: g[0][1] });
            }
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            i.pipelines = [made + loaded, making, waiting];
            i
        }

        fn panel(&mut self) -> Panel {
            // The title's frames: the last second's rate, large, and its
            // frame time; after the rate, in brackets, what the swap chain
            // was given while frame generation runs.
            let each = crate::dlssfg::generated_each();
            let shown = match (self.presents.front(), self.presents.back()) {
                (Some(&(t0, c0)), Some(&(t1, c1))) if each > 0 && t1 > t0 => {
                    Some((c1 - c0) as f64 / t1.duration_since(t0).as_secs_f64())
                }
                _ => None,
            };
            let (mut n, mut sum) = (0u32, 0.0f32);
            for &ms in self.times.iter().rev() {
                if sum >= RATE_OVER_MS {
                    break;
                }
                (n, sum) = (n + 1, sum + ms);
            }
            let longest = self.times.iter().copied().fold(0.0f32, f32::max);
            let mut head = Vec::new();
            if n > 0 {
                let rate = format!("{:.0}", n as f32 * 1000.0 / sum);
                let mut after = rate.chars().count() as u16 * 2 + 1;
                head.push(span(0, rate, Tone::Heading));
                if let Some(shown) = shown {
                    let shown = format!("({shown:.0})");
                    let width = shown.chars().count() as u16;
                    head.push(span(after, shown, Tone::Rgb(GENERATED)));
                    after += width + 1;
                }
                head.push(span(after, "fps", Tone::Dim));
                head.push(right(format!("{:.1} ms", sum / n as f32), Tone::Value));
            } else {
                head.push(span(0, "-", Tone::Dim));
                head.push(span(3, "fps", Tone::Dim));
            }
            let mut rows = vec![Row { band: Band::Head, spans: head }];
            // Level 1: the rate alone.
            if super::level() == 1 {
                return Panel { columns: COLUMNS, rows };
            }
            // The frames' times, a bar each, the top of the graph the
            // longest (at least 33.3 ms, a frame at 30 fps); one more than
            // half again as long as the median is a hitch.
            self.times_scratch.clear();
            self.times_scratch.extend(self.times.iter().copied());
            let median = if self.times_scratch.is_empty() {
                0.0
            } else {
                let mid = self.times_scratch.len() / 2;
                *self.times_scratch.select_nth_unstable_by(mid, f32::total_cmp).1
            };
            let top = longest.max(1000.0 / 30.0);
            let bars = self
                .times
                .iter()
                .map(|&ms| {
                    let tone = if ms > 1.5 * median { Tone::Fixed } else { Tone::Value };
                    ((ms / top * 255.0).clamp(0.0, 255.0) as u8, tone)
                })
                .collect();
            rows.push(Row {
                band: Band::Bars(bars),
                spans: Vec::new(),
            });
            // The last minute's frames: the slowest hundredth and the
            // slowest thousandth of them, each as the mean of those
            // frames' times (at least one frame), and the longest.
            if self.minute.len() >= LOWS_LEAST {
                self.minute_scratch.clear();
                self.minute_scratch.extend(self.minute.iter().copied());
                let len = self.minute_scratch.len();
                let count = |share: f32| ((len as f32 * share).ceil() as usize).clamp(1, len);
                let k1 = count(0.01);
                let k01 = count(0.001).min(k1);
                let desc = |a: &f32, b: &f32| b.total_cmp(a);
                let top_1pct = if k1 < len {
                    self.minute_scratch.select_nth_unstable_by(k1, desc).0
                } else {
                    &mut self.minute_scratch[..]
                };
                let low_1pct = top_1pct.iter().sum::<f32>() / k1 as f32;
                let top_01pct = if k01 < top_1pct.len() {
                    top_1pct.select_nth_unstable_by(k01, desc).0
                } else {
                    top_1pct
                };
                let low_01pct = top_01pct.iter().sum::<f32>() / k01 as f32;
                let longest_minute =
                    top_01pct.iter().copied().max_by(f32::total_cmp).unwrap_or(0.0);
                rows.push(line(
                    vg_core::i18n::text("perf.1pct_low"),
                    rate_and_time(low_1pct),
                    Tone::Value,
                ));
                rows.push(line(
                    vg_core::i18n::text("perf.01pct_low"),
                    rate_and_time(low_01pct),
                    Tone::Value,
                ));
                rows.push(line(
                    vg_core::i18n::text("perf.longest"),
                    rate_and_time(longest_minute),
                    Tone::Dim,
                ));
            } else {
                for key in ["perf.1pct_low", "perf.01pct_low", "perf.longest"] {
                    rows.push(line(vg_core::i18n::text(key), "-", Tone::Dim));
                }
            }
            // The card's last second, from the frame line.
            let [busy, copied] = [&BUSY, &COPIED].map(|v| f32::from_bits(v.load(Ordering::Relaxed)));
            // With `VIGILANTE_READINGS=1` this number is labelled for what it is (the share of the second in
            // which something of ours was queued, not work: `crate::readings`) and the honest readings follow.
            let readings = crate::readings::on();
            let (readings_top, readings_mem) = if readings { crate::readings::rows(super::level()) } else { Default::default() };
            if !busy.is_nan() {
                rows.push(line(if readings { "queued" } else { "GPU" }, format!("{busy:.0}%  {copied:.0} MB/frame"), Tone::Value));
            }
            rows.extend(readings_top.iter().map(readings_row));
            // Memory: the process's private memory in the PC's physical
            // memory (`crate::host::private_resident`); the card's own memory in
            // use, the target the layer aims to stay under
            // (`crate::cardmem`) and the budget, then that memory by the
            // layer's pools ([`memory`]); and the PC's memory shared with
            // the card once it is used.
            if !readings {
                rows.push(line("RAM", format!("{:.1} GB", gb(crate::host::private_resident())), Tone::Value));
            }
            rows.extend(readings_mem.iter().map(readings_row));
            if let Some(g) = crate::host::host().and_then(|h| h.video_memory_groups()) {
                let over = |group: [u64; 4]| if group[1] > group[0] { Tone::Fixed } else { Tone::Value };
                let target = crate::cardmem::figures().map_or(g[0][0], |f| f.target());
                if !readings {
                    rows.push(line("VRAM", format!("{:.1} / {:.1} / {:.1} GB", gb(g[0][1]), gb(target), gb(g[0][0])), over(g[0])));
                }
                if super::level() >= 3 {
                    memory(&mut rows, g[0][0], g[0][1]);
                }
                if super::level() >= 3 && g[1][1] >= 1 << 29 {
                    rows.push(line(
                        vg_core::i18n::text("perf.shared"),
                        format!("{:.1} / {:.1} GB", gb(g[1][1]), gb(g[1][0])),
                        over(g[1]),
                    ));
                }
            }
            // Host pipelines made and loaded so far; and, while any is being
            // made, those being made now and those queued behind them (the
            // queue's count holds both).
            let [made, loaded, making, waiting] = crate::pipeline::host_counts();
            rows.push(line(vg_core::i18n::text("perf.pipelines"), format!("{}", made + loaded), Tone::Value));
            if waiting > 0 {
                let queued = waiting.saturating_sub(making);
                rows.push(line(
                    vg_core::i18n::text("perf.compiling"),
                    vg_core::i18n::format("perf.compiling_detail", &[&making, &queued]),
                    Tone::Fixed,
                ));
            }
            Panel { columns: COLUMNS, rows }
        }
    }
}

#[cfg(test)]
mod cycle_tests {
    use super::card_next;

    /// F3 on the v2 card: hidden -> fps/ms only (0) -> simple (1) -> medium (2) -> full (3) -> hidden. No step of the
    /// name alone.
    #[test]
    fn the_cycle_goes_fps_ms_simple_medium_full_off() {
        let mut shown = false;
        let mut level = 3;
        let mut seen = Vec::new();
        for _ in 0..5 {
            match card_next(shown, level) {
                Some(next) => {
                    shown = true;
                    level = next;
                    seen.push(Some(next));
                }
                None => {
                    shown = false;
                    seen.push(None);
                }
            }
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), Some(3), None]);
        // And around again from hidden.
        assert_eq!(card_next(false, 3), Some(0));
    }
}

#[cfg(test)]
mod start_tests {
    use super::start_choice;

    /// No setting: the overlay is on at the first step of F3's loop (the card's frame rate and time, level 0).
    #[test]
    fn with_no_setting_the_overlay_starts_on_at_the_first_step() {
        assert_eq!(start_choice(None, None), (true, 0));
        assert_eq!(start_choice(None, Some("2")), (true, 2));
        assert_eq!(start_choice(None, Some("9")), (true, 3));
        assert_eq!(start_choice(None, Some("0")), (true, 1));
    }

    /// An explicit choice wins: a word that says no is off, `1` is as before (level 3).
    #[test]
    fn an_explicit_choice_wins() {
        for no in ["0", "off", " False ", "NO", ""] {
            assert!(!start_choice(Some(no), None).0, "{no}");
        }
        assert_eq!(start_choice(Some("1"), None), (true, 3));
        assert_eq!(start_choice(Some("1"), Some("1")), (true, 1));
    }
}
