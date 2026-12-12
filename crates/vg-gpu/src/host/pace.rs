//! Ported from veccnf (Vect/veccnf `host/pace.rs`, itself Darner's `host\pace.rs`).
//!
//! Presents shown at an even pace (`VIGILANTE_PACE=1`; off by default, so presents come as they
//! did): one that is ready early is held back, by a thread of its own,
//! until the frames' mean time since the one before it has passed.
//!
//! Why. The title presents on an even beat, but its threads submit the next
//! frame's lists while a present stands, and how much of them lies ahead of
//! the present in the line of submissions alternates from frame to frame. The
//! layer's present is called when the line reaches it, so it comes early
//! after little work and late after much: the frames are made at an even
//! rate and shown at an uneven one. A frame-rate cap does not help: it paces
//! the title, which is paced already. The console shows each frame at a
//! refresh, whenever its present was called.
//!
//! What it does. The frame's copy into the back buffer is recorded and sent
//! where it was, in the frame's place among the submissions; only the call
//! that shows it waits. The thread that serves the line goes on with the
//! next submissions meanwhile: nothing is taken from the frame rate. A
//! present that finds the one before it still held shows that one first, at
//! once, so at most one is ever held and the back buffers keep their turn.
//!
//! What it does not touch: a present while frame generation runs (DLSS's or
//! FSR's, `crate::dlssfg`, which shows its frames with a pacer of its own),
//! nor one while Reflex's low latency mode is on in the driver
//! (`crate::reflex`: its present markers stand around the call, and holding
//! a present back is the opposite of what the mode is for). Those are shown
//! as they come.
//!
//! What it gave in Darner, whose pacer this is (Ryzen 7 9800X3D, RTX 4090,
//! 2560x1440, DLSS Quality, no frame generation, on and off every 12 s of
//! one drive, some 3,300 frames a side): frames 10 ms or more from the one
//! before in 16 % against 76 %, the 95th hundredth of the frame times 46.7
//! against 64.2 ms, the slowest hundredth 13.6 against 10.6 frames a
//! second; the mean frame time the same (37.5 against 37.3 ms). Four
//! presents in five were held, 11 to 15 ms each.
//!
//! What it costs: a frame held is shown up to three fifths of a frame later
//! than it could have been, every other frame in the alternation above.

use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Whether presents are paced: only in a run with `VIGILANTE_PACE=1` (an option, off by default).
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("VIGILANTE_PACE").is_ok_and(|v| !matches!(v.trim(), "" | "0")))
}

/// Whether a present that is ready now may be held: pacing is on, and
/// nothing else paces the presents or reads them at the call (frame
/// generation, Streamline, Reflex).
pub(super) fn may_hold() -> bool {
    on() && crate::dlssfg::generated_each() == 0 && !crate::slfg::live() && !crate::reflex::active()
}

/// A longer time between two presents is no frame (a load, a pause).
const NO_FRAME_NS: f64 = 250e6;
/// Presents the mean time between them is smoothed over.
const SMOOTH: f64 = 8.0;
/// The share of the mean that must have passed since the last one shown: a
/// little under all of it, so that what is held never adds up.
const SHARE: f64 = 0.97;
/// The most a present is held, as a share of the mean.
const HOLD_MOST: f64 = 0.6;
/// Less than this is not worth a thread's waking.
const LEAST_NS: f64 = 1e6;

/// How long a present that is ready now is held, in nanoseconds (0: shown
/// at once). `gap`: since the present before it was ready; `ago`: since one
/// was last shown; `mean`: the mean of the gaps, brought up to date here.
fn hold(mean: &mut f64, gap: Option<f64>, ago: Option<f64>) -> f64 {
    match gap {
        Some(gap) if gap > 0.0 && gap < NO_FRAME_NS => {
            *mean = if *mean == 0.0 {
                gap
            } else {
                *mean + (gap - *mean) / SMOOTH
            }
        }
        _ => {
            *mean = 0.0;
            return 0.0;
        }
    }
    let Some(ago) = ago else {
        return 0.0;
    };
    let hold = (*mean * SHARE - ago).min(*mean * HOLD_MOST);
    if hold < LEAST_NS { 0.0 } else { hold }
}

