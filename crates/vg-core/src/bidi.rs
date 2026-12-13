//! Right-to-left text: which languages read right to left, Arabic joining (the letters of a word take their
//! initial, medial, final or isolated shape), the bidirectional order of mixed text (Arabic or Hebrew with English
//! words, version numbers and digits), and the digits of Persian.
//!
//! Everything here is a no-op for left-to-right text: [`visual`] and [`shape`] give back the very same string
//! (borrowed, not even copied) when the text has no right-to-left letter and the paragraph is left-to-right, so
//! English and every other left-to-right language draw byte-identical to before.
//!
//! The order is the Unicode bidirectional algorithm (UAX #9) for one paragraph on one line: the weak rules W1-W7,
//! the neutral rules N1-N2, the implicit levels I1-I2, the line rules L1-L2 and mirroring L4. Left out on purpose:
//! the explicit embeddings and isolates (X rules; their characters are dropped from the output) and the paired
//! brackets rule N0 (a bracket takes the neutral rules' direction; it is mirrored in right-to-left runs).

use std::borrow::Cow;

/// The language tags (first subtag) of the scripts written right to left that VIgilante has or may get.
const RTL_LANGUAGES: [&str; 8] = ["ar", "fa", "he", "iw", "ur", "ps", "yi", "dv"];

/// Whether the language `tag` (`ar`, `fa-IR`, `he_IL`, ...) is written right to left.
pub fn is_rtl_tag(tag: &str) -> bool {
    let main = tag.trim().split(['-', '_', '.', '@']).next().unwrap_or("");
    RTL_LANGUAGES.iter().any(|l| l.eq_ignore_ascii_case(main))
}

/// Bidirectional character classes (UAX #9, Table 4), with the formatting characters folded into [`Class::Bn`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Class {
    /// Left-to-right letter.
    L,
    /// Right-to-left letter (Hebrew).
    R,
    /// Arabic letter.
    Al,
    /// European digit.
    En,
    /// European separator (+ -).
    Es,
    /// European terminator (# $ % degree).
    Et,
    /// Arabic-Indic digit.
    An,
    /// Common separator (, . / :).
    Cs,
    /// Non-spacing mark.
    Nsm,
    /// Boundary neutral: format controls, dropped.
    Bn,
    /// Paragraph or segment separator.
    B,
    /// White space.
    Ws,
    /// Other neutral.
    On,
}

/// The class of `c`.
pub fn class(c: char) -> Class {
    use Class::*;
    let u = c as u32;
    match u {
        0x30..=0x39 => En,
        0x2B | 0x2D => Es,
        0x23..=0x25 => Et,
        0x2C | 0x2E | 0x2F | 0x3A | 0xA0 => Cs,
        0x20 | 0x09 | 0x0B | 0x0C | 0x2000..=0x200A | 0x3000 | 0x2028 => Ws,
        0x0A | 0x0D | 0x1C..=0x1E | 0x85 | 0x2029 => B,
        0x00..=0x08 | 0x0E..=0x1B | 0x7F..=0x84 | 0x86..=0x9F | 0xAD => Bn,
        0x21 | 0x22 | 0x26..=0x2A | 0x3B..=0x40 | 0x5B..=0x60 | 0x7B..=0x7E => On,
        0x41..=0x5A | 0x61..=0x7A => L,
        0xA1 | 0xA6..=0xA9 | 0xAB | 0xAC | 0xAE | 0xAF | 0xB4 | 0xB6..=0xB8 | 0xBB..=0xBF | 0xD7 | 0xF7 => On,
        0xA2..=0xA5 | 0xB0 | 0xB1 => Et,
        0xB2 | 0xB3 | 0xB9 => En,
        0x300..=0x36F => Nsm,
        0x200B..=0x200D | 0x202A..=0x202E | 0x2060..=0x2069 | 0xFEFF => Bn,
        0x200E => L,
        0x200F => R,
        0x061C => Al,
        0x2010..=0x2027 | 0x2030..=0x205E | 0x2190..=0x2BFF | 0x3001..=0x3004 | 0x3008..=0x3020 => {
            if (0x2030..=0x2034).contains(&u) { Et } else { On }
        }
        // Hebrew.
        0x0591..=0x05BD | 0x05BF | 0x05C1 | 0x05C2 | 0x05C4 | 0x05C5 | 0x05C7 => Nsm,
        0x0590..=0x05FF | 0x07C0..=0x085F | 0xFB1D..=0xFB4F => R,
        // Arabic.
        0x0600..=0x0605 => An,
        0x060C => Cs,
        0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E4 | 0x06E7 | 0x06E8 | 0x06EA..=0x06ED => Nsm,
        0x0660..=0x0669 | 0x066B | 0x066C => An,
        0x06F0..=0x06F9 => En,
        0x0608 | 0x060B | 0x066A => Al,
        0x0600..=0x07BF | 0x0860..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFE => Al,
        _ => L,
    }
}

