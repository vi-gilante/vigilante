//! Keyboard layouts (the MODS tab's "Keyboard layout", `VIGILANTE_TRUEKEYS_LAYOUT`).
//!
//! `truekeys.ini` names keys the way an English (US) keyboard has them: `W` is the key under the
//! left middle finger above `A S D`. The game's keyboard table is indexed by *virtual key*, and a
//! virtual key follows what the layout prints, not the place: on a French AZERTY keyboard the
//! key in the W place is `Z`, so `W` in the ini was a key at the bottom left, and the walking keys
//! were not under the fingers.
//!
//! A layout is one table in `data/layouts/<id>.tsv` (scan code, virtual key, printed character
//! for each key of the typing area, read from Windows by `tools/keyboard-layouts`) plus the list
//! of scan codes that are read by their place:
//!
//! - **input** ([`Layout::to_game`]): the key the player presses, as Windows names it for that
//!   layout, becomes the key the ini names for that place. Pressing AZERTY `Z` gives the game
//!   `W`. Keys not on the list pass as they are (mnemonic keys: `M` for the map stays the key
//!   printed `M`);
//! - **key caps** ([`Layout::shown`]): the picture for a bound key is the picture of what the
//!   key prints in that place (the cap for `W` shows `Z`).
//!
//! English has no positional keys, so it changes nothing, byte for byte. Only pictures that exist
//! (letters, digits, the ini's punctuation) can be shown; a key with no picture keeps the English
//! cap and its place is still right.

use core::sync::atomic::{AtomicU8, Ordering};

/// A layout and its table.
pub struct Layout {
    /// The value of `VIGILANTE_TRUEKEYS_LAYOUT`.
    pub id: &'static str,
    table: &'static str,
}

/// One key of the typing area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub scan: u8,
    pub vk: u8,
    /// The unshifted character, 0 for none or a dead key.
    pub ch: u32,
}

macro_rules! layout {
    ($id:literal) => {
        Layout {
            id: $id,
            table: include_str!(concat!("../data/layouts/", $id, ".tsv")),
        }
    };
}

/// Every layout, English first (the default; also the answer when nothing else fits).
pub const LAYOUTS: &[Layout] = &[
    layout!("en"),
    layout!("fr"),
    layout!("be"),
    layout!("de"),
    layout!("ch"),
    layout!("es"),
    layout!("it"),
    layout!("pt"),
    layout!("uk"),
    layout!("nordic"),
    layout!("usi"),
];

fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text.trim(), 16).ok()
}

impl Layout {
    /// The layout's name as the table says it.
    pub fn name(&self) -> &'static str {
        self.field("name")
    }

    /// The Windows layout id (KLID) the table was read from.
    pub fn klid(&self) -> &'static str {
        self.field("klid")
    }

    fn field(&self, key: &str) -> &'static str {
        self.table
            .lines()
            .filter(|l| !l.starts_with('#'))
            .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('\t')))
            .unwrap_or("")
            .trim()
    }

    /// The keys, in the table's order.
    pub fn keys(&self) -> impl Iterator<Item = Key> + '_ {
        self.table
            .lines()
            .filter(|l| {
                !l.starts_with('#') && l.as_bytes().first().is_some_and(u8::is_ascii_hexdigit)
            })
            .filter_map(|l| {
                let mut f = l.split('\t');
                let (scan, vk, ch) = (hex(f.next()?)?, hex(f.next()?)?, hex(f.next()?)?);
                Some(Key {
                    scan: scan as u8,
                    vk: vk as u8,
                    ch,
                })
            })
    }

    /// Scan codes read by their place.
    pub fn positional(&self) -> impl Iterator<Item = u8> + '_ {
        self.field("positional")
            .split_whitespace()
            .filter_map(hex)
            .map(|s| s as u8)
    }

    fn is_positional(&self, scan: u8) -> bool {
        self.positional().any(|s| s == scan)
    }

    /// The virtual key this layout has at a scan code.
    pub fn vk_at(&self, scan: u8) -> Option<u8> {
        self.keys().find(|k| k.scan == scan).map(|k| k.vk)
    }

    fn scan_of(&self, vk: u8) -> Option<u8> {
        self.keys().find(|k| k.vk == vk).map(|k| k.scan)
    }

    /// The key the game is given for a key pressed on this layout (virtual keys as Windows names
    /// them for it): the English key of that place for the positional ones, else the key itself.
    pub fn to_game(&self, vk: u8) -> u8 {
        match self.scan_of(vk) {
            Some(scan) if self.is_positional(scan) => english().vk_at(scan).unwrap_or(vk),
            _ => vk,
        }
    }

    /// The key to draw on the cap of the game's key `game`: what this layout prints in its place.
    pub fn shown(&self, game: u8) -> u8 {
        match english().scan_of(game) {
            Some(scan) if self.is_positional(scan) => self.vk_at(scan).unwrap_or(game),
            _ => game,
        }
    }

    /// The game key whose cap shows `label` (the inverse of [`shown`](Self::shown)).
    pub fn game_key_for(&self, label: u8) -> u8 {
        self.positional()
            .find(|&s| self.vk_at(s) == Some(label))
            .and_then(|s| english().vk_at(s))
            .unwrap_or(label)
    }
}

