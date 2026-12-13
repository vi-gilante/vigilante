//! VIgilante's: an opt-in log of the actions the game asks for that no key drives
//! (`VIGILANTE_TRUEKEYS_LOG_UNBOUND=1`). Off by default: with it off nothing here runs but one
//! flag check, and nothing about keys or the mouse is recorded, only the names of game actions.
//!
//! Two kinds of sightings feed it (see [`Source`]): a button prompt whose action has no key (so
//! it shows no key cap), and an action the game reads through its hold / history path (the
//! code behind "hold to ..." prompts) that no section of `truekeys.ini` and no `[native]` line
//! drives. The plain per-frame value read is not used: the game polls nearly every action
//! there every frame, so it says nothing about what is wanted.
//!
//! Each action is logged at most once per [`INTERVAL_MS`], and a summary goes out at exit.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicBool, Ordering};

use crate::lock::Lock;

/// The least time between two log lines for one action.
pub const INTERVAL_MS: u64 = 60_000;
/// Distinct actions kept (anything past this is counted, not named).
const MAX_ENTRIES: usize = 512;
/// Lines in the exit summary.
const SUMMARY_LINES: usize = 40;

/// How the action was seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A button prompt asked for the action and no key stands for it.
    Prompt,
    /// A prompt's icon list held a button picture (or a picture) no key stands for.
    Icon,
    /// The game read the action's hold / history rows.
    History,
    /// A prompt asked for an action the ini does drive (an axis, a spare key), yet shows no key
    /// cap: not unbound, but the prompt is empty all the same.
    NoCap,
}

impl Source {
    fn bit(self) -> u8 {
        match self {
            Source::Prompt => 1,
            Source::Icon => 2,
            Source::History => 4,
            Source::NoCap => 8,
        }
    }

    /// The word the log uses.
    pub fn label(self) -> &'static str {
        match self {
            Source::Prompt => "prompt",
            Source::Icon => "prompt icon",
            Source::History => "hold/history read",
            Source::NoCap => "bound, no key cap",
        }
    }
}

struct Entry {
    count: u32,
    last_logged: Option<u64>,
    first_state: String,
    sources: u8,
}

/// The rate limiter and the tally. Pure: the clock is passed in.
pub struct Tracker {
    interval_ms: u64,
    entries: BTreeMap<String, Entry>,
    dropped: u32,
}

impl Tracker {
    pub const fn new(interval_ms: u64) -> Tracker {
        Tracker { interval_ms, entries: BTreeMap::new(), dropped: 0 }
    }

    /// Counts a sighting of `name` in `state`. Returns the log line when this action has not
    /// been logged in the last interval, else None.
    pub fn note(&mut self, name: &str, state: &str, source: Source, now_ms: u64) -> Option<String> {
        if !self.entries.contains_key(name) {
            if self.entries.len() >= MAX_ENTRIES {
                self.dropped = self.dropped.saturating_add(1);
                return None;
            }
            self.entries.insert(String::from(name), Entry { count: 0, last_logged: None, first_state: String::from(state), sources: 0 });
        }
        let e = self.entries.get_mut(name)?;
        e.count = e.count.saturating_add(1);
        e.sources |= source.bit();
        if let Some(at) = e.last_logged {
            if now_ms.saturating_sub(at) < self.interval_ms {
                return None;
            }
        }
        e.last_logged = Some(now_ms);
        Some(if source == Source::NoCap {
            format!("TrueKeys: prompt shows no key cap: {name} (state {state}) [bound in truekeys.ini, but no key cap picture]")
        } else {
            format!("TrueKeys: action read but not bound: {name} (state {state}) [{}]", source.label())
        })
    }

    /// How many distinct actions were seen.
    pub fn distinct(&self) -> usize {
        self.entries.len()
    }

