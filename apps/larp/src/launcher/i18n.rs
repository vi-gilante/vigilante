//! The launcher's language. The texts in the code are English and are the keys: a language is a table
//! (`lang/<code>.tsv`: the English text, a tab, the translation) and every text the launcher draws or
//! measures goes through [`tr`]. A text with no entry shows in English, so a language can be added or
//! grown a few texts at a time, and texts built with `format!` stay English until their whole
//! sentence is in a table.
//!
//! Which language: `VIGILANTE_LAUNCHER_LANG` (`en`, `fr`, `es`, `de`, `ru`, or `auto`), else the choice
//! made in the dropdown on the PLAY page (`profiles/language.txt`), else the Windows display language
//! when it is one of these, else English.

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

/// The choices of the dropdown: the code kept in the file, the words shown (each in its own language;
/// auto is translated).
pub const CHOICES: [(&str, &str); 6] = [("auto", "Auto (Windows)"), ("en", "English"), ("fr", "Français"), ("es", "Español"), ("de", "Deutsch"), ("ru", "Русский")];

fn saved_file() -> std::path::PathBuf {
    crate::launcher::profile_dir().join("language.txt")
}

/// The code kept by the dropdown (`auto` when none).
pub fn saved() -> String {
    let text = std::fs::read_to_string(saved_file()).unwrap_or_default();
    let code = text.trim();
    if CHOICES.iter().any(|c| c.0 == code) { code.to_owned() } else { "auto".to_owned() }
}

/// Keeps the dropdown's choice and uses it now.
pub fn save(code: &str) {
    let Some(&(code, _)) = CHOICES.iter().find(|c| c.0 == code) else { return };
    let file = saved_file();
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(std::path::Path::new(".")));
    let _ = if code == "auto" { std::fs::remove_file(&file).or(Ok::<(), std::io::Error>(())) } else { std::fs::write(&file, code) };
    init();
}

/// Reads the choice at start: the environment, else what the dropdown kept, else Windows.
pub fn init() {
    // SAFETY: no arguments.
    let windows = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
    let from_env = std::env::var("VIGILANTE_LAUNCHER_LANG").ok();
    let asked = from_env.filter(|v| !v.trim().is_empty()).unwrap_or_else(saved);
    set(choose(Some(&asked), windows));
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
    fn every_dropdown_choice_is_a_language_or_auto() {
        for (code, _) in CHOICES {
            assert!(code == "auto" || Lang::from_code(code).is_some(), "{code}");
        }
        assert_eq!(CHOICES.len(), 1 + 1 + ALL.len());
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