/// English (US), the table every other one is read against.
pub fn english() -> &'static Layout {
    &LAYOUTS[0]
}

/// A layout by the value of `VIGILANTE_TRUEKEYS_LAYOUT` (case does not matter). `None` for an
/// unknown value; `auto` is asked of [`detect`].
pub fn by_id(id: &str) -> Option<&'static Layout> {
    let id = id.trim();
    LAYOUTS.iter().find(|l| l.id.eq_ignore_ascii_case(id))
}

/// The layout for a Windows input language (the low word of the keyboard layout handle), for
/// "Detect from Windows". Languages with no table here, and every other English one, get English:
/// nothing changes for them.
pub fn from_language(langid: u16) -> &'static Layout {
    let (primary, sub) = (langid & 0x3FF, langid >> 10);
    let id = match primary {
        0x0C => match sub {
            0x02 => "be",
            0x03 => "en", // Canadian French keyboards are QWERTY.
            0x04 => "ch",
            _ => "fr",
        },
        0x13 if sub == 0x02 => "be",
        0x07 => {
            if sub == 0x02 {
                "ch"
            } else {
                "de"
            }
        }
        0x10 if sub == 0x02 => "ch",
        0x10 => "it",
        0x0A => "es",
        0x16 => "pt",
        0x09 if matches!(sub, 0x02 | 0x06) => "uk",
        0x1D | 0x0B | 0x06 | 0x14 => "nordic",
        _ => "en",
    };
    by_id(id).unwrap_or_else(english)
}

// The layout in use: the tables are read once into 256-entry arrays, so the per-key calls cost an
// array read.
static ACTIVE: AtomicU8 = AtomicU8::new(0);
static TO_GAME: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];
static FOR_LABEL: [AtomicU8; 256] = [const { AtomicU8::new(0) }; 256];

/// Makes `layout` the one in use.
pub fn set_active(layout: &'static Layout) {
    for vk in 0..=255u8 {
        TO_GAME[vk as usize].store(layout.to_game(vk), Ordering::Relaxed);
        FOR_LABEL[vk as usize].store(layout.game_key_for(vk), Ordering::Relaxed);
    }
    let at = LAYOUTS
        .iter()
        .position(|l| core::ptr::eq(l, layout))
        .unwrap_or(0);
    ACTIVE.store(at as u8, Ordering::Relaxed);
}

/// The layout in use (English until [`set_active`]).
pub fn active() -> &'static Layout {
    &LAYOUTS[usize::from(ACTIVE.load(Ordering::Relaxed))]
}

/// Whether a layout other than English is in use.
pub fn translating() -> bool {
    ACTIVE.load(Ordering::Relaxed) != 0
}

