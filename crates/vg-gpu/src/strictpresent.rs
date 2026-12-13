//! `VIGILANTE_STRICT_PRESENT=1` (experimental, off by default): the present
//! does not run what a queue still holds past an unmet wait, and the counts
//! of how often it did (`crate::queue`'s forced pass), which work in every
//! build.
//!
//! By default a present runs everything a queue still holds, passing waits
//! for fences and for memory values that are not met (the title's CPU gate
//! word is stored by a write-back job nothing waits for before the present
//! of the same frame). That passes a wait the console would keep, so a
//! benchmark run can ask for the other way: a queue stays at its wait until
//! the normal pass meets it. If nothing ever does, the title's thread that
//! waits for that queue's fence waits for good: this module says so every
//! [`WARN_EVERY_MS`] while a queue stays held across presents, the stall
//! report (`crate::stall`, 20 s) names who waits for whom, and the title's
//! own watchdog ends the title after about 30 s without its main thread
//! advancing. The layer does not feed that watchdog for this wait, and
//! never times a wait out and goes on (that is the bypass this option
//! turns off).

use std::ffi::OsStr;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// Whether the option's value turns it on: `1` only.
pub(crate) fn is_on(value: Option<&OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// Whether `VIGILANTE_STRICT_PRESENT=1` is set (read once, said once).
pub(crate) fn strict() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = is_on(std::env::var_os("VIGILANTE_STRICT_PRESENT").as_deref());
        if on {
            tracing::warn!(
                "strict present is ON (VIGILANTE_STRICT_PRESENT=1, experimental): a present does not run what a queue holds \
                 past an unmet wait; if a wait is never met the title stops, and its watchdog ends it after about 30 s"
            );
        }
        on
    })
}

/// The waits a forced pass at a present passed unmet.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Passed {
    /// A queue's wait for a fence value that the fence had not reached.
    pub fence: bool,
    /// A queue's wait for a memory value that was not in memory.
    pub value: bool,
}

static PRESENTS: AtomicU64 = AtomicU64::new(0);
static FORCED_FENCE: AtomicU64 = AtomicU64::new(0);
static FORCED_VALUE: AtomicU64 = AtomicU64::new(0);
static FORCED_ANY: AtomicU64 = AtomicU64::new(0);
static ENDED_HELD: AtomicU64 = AtomicU64::new(0);

/// A present was made; what its forced pass passed (nothing, with the option on).
pub(crate) fn present(passed: Passed) {
    PRESENTS.fetch_add(1, Relaxed);
    if passed.fence {
        FORCED_FENCE.fetch_add(1, Relaxed);
    }
    if passed.value {
        FORCED_VALUE.fetch_add(1, Relaxed);
    }
    if passed.fence || passed.value {
        FORCED_ANY.fetch_add(1, Relaxed);
    }
}

/// Counts since the start: presents, presents that passed an unmet fence wait,
/// an unmet memory-value wait, either, and (strict only) presents that ended with a queue held.
pub(crate) fn counts() -> [u64; 5] {
    [&PRESENTS, &FORCED_FENCE, &FORCED_VALUE, &FORCED_ANY, &ENDED_HELD].map(|c| c.load(Relaxed))
}

/// The line of counts, for the frame report: "forced N of M presents".
pub(crate) fn line(counts: [u64; 5], strict: bool) -> String {
    let [presents, fence, value, any, held] = counts;
    let mode = if strict {
        format!("strict present ON: no wait passed; {held} presents ended with a queue still held at a wait")
    } else {
        "strict present off (the default)".to_owned()
    };
    format!(
        "present waits: forced {any} of {presents} presents (past an unmet fence wait {fence}, past an unmet memory-value wait {value}); {mode}"
    )
}

/// Said by the frame report: the counts so far, one line.
pub(crate) fn report() {
    tracing::info!("{}", line(counts(), strict()));
}

/// How long a queue must stay held across presents before the first warning,
/// and between the warnings after it.
pub(crate) const WARN_EVERY_MS: u64 = 5_000;