/// Whether `text` has a letter or a digit sign of a right-to-left script.
pub fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| matches!(class(c), Class::R | Class::Al | Class::An))
}

/// Whether `c` is a combining mark (it takes no room of its own).
pub fn is_mark(c: char) -> bool {
    class(c) == Class::Nsm
}

// ---- Arabic joining ------------------------------------------------------------------------------------------

/// The letters that join, with the code point of their isolated form: a dual-joining letter has the four forms
/// isolated, final, initial, medial at consecutive code points, a right-joining one only isolated and final.
/// (letter, isolated form, dual-joining)
const FORMS: &[(u32, u32, bool)] = &[
    (0x0622, 0xFE81, false),
    (0x0623, 0xFE83, false),
    (0x0624, 0xFE85, false),
    (0x0625, 0xFE87, false),
    (0x0626, 0xFE89, true),
    (0x0627, 0xFE8D, false),
    (0x0628, 0xFE8F, true),
    (0x0629, 0xFE93, false),
    (0x062A, 0xFE95, true),
    (0x062B, 0xFE99, true),
    (0x062C, 0xFE9D, true),
    (0x062D, 0xFEA1, true),
    (0x062E, 0xFEA5, true),
    (0x062F, 0xFEA9, false),
    (0x0630, 0xFEAB, false),
    (0x0631, 0xFEAD, false),
    (0x0632, 0xFEAF, false),
    (0x0633, 0xFEB1, true),
    (0x0634, 0xFEB5, true),
    (0x0635, 0xFEB9, true),
    (0x0636, 0xFEBD, true),
    (0x0637, 0xFEC1, true),
    (0x0638, 0xFEC5, true),
    (0x0639, 0xFEC9, true),
    (0x063A, 0xFECD, true),
    (0x0641, 0xFED1, true),
    (0x0642, 0xFED5, true),
    (0x0643, 0xFED9, true),
    (0x0644, 0xFEDD, true),
    (0x0645, 0xFEE1, true),
    (0x0646, 0xFEE5, true),
    (0x0647, 0xFEE9, true),
    (0x0648, 0xFEED, false),
    (0x0649, 0xFEEF, false),
    (0x064A, 0xFEF1, true),
    // Persian (and Urdu) letters, in Arabic Presentation Forms-A.
    (0x067E, 0xFB56, true),  // peh
    (0x0686, 0xFB7A, true),  // tcheh
    (0x0698, 0xFB8A, false), // jeh
    (0x06A9, 0xFB8E, true),  // keheh
    (0x06AF, 0xFB92, true),  // gaf
    (0x06CC, 0xFBFC, true),  // Farsi yeh
];

/// Lam-alef ligatures: (alef, isolated ligature; the final one follows it).
const LAM_ALEF: &[(u32, u32)] = &[(0x0622, 0xFEF5), (0x0623, 0xFEF7), (0x0625, 0xFEF9), (0x0627, 0xFEFB)];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Join {
    /// Does not join (and breaks a word).
    No,
    /// Joins the letter before it only.
    Right,
    /// Joins both sides.
    Dual,
    /// A mark: invisible to joining.
    Transparent,
}

fn form_of(c: char) -> Option<(u32, bool)> {
    let u = c as u32;
    FORMS.iter().find(|f| f.0 == u).map(|f| (f.1, f.2))
}

