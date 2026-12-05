//! The NVIDIA shader heap row: what the driver setting says, and the
//! arguments that set it. Pure, so it is tested without a window.

/// The driver's own heap size when nothing is set, MiB.
pub const DRIVER_DEFAULT_MB: u32 = 512;
/// The sizes the row offers, MiB. 2048 is the default choice.
pub const CHOICES: [u32; 3] = [1024, 2048, 4096];
pub const DEFAULT_CHOICE: usize = 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Heap {
    /// Not read yet (or being read).
    Unknown,
    /// No NVIDIA adapter or driver.
    NotNvidia,
    /// NVIDIA, heap at the driver's 512 MiB.
    Default,
    /// NVIDIA, heap set to this many MiB.
    Set(u32),
}

impl Heap {
    /// From `nvprofile::query_heap_mb`: `None` no NVIDIA driver, `Some(None)`
    /// nothing set, `Some(Some(mb))` set.
    pub fn from_query(q: Option<Option<u32>>) -> Heap {
        match q {
            None => Heap::NotNvidia,
            Some(None) => Heap::Default,
            Some(Some(mb)) if mb <= DRIVER_DEFAULT_MB => Heap::Default,
            Some(Some(mb)) => Heap::Set(mb),
        }
    }

    pub fn text(self) -> String {
        match self {
            Heap::Unknown => "reading...".to_owned(),
            Heap::NotNvidia => "not NVIDIA".to_owned(),
            Heap::Default => format!("{DRIVER_DEFAULT_MB} MiB (default)"),
            Heap::Set(mb) => format!("{mb} MiB"),
        }
    }

    /// True when the card is NVIDIA and the heap is still the small default.
    pub fn warn(self) -> bool {
        self == Heap::Default
    }

    pub fn is_nvidia(self) -> bool {
        !matches!(self, Heap::NotNvidia)
    }
}

/// Whether an adapter name is an NVIDIA one.
pub fn looks_nvidia(gpu: &str) -> bool {
    let g = gpu.to_ascii_lowercase();
    ["nvidia", "geforce", "rtx", "gtx", "quadro"].iter().any(|k| g.contains(k))
}

/// The arguments of the elevated run, one string for ShellExecute: the
/// title's executable name is quoted.
pub fn args(mb: u32, exe: Option<&str>) -> String {
    let mut s = format!("nv-profile --mb {mb}");
    if let Some(e) = exe.map(str::trim).filter(|e| !e.is_empty()) {
        let e = e.replace('"', "");
        s.push_str(&format!(" --exe \"{e}\""));
    }
    s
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
        assert_eq!(Heap::from_query(None), Heap::NotNvidia);
        assert_eq!(Heap::from_query(Some(None)), Heap::Default);
        assert_eq!(Heap::from_query(Some(Some(512))), Heap::Default);
        assert_eq!(Heap::from_query(Some(Some(2048))), Heap::Set(2048));
    }

    #[test]
    fn the_words_and_the_warning() {
        assert_eq!(Heap::Default.text(), "512 MiB (default)");
        assert_eq!(Heap::Set(2048).text(), "2048 MiB");
        assert_eq!(Heap::NotNvidia.text(), "not NVIDIA");
        assert!(Heap::Default.warn());
        assert!(!Heap::Set(2048).warn() && !Heap::NotNvidia.warn() && !Heap::Unknown.warn());
        assert!(!Heap::NotNvidia.is_nvidia() && Heap::Default.is_nvidia());
    }

    #[test]
    fn the_arguments_are_quoted() {
        assert_eq!(args(2048, None), "nv-profile --mb 2048");
        assert_eq!(args(1024, Some("game_scarlett_master.exe")), "nv-profile --mb 1024 --exe \"game_scarlett_master.exe\"");
        assert_eq!(args(4096, Some("a\"b.exe")), "nv-profile --mb 4096 --exe \"ab.exe\"");
        assert_eq!(args(2048, Some("  ")), "nv-profile --mb 2048");
    }

    #[test]
    fn nvidia_names_and_the_default_choice() {
        assert!(looks_nvidia("NVIDIA GeForce RTX 4070"));
        assert!(!looks_nvidia("AMD Radeon RX 7800"));
        assert_eq!(CHOICES[DEFAULT_CHOICE], 2048);
        assert_eq!(button(2048), "Set to 2048 MB (needs admin)");
    }
}