/// A present whose copy has been sent and whose call waits: with presents
/// sent ahead (`super::late`), the submission its copy flew as and the
/// presents in the air before it (0 and 0 without), for
/// `super::present_ahead`.
#[derive(Clone, Copy)]
pub(super) struct Held {
    pub(super) flown: u64,
    pub(super) air: u64,
}

/// What a swap chain's presents keep for their pace.
#[derive(Default)]
pub(super) struct Pace {
    /// When the last present was ready, and when one was last shown.
    ready: Option<Instant>,
    shown: Option<Instant>,
    /// The mean time between presents being ready, in nanoseconds.
    mean: f64,
    /// The present that is held, and when it is due.
    pub(super) held: Option<(Held, Instant)>,
    /// Since the last line: presents, those held, the time they were held
    /// in nanoseconds, and those shown early because the next one came.
    stats: [u64; 4],
    said: Option<Instant>,
}

impl Pace {
    /// A present is ready at `now`: when it is to be shown, if later.
    pub(super) fn ready(&mut self, now: Instant) -> Option<Instant> {
        let since = |at: Option<Instant>| at.map(|at| now.saturating_duration_since(at).as_nanos() as f64);
        let hold = hold(&mut self.mean, since(self.ready.replace(now)), since(self.shown));
        self.stats[0] += 1;
        (hold > 0.0).then(|| now + Duration::from_nanos(hold as u64))
    }

    /// `held` is held until `due`.
    pub(super) fn hold(&mut self, held: Held, due: Instant, now: Instant) {
        self.held = Some((held, due));
        self.stats[1] += 1;
        self.stats[2] += due.saturating_duration_since(now).as_nanos() as u64;
    }

    /// The held present, if there is one: to be shown now, `early` if the
    /// next one came before it was due.
    pub(super) fn take(&mut self, early: bool) -> Option<Held> {
        let (held, _) = self.held.take()?;
        self.stats[3] += u64::from(early);
        Some(held)
    }

    /// A present was called at `now`; every 5 s, a line of what was held.
    pub(super) fn shown(&mut self, now: Instant) {
        self.shown = Some(now);
        let said = *self.said.get_or_insert(now);
        if now.saturating_duration_since(said) < Duration::from_secs(5) || self.stats[0] == 0 {
            return;
        }
        let [all, held, ns, early] = std::mem::take(&mut self.stats);
        self.said = Some(now);
        if held == 0 {
            return;
        }
        tracing::info!(
            "presents shown at an even pace (VIGILANTE_PACE=1) in the last 5 s: {held} of {all} held back, \
             {:.1} ms each in the mean, {early} of them shown when the next one came; the presents were ready \
             {:.1} ms apart in the mean",
            ns as f64 / held as f64 / 1e6,
            self.mean / 1e6,
        );
    }
}

/// When the thread that shows held presents is to look, if it is.
static DUE: (Mutex<Option<Instant>>, Condvar) = (Mutex::new(None), Condvar::new());

/// The thread that shows held presents looks at `due`; `false` if there is
/// no such thread (the present is then shown at once, as without this).
pub(super) fn wake_at(due: Instant) -> bool {
    static STARTED: OnceLock<bool> = OnceLock::new();
    let started = *STARTED.get_or_init(|| std::thread::Builder::new().name("larp-pace".into()).spawn(serve).is_ok());
    if started {
        *DUE.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(due);
        DUE.1.notify_one();
    }
    started
}