fn join_of(c: char) -> Join {
    let u = c as u32;
    if let Some((_, dual)) = form_of(c) {
        return if dual { Join::Dual } else { Join::Right };
    }
    match u {
        // Tatweel and the zero width joiner join both sides.
        0x0640 | 0x200D => Join::Dual,
        0x0600..=0x06FF | 0x0750..=0x077F if class(c) == Class::Nsm => Join::Transparent,
        _ if class(c) == Class::Nsm => Join::Transparent,
        _ => Join::No,
    }
}

/// `text` with the Arabic letters in their joined shapes (Arabic Presentation Forms), still in logical order. A
/// text with no Arabic letter comes back as it is.
pub fn shape(text: &str) -> Cow<'_, str> {
    if !text.chars().any(|c| form_of(c).is_some() || c == '\u{0640}') {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let join: Vec<Join> = chars.iter().map(|&c| join_of(c)).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let Some((iso, dual)) = form_of(c) else {
            out.push(c);
            i += 1;
            continue;
        };
        // The letter before, skipping marks: does it reach forward?
        let before = (0..i).rev().map(|k| join[k]).find(|j| *j != Join::Transparent);
        let joined_before = before == Some(Join::Dual);
        // Lam followed by an alef is one ligature.
        if c == '\u{0644}'
            && let Some(&(_, lig)) = chars.get(i + 1).and_then(|&n| LAM_ALEF.iter().find(|a| a.0 == n as u32))
        {
            out.push(char::from_u32(lig + u32::from(joined_before)).unwrap_or(c));
            i += 2;
            continue;
        }
        let after = (i + 1..chars.len()).map(|k| join[k]).find(|j| *j != Join::Transparent);
        let joins_after = dual && matches!(after, Some(Join::Dual | Join::Right));
        let offset = match (joined_before, joins_after, dual) {
            (false, false, _) => 0,
            (true, false, _) => 1,
            (false, true, _) => 2,
            (true, true, _) => 3,
        };
        out.push(char::from_u32(iso + offset).unwrap_or(c));
        i += 1;
    }
    Cow::Owned(out)
}

// ---- Bidirectional order -------------------------------------------------------------------------------------

/// The mirror image of a bracket-like character, for right-to-left runs (L4).
fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '\u{AB}' => '\u{BB}',
        '\u{BB}' => '\u{AB}',
        '\u{2039}' => '\u{203A}',
        '\u{203A}' => '\u{2039}',
        other => other,
    }
}

/// The paragraph's own direction from its first strong letter (P2, P3): true for right to left.
pub fn first_strong_is_rtl(text: &str) -> Option<bool> {
    text.chars().find_map(|c| match class(c) {
        Class::L => Some(false),
        Class::R | Class::Al => Some(true),
        _ => None,
    })
}

