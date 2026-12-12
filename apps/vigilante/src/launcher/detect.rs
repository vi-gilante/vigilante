//! What the launcher can tell about this PC for the Basics page: which frame generator "Auto" means on
//! the card, the memory preset to suggest, and the render size of an upscaler mode. Pure (the RAM read
//! apart), so it is tested with made-up cards. Nothing here changes a profile unless [`apply`] is called,
//! and that happens only from a button.

use vg_gpu::adapters::{Adapter, Kind, NVIDIA};

use super::profile::{Profile, start};

const AMD: u32 = 0x1002;

/// What the Frame generator drop-down's "Auto" entry stands for on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auto {
    /// NVIDIA's frame generation (RTX 40 and 50).
    Dlss,
    /// AMD's (Radeon cards).
    Fsr,
    /// The layer's own, which needs no card (what RTX 20 and 30 are given).
    Mvfg,
    /// A card the rules do not name: the layer picks at the start (DLSS, else FSR, when it offers one).
    Layer,
}

impl Auto {
    /// The first entry of the drop-down.
    pub fn label(self) -> &'static str {
        match self {
            Auto::Dlss => "Auto (DLSS)",
            Auto::Fsr => "Auto (FSR)",
            Auto::Mvfg => "Auto (MVFG)",
            Auto::Layer => "Auto (the layer decides)",
        }
    }

    /// The generator's short name for the summary; `None` when the layer decides.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Auto::Dlss => Some("DLSS"),
            Auto::Fsr => Some("FSR"),
            Auto::Mvfg => Some("MVFG"),
            Auto::Layer => None,
        }
    }
}

/// The GeForce RTX series of a card name: 20, 30, 40 or 50 ("NVIDIA GeForce RTX 4070 Ti SUPER" is 40).
/// `None` for any other name (a GTX, an RTX A-series or a Quadro RTX 6000 is not a series of these).
pub fn rtx_series(name: &str) -> Option<u32> {
    let lower = name.to_ascii_lowercase();
    let after = lower.split("rtx").nth(1)?;
    let model = after.split(|c: char| !c.is_ascii_alphanumeric()).find(|t| !t.is_empty())?;
    if model.len() != 4 || !model.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let series = model.parse::<u32>().ok()? / 100;
    matches!(series, 20 | 30 | 40 | 50).then_some(series)
}

/// What "Auto" means on `card` (`None`: no card known). A virtual adapter says nothing about the real one.
pub fn auto_generator(card: Option<&Adapter>) -> Auto {
    let Some(c) = card.filter(|c| !matches!(c.kind, Kind::Virtual(_))) else { return Auto::Layer };
    let lower = c.name.to_ascii_lowercase();
    if c.vendor == NVIDIA || (c.vendor == 0 && super::heap::looks_nvidia(&c.name)) {
        return match rtx_series(&c.name) {
            Some(40 | 50) => Auto::Dlss,
            Some(_) => Auto::Mvfg,
            None => Auto::Layer,
        };
    }
    if c.vendor == AMD || lower.contains("radeon") {
        return Auto::Fsr;
    }
    Auto::Layer
}

/// A render size's label for an upscaler mode: "Quality (x0.67, 1712x960)". `output` is the profile's
/// output size, when it names one: without it the size is left out, not guessed.
pub fn mode_label(mode: &str, scale: f32, output: Option<(i32, i32)>) -> String {
    let mut name = mode.to_owned();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    match output {
        Some((w, h)) => {
            let (rw, rh) = vg_gpu::dlss::render_size_for(w, h, scale);
            format!("{name} (x{scale:.2}, {rw}x{rh})")
        }
        None => format!("{name} (x{scale:.2})"),
    }
}

/// "2560x1440" as numbers.
pub fn parse_size(text: &str) -> Option<(i32, i32)> {
    let (w, h) = text.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// The memory options a PC of this size is suggested. Both values are in the option lists of the
/// launcher (`STARTS`), so applying them is never turned back to the default at launch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Preset {
    /// "8 GB card".
    pub name: &'static str,
    /// `stream_budget`, MB; "" is the option's default.
    pub stream: &'static str,
    /// `card_budget`, MB; "" is the option's default (the system's own budget).
    pub card: &'static str,
}

