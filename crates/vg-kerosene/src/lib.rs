//! Kerosene (MIT, ACDevkit and the Kerosene contributors), the story-mode menu, built into the
//! program. Off unless `VIGILANTE_KEROSENE=1`: then, before the title runs, its tick is put on
//! one of the game's natives and its menu is shown in a panel drawn as the performance panel
//! is. Its own code is in `vendor/`, ViceHook's part and our shim in `vendor/vicehook` and
//! `shim/`.
//!
//! Left out of the original: addons (other people's DLLs), the developer's command file, the
//! self test, the second-copy check, and what draws over the picture itself (the Visuals page,
//! the speedometer, markers).

pub mod panel;

/// The variable that switches it on: `1`.
pub const VARIABLE: &str = "VIGILANTE_KEROSENE";

/// Whether it is asked for.
pub fn wanted() -> bool {
    std::env::var(VARIABLE).is_ok_and(|v| v.trim() == "1")
}

/// The lists it reads, put in its folder when missing (a file there is the player's to change).
#[cfg(any(windows, test))]
const DATA: [(&str, &str); 13] = [
    ("locations.txt", include_str!("../vendor/kerosene/data/locations.txt")),
    ("peds.txt", include_str!("../vendor/kerosene/data/peds.txt")),
    ("scenarios.txt", include_str!("../vendor/kerosene/data/scenarios.txt")),
    ("vehicles.txt", include_str!("../vendor/kerosene/data/vehicles.txt")),
    ("weapons.txt", include_str!("../vendor/kerosene/data/weapons.txt")),
    ("locales/de-DE.ini", include_str!("../vendor/kerosene/data/locales/de-DE.ini")),
    ("locales/en-US.ini", include_str!("../vendor/kerosene/data/locales/en-US.ini")),
    ("locales/es-MX.ini", include_str!("../vendor/kerosene/data/locales/es-MX.ini")),
    ("locales/fr-FR.ini", include_str!("../vendor/kerosene/data/locales/fr-FR.ini")),
    ("locales/pt-BR.ini", include_str!("../vendor/kerosene/data/locales/pt-BR.ini")),
    ("locales/ru-RU.ini", include_str!("../vendor/kerosene/data/locales/ru-RU.ini")),
    ("locales/tr-TR.ini", include_str!("../vendor/kerosene/data/locales/tr-TR.ini")),
    ("locales/zh-CN.ini", include_str!("../vendor/kerosene/data/locales/zh-CN.ini")),
];

#[cfg(any(windows, test))]
fn write_data(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, text) in DATA {
        let file = dir.join(name);
        if !file.exists() {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(file, text)?;
        }
    }
    Ok(())
}

pub mod online;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{hook, install, register_online};

/// Nothing: only the Windows build has it.
///
/// # Safety
/// No requirement.
#[cfg(not(windows))]
pub unsafe fn hook(_base: usize) -> bool {
    false
}

/// Nothing: only the Windows build has it.
///
/// # Safety
/// No requirement.
#[cfg(not(windows))]
pub unsafe fn register_online() {}

#[cfg(not(windows))]
/// Nothing: only the Windows build has it.
///
/// # Safety
/// No requirement.
pub unsafe fn install(_base: usize, _dir: &std::path::Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn missing_lists_are_written_and_the_players_are_kept() {
        let dir = std::env::temp_dir().join(format!("vig-kerosene-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::write_data(&dir).unwrap();
        for (name, text) in super::DATA {
            assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), text, "{name}");
        }
        std::fs::write(dir.join("peds.txt"), "mine").unwrap();
        super::write_data(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("peds.txt")).unwrap(), "mine");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