/// The embedding level of each character (after I1, I2, with L1), for a paragraph whose base direction is
/// `base_rtl`.
fn levels_of(chars: &[char], base_rtl: bool) -> Vec<u8> {
    use Class::*;
    let base: u8 = u8::from(base_rtl);
    let sos = if base_rtl { R } else { L };
    let original: Vec<Class> = chars.iter().map(|&c| class(c)).collect();
    let mut t = original.clone();

    // W1: a mark takes the class of the letter before it.
    for i in 0..t.len() {
        if t[i] == Nsm {
            t[i] = if i == 0 { sos } else { t[i - 1] };
        }
    }
    // W2: a European digit after an Arabic letter is an Arabic digit.
    let mut strong = sos;
    for c in t.iter_mut() {
        match *c {
            L | R | Al => strong = *c,
            En if strong == Al => *c = An,
            _ => {}
        }
    }
    // W3.
    for c in t.iter_mut() {
        if *c == Al {
            *c = R;
        }
    }
    // W4: one separator between two numbers of a kind joins them.
    for i in 1..t.len().saturating_sub(1) {
        let (a, b) = (t[i - 1], t[i + 1]);
        match t[i] {
            Es if a == En && b == En => t[i] = En,
            Cs if a == En && b == En => t[i] = En,
            Cs if a == An && b == An => t[i] = An,
            _ => {}
        }
    }
    // W5: terminators next to a European digit are digits.
    let mut i = 0;
    while i < t.len() {
        if t[i] == Et {
            let start = i;
            while i < t.len() && t[i] == Et {
                i += 1;
            }
            let touches = (start > 0 && t[start - 1] == En) || (i < t.len() && t[i] == En);
            if touches {
                t[start..i].fill(En);
            }
        } else {
            i += 1;
        }
    }
    // W6: the other separators and terminators are neutral.
    for c in t.iter_mut() {
        if matches!(*c, Es | Et | Cs) {
            *c = On;
        }
    }
    // W7: a European digit after a left-to-right letter is one.
    let mut strong = sos;
    for c in t.iter_mut() {
        match *c {
            L | R => strong = *c,
            En if strong == L => *c = L,
            _ => {}
        }
    }
    // Format controls take no part: they count as neutral here and are dropped from the output later.
    let neutral = |c: Class| matches!(c, B | Ws | On | Bn);
    // N1, N2: neutrals between two letters of a direction follow it (digits count as right to left), else the paragraph.
    let strength = |c: Class| match c {
        L => Some(false),
        R | En | An => Some(true),
        _ => None,
    };
    let mut i = 0;
    while i < t.len() {
        if neutral(t[i]) {
            let start = i;
            while i < t.len() && neutral(t[i]) {
                i += 1;
            }
            let before = if start == 0 { Some(base_rtl) } else { strength(t[start - 1]) };
            let after = if i == t.len() { Some(base_rtl) } else { strength(t[i]) };
            let rtl = if before == after { before.unwrap_or(base_rtl) } else { base_rtl };
            t[start..i].fill(if rtl { R } else { L });
        } else {
            i += 1;
        }
    }
    // I1, I2.
    let mut levels: Vec<u8> = t
        .iter()
        .map(|&c| match (base, c) {
            (0, R) => 1,
            (0, An | En) => 2,
            (1, L | En | An) => 2,
            _ => base,
        })
        .collect();
    // L1: separators and the white space before them or the end of the line go back to the paragraph's level.
    let mut trailing = true;
    for i in (0..chars.len()).rev() {
        match original[i] {
            B => {
                levels[i] = base;
                trailing = true;
            }
            Ws | Bn if trailing => levels[i] = base,
            _ => trailing = false,
        }
    }
    levels
}

