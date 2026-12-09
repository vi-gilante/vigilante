//! The launcher's language. The texts in the code are English and are the keys: a language is a table
//! (`lang/<code>.tsv`: the English text, a tab, the translation) and every text the launcher draws or
//! measures goes through [`tr`]. A text with no entry shows in English, so a language can be added or
//! grown a few texts at a time, and texts built with `format!` stay English until their whole
//! sentence is in a table.
//!
//! Which language: `VIGILANTE_LAUNCHER_LANG` (`en`, `fr`, `es`, `de`, `ru`, or `auto`), else the
//! Windows display language when it is one of these, else English.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Fr,
    Es,
    De,
    Ru,
}

const ALL: [(Lang, &str, &str); 4] = [
    (Lang::Fr, "fr", include_str!("lang/fr.tsv")),
    (Lang::Es, "es", include_str!("lang/es.tsv")),
    (Lang::De, "de", include_str!("lang/de.tsv")),
    (Lang::Ru, "ru", include_str!("lang/ru.tsv")),
];

impl Lang {
    /// A language by its code (`fr`, `fr-FR`, ...), `None` for one with no table.
    pub fn from_code(code: &str) -> Option<Lang> {
        let code = code.trim().to_ascii_lowercase();
        let main = code.split(['-', '_']).next().unwrap_or("");
        match main {
            "en" => Some(Lang::En),
            _ => ALL.iter().find(|(_, c, _)| *c == main).map(|(l, ..)| *l),
        }
    }

    /// From a Windows language id (its low ten bits are the main language).
    pub fn from_windows(langid: u16) -> Lang {
        match langid & 0x3FF {
            0x0C => Lang::Fr,
            0x0A => Lang::Es,
            0x07 => Lang::De,
            0x19 => Lang::Ru,
            _ => Lang::En,
        }
    }

    fn table(self) -> Option<&'static str> {
        ALL.iter().find(|(l, ..)| *l == self).map(|(.., t)| *t)
    }
}

/// The language to use: what the variable says, or Windows' (`windows` is its display language id).
pub fn choose(asked: Option<&str>, windows: u16) -> Lang {
    match asked.map(str::trim).filter(|a| !a.is_empty() && !a.eq_ignore_ascii_case("auto")) {
        Some(code) => Lang::from_code(code).unwrap_or(Lang::En),
        None => Lang::from_windows(windows),
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set(lang: Lang) {
    CURRENT.store(lang as u8, Ordering::Relaxed);
}

pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Lang::Fr,
        2 => Lang::Es,
        3 => Lang::De,
        4 => Lang::Ru,
        _ => Lang::En,
    }
}

/// Reads the choice at start (once).
pub fn init() {
    // SAFETY: no arguments.
    let windows = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    set(choose(std::env::var("VIGILANTE_LAUNCHER_LANG").ok().as_deref(), windows));
}

fn entries(lang: Lang) -> Option<&'static HashMap<&'static str, &'static str>> {
    static MAPS: [OnceLock<HashMap<&'static str, &'static str>>; 5] = [const { OnceLock::new() }; 5];
    let text = lang.table()?;
    Some(MAPS[lang as usize].get_or_init(|| text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect()))
}

/// The text in the launcher's language; the English text when there is no translation.
pub fn tr(english: &str) -> Cow<'_, str> {
    match entries(current()).and_then(|m| m.get(english)) {
        Some(t) => Cow::Borrowed(t),
        None => Cow::Borrowed(english),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_language_is_asked_for_or_windows_or_english() {
        assert_eq!(choose(Some("fr"), 0x0409), Lang::Fr);
        assert_eq!(choose(Some("RU-ru"), 0x0409), Lang::Ru);
        assert_eq!(choose(Some("en"), 0x040C), Lang::En);
        assert_eq!(choose(Some("auto"), 0x0407), Lang::De);
        assert_eq!(choose(None, 0x040A), Lang::Es);
        assert_eq!(choose(Some(""), 0x0419), Lang::Ru);
        // No table for it: English, whatever Windows says.
        assert_eq!(choose(Some("klingon"), 0x040C), Lang::En);
        assert_eq!(choose(None, 0x0411), Lang::En);
    }

    #[test]
    fn every_table_is_whole_and_keeps_its_placeholders() {
        let english = ALL[0].2.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).map(|(e, _)| e).collect::<Vec<_>>();
        for (lang, code, text) in ALL {
            let rows: Vec<(&str, &str)> = text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect();
            assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), english, "{code}: the same texts in the same order");
            let mut seen = std::collections::HashSet::new();
            for (en, t) in &rows {
                assert!(seen.insert(*en), "{code}: {en} twice");
                assert!(!t.trim().is_empty() && !t.contains('\t'), "{code}: {en}");
                assert_eq!(en.matches("{}").count(), t.matches("{}").count(), "{code}: {en}");
                assert!(entries(lang).unwrap().contains_key(en));
            }
        }
    }

    #[test]
    fn a_text_without_a_translation_stays_english() {
        set(Lang::Fr);
        assert_eq!(tr("PLAY"), "JOUER");
        assert_eq!(tr("A text nobody translated"), "A text nobody translated");
        set(Lang::En);
        assert_eq!(tr("PLAY"), "PLAY");
    }
}
