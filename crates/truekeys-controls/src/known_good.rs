//! Pins what the shipped `truekeys.ini` and the look direction did in VIgilante 3.0.1 (TrueKeys
//! 0.1.10 and our pool aim, played and good), so that porting a newer TrueKeys cannot change them
//! unseen: a 3.0.2 build with the 0.4.2 defaults had the keyboard dead at the title, W not driving
//! and the mouse look the wrong way round. New upstream behaviour comes in as an option, off.
//!
//! The 3.0.1 default is kept as `config/previous/003-...ini`; the 0.4.2 defaults as `004-...ini`
//! (replaced by the shipped file when a user's copy is exactly that, as every earlier default).

use crate::config::{key_code, Config, What, PREVIOUS_DEFAULTS};

const SHIPPED: &str = include_str!("../../truekeys/config/truekeys.ini");
const V3_0_1: &str = include_str!("../../truekeys/config/previous/003-vg-3.0.1-truekeys-0.2.2.ini");

/// The lines that carry meaning: no comments, no blanks, no trailing comments.
fn lines(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim().replace('\r', ""))
        .filter(|l| !l.is_empty())
        .collect()
}

/// Options that did not exist in 3.0.1; each is off and says so.
const NEW_OPTIONS: [&str; 4] = ["frame_fallback = off", "mouse_thread = off", "vodka = off", "confine_cursor = off"];

fn names(c: &Config, state: &str, key: &str) -> Vec<(String, f32)> {
    let t = c.lookup(&c.chain(state, false), key_code(key).unwrap()).unwrap_or_else(|| panic!("{key} is bound in {state}"));
    t.iter()
        .filter_map(|t| match &t.what {
            What::Action(n, _, v) => Some((n.clone(), *v)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_shipped_file_is_the_3_0_1_file_plus_the_new_options_off() {
    let (mut shipped, old) = (lines(SHIPPED), lines(V3_0_1));
    for option in NEW_OPTIONS {
        let at = shipped.iter().position(|l| l == option).unwrap_or_else(|| panic!("the new option `{option}` is missing"));
        shipped.remove(at);
    }
    assert_eq!(shipped, old, "a binding of the shipped truekeys.ini differs from the one 3.0.1 shipped: make it an option, off");
}

#[test]
fn the_new_options_are_off_in_the_code_and_in_the_file() {
    let (c, notes) = Config::parse(SHIPPED);
    assert!(notes.is_empty(), "{notes:?}");
    assert!(!c.frame_fallback && !c.mouse_thread && !c.vodka && !c.mouse.confine_cursor);
    let d = Config::default();
    assert!(!d.frame_fallback && !d.mouse_thread && !d.vodka && !d.mouse.confine_cursor);
    // A file from 3.0.1 has none of the keys: it must mean "off", as it did.
    let (old, _) = Config::parse(V3_0_1);
    assert!(!old.frame_fallback && !old.mouse_thread && !old.vodka && !old.mouse.confine_cursor);
}

#[test]
fn walking_and_driving_keys_are_as_in_3_0_1() {
    let (c, _) = Config::parse(SHIPPED);
    // On foot W is up on the stick (y = -1), S down, A left (x = -1), D right.
    let has = |state: &str, key: &str, action: &str, value: f32| names(&c, state, key).iter().any(|(n, v)| n == action && *v == value);
    assert!(has("foot", "W", "MOVE_UD", -1.0));
    assert!(has("foot", "S", "MOVE_UD", 1.0));
    assert!(has("foot", "A", "MOVE_LR", -1.0));
    assert!(has("foot", "D", "MOVE_LR", 1.0));
    // In a car W is the throttle on the keyboard (no mouse button), S the brake.
    for state in ["car", "motorbike", "bicycle", "boat"] {
        let w = names(&c, state, "W");
        assert!(!w.is_empty(), "W does something in {state}");
    }
    let car_w = names(&c, "car", "W");
    assert!(car_w.iter().any(|(n, _)| n == "VEH_ACCELERATE"), "{car_w:?}");
    // S: brake is the game's own native key on S; the section only adds the lockpick stick.
    assert!(c.keybind.iter().any(|(a, k)| a == "VEH_BRAKE" && *k == key_code("S").unwrap()));
    assert!(car_w.iter().any(|(n, v)| n == "VEH_ACCELERATE" && *v == crate::config::LEVEL));
}

#[test]
fn the_title_and_menus_take_space_and_enter() {
    let (c, _) = Config::parse(SHIPPED);
    // [menu]: Space is the Enter key, and Enter is the game's native accept.
    let menu = c.lookup(&c.chain("menu", false), key_code("Space").unwrap()).expect("Space in the menu");
    assert_eq!(menu.iter().map(|t| t.what.clone()).collect::<Vec<_>>(), [What::Key(key_code("Enter").unwrap())]);
    let enter = key_code("Enter").unwrap();
    for action in ["FRONTEND_ACCEPT", "GAME_MENU_ACCEPT"] {
        assert!(c.keybind.iter().any(|(a, k)| a == action && *k == enter), "{action} is not on Enter");
    }
    assert!(c.keybind.iter().any(|(a, k)| a == "JUMP" && *k == key_code("Space").unwrap()), "Space jumps");
}

#[test]
fn the_mouse_look_is_not_inverted() {
    let (c, _) = Config::parse(SHIPPED);
    assert!(!c.mouse.invert_y, "invert_y is off by default");
    assert!(!Config::default().mouse.invert_y);
    // Mouse down (+dy) looks down: the pitch step is `ydir * dy` with ydir -1 unless inverted.
    assert_eq!(crate::config::y_sign(false), -1.0);
    assert_eq!(crate::config::y_sign(true), 1.0);
}

#[test]
fn an_old_config_keeps_its_meaning() {
    // Every shipped default so far is replaced when untouched; an edited one is never touched, and a key
    // it lacks falls back to the old behaviour (off), not to the new one.
    assert!(PREVIOUS_DEFAULTS.len() >= 4);
    for (i, old) in PREVIOUS_DEFAULTS.iter().enumerate() {
        assert!(crate::config::is_previous_default(old), "default {i} is recognised");
        let edited = alloc::format!("{old}\nX = JUMP   # mine\n");
        assert!(!crate::config::is_previous_default(&edited), "an edited copy of default {i} is kept");
        let (c, _) = Config::parse(old);
        assert!(!c.frame_fallback && !c.mouse_thread && !c.mouse.confine_cursor, "default {i}: new options are off when absent");
    }
    assert!(!crate::config::is_previous_default(SHIPPED), "the shipped file is current, not previous");
}