/// The characters of `text` in the order they stand on a line from left to right, brackets mirrored where the run
/// reads right to left. `base_rtl` is the paragraph's direction.
fn reorder(text: &str, base_rtl: bool) -> String {
    // Format controls (marks, embeddings) have done their work as neutrals: they are not drawn.
    let chars: Vec<char> = text.chars().filter(|&c| class(c) != Class::Bn).collect();
    let levels = levels_of(&chars, base_rtl);
    let mut order: Vec<usize> = (0..chars.len()).collect();
    let highest = levels.iter().copied().max().unwrap_or(0);
    let lowest_odd = levels.iter().copied().filter(|l| l % 2 == 1).min();
    if let Some(lowest_odd) = lowest_odd {
        for level in (lowest_odd..=highest).rev() {
            let mut i = 0;
            while i < order.len() {
                if levels[order[i]] >= level {
                    let start = i;
                    while i < order.len() && levels[order[i]] >= level {
                        i += 1;
                    }
                    order[start..i].reverse();
                } else {
                    i += 1;
                }
            }
        }
    }
    let mut out: Vec<char> = order
        .iter()
        .map(|&k| if levels[k] % 2 == 1 { mirror(chars[k]) } else { chars[k] })
        .collect();
    // A mark stands after its letter in the logical order and must still follow it on screen: after the reversal
    // it came before; put each run of marks back behind its base character.
    let mut i = 0;
    while i < out.len() {
        if is_mark(out[i]) {
            let start = i;
            while i < out.len() && is_mark(out[i]) {
                i += 1;
            }
            if i < out.len() && levels[order[i]] % 2 == 1 {
                let base = out.remove(i);
                out.insert(start, base);
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    // The direction marks have done their work too.
    out.into_iter().filter(|c| !matches!(*c, '\u{200E}' | '\u{200F}' | '\u{061C}')).collect()
}

/// `text` as it stands on a line, left to right: the Arabic letters joined, the mixed text in display order and the
/// brackets mirrored. `base_rtl` is the direction of the paragraph (true in a right-to-left language). Text with
/// no right-to-left letter in a left-to-right paragraph comes back untouched.
pub fn visual(text: &str, base_rtl: bool) -> Cow<'_, str> {
    if !base_rtl && !has_rtl(text) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(reorder(&shape(text), base_rtl))
}

// ---- Digits --------------------------------------------------------------------------------------------------

/// The digits a language writes its figures with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Digits {
    Western,
    /// Arabic-Indic digits U+0660..0669.
    ArabicIndic,
    /// Extended Arabic-Indic (Persian) digits U+06F0..06F9.
    Persian,
}

impl Digits {
    /// The digits the script of `tag` uses in print. Arabic UI text commonly keeps Western digits, so Arabic
    /// only takes its own with `VIGILANTE_DIGITS=native`; Persian has its own by default.
    pub fn for_tag(tag: &str, native_arabic: bool) -> Digits {
        let main = tag.trim().split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        match main.as_str() {
            "fa" | "ps" => Digits::Persian,
            "ar" | "ur" if native_arabic => Digits::ArabicIndic,
            _ => Digits::Western,
        }
    }

    fn base(self) -> Option<u32> {
        match self {
            Digits::Western => None,
            Digits::ArabicIndic => Some(0x0660),
            Digits::Persian => Some(0x06F0),
        }
    }
}

/// `text` with its figures written in `digits`. A run of digits is left alone when a letter or an underscore
/// touches it (`F1`, `VIGILANTE_X2`, `D3D12`) or when it is part of a dotted version or address (`3.1.1`, two
/// dots or more); a decimal such as `2.5` is converted.
pub fn localize_digits(text: &str, digits: Digits) -> Cow<'_, str> {
    let Some(zero) = digits.base() else { return Cow::Borrowed(text) };
    if !text.bytes().any(|b| b.is_ascii_digit()) {
        return Cow::Borrowed(text);
    }
    let chars: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_ascii_alphabetic() || c == '_';
    let mut out = String::with_capacity(text.len() + 8);
    let mut i = 0;
    while i < chars.len() {
        if !chars[i].is_ascii_digit() {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        // A token of digits and dots that start and end in a digit.
        let start = i;
        let mut end = i;
        let mut k = i;
        while k < chars.len() && (chars[k].is_ascii_digit() || (chars[k] == '.' && chars.get(k + 1).is_some_and(char::is_ascii_digit))) {
            k += 1;
            if chars[k - 1].is_ascii_digit() {
                end = k;
            }
        }
        i = end;
        let token = &chars[start..end];
        let dots = token.iter().filter(|&&c| c == '.').count();
        let touches_word = (start > 0 && word(chars[start - 1])) || (end < chars.len() && word(chars[end]));
        let keep = touches_word || dots >= 2;
        for &c in token {
            out.push(if keep || !c.is_ascii_digit() { c } else { char::from_u32(zero + (c as u32 - '0' as u32)).unwrap_or(c) });
        }
    }
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALEF: char = '\u{0627}';
    const BEH: char = '\u{0628}';
    const LAM: char = '\u{0644}';
    const MEEM: char = '\u{0645}';
    const HEH: char = '\u{0647}';

    #[test]
    fn the_right_to_left_languages_are_named_by_their_main_tag() {
        for tag in ["ar", "ar-SA", "fa", "fa_IR", "he-IL", "iw", "AR", " ur "] {
            assert!(is_rtl_tag(tag), "{tag}");
        }
        for tag in ["en", "en-GB", "de", "ru", "ko", "ja", "zh-CN", "pt-BR", "tr", "", "arn", "heb"] {
            assert!(!is_rtl_tag(tag), "{tag}");
        }
    }

    #[test]
    fn left_to_right_text_is_returned_untouched_and_not_even_copied() {
        for text in ["Settings", "Version 3.1.1-rc1 (F1) 100% \"x\" <b>", "Français / Türkçe / 日本語 한국어", ""] {
            assert!(matches!(visual(text, false), Cow::Borrowed(t) if t == text), "{text}");
            assert!(matches!(shape(text), Cow::Borrowed(_)));
        }
    }

    #[test]
    fn classes_of_the_scripts() {
        assert_eq!(class('a'), Class::L);
        assert_eq!(class('7'), Class::En);
        assert_eq!(class('\u{05D0}'), Class::R);
        assert_eq!(class(ALEF), Class::Al);
        assert_eq!(class('\u{0663}'), Class::An);
        assert_eq!(class('\u{06F3}'), Class::En);
        assert_eq!(class('\u{064E}'), Class::Nsm);
        assert_eq!(class('\u{200F}'), Class::R);
        assert_eq!(class('-'), Class::Es);
        assert_eq!(class(' '), Class::Ws);
        assert!(has_rtl("abc \u{05D0}") && has_rtl("x \u{0663}") && !has_rtl("abc 123"));
    }

    #[test]
    fn arabic_letters_take_their_joined_shapes() {
        // beh + alef + beh: initial beh, final alef, isolated beh (alef breaks the word).
        let word: String = [BEH, ALEF, BEH].iter().collect();
        let shaped: Vec<u32> = shape(&word).chars().map(|c| c as u32).collect();
        assert_eq!(shaped, [0xFE91, 0xFE8E, 0xFE8F]);
        // meem + heh + meem + beh: initial, medial, medial, final.
        let word: String = [MEEM, HEH, MEEM, BEH].iter().collect();
        let shaped: Vec<u32> = shape(&word).chars().map(|c| c as u32).collect();
        assert_eq!(shaped, [0xFEE3, 0xFEEC, 0xFEE4, 0xFE90]);
        // A lone letter is isolated; a space ends the word.
        assert_eq!(shape("\u{0628} \u{0628}").chars().map(|c| c as u32).collect::<Vec<_>>(), [0xFE8F, 0x20, 0xFE8F]);
    }

    #[test]
    fn lam_alef_is_one_ligature_and_a_mark_does_not_break_joining() {
        let lam_alef: String = [LAM, ALEF].iter().collect();
        assert_eq!(shape(&lam_alef).chars().collect::<Vec<_>>(), ['\u{FEFB}']);
        let beh_lam_alef: String = [BEH, LAM, ALEF].iter().collect();
        assert_eq!(shape(&beh_lam_alef).chars().map(|c| c as u32).collect::<Vec<_>>(), [0xFE91, 0xFEFC]);
        // beh + fatha + meem: the vowel sign is invisible to joining.
        let marked: String = [BEH, '\u{064E}', MEEM].iter().collect();
        assert_eq!(shape(&marked).chars().map(|c| c as u32).collect::<Vec<_>>(), [0xFE91, 0x064E, 0xFEE2]);
    }

    #[test]
    fn persian_letters_join_with_their_own_forms() {
        // peh + yeh: initial peh (FB58), final Farsi yeh (FBFD).
        let word: String = ['\u{067E}', '\u{06CC}'].iter().collect();
        assert_eq!(shape(&word).chars().map(|c| c as u32).collect::<Vec<_>>(), [0xFB58, 0xFBFD]);
        // gaf + jeh: jeh joins only the letter before it.
        let word: String = ['\u{06AF}', '\u{0698}', '\u{06AF}'].iter().collect();
        assert_eq!(shape(&word).chars().map(|c| c as u32).collect::<Vec<_>>(), [0xFB94, 0xFB8B, 0xFB92]);
    }

    #[test]
    fn hebrew_runs_right_to_left_and_digits_and_english_keep_their_order() {
        // Logical: alef bet gimel; on a line it reads right to left, so left to right it is gimel bet alef.
        assert_eq!(visual("\u{05D0}\u{05D1}\u{05D2}", true), "\u{05D2}\u{05D1}\u{05D0}");
        assert_eq!(visual("\u{05D0}\u{05D1}\u{05D2}", false), "\u{05D2}\u{05D1}\u{05D0}");
        // Hebrew, a space, an English word: the word stays readable and sits on the left in a right-to-left paragraph.
        assert_eq!(visual("\u{05D0}\u{05D1} abc", true), "abc \u{05D1}\u{05D0}");
        // A number inside Hebrew keeps its digits left to right.
        assert_eq!(visual("\u{05D0} 123 \u{05D1}", true), "\u{05D1} 123 \u{05D0}");
    }

    #[test]
    fn version_numbers_and_english_tokens_in_an_arabic_sentence_stay_whole() {
        // "VIgilante 3.1.1 " + alef + beh in a right-to-left paragraph: logical order is the reading order.
        let text = format!("{ALEF}{BEH} VIgilante 3.1.1");
        let shown = visual(&text, true).into_owned();
        // On the line, left to right: the token and version first (they come last when reading), then the Arabic.
        assert!(shown.starts_with("VIgilante 3.1.1 "), "{shown}");
        assert!(shown.ends_with('\u{FE8D}'), "{shown:?}");
        assert!(shown.contains("3.1.1"));
        // A figure and its unit: read from the right the figure comes first, so the unit stands on its left.
        let text = format!("{ALEF}{BEH} 144 fps");
        assert!(visual(&text, true).starts_with("fps 144 "), "{:?}", visual(&text, true));
    }

    #[test]
    fn arabic_indic_digits_read_left_to_right_inside_the_run() {
        let text = format!("{ALEF} \u{0661}\u{0662}\u{0663}");
        let shown = visual(&text, true).into_owned();
        assert!(shown.starts_with("\u{0661}\u{0662}\u{0663}"), "{shown:?}");
    }

    #[test]
    fn brackets_mirror_in_right_to_left_runs_and_trailing_punctuation_moves_to_the_left() {
        let text = format!("{ALEF}{BEH} (abc)");
        assert_eq!(visual(&text, true).chars().take(5).collect::<String>(), "(abc)");
        // The full stop that ends an Arabic sentence stands at its left end.
        let text = format!("{ALEF}{BEH}.");
        assert_eq!(visual(&text, true).chars().next(), Some('.'));
        // "(" after Arabic text opens on the right of the closing one: mirrored.
        let text = format!("({ALEF})");
        let shown: Vec<char> = visual(&text, true).chars().collect();
        assert_eq!(shown.first(), Some(&'(')); // the closing bracket of the logical text, mirrored, stands first
        assert_eq!(shown.last(), Some(&')'));
    }

    #[test]
    fn a_right_to_left_paragraph_of_english_only_keeps_its_letters_in_order() {
        assert_eq!(visual("Hello world", true), "Hello world");
        // Its end punctuation goes to the left: the paragraph reads right to left.
        assert_eq!(visual("Hello!", true), "!Hello");
    }

    #[test]
    fn the_paragraph_direction_comes_from_the_first_strong_letter() {
        assert_eq!(first_strong_is_rtl("  123 abc"), Some(false));
        assert_eq!(first_strong_is_rtl("123 \u{05D0}"), Some(true));
        assert_eq!(first_strong_is_rtl("123 -"), None);
    }

    #[test]
    fn format_controls_are_not_drawn() {
        assert_eq!(visual("a\u{200F}\u{05D0}", false), "a\u{05D0}");
    }

    #[test]
    fn persian_digits_replace_figures_but_not_codes_and_versions() {
        let p = |t: &str| localize_digits(t, Digits::Persian).into_owned();
        assert_eq!(p("144 fps"), "\u{06F1}\u{06F4}\u{06F4} fps");
        assert_eq!(p("2.5 GiB"), "\u{06F2}.\u{06F5} GiB");
        assert_eq!(p("F1 and D3D12 and VIGILANTE_X2"), "F1 and D3D12 and VIGILANTE_X2");
        assert_eq!(p("version 3.1.1"), "version 3.1.1");
        assert_eq!(p("no digits"), "no digits");
        assert_eq!(localize_digits("12", Digits::ArabicIndic).as_ref(), "\u{0661}\u{0662}");
        assert!(matches!(localize_digits("12", Digits::Western), Cow::Borrowed("12")));
    }

    #[test]
    fn a_language_picks_its_digits() {
        assert_eq!(Digits::for_tag("fa", false), Digits::Persian);
        assert_eq!(Digits::for_tag("fa-IR", true), Digits::Persian);
        assert_eq!(Digits::for_tag("ar", false), Digits::Western);
        assert_eq!(Digits::for_tag("ar-SA", true), Digits::ArabicIndic);
        assert_eq!(Digits::for_tag("he", true), Digits::Western);
        assert_eq!(Digits::for_tag("en", true), Digits::Western);
    }
}
