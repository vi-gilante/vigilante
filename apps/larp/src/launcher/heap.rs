//! The NVIDIA shader heap: what the driver setting says, when the launcher
//! warns about it, which size it offers, the arguments of the elevated run
//! and what to say afterwards. Pure, so it is tested without a window.

use larp_gpu::adapters::{Adapter, NVIDIA};

/// The driver's own heap size when nothing is set, MiB.
pub const DRIVER_DEFAULT_MB: u32 = 512;
/// The sizes offered, MiB: the ones `nv-profile --mb` takes.
pub const CHOICES: [u32; 2] = [1024, 2048];
/// A card with no more memory than this (MiB) is an "8 GB card": a little
/// over 8192, as drivers do not all report the same.
const SMALL_CARD_MIB: u64 = 8 * 1024 + 512;
/// NVAPI's "invalid user privilege", as the elevated run's exit code.
const NVAPI_NO_PRIVILEGE: i32 = -137;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heap {
    /// Not read yet (or being read).
    Unknown,
    /// No NVIDIA adapter.
    NotNvidia,
    /// The driver did not answer the question.
    Unreadable,
    /// NVIDIA, heap at the driver's 512 MiB.
    Default,
    /// NVIDIA, heap set to this many MiB.
    Set(u32),
}

impl Heap {
    /// From `nvprofile::query_heap_mb`: `None` no answer from the driver,
    /// `Some(None)` nothing set, `Some(Some(mb))` set.
    pub fn from_query(q: Option<Option<u32>>) -> Heap {
        match q {
            None => Heap::Unreadable,
            Some(None) => Heap::Default,
            Some(Some(mb)) if mb <= DRIVER_DEFAULT_MB => Heap::Default,
            Some(Some(mb)) => Heap::Set(mb),
        }
    }

    pub fn text(self) -> String {
        match self {
            Heap::Unknown => "reading...".to_owned(),
            Heap::NotNvidia => "not NVIDIA".to_owned(),
            Heap::Unreadable => "not readable".to_owned(),
            Heap::Default => format!("{DRIVER_DEFAULT_MB} MiB (default)"),
            Heap::Set(mb) => format!("{mb} MiB"),
        }
    }

    /// True when the card is NVIDIA and the heap is still the small default.
    pub fn warn(self) -> bool {
        self == Heap::Default
    }

    /// Whether the setting can be changed from here.
    pub fn is_nvidia(self) -> bool {
        !matches!(self, Heap::NotNvidia | Heap::Unreadable)
    }
}

/// The PLAY page's warning: the heap is at the default, and the game is not
/// run is not on a card of another make (`card` the one it will use, when known).
pub fn show_warning(heap: Heap, card: Option<&Adapter>) -> bool {
    heap.warn() && card.is_none_or(|c| c.vendor == NVIDIA)
}

/// Whether an adapter name is an NVIDIA one.
pub fn looks_nvidia(gpu: &str) -> bool {
    let g = gpu.to_ascii_lowercase();
    !g.contains("radeon") && ["nvidia", "geforce", "rtx", "gtx", "quadro"].iter().any(|k| g.contains(k))
}

/// The memory (MiB) of the NVIDIA card the game would use: that one, else
/// the largest NVIDIA card. `None` when it is not known.
pub fn card_mib(adapters: &[Adapter], card: Option<&Adapter>) -> Option<u64> {
    match card.filter(|c| c.vendor == NVIDIA) {
        Some(c) => c.memory_mib,
        None => adapters.iter().filter(|a| a.vendor == NVIDIA).filter_map(|a| a.memory_mib).max(),
    }
}

/// 1024 MiB for a card of 8 GB or less, else 2048 (also when not known).
pub fn recommended(card_mib: Option<u64>) -> u32 {
    match card_mib {
        Some(m) if m <= SMALL_CARD_MIB => 1024,
        _ => 2048,
    }
}

pub fn choice_of(mb: u32) -> usize {
    CHOICES.iter().position(|&c| c == mb).unwrap_or(CHOICES.len() - 1)
}

/// The arguments of the elevated run, one string for ShellExecute: the
/// title's executable name is quoted. `--status-exit` makes the run end with
/// the driver's error number, as its console is not seen.
pub fn args(mb: u32, exe: Option<&str>) -> String {
    let mut s = format!("nv-profile --mb {mb} --status-exit");
    if let Some(e) = exe.map(str::trim).filter(|e| !e.is_empty()) {
        let e = e.replace('"', "");
        s.push_str(&format!(" --exe \"{e}\""));
    }
    s
}

/// What became of the elevated run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// The user said no to Windows' administrator prompt.
    Declined,
    /// Windows could not start it (its error number).
    NotStarted(u32),
    /// It ran and ended with this code.
    Ended(i32),
    /// It had not ended after a good while.
    StillRunning,
}

/// What to say, and whether it is good news: `after` is the heap as read
/// again once the run was over.
pub fn result(outcome: Outcome, wanted: u32, after: Heap) -> (String, bool) {
    if let Heap::Set(now) = after
        && now == wanted
        && !matches!(outcome, Outcome::Declined | Outcome::NotStarted(_))
    {
        return (format!("Shader heap is now {now} MiB. It applies the next time the game starts."), true);
    }
    let text = match outcome {
        Outcome::Declined => "Nothing was changed: the Windows administrator prompt was declined.".to_owned(),
        Outcome::NotStarted(e) => format!("Nothing was changed: Windows could not start the administrator step (error {e})."),
        Outcome::Ended(NVAPI_NO_PRIVILEGE) => "Not set: the NVIDIA driver refused to save it (no administrator rights).".to_owned(),
        Outcome::Ended(0) if after == Heap::Unreadable => "The step finished, but the heap could not be read back.".to_owned(),
        Outcome::Ended(0) => format!("The step finished, but the driver still reports {}.", after.text()),
        Outcome::Ended(code) => format!("Not set: the NVIDIA driver step failed (code {code})."),
        Outcome::StillRunning => "The administrator step has not finished. Restart the launcher to read the heap again.".to_owned(),
    };
    (text, false)
}