/// [`Layout::to_game`] for the layout in use.
pub fn to_game(vk: u8) -> u8 {
    if translating() {
        TO_GAME[usize::from(vk)].load(Ordering::Relaxed)
    } else {
        vk
    }
}

/// [`Layout::game_key_for`] for the layout in use.
pub fn game_key_for(label: u8) -> u8 {
    if translating() {
        FOR_LABEL[usize::from(label)].load(Ordering::Relaxed)
    } else {
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Config, What};

    /// Every key name the default `truekeys.ini` binds, as codes (mouse, wheel and arrows too).
    fn bound_keys() -> Vec<u16> {
        let (c, notes) = Config::parse(include_str!("../config/truekeys.ini"));
        assert!(notes.is_empty(), "{notes:?}");
        let mut keys: Vec<u16> = c
            .sections
            .iter()
            .flat_map(|s| s.binds.iter().map(|(k, _)| *k))
            .chain(c.keybind.iter().map(|(_, k)| *k))
            .collect();
        for s in &c.sections {
            for (_, targets) in &s.binds {
                keys.extend(targets.iter().filter_map(|t| {
                    if let What::Key(k) = t.what {
                        Some(k)
                    } else {
                        None
                    }
                }));
            }
        }
        keys.extend(c.aim_key);
        keys.extend(c.pressure_key);
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    #[test]
    fn the_default_ini_binds_what_the_tests_below_look_at() {
        let keys = bound_keys();
        for name in [
            "W", "A", "S", "D", "Q", "E", "R", "F", "G", "H", "N", "C", "M", "Z", "Y", "1", "9", "Comma", "Backspace", "LAlt",
            "Period", "Space", "Mouse1",
        ] {
            assert!(
                keys.contains(&crate::config::key_code(name).unwrap()),
                "{name} is not bound by the default ini"
            );
        }
    }

    #[test]
    fn english_is_today_exactly() {
        let en = english();
        assert_eq!(en.id, "en");
        assert_eq!(en.positional().count(), 0);
        for vk in 0..=255u8 {
            assert_eq!(en.to_game(vk), vk);
            assert_eq!(en.shown(vk), vk);
            assert_eq!(en.game_key_for(vk), vk);
        }
        // The table is a US keyboard: letters where they are.
        for (scan, letter) in [
            (0x10, b'Q'),
            (0x11, b'W'),
            (0x1E, b'A'),
            (0x1F, b'S'),
            (0x20, b'D'),
            (0x2C, b'Z'),
        ] {
            assert_eq!(en.vk_at(scan), Some(letter));
        }
    }

    #[test]
    fn every_layout_table_is_sound() {
        for l in LAYOUTS {
            check_table(l);
        }
    }

    fn check_table(l: &Layout) {
        let en = english();
        {
            assert!(!l.name().is_empty() && !l.klid().is_empty(), "{}", l.id);
            let keys: Vec<Key> = l.keys().collect();
            // The same scan codes as English, each once; a virtual key is on one key only.
            assert_eq!(
                keys.iter().map(|k| k.scan).collect::<Vec<_>>(),
                en.keys().map(|k| k.scan).collect::<Vec<_>>(),
                "{}",
                l.id
            );
            for (i, k) in keys.iter().enumerate() {
                assert!(
                    keys[i + 1..].iter().all(|o| o.vk != k.vk),
                    "{}: virtual key {:#x} is on two keys",
                    l.id,
                    k.vk
                );
            }
            // The letters and digits Windows puts on a key are where this layout says (a layout
            // cannot lose a letter).
            for letter in b'A'..=b'Z' {
                assert!(
                    l.scan_of(letter).is_some(),
                    "{} has no key for {}",
                    l.id,
                    letter as char
                );
            }
            for scan in l.positional() {
                // Read by place only where both layouts have a letter, or the cap has no picture.
                assert!(
                    en.vk_at(scan).is_some_and(|v| v.is_ascii_uppercase()),
                    "{} {scan:#x}",
                    l.id
                );
                assert!(
                    l.vk_at(scan).is_some_and(|v| v.is_ascii_uppercase()),
                    "{} {scan:#x}",
                    l.id
                );
            }
        }
    }

    /// For each layout: the keys the ini binds are all there to press, no key is bound twice, and
    /// what is shown is what is pressed.
    #[test]
    fn every_bound_key_has_exactly_one_key_on_every_layout() {
        for l in LAYOUTS {
            check_bindings(l);
        }
    }

    fn check_bindings(l: &Layout) {
        let bound = bound_keys();
        {
            // What the game gets from every key of the layout.
            let given: Vec<(u8, u8)> = l.keys().map(|k| (k.vk, l.to_game(k.vk))).collect();
            // No key twice: two keys never give the game the same key.
            for (i, (vk, g)) in given.iter().enumerate() {
                assert!(
                    given[i + 1..].iter().all(|(_, o)| o != g),
                    "{}: the game's {g:#x} comes from two keys ({vk:#x} and another)",
                    l.id
                );
            }
            // Every bound key of the typing area can be pressed on this layout.
            for &code in bound.iter().filter(|&&c| c <= 0xFF) {
                let code = code as u8;
                let in_area = english().scan_of(code).is_some();
                if in_area {
                    assert!(
                        given.iter().any(|(_, g)| *g == code),
                        "{}: nothing gives the game {} ({code:#x})",
                        l.id,
                        crate::config::key_name(u16::from(code))
                    );
                }
            }
            // The cap picture and the key go together both ways.
            for code in 0..=255u8 {
                assert_eq!(l.game_key_for(l.shown(code)), code, "{} {code:#x}", l.id);
            }
        }
    }

    /// One test per layout, so a failure names it: its table is sound and its keys bind once.
    macro_rules! per_layout {
        ($($name:ident => $id:literal),* $(,)?) => {$(
            #[test]
            fn $name() {
                let l = by_id($id).expect($id);
                check_table(l);
                check_bindings(l);
            }
        )*};
    }
    per_layout! {
        layout_en => "en", layout_fr => "fr", layout_be => "be", layout_de => "de", layout_ch => "ch",
        layout_es => "es", layout_it => "it", layout_pt => "pt", layout_uk => "uk", layout_nordic => "nordic",
        layout_usi => "usi",
    }

    #[test]
    fn every_layout_has_a_test_above() {
        assert_eq!(
            LAYOUTS.len(),
            11,
            "a new layout needs a line in per_layout!"
        );
    }

    #[test]
    fn azerty_keeps_the_walking_keys_under_the_fingers() {
        for id in ["fr", "be"] {
            let l = by_id(id).unwrap();
            // The keys printed Z Q S D move (the places of W A S D).
            assert_eq!(
                [b'Z', b'Q', b'S', b'D'].map(|k| l.to_game(k)),
                [b'W', b'A', b'S', b'D'],
                "{id}"
            );
            // E, R, F, C, V and the rest of the left hand are where they are.
            assert_eq!(
                [b'E', b'R', b'F', b'C', b'V', b'X'].map(|k| l.to_game(k)),
                [b'E', b'R', b'F', b'C', b'V', b'X']
            );
            // The printed A and W are on the places of Q and Z (cover, radar).
            assert_eq!([b'A', b'W'].map(|k| l.to_game(k)), [b'Q', b'Z']);
            // Mnemonic keys keep the printed letter: M is the key printed M, as the ini names it.
            assert_eq!(l.to_game(b'M'), b'M');
            // The caps show what the keys print: W (forward) shows Z, A (left) shows Q.
            assert_eq!(
                [b'W', b'A', b'S', b'D', b'Q', b'Z'].map(|g| l.shown(g)),
                [b'Z', b'Q', b'S', b'D', b'A', b'W']
            );
            assert_eq!(l.game_key_for(b'Z'), b'W');
            assert_eq!(l.game_key_for(b'M'), b'M');
            // The punctuation of the ini is on keys of this layout.
            assert_eq!(l.scan_of(0xBC).is_some() && l.scan_of(0xBE).is_some(), true);
        }
    }

    #[test]
    fn layouts_whose_letters_are_in_the_english_places_change_nothing_for_the_ini() {
        for id in ["de", "ch", "es", "it", "pt", "uk", "nordic", "usi"] {
            let l = by_id(id).unwrap();
            assert_eq!(l.positional().count(), 0, "{id}");
            for vk in 0..=255u8 {
                assert_eq!(l.to_game(vk), vk, "{id}");
                assert_eq!(l.shown(vk), vk, "{id}");
            }
        }
        // The Y and Z of a QWERTZ keyboard are the other way round, and printed as they are.
        let de = by_id("de").unwrap();
        assert_eq!((de.vk_at(0x15), de.vk_at(0x2C)), (Some(b'Z'), Some(b'Y')));
    }

    #[test]
    fn the_active_layout_is_a_cached_copy_of_the_table() {
        // Nothing is done while English is in use, even before any layout is chosen.
        set_active(english());
        assert!(!translating());
        assert_eq!((to_game(b'Z'), game_key_for(b'Z')), (b'Z', b'Z'));
        let fr = by_id("fr").unwrap();
        set_active(fr);
        assert!(translating() && core::ptr::eq(active(), fr));
        for vk in 0..=255u8 {
            assert_eq!(to_game(vk), fr.to_game(vk));
            assert_eq!(game_key_for(vk), fr.game_key_for(vk));
        }
        set_active(english());
        assert!(!translating());
        assert_eq!(to_game(b'Z'), b'Z');
    }

    #[test]
    fn ids_and_windows_languages_find_their_layout() {
        assert_eq!(by_id(" FR ").unwrap().id, "fr");
        assert!(by_id("klingon").is_none());
        let id = |lang: u16| from_language(lang).id;
        assert_eq!(id(0x040C), "fr");
        assert_eq!(id(0x080C), "be");
        assert_eq!(id(0x0C0C), "en"); // French (Canada)
        assert_eq!(id(0x100C), "ch");
        assert_eq!(id(0x0407), "de");
        assert_eq!(id(0x0807), "ch");
        assert_eq!(id(0x040A), "es");
        assert_eq!(id(0x0410), "it");
        assert_eq!(id(0x0816), "pt");
        assert_eq!(id(0x0809), "uk");
        assert_eq!(id(0x0409), "en");
        assert_eq!(id(0x041D), "nordic");
        assert_eq!(id(0x0414), "nordic");
        assert_eq!(id(0x0411), "en"); // no table: nothing changes
    }
}

#[cfg(test)]
mod upstream_0_1_9_keys {
    use super::*;
    use crate::config::key_code;

    /// The keys TrueKeys 0.1.7 - 0.1.9 added or moved (the pressure meter's Alt, Rest on
    /// Backspace, the horn on G, H for the wardrobe and the taunt, E to lock on from a vehicle) are
    /// not on a place a layout moves, so every layout gives the game exactly the key the ini names
    /// and shows the same cap. Only Z (radar) and the walking keys are positional, on AZERTY.
    #[test]
    fn the_new_keys_are_the_same_key_on_every_layout() {
        for l in LAYOUTS {
            for name in ["Backspace", "LAlt", "G", "H", "N", "E"] {
                let vk = key_code(name).unwrap() as u8;
                assert_eq!(l.to_game(vk), vk, "{} {name}", l.id);
                assert_eq!(l.shown(vk), vk, "{} {name}", l.id);
            }
        }
    }

    /// Z is where the English layout has it: on AZERTY the key printed W, and its cap shows W.
    #[test]
    fn the_radar_key_follows_its_place_on_azerty() {
        let z = key_code("Z").unwrap() as u8;
        for id in ["fr", "be"] {
            let l = by_id(id).unwrap();
            assert_eq!(l.to_game(b'W'), z, "{id}");
            assert_eq!(l.shown(z), b'W', "{id}");
        }
    }
}
