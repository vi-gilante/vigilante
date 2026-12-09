//! The mods built into the program, as the MODS tab lists them. A mod is on or off for a profile
//! by an environment variable in that profile's `[env]`, and so are its settings: they follow
//! derived profiles like every other value. Adding a mod is adding an entry to [`MODS`] (and, in
//! the layer, the code that reads its variables).
//!
//! Not the `mods\` folder of DLL and ASI files, which the program loads as they are.

use std::collections::BTreeMap;

/// What a setting of a mod can be.
pub enum Kind {
    /// On or off. `default` is what an unset variable means.
    Switch { default: bool },
    /// One of these values, or unset (shown as the first words).
    Choice { unset: &'static str, values: &'static [&'static str] },
    /// The same, with a name to show for each value: (value, name).
    Named { unset: &'static str, values: &'static [(&'static str, &'static str)] },
}

impl Kind {
    /// What a choice setting offers: the words for "not set", then (value, words) for each value.
    pub fn options(&self) -> Option<(&'static str, Vec<(&'static str, &'static str)>)> {
        match *self {
            Kind::Switch { .. } => None,
            Kind::Choice { unset, values } => Some((unset, values.iter().map(|v| (*v, *v)).collect())),
            Kind::Named { unset, values } => Some((unset, values.to_vec())),
        }
    }
}

pub struct ModSetting {
    pub env: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    pub kind: Kind,
}

pub struct Mod {
    pub name: &'static str,
    /// The variable that switches it: `1` on, unset off.
    pub env: &'static str,
    pub about: &'static str,
    pub author: &'static str,
    pub licence: &'static str,
    pub link: &'static str,
    pub settings: &'static [ModSetting],
    /// A settings file of its own, beside the program: (name, what a missing one starts as).
    pub file: Option<(&'static str, &'static str)>,
    /// What changes elsewhere while it is on.
    pub takes_over: &'static str,
}

/// The keyboard layouts of TrueKeys (`crates/truekeys/data/layouts`): value, name.
const LAYOUTS: Kind = Kind::Named {
    unset: "English (QWERTY)",
    values: &[
        ("fr", "French (AZERTY)"),
        ("be", "Belgian (AZERTY)"),
        ("de", "German (QWERTZ)"),
        ("ch", "Swiss (QWERTZ)"),
        ("es", "Spanish"),
        ("it", "Italian"),
        ("pt", "Portuguese"),
        ("uk", "British (UK)"),
        ("nordic", "Nordic (SV FI DA NO)"),
        ("usi", "US International"),
        ("auto", "Detect from Windows"),
    ],
};

const SENSITIVITY: Kind = Kind::Choice {
    unset: "As truekeys.ini",
    values: &["0.25", "0.5", "0.7", "1", "1.25", "1.5", "2", "3", "4"],
};

pub const MODS: &[Mod] = &[Mod {
    name: "TrueKeys",
    env: "VIGILANTE_TRUEKEYS",
    about: "Native keyboard and mouse: every key drives the game's own control actions on foot, in each kind of vehicle and in menus, instead of pretending to be a controller. The mouse turns the camera, works menus and the world map, and prompts show key caps.",
    author: "the truekeys contributors (FiveNine and others)",
    licence: "MIT",
    link: "https://github.com/FiveNine/truekeys",
    settings: &[
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_SENS",
            label: "Mouse sensitivity",
            about: "How far the camera turns on foot.",
            kind: SENSITIVITY,
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_AIM_SENS",
            label: "Aim sensitivity",
            about: "The same while aiming (truekeys.ini starts at 0.7).",
            kind: SENSITIVITY,
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_VEHICLE_SENS",
            label: "Vehicle sensitivity",
            about: "The same in a vehicle.",
            kind: SENSITIVITY,
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_INVERT_Y",
            label: "Invert mouse Y",
            about: "Moving the mouse up looks down.",
            kind: Kind::Switch { default: false },
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_MENUS",
            label: "Mouse in menus",
            about: "A pointer in menus; the item under it gets the focus.",
            kind: Kind::Switch { default: true },
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_LAYOUT",
            label: "Keyboard layout",
            about: "AZERTY: ZQSD walk, the keys of WASD. Key caps show what your keys print. Detect reads Windows at start.",
            kind: LAYOUTS,
        },
        ModSetting {
            env: "VIGILANTE_TRUEKEYS_KEYCAPS",
            label: "Key-cap prompts",
            about: "Button prompts show the key to press. Off leaves them to the game or your prompt style.",
            kind: Kind::Switch { default: true },
        },
    ],
    file: Some(("truekeys.ini", include_str!("../../../../crates/truekeys/config/truekeys.ini"))),
    takes_over: "While on, it replaces VIgilante's own mouse and keyboard (mouse look, map and menu mouse, keyboard driving, controls.ini and bindings.ini). A real controller keeps working. Shift+F10 switches it off and on in the game.",
}, Mod {
    name: "Kerosene",
    env: "VIGILANTE_KEROSENE",
    about: "A story-mode menu in the game: player, weapons, vehicle and ped spawner, wardrobe, animations, bodyguards, freecam, noclip, teleports, world, time and weather. Drawn in the look of the performance panel. For game build 1.0.2.1, offline only. Many options change your save or can crash the game: keep a backup of your saves.",
    author: "ACDevkit and contributors; ViceHook: Ethan Aldrich; KLVS and Z-ROX",
    licence: "MIT",
    link: "https://github.com/ACDevkit/Kerosene",
    settings: &[],
    file: None,
    takes_over: "F9 opens its menu (pad: RB + d-pad left), F11 noclip, F12 ghost camera. While its menu is open the keyboard, the d-pad, A and B do not reach the game. Left out of the original: addons, the Visuals page, the speedometer and on-screen markers.",
}];

/// Whether the profile with this `[env]` has the mod on.
pub fn is_on(env: &BTreeMap<String, String>, m: &Mod) -> bool {
    env.get(m.env).is_some_and(|v| v.trim() == "1")
}

pub fn set_on(env: &mut BTreeMap<String, String>, m: &Mod, on: bool) {
    if on {
        env.insert(m.env.to_owned(), "1".to_owned());
    } else {
        env.remove(m.env);
    }
}

/// A switch setting as the profile has it.
pub fn switched(env: &BTreeMap<String, String>, s: &ModSetting) -> bool {
    let Kind::Switch { default } = s.kind else { return false };
    match env.get(s.env).map(|v| v.trim()) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

/// Sets a switch setting; its default is kept as "not set".
pub fn set_switch(env: &mut BTreeMap<String, String>, s: &ModSetting, on: bool) {
    let Kind::Switch { default } = s.kind else { return };
    if on == default {
        env.remove(s.env);
    } else {
        env.insert(s.env.to_owned(), if on { "1" } else { "0" }.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::launcher::envvars::ENV;

    #[test]
    fn a_mod_is_off_until_switched_on_and_defaults_are_not_written() {
        let m = &MODS[0];
        let mut env = BTreeMap::new();
        assert!(!is_on(&env, m));
        set_on(&mut env, m, true);
        assert!(is_on(&env, m));
        set_on(&mut env, m, false);
        assert!(env.is_empty());
        for s in m.settings {
            if let Kind::Switch { default } = s.kind {
                set_switch(&mut env, s, !default);
                assert_eq!(switched(&env, s), !default);
                set_switch(&mut env, s, default);
                assert!(env.is_empty() && switched(&env, s) == default);
            }
        }
    }

    #[test]
    fn the_layout_choice_offers_every_layout_the_program_has() {
        let s = MODS[0].settings.iter().find(|s| s.env == "VIGILANTE_TRUEKEYS_LAYOUT").unwrap();
        let (unset, values) = s.kind.options().unwrap();
        // English is "not set": the profile is the same as before the choice existed.
        assert_eq!(unset, "English (QWERTY)");
        let mut offered: Vec<&str> = values.iter().map(|v| v.0).collect();
        assert_eq!(offered.pop(), Some("auto"));
        let mut known: Vec<&str> = truekeys::layouts::LAYOUTS.iter().map(|l| l.id).filter(|id| *id != "en").collect();
        offered.sort_unstable();
        known.sort_unstable();
        assert_eq!(offered, known);
    }

    #[test]
    fn every_variable_of_a_mod_is_on_the_advanced_page() {
        for m in MODS {
            let own = std::iter::once(m.env).chain(m.settings.iter().map(|s| s.env));
            for name in own {
                assert!(name.starts_with("VIGILANTE_"), "{name}");
                assert!(ENV.iter().any(|e| e.name == name), "{name} is not in envvars.rs");
            }
        }
    }
}