    /// The exit summary, most-seen first (a header line, then one line per action).
    pub fn summary(&self) -> Vec<String> {
        let mut rows: Vec<(&String, &Entry)> = self.entries.iter().collect();
        rows.sort_by(|a, b| b.1.count.cmp(&a.1.count).then_with(|| a.0.cmp(b.0)));
        let mut out = Vec::new();
        if rows.is_empty() {
            out.push(String::from("TrueKeys: unbound summary: no action was read without a key"));
            return out;
        }
        out.push(format!("TrueKeys: unbound summary: {} action(s) read but not bound", rows.len()));
        for (name, e) in rows.iter().take(SUMMARY_LINES) {
            let mut seen = String::new();
            for s in [Source::Prompt, Source::Icon, Source::History, Source::NoCap] {
                if e.sources & s.bit() != 0 {
                    if !seen.is_empty() {
                        seen.push_str(", ");
                    }
                    seen.push_str(s.label());
                }
            }
            out.push(format!("TrueKeys: unbound: {name} x{} (first in state {}; {seen})", e.count, e.first_state));
        }
        if rows.len() > SUMMARY_LINES {
            out.push(format!("TrueKeys: unbound: {} more not listed", rows.len() - SUMMARY_LINES));
        }
        if self.dropped > 0 {
            out.push(format!("TrueKeys: unbound: {} sighting(s) of further actions not kept (table full)", self.dropped));
        }
        out
    }
}

/// The unbound-detection step, with the game and the config passed in as functions: for each id
/// in `ids`, ask `name_of` for its name, skip it when `is_bound(name)`, else note it. Returns the
/// log lines that are due.
pub fn observe(
    tracker: &mut Tracker,
    ids: &[usize],
    name_of: impl Fn(usize) -> String,
    is_bound: impl Fn(&str) -> bool,
    state: &str,
    source: Source,
    now_ms: u64,
) -> Vec<String> {
    let mut lines = Vec::new();
    for &id in ids {
        let name = name_of(id);
        if is_bound(&name) {
            continue;
        }
        if let Some(line) = tracker.note(&name, state, source, now_ms) {
            lines.push(line);
        }
    }
    lines
}

static ENABLED: AtomicBool = AtomicBool::new(false);
static TRACKER: Lock<Tracker> = Lock::new(Tracker::new(INTERVAL_MS));

/// Switches the log on or off (the layer does this once, from `VIGILANTE_TRUEKEYS_LOG_UNBOUND`).
pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Whether it is on. The only cost of the feature while it is off.
#[inline]
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Notes one sighting and logs it when due. Does nothing while off, and skips the sighting
/// rather than wait when another thread is inside.
pub fn note(name: &str, state: &str, source: Source) {
    if !enabled() {
        return;
    }
    let line = {
        let Some(mut t) = TRACKER.try_lock() else { return };
        t.note(name, state, source, crate::sys::now_ms())
    };
    if let Some(line) = line {
        crate::log::info(format_args!("{line}"));
    }
}

/// Notes a list of sightings from [`observe`] (the per-frame drain).
pub fn note_all(ids: &[usize], name_of: impl Fn(usize) -> String, is_bound: impl Fn(&str) -> bool, state: &str, source: Source) {
    if !enabled() || ids.is_empty() {
        return;
    }
    let lines = {
        let Some(mut t) = TRACKER.try_lock() else { return };
        observe(&mut t, ids, name_of, is_bound, state, source, crate::sys::now_ms())
    };
    for line in lines {
        crate::log::info(format_args!("{line}"));
    }
}