/// Watches whether queues stay held across presents (strict only).
#[derive(Default, Debug)]
pub(crate) struct HeldWatch {
    /// Since when (ms) every present has ended with a queue held.
    since: Option<u64>,
    /// When (ms) the last warning was said.
    warned: Option<u64>,
}

impl HeldWatch {
    /// A present ended at `now` ms with queues held or not; whether to warn now.
    pub(crate) fn step(&mut self, now: u64, held: bool) -> bool {
        if !held {
            *self = HeldWatch::default();
            return false;
        }
        let since = *self.since.get_or_insert(now);
        let due = now.saturating_sub(self.warned.unwrap_or(since)) >= WARN_EVERY_MS;
        if due {
            self.warned = Some(now);
        }
        due
    }
}

/// Strict only: a present ended, `held` if a queue still holds something.
/// Warns, at most every [`WARN_EVERY_MS`], with what the queues stand at.
pub(crate) fn ended(held: bool, report: impl FnOnce() -> Vec<String>) {
    if held {
        ENDED_HELD.fetch_add(1, Relaxed);
    }
    static WATCH: Mutex<Option<HeldWatch>> = Mutex::new(None);
    static START: OnceLock<std::time::Instant> = OnceLock::new();
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64;
    let due = WATCH.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HeldWatch::default).step(now, held);
    if due {
        tracing::warn!(
            "strict present: a queue has stayed held at a wait across presents for over {} s; the title waits until the wait is met \
             (its watchdog ends it after about 30 s of no progress): {}",
            WARN_EVERY_MS / 1000,
            report().join("; ")
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_turns_it_on() {
        assert!(!is_on(None));
        for v in ["", "0", "off", "true", "2", "on"] {
            assert!(!is_on(Some(OsStr::new(v))), "{v}");
        }
        assert!(is_on(Some(OsStr::new("1"))));
    }

    #[test]
    fn a_present_counts_a_forced_pass_once_whatever_it_passed() {
        let before = counts();
        present(Passed::default());
        present(Passed { fence: true, value: false });
        present(Passed { fence: true, value: true });
        present(Passed { fence: false, value: true });
        let after = counts();
        assert_eq!(after[0] - before[0], 4, "presents");
        assert_eq!(after[1] - before[1], 2, "fence");
        assert_eq!(after[2] - before[2], 2, "value");
        assert_eq!(after[3] - before[3], 3, "forced presents");
    }

    #[test]
    fn the_line_says_forced_n_of_m() {
        let l = line([100, 3, 2, 4, 0], false);
        assert!(l.contains("forced 4 of 100 presents"), "{l}");
        assert!(l.contains("fence wait 3") && l.contains("memory-value wait 2"), "{l}");
        assert!(l.contains("off (the default)"), "{l}");
        let s = line([100, 0, 0, 0, 7], true);
        assert!(s.contains("forced 0 of 100") && s.contains("ON") && s.contains("7 presents ended"), "{s}");
    }

    #[test]
    fn a_held_queue_warns_after_the_wait_and_then_at_intervals() {
        let mut w = HeldWatch::default();
        assert!(!w.step(0, true));
        assert!(!w.step(WARN_EVERY_MS - 1, true));
        assert!(w.step(WARN_EVERY_MS, true), "first warning");
        assert!(!w.step(WARN_EVERY_MS + 100, true));
        assert!(!w.step(2 * WARN_EVERY_MS - 1, true));
        assert!(w.step(2 * WARN_EVERY_MS, true), "second warning");
    }

    #[test]
    fn a_present_with_nothing_held_starts_the_count_again() {
        let mut w = HeldWatch::default();
        assert!(!w.step(0, true));
        assert!(!w.step(WARN_EVERY_MS - 1, false));
        assert!(!w.step(WARN_EVERY_MS, true), "held again from here");
        assert!(w.step(2 * WARN_EVERY_MS, true));
    }
}