/// The preset for a card with `vram_mib` of memory; `None` when the memory is not known. The limits sit
/// between the common sizes, as drivers report a little less than the nominal size: up to 6.5 GB, up to
/// 11 GB (a 10 GB card is given the 8 GB values, which keep a margin), up to 13 GB, and above.
pub fn memory_preset(vram_mib: Option<u64>) -> Option<Preset> {
    let v = vram_mib.filter(|v| *v > 0)?;
    Some(match v {
        ..=6656 => Preset { name: "6 GB card or less", stream: "2000", card: "4096" },
        ..=11264 => Preset { name: "8 GB card", stream: "2500", card: "6144" },
        ..=13312 => Preset { name: "12 GB card", stream: "3000", card: "10240" },
        _ => Preset { name: "16 GB card or more", stream: "3000", card: "" },
    })
}

/// Whether the profile has this preset's two values already.
pub fn matches(p: &Profile, preset: &Preset) -> bool {
    let has = |key: &str, want: &str| start(key).is_some_and(|s| p.start_value(s) == want);
    has("stream_budget", preset.stream) && has("card_budget", preset.card)
}

/// Sets the preset's two options, and only those, in one change of the profile.
pub fn apply(p: &mut Profile, preset: &Preset) {
    for (key, value) in [("stream_budget", preset.stream), ("card_budget", preset.card)] {
        if let Some(s) = start(key) {
            p.set_start(s, value);
        }
    }
}

/// The installed memory in MiB, as Windows reports it (a little under the nominal size).
pub fn total_ram_mib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a zeroed struct with its length set, as the call asks.
    unsafe {
        let mut m: MEMORYSTATUSEX = std::mem::zeroed();
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut m) != 0 && m.ullTotalPhys > 0).then(|| m.ullTotalPhys / (1024 * 1024))
    }
}

