//! What the settings page shows: the options sorted into groups, and how
//! each one reads and writes a [`Profile`]. No window code, so it is
//! tested.

use larp_game::settings::{Page, SETTINGS};

use super::profile::{Profile, STARTS, Store, start};

/// One row of the settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// `SETTINGS[i]`.
    Setting(usize),
    /// `STARTS[i]`.
    Start(usize),
    /// The `controls.ini` lines that are not a known option (key bindings).
    Bindings,
}

pub struct Group {
    pub name: &'static str,
    pub items: Vec<Item>,
}

const DISPLAY: &[&str] = &["console", "display_mode", "stretch", "resolution", "hud_placement", "hud_scale", "frame_rate", "sync_interval", "gamma", "exposure", "scaling_mode", "language", "first_person"];
const UPSCALING: &[&str] = &[
    "upscaler",
    "upscaler_mode",
    "upscaler_sharpening",
    "frame_generation",
    "frame_generator",
    "mfg_unlocker",
    "reflex",
    "taa",
    "motion_blur",
    "motion_blur_limit",
    "motion_blur_scale",
    "depth_of_field",
];
const ENGINE: &[&str] = &["stream_budget", "card_budget", "texture_detail", "nvapi_cvv", "advisor", "perf_overlay", "prewarm", "ray_tracing", "even_pace", "live_frame_log"];
const GAME: &[&str] = &["prompts", "ds_triggers", "vehicle_auto_center", "sensitivity", "aim_sensitivity", "invert_y", "wheel_invert"];

/// The groups in the order of the sidebar. Every option is in exactly one;
/// the untested settings are the last group.
pub fn groups() -> Vec<Group> {
    let find = |key: &str| -> Option<Item> {
        SETTINGS.iter().position(|s| s.key == key).map(Item::Setting).or_else(|| STARTS.iter().position(|s| s.key == key).map(Item::Start))
    };
    let make = |name, keys: &[&str]| Group { name, items: keys.iter().filter_map(|k| find(k)).collect() };
    let mut game = make("Game & Cache", GAME);
    game.items.push(Item::Bindings);
    let advanced = Group { name: "Advanced Quality", items: SETTINGS.iter().enumerate().filter(|(_, s)| s.page == Page::Untested).map(|(i, _)| Item::Setting(i)).collect() };
    vec![make("Display & Output", DISPLAY), make("Upscaling & Quality", UPSCALING), make("Engine & Memory", ENGINE), game, advanced]
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Setting(i) => SETTINGS[i].label,
            Item::Start(i) => STARTS[i].label,
            Item::Bindings => "Key bindings",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Item::Setting(i) => SETTINGS[i].about,
            Item::Start(i) => STARTS[i].about,
            Item::Bindings => "Extra lines of controls.ini (key = value), one per line. Keys set here are for the older mouse and keyboard (VIGILANTE_KBM_EXPERIMENTAL=0); the default one reads bindings.ini, changed in the game with F1 > Keys.",
        }
    }

    /// The choices as shown. A `settings.ini` option starts with its default.
    pub fn options(self) -> Vec<String> {
        match self {
            Item::Setting(i) => std::iter::once("default".to_owned()).chain(SETTINGS[i].choices.iter().map(|c| larp_game::settings::choice_label(SETTINGS[i].target, c.text))).collect(),
            Item::Start(i) => STARTS[i].values.iter().map(|v| v.1.to_owned()).collect(),
            Item::Bindings => Vec::new(),
        }
    }

    /// For an off/on start option: the index of "off" and of "on".
    pub fn switch(self) -> Option<(usize, usize)> {
        let Item::Start(i) = self else { return None };
        let v = STARTS[i].values;
        let at = |t: &str| v.iter().position(|x| x.1 == t);
        (v.len() == 2).then(|| at("off").zip(at("on"))).flatten()
    }

    /// The index of the profile's choice among [`options`](Self::options).
    pub fn current(self, p: &Profile) -> usize {
        match self {
            Item::Setting(i) => {
                let def = &SETTINGS[i];
                p.settings.get(def.key).and_then(|v| def.choices.iter().position(|c| c.text.eq_ignore_ascii_case(v))).map_or(0, |n| n + 1)
            }
            Item::Start(i) => {
                let s = &STARTS[i];
                let v = p.start_value(s);
                s.values.iter().position(|x| x.0 == v).unwrap_or(0)
            }
            Item::Bindings => 0,
        }
    }

    /// The text of the choice now.
    pub fn shown(self, p: &Profile) -> String {
        match self {
            Item::Bindings => match bindings(p).lines().count() {
                0 => "none".to_owned(),
                1 => "1 line".to_owned(),
                n => format!("{n} lines"),
            },
            _ => self.options().get(self.current(p)).cloned().unwrap_or_default(),
        }
    }

    /// Whether the profile's value of this option is not `base`'s.
    pub fn differs(self, p: &Profile, base: &Profile) -> bool {
        match self {
            Item::Setting(i) => p.settings.get(SETTINGS[i].key) != base.settings.get(SETTINGS[i].key),
            Item::Start(i) => {
                let s = &STARTS[i];
                let of = |q: &Profile| match s.store {
                    Store::Menu => q.menu.get(s.key).cloned(),
                    Store::Controls => q.controls.get(s.key).cloned(),
                };
                of(p) != of(base)
            }
            Item::Bindings => bindings(p) != bindings(base),
        }
    }

    /// Puts this option back to what `base` has.
    pub fn reset_to(self, p: &mut Profile, base: &Profile) {
        fn copy(to: &mut std::collections::BTreeMap<String, String>, from: &std::collections::BTreeMap<String, String>, key: &str) {
            match from.get(key) {
                Some(v) => to.insert(key.to_owned(), v.clone()),
                None => to.remove(key),
            };
        }
        match self {
            Item::Setting(i) => copy(&mut p.settings, &base.settings, SETTINGS[i].key),
            Item::Start(i) => {
                let s = &STARTS[i];
                match s.store {
                    Store::Menu => copy(&mut p.menu, &base.menu, s.key),
                    Store::Controls => copy(&mut p.controls, &base.controls, s.key),
                }
            }
            Item::Bindings => {
                p.controls.retain(|k, _| start(k).is_some());
                for (k, v) in &base.controls {
                    if start(k).is_none() {
                        p.controls.insert(k.clone(), v.clone());
                    }
                }
            }
        }
    }

    /// Sets choice `idx` in the profile.
    pub fn choose(self, p: &mut Profile, idx: usize) {
        match self {
            Item::Setting(i) => {
                let def = &SETTINGS[i];
                p.set_setting(def.key, idx.checked_sub(1).and_then(|c| def.choices.get(c)).map(|c| c.text));
            }
            Item::Start(i) => {
                if let Some(v) = STARTS[i].values.get(idx) {
                    p.set_start(&STARTS[i], v.0);
                }
            }
            Item::Bindings => {}
        }
    }
}