/// The button's words.
pub fn button(mb: u32) -> String {
    format!("Set to {mb} MB (needs admin)")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_query_becomes_a_value() {
        assert_eq!(Heap::from_query(None), Heap::Unreadable);
        assert_eq!(Heap::from_query(Some(None)), Heap::Default);
        assert_eq!(Heap::from_query(Some(Some(512))), Heap::Default);
        assert_eq!(Heap::from_query(Some(Some(2048))), Heap::Set(2048));
    }

    fn card(name: &str, vendor: u32, mib: u64) -> Adapter {
        Adapter { memory_mib: Some(mib), ..Adapter::new(name, vendor, larp_gpu::adapters::Kind::Hardware) }
    }

    #[test]
    fn warns_only_at_the_default_on_nvidia() {
        assert!(show_warning(Heap::Default, None));
        assert!(show_warning(Heap::Default, Some(&card("NVIDIA GeForce RTX 4070", NVIDIA, 12010))));
        assert!(!show_warning(Heap::Default, Some(&card("AMD Radeon RX 7800 XT", 0x1002, 16368))));
        assert!(!show_warning(Heap::Default, Some(&card("Intel(R) Arc(TM) A770", 0x8086, 16256))));
        for h in [Heap::Unknown, Heap::NotNvidia, Heap::Unreadable, Heap::Set(1024), Heap::Set(2048)] {
            assert!(!show_warning(h, None), "{h:?}");
        }
        assert!(!Heap::NotNvidia.is_nvidia() && !Heap::Unreadable.is_nvidia() && Heap::Default.is_nvidia());
        assert_eq!(Heap::Default.text(), "512 MiB (default)");
    }

    #[test]
    fn eight_gigabyte_cards_get_1024() {
        assert_eq!(recommended(Some(6144)), 1024);
        assert_eq!(recommended(Some(8188)), 1024);
        assert_eq!(recommended(Some(8192)), 1024);
        assert_eq!(recommended(Some(10240)), 2048);
        assert_eq!(recommended(Some(12282)), 2048);
        assert_eq!(recommended(None), 2048);
        assert_eq!(CHOICES[choice_of(1024)], 1024);
        assert_eq!(CHOICES[choice_of(2048)], 2048);
    }

    #[test]
    fn the_card_asked_about_is_the_nvidia_one() {
        let a = [card("AMD Radeon(TM) Graphics", 0x1002, 512), card("NVIDIA GeForce RTX 4060", NVIDIA, 8188), card("NVIDIA GeForce RTX 4090", NVIDIA, 24564)];
        assert_eq!(card_mib(&a, None), Some(24564));
        assert_eq!(card_mib(&a, Some(&a[1])), Some(8188));
        assert_eq!(card_mib(&a, Some(&a[0])), Some(24564));
        assert_eq!(card_mib(&a[..1], None), None);
        assert!(looks_nvidia("NVIDIA GeForce RTX 4070"));
        assert!(!looks_nvidia("AMD Radeon RX 7800"));
    }

    #[test]
    fn the_arguments_are_quoted() {
        assert_eq!(args(2048, None), "nv-profile --mb 2048 --status-exit");
        assert_eq!(args(1024, Some("game_scarlett_master.exe")), "nv-profile --mb 1024 --status-exit --exe \"game_scarlett_master.exe\"");
        assert_eq!(args(1024, Some("a\"b.exe")), "nv-profile --mb 1024 --status-exit --exe \"ab.exe\"");
        assert_eq!(args(2048, Some("  ")), "nv-profile --mb 2048 --status-exit");
    }

    #[test]
    fn the_result_says_what_really_happened() {
        let ok = result(Outcome::Ended(0), 2048, Heap::Set(2048));
        assert!(ok.1 && ok.0.contains("2048 MiB"));
        // Read back says set although the exit code is odd: the driver has the last word.
        assert!(result(Outcome::Ended(1), 1024, Heap::Set(1024)).1);
        let no = result(Outcome::Declined, 2048, Heap::Default);
        assert!(!no.1 && no.0.contains("declined"));
        // Already that size, but the prompt was declined: still not reported as done.
        assert!(!result(Outcome::Declined, 2048, Heap::Set(2048)).1);
        // Asked to go down and the driver still holds the larger one: not done.
        assert!(!result(Outcome::Ended(0), 1024, Heap::Set(2048)).1);
        assert!(result(Outcome::Ended(-137), 2048, Heap::Default).0.contains("refused"));
        assert!(result(Outcome::Ended(-5), 2048, Heap::Default).0.contains("-5"));
        assert!(result(Outcome::Ended(0), 2048, Heap::Default).0.contains("512 MiB"));
        assert!(!result(Outcome::Ended(0), 2048, Heap::Unreadable).1);
        assert!(!result(Outcome::NotStarted(2), 2048, Heap::Default).1);
        assert!(!result(Outcome::StillRunning, 2048, Heap::Default).1);
        assert_eq!(button(2048), "Set to 2048 MB (needs admin)");
    }
}