/// A size in MiB as "12 GB" (rounded to a whole GB from 1 GB up).
pub fn gb(mib: u64) -> String {
    format!("{} GB", (mib + 512) / 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, vendor: u32, mib: u64) -> Adapter {
        Adapter { memory_mib: Some(mib), ..Adapter::new(name, vendor, Kind::Hardware) }
    }

    #[test]
    fn the_rtx_series_is_read_from_the_name() {
        assert_eq!(rtx_series("NVIDIA GeForce RTX 2070 SUPER"), Some(20));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 3060 Ti"), Some(30));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 4070"), Some(40));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 4090 Laptop GPU"), Some(40));
        assert_eq!(rtx_series("NVIDIA GeForce RTX 5080"), Some(50));
        assert_eq!(rtx_series("NVIDIA GeForce GTX 1080"), None);
        assert_eq!(rtx_series("NVIDIA RTX A4000"), None);
        assert_eq!(rtx_series("Quadro RTX 6000"), None);
        assert_eq!(rtx_series("AMD Radeon RX 7800 XT"), None);
    }

    #[test]
    fn auto_follows_the_rules_for_each_make_of_card() {
        use Auto::*;
        let nv = |n: &str| card(n, NVIDIA, 8192);
        assert_eq!(auto_generator(Some(&nv("NVIDIA GeForce RTX 2060"))), Mvfg);
        assert_eq!(auto_generator(Some(&nv("NVIDIA GeForce RTX 3080"))), Mvfg);
        assert_eq!(auto_generator(Some(&nv("NVIDIA GeForce RTX 4070"))), Dlss);
        assert_eq!(auto_generator(Some(&nv("NVIDIA GeForce RTX 5090"))), Dlss);
        // An NVIDIA card the rules do not name, and other makes.
        assert_eq!(auto_generator(Some(&nv("NVIDIA GeForce GTX 1660"))), Layer);
        assert_eq!(auto_generator(Some(&card("AMD Radeon RX 7800 XT", AMD, 16384))), Fsr);
        assert_eq!(auto_generator(Some(&card("Intel(R) Arc(TM) A770", 0x8086, 16384))), Layer);
        assert_eq!(auto_generator(Some(&card("Intel(R) UHD Graphics", 0x8086, 128))), Layer);
        assert_eq!(auto_generator(None), Layer);
        // A virtual adapter carrying a real card's name says nothing about the real one.
        let virt = Adapter::new("NVIDIA GeForce RTX 4070", NVIDIA, Kind::Virtual("test"));
        assert_eq!(auto_generator(Some(&virt)), Layer);
        // The registry's list has no vendor id: the name decides for NVIDIA.
        let reg = Adapter::new("NVIDIA GeForce RTX 3070", 0, Kind::Unknown("read from the registry"));
        assert_eq!(auto_generator(Some(&reg)), Mvfg);
        assert_eq!(Dlss.label(), "Auto (DLSS)");
        assert_eq!(Layer.name(), None);
    }

    #[test]
    fn the_mode_labels_carry_the_real_render_size() {
        // The sizes the layer logs: quality at 2560x1440 is 1712x960, performance 1280x720.
        assert_eq!(mode_label("quality", 2.0 / 3.0, Some((2560, 1440))), "Quality (x0.67, 1712x960)");
        assert_eq!(mode_label("performance", 0.5, Some((2560, 1440))), "Performance (x0.50, 1280x720)");
        assert_eq!(mode_label("ultra performance", 1.0 / 3.0, Some((3840, 2160))), "Ultra performance (x0.33, 1280x720)");
        assert_eq!(mode_label("native", 1.0, Some((1920, 1080))), "Native (x1.00, 1920x1072)");
        assert_eq!(mode_label("balanced", 0.58, Some((1920, 1080))), "Balanced (x0.58, 1120x624)");
        // No output size in the profile: the scale alone, no invented size.
        assert_eq!(mode_label("quality", 2.0 / 3.0, None), "Quality (x0.67)");
        assert_eq!(parse_size("2560x1440"), Some((2560, 1440)));
        assert_eq!(parse_size("auto"), None);
    }

    #[test]
    fn the_preset_follows_the_memory_of_the_card() {
        assert_eq!(memory_preset(None), None);
        assert_eq!(memory_preset(Some(0)), None);
        let at = |m| memory_preset(Some(m)).unwrap();
        assert_eq!((at(4096).stream, at(4096).card), ("2000", "4096"));
        assert_eq!((at(6144).stream, at(6144).card), ("2000", "4096"));
        assert_eq!((at(8188).stream, at(8188).card), ("2500", "6144"));
        assert_eq!((at(10240).stream, at(10240).card), ("2500", "6144"));
        assert_eq!((at(12010).stream, at(12010).card), ("3000", "10240"));
        assert_eq!((at(16376).stream, at(16376).card), ("3000", ""));
        assert_eq!((at(24564).stream, at(24564).card), ("3000", ""));
        assert_eq!(gb(12010), "12 GB");
        assert_eq!(gb(8188), "8 GB");
    }

    #[test]
    fn every_preset_value_is_in_the_options_so_apply_at_launch_keeps_it() {
        for vram in [4096, 8188, 12010, 24564] {
            let preset = memory_preset(Some(vram)).unwrap();
            for (key, value) in [("stream_budget", preset.stream), ("card_budget", preset.card)] {
                assert!(start(key).unwrap().values.iter().any(|v| v.0 == value), "{key} {value}");
            }
        }
    }

    #[test]
    fn a_suggestion_changes_nothing_until_it_is_applied() {
        let mut p = Profile::new("p");
        let before = p.clone();
        let preset = memory_preset(Some(12010)).unwrap();
        // Looking at it (the page draws this every frame) leaves the profile as it was.
        assert!(!matches(&p, &preset));
        assert_eq!(p, before);
        apply(&mut p, &preset);
        assert!(matches(&p, &preset));
        assert_eq!(p.menu.get("stream_budget").map(String::as_str), Some("3000"));
        assert_eq!(p.menu.get("card_budget").map(String::as_str), Some("10240"));
        // Only the two memory budgets: nothing else was written.
        assert_eq!(p.menu.len(), 2);
        assert!(p.settings.is_empty() && p.env.is_empty() && p.controls.is_empty());
        // The 16 GB preset puts the card budget back to the system's own (no key).
        apply(&mut p, &memory_preset(Some(24564)).unwrap());
        assert_eq!(p.menu.get("card_budget"), None);
        assert_eq!(p.menu.get("stream_budget").map(String::as_str), Some("3000"));
    }
}