/// The profile's key bindings as the lines of an edit box.
pub fn bindings(p: &Profile) -> String {
    p.controls.iter().filter(|(k, _)| start(k).is_none()).map(|(k, v)| format!("{k} = {v}\r\n")).collect()
}

/// Replaces the profile's key bindings with the `key = value` lines of `text`.
pub fn set_bindings(p: &mut Profile, text: &str) {
    p.controls.retain(|k, _| start(k).is_some());
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with([';', '#']) {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if !k.is_empty() && !v.is_empty() && start(k).is_none() {
                p.controls.insert(k.to_owned(), v.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_is_in_exactly_one_group() {
        let gs = groups();
        let all: Vec<Item> = gs.iter().flat_map(|g| g.items.iter().copied()).collect();
        for i in 0..SETTINGS.len() {
            assert_eq!(all.iter().filter(|x| **x == Item::Setting(i)).count(), 1, "setting {}", SETTINGS[i].key);
        }
        for i in 0..STARTS.len() {
            assert_eq!(all.iter().filter(|x| **x == Item::Start(i)).count(), 1, "start {}", STARTS[i].key);
        }
        assert_eq!(all.iter().filter(|x| **x == Item::Bindings).count(), 1);
        assert_eq!(all.len(), SETTINGS.len() + STARTS.len() + 1);
    }

    #[test]
    fn choosing_reads_back_and_default_clears() {
        let mut p = Profile::new("p");
        let ix = SETTINGS.iter().position(|s| s.key == "upscaler").unwrap();
        let up = Item::Setting(ix);
        up.choose(&mut p, 2);
        assert_eq!(up.current(&p), 2);
        assert_eq!(up.shown(&p), SETTINGS[ix].choices[1].text);
        up.choose(&mut p, 0);
        assert!(p.settings.is_empty());
        assert_eq!(up.shown(&p), "default");
        let console = Item::Start(STARTS.iter().position(|s| s.key == "console").unwrap());
        console.choose(&mut p, 2);
        assert_eq!(console.shown(&p), "Series S");
    }

    #[test]
    fn off_on_switches_are_found_whatever_their_order() {
        let adv = Item::Start(STARTS.iter().position(|s| s.key == "advisor").unwrap());
        assert_eq!(adv.switch(), Some((1, 0)));
        let ov = Item::Start(STARTS.iter().position(|s| s.key == "perf_overlay").unwrap());
        assert_eq!(ov.switch(), Some((0, 1)));
        let console = Item::Start(STARTS.iter().position(|s| s.key == "console").unwrap());
        assert_eq!(console.switch(), None);
    }

    #[test]
    fn bindings_round_trip_and_leave_known_controls() {
        let mut p = Profile::new("p");
        p.controls.insert("sensitivity".into(), "2".into());
        set_bindings(&mut p, "jump = space\r\n; no\r\nfire = mouse1\r\nsensitivity = 9\r\nbad\r\n");
        assert_eq!(bindings(&p), "fire = mouse1\r\njump = space\r\n");
        assert_eq!(p.controls.get("sensitivity").map(String::as_str), Some("2"));
        assert_eq!(Item::Bindings.shown(&p), "2 lines");
    }
}