/// Shows each held present when it is due, for as long as the process runs.
fn serve() {
    let (lock, moved) = &DUE;
    loop {
        let due = {
            let mut due = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                match due.take() {
                    Some(due) => break due,
                    None => due = moved.wait(due).unwrap_or_else(|e| e.into_inner()),
                }
            }
        };
        // (`sleep`, not the condition's time-out: it wakes within half a
        // millisecond, the other at the system timer's next tick.)
        let wait = due.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        // Held again meanwhile, for later (the one this was for was shown
        // when the next came): looked at again then.
        if let Some(later) = super::host().and_then(super::Host::show_held) {
            let mut due = lock.lock().unwrap_or_else(|e| e.into_inner());
            if due.is_none() {
                *due = Some(later);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_held_without_a_mean_or_after_a_pause() {
        let ms = 1e6;
        let mut mean = 0.0;
        // The first present, and the first after it: shown as they come.
        assert_eq!(hold(&mut mean, None, None), 0.0);
        assert_eq!(hold(&mut mean, Some(30.0 * ms), None), 0.0);
        assert_eq!(mean, 30.0 * ms);
        // A pause forgets the mean.
        assert_eq!(hold(&mut mean, Some(400.0 * ms), Some(400.0 * ms)), 0.0);
        assert_eq!(mean, 0.0);
    }

    #[test]
    fn an_early_present_is_held_and_a_late_one_is_not() {
        let ms = 1e6;
        let mut mean = 40.0 * ms;
        // Ready 20 ms after the last was shown: held to 97 % of the mean.
        let held = hold(&mut mean, Some(40.0 * ms), Some(20.0 * ms));
        assert!((held - 18.8 * ms).abs() < 0.01 * ms, "{held}");
        // Ready when the mean has passed: at once. Just short of it: at once too.
        assert_eq!(hold(&mut mean, Some(40.0 * ms), Some(41.0 * ms)), 0.0);
        assert_eq!(hold(&mut mean, Some(40.0 * ms), Some(38.5 * ms)), 0.0);
        // Never longer than three fifths of the mean.
        assert_eq!(hold(&mut mean, Some(40.0 * ms), Some(2.0 * ms)), 24.0 * ms);
    }

    /// Presents ready 25 and 50 ms apart in turn are shown some 37 ms apart,
    /// and none later than three fifths of a frame after it was ready.
    #[test]
    fn frames_ready_in_turn_early_and_late_are_shown_evenly() {
        let ms = 1e6;
        let (mut mean, mut now, mut ready, mut shown) = (0.0, 0.0, None::<f64>, None::<f64>);
        let mut gaps = Vec::new();
        for n in 0..200 {
            now += if n % 2 == 0 { 25.0 * ms } else { 50.0 * ms };
            let held = hold(&mut mean, ready.map(|at| now - at), shown.map(|at| now - at));
            ready = Some(now);
            // (Of the mean as it stands, which swings a little about 37.5 ms.)
            assert!(held <= 0.6 * mean + 1.0, "{held} {mean}");
            let at = now + held;
            if let Some(before) = shown
                && n >= 40
            {
                gaps.push(at - before);
            }
            shown = Some(at);
        }
        let (least, most) = gaps.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &g| (lo.min(g), hi.max(g)));
        assert!(least > 35.0 * ms && most < 40.0 * ms, "{least} {most}");
    }

    /// The pace's own bookkeeping: a held present is taken once, and a
    /// present ready after a pause is not held.
    #[test]
    fn a_held_present_is_taken_once() {
        let mut pace = Pace::default();
        let start = Instant::now();
        assert!(pace.ready(start).is_none());
        pace.shown(start);
        let next = start + Duration::from_millis(40);
        assert!(pace.ready(next).is_none(), "ready when the mean has passed: shown at once");
        pace.shown(next);
        // Ready 10 ms after the last was shown, with a 40 ms mean: held.
        let early = next + Duration::from_millis(10);
        let due = pace.ready(early).expect("held");
        assert!(due > early);
        pace.hold(Held { flown: 7, air: 0 }, due, early);
        assert_eq!(pace.take(true).map(|h| h.flown), Some(7));
        assert!(pace.take(false).is_none());
        // A pause: shown as it comes.
        assert!(pace.ready(early + Duration::from_secs(1)).is_none());
    }
}
