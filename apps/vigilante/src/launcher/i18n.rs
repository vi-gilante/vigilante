//! The launcher's language. The texts in the code are English and are the keys: a language is a table
//! (`lang/<code>.tsv`: the English text, a tab, the translation) and every text the launcher draws or
//! measures goes through [`tr`]. A text with no entry shows in English, so a language can be added or
//! grown a few texts at a time, and texts built with `format!` stay English until their whole
//! sentence is in a table.
//!
//! Which language: `VIGILANTE_LAUNCHER_LANG` (`en`, `fr`, `es`, `de`, `ru`, `it`, `ko`, `ja`, `ar`, `fa`, `he`, or `auto`), else the choice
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
    It,
    Ko,
    Ja,
    Ar,
    Fa,
    He,
}

/// The languages with a table. Arabic, Persian, Hebrew, Korean, Japanese and Italian are machine translations
/// (their tables say so in their first line) that no native speaker has reviewed yet.
const ALL: [(Lang, &str, &str); 10] = [
    (Lang::Fr, "fr", include_str!("lang/fr.tsv")),
    (Lang::Es, "es", include_str!("lang/es.tsv")),
    (Lang::De, "de", include_str!("lang/de.tsv")),
    (Lang::Ru, "ru", include_str!("lang/ru.tsv")),
    (Lang::It, "it", include_str!("lang/it.tsv")),
    (Lang::Ko, "ko", include_str!("lang/ko.tsv")),
    (Lang::Ja, "ja", include_str!("lang/ja.tsv")),
    (Lang::Ar, "ar", include_str!("lang/ar.tsv")),
    (Lang::Fa, "fa", include_str!("lang/fa.tsv")),
    (Lang::He, "he", include_str!("lang/he.tsv")),
];

/// Every language, in the order of [`Lang`]'s numbers.
const ORDER: [Lang; 11] = [Lang::En, Lang::Fr, Lang::Es, Lang::De, Lang::Ru, Lang::It, Lang::Ko, Lang::Ja, Lang::Ar, Lang::Fa, Lang::He];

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
            0x10 => Lang::It,
            0x12 => Lang::Ko,
            0x11 => Lang::Ja,
            0x01 => Lang::Ar,
            0x29 => Lang::Fa,
            0x0D => Lang::He,
            _ => Lang::En,
        }
    }

    /// Whether the language is written right to left: the launcher then mirrors its layout.
    pub fn is_rtl(self) -> bool {
        matches!(self, Lang::Ar | Lang::Fa | Lang::He)
    }

    /// The face that draws the language's letters. None: the launcher's own (Segoe UI), which covers it.
    pub fn face(self) -> Option<&'static str> {
        match self {
            Lang::Ko => Some("Malgun Gothic"),
            Lang::Ja => Some("Yu Gothic UI"),
            _ => None,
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
    ORDER.get(usize::from(CURRENT.load(Ordering::Relaxed))).copied().unwrap_or(Lang::En)
}

/// Whether the launcher's language reads right to left.
pub fn rtl() -> bool {
    current().is_rtl()
}

/// The choices of the dropdown: the code kept in the file, the words shown (each in its own language;
/// auto is translated).
pub const CHOICES: [(&str, &str); 12] = [
    ("auto", "Auto (Windows)"),
    ("en", "English"),
    ("fr", "Français"),
    ("es", "Español"),
    ("de", "Deutsch"),
    ("ru", "Русский"),
    ("it", "Italiano"),
    ("ko", "한국어"),
    ("ja", "日本語"),
    ("ar", "العربية"),
    ("fa", "فارسی"),
    ("he", "עברית"),
];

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

/// One language: whole texts, and texts with `{}` in them (a name, a number) matched piece by piece.
struct Table {
    whole: HashMap<String, String>,
    /// (the English pieces between the `{}`, the translation), longest English first.
    templates: Vec<(Vec<String>, String)>,
}

/// A table line's text: a backslash and an n stand for a new line.
fn unescape(s: &str) -> String {
    s.replace("\\n", "\n")
}

fn parse(text: &str) -> Table {
    let mut whole = HashMap::new();
    let mut templates: Vec<(Vec<String>, String)> = Vec::new();
    for (en, tr) in text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')) {
        let (en, tr) = (unescape(en), unescape(tr));
        if en.contains("{}") {
            templates.push((en.split("{}").map(str::to_owned).collect(), tr));
        } else {
            whole.insert(en, tr);
        }
    }
    templates.sort_by_key(|(pieces, _)| std::cmp::Reverse(pieces.iter().map(String::len).sum::<usize>()));
    Table { whole, templates }
}

fn table(lang: Lang) -> Option<&'static Table> {
    static MAPS: [OnceLock<Table>; 11] = [const { OnceLock::new() }; 11];
    let text = lang.table()?;
    Some(MAPS[lang as usize].get_or_init(|| parse(text)))
}