/// The summary lines for the exit log (empty while off).
pub fn summary() -> Vec<String> {
    if !enabled() {
        return Vec::new();
    }
    TRACKER.lock().summary()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_line_per_action_per_minute() {
        let mut t = Tracker::new(60_000);
        assert!(t.note("PULL_X", "foot", Source::Prompt, 1_000).is_some());
        // Every frame for the next 59 s: nothing more.
        for ms in (1_016..60_000).step_by(16) {
            assert_eq!(t.note("PULL_X", "foot", Source::Prompt, ms), None);
        }
        // Another action has its own clock.
        assert!(t.note("OTHER", "foot", Source::Prompt, 2_000).is_some());
        // A minute after the first line it is due again, once.
        assert!(t.note("PULL_X", "foot", Source::Prompt, 61_000).is_some());
        assert_eq!(t.note("PULL_X", "foot", Source::Prompt, 61_016), None);
    }

    #[test]
    fn line_format_names_the_action_and_state() {
        let mut t = Tracker::new(60_000);
        let line = t.note("CONTEXT_RT", "menu", Source::History, 0).unwrap();
        assert!(line.starts_with("TrueKeys: action read but not bound: CONTEXT_RT (state menu)"), "{line}");
    }

    #[test]
    fn a_bound_action_with_no_cap_is_worded_apart() {
        let mut t = Tracker::new(60_000);
        let line = t.note("MOVE_UD", "foot", Source::NoCap, 0).unwrap();
        assert!(line.starts_with("TrueKeys: prompt shows no key cap: MOVE_UD (state foot)"), "{line}");
        assert!(!line.contains("not bound"));
    }

    #[test]
    fn table_is_bounded_and_counts_what_it_drops() {
        let mut t = Tracker::new(60_000);
        for i in 0..MAX_ENTRIES + 5 {
            t.note(&format!("A{i}"), "foot", Source::Prompt, 0);
        }
        assert_eq!(t.distinct(), MAX_ENTRIES);
        assert!(t.summary().last().unwrap().contains("5 sighting(s)"));
        // A known name still counts.
        assert_eq!(t.note("A0", "foot", Source::Prompt, 1), None);
    }

    #[test]
    fn summary_orders_by_count_and_lists_sources() {
        let mut t = Tracker::new(60_000);
        assert!(t.summary()[0].contains("no action"));
        t.note("RARE", "foot", Source::Prompt, 0);
        for ms in 0..5 {
            t.note("OFTEN", "car", Source::History, ms);
        }
        t.note("OFTEN", "car", Source::Prompt, 9);
        let s = t.summary();
        assert!(s[0].contains("2 action(s)"));
        assert!(s[1].contains("OFTEN x6") && s[1].contains("prompt, hold/history read"), "{}", s[1]);
        assert!(s[2].contains("RARE x1"));
    }

    #[test]
    fn observe_skips_bound_actions_and_names_the_rest() {
        let name_of = |id: usize| match id {
            1 => String::from("JUMP"),
            2 => String::from("CONTEXT_RT"),
            3 => String::from("CONTEXT_B"),
            _ => format!("#{id:03x}"),
        };
        // Only JUMP has a key (fake config).
        let bound = |n: &str| n == "JUMP";
        let mut t = Tracker::new(60_000);
        let lines = observe(&mut t, &[1, 2, 3, 0x2ac], name_of, bound, "foot", Source::History, 10);
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("CONTEXT_RT") && lines[1].contains("CONTEXT_B") && lines[2].contains("#2ac"));
        assert!(!lines.iter().any(|l| l.contains("JUMP")));
        // The same ids a frame later: all inside the minute, nothing more.
        assert!(observe(&mut t, &[1, 2, 3, 0x2ac], name_of, bound, "foot", Source::History, 26).is_empty());
        // Once the player binds CONTEXT_RT it is no longer reported, even after the minute.
        let bound_now = |n: &str| n == "JUMP" || n == "CONTEXT_RT";
        let later = observe(&mut t, &[2, 3], name_of, bound_now, "foot", Source::History, 70_000);
        assert_eq!(later.len(), 1);
        assert!(later[0].contains("CONTEXT_B"));
    }

    #[test]
    fn off_by_default_and_silent() {
        assert!(!enabled());
        note("X", "foot", Source::Prompt);
        assert!(summary().is_empty());
    }
}