/// The values a template has in `text`, if it fits.
fn captures<'a>(pieces: &[String], text: &'a str) -> Option<Vec<&'a str>> {
    let (first, last) = (pieces.first()?, pieces.last()?);
    if pieces.len() < 2 || text.len() < first.len() + last.len() || !text.starts_with(first.as_str()) || !text.ends_with(last.as_str()) {
        return None;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    let mut out = Vec::new();
    for piece in &pieces[1..pieces.len() - 1] {
        let at = if piece.is_empty() { 0 } else { rest.find(piece.as_str())? };
        out.push(&rest[..at]);
        rest = &rest[at + piece.len()..];
    }
    out.push(rest);
    Some(out)
}

fn translate(table: &Table, english: &str, depth: u8) -> Option<String> {
    if let Some(t) = table.whole.get(english) {
        return Some(t.clone());
    }
    if depth == 0 {
        return None;
    }
    for (pieces, translation) in &table.templates {
        if let Some(values) = captures(pieces, english) {
            // The values are translated too ("windowed", a console name) where they have an entry.
            let mut values = values.into_iter().map(|v| translate(table, v, depth - 1).unwrap_or_else(|| v.to_owned()));
            let mut out = String::new();
            let mut rest = translation.as_str();
            while let Some(at) = rest.find("{}") {
                out.push_str(&rest[..at]);
                out.push_str(&values.next().unwrap_or_default());
                rest = &rest[at + 2..];
            }
            out.push_str(rest);
            return Some(out);
        }
    }
    None
}

/// The text in the launcher's language; the English text when there is no translation.
pub fn tr(english: &str) -> Cow<'_, str> {
    match table(current()).and_then(|t| translate(t, english, 2)) {
        Some(t) => Cow::Owned(t),
        None => Cow::Borrowed(english),
    }
}

/// The language is one global: the tests that change it take turns.
#[cfg(test)]
pub(crate) static LANG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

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
        assert_eq!(choose(None, 0x0411), Lang::Ja);
        assert_eq!(choose(None, 0x0401), Lang::Ar);
        assert_eq!(choose(None, 0x0429), Lang::Fa);
        assert_eq!(choose(None, 0x040D), Lang::He);
        // No table for it: English, whatever Windows says.
        assert_eq!(choose(Some("klingon"), 0x040C), Lang::En);
        assert_eq!(choose(None, 0x0415), Lang::En);
    }

    #[test]
    fn every_table_is_whole_and_keeps_its_placeholders() {
        let rows = |text: &'static str| text.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect::<Vec<_>>();
        let english: Vec<&str> = rows(ALL[0].2).iter().map(|r| r.0).collect();
        for (_, code, text) in ALL {
            let rows = rows(text);
            assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), english, "{code}: the same texts in the same order");
            let mut seen = std::collections::HashSet::new();
            for (en, t) in &rows {
                assert!(seen.insert(*en), "{code}: {en} twice");
                assert!(!t.trim().is_empty() && !t.contains('\t'),"{code}: {en}");
                // A translation may leave a value out (a plural s), never invent one.
                assert!(t.matches("{}").count() <= en.matches("{}").count(), "{code}: {en}");
                assert!(en.matches("{}").count() == 0 || t.contains("{}"), "{code}: {en} shows no value");
            }
        }
    }

    #[test]
    fn a_text_with_a_name_or_a_number_in_it_is_matched_by_its_pieces() {
        let _turn = LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set(Lang::Fr);
        assert_eq!(tr("Target: Series S · windowed"), "Cible : Series S · fenêtré");
        assert_eq!(tr("Renamed to \"X\""), "Renommé en « X »");
        assert_eq!(tr("Something else {}"), "Something else {}");
        set(Lang::En);
    }

    #[test]
    fn only_arabic_persian_and_hebrew_read_right_to_left() {
        for (lang, code, _) in ALL {
            assert_eq!(lang.is_rtl(), matches!(code, "ar" | "fa" | "he"), "{code}");
        }
        assert!(!Lang::En.is_rtl());
        let _turn = LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set(Lang::Ar);
        assert!(rtl());
        set(Lang::En);
        assert!(!rtl());
    }

    #[test]
    fn the_numbers_of_the_languages_round_trip() {
        let _turn = LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for lang in ORDER {
            set(lang);
            assert_eq!(current(), lang);
        }
        set(Lang::En);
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
        let _turn = LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set(Lang::Fr);
        assert_eq!(tr("PLAY"), "JOUER");
        assert_eq!(tr("A text nobody translated"), "A text nobody translated");
        set(Lang::En);
        assert_eq!(tr("PLAY"), "PLAY");
    }
}
