//! The kit's lint: a test that fails when overlay UI code outside `overlay/kit/` holds a colour literal, a font face,
//! a font weight or (in the card layout) a bare number with a decimal point. Those belong in the kit: a new token or
//! a component method, then `node tools/ui-kit.mjs`. Known exceptions are listed, each with its reason, in
//! `lint-allow.txt` beside this file (`<file> | <text of the line, or a part of it> | <reason>`).
//!
//! What is scanned: the non-test code (everything before the first `#[cfg(test)]`) of the files in [`FILES`], with
//! comments and string literals blanked out. The test below proves the lint itself catches each kind of literal.

use std::path::Path;

/// The overlay UI files held to the rule (paths from the crate's folder).
const FILES: &[&str] = &[
    "src/overlay.rs",
    "src/overlay/v2.rs",
    "src/overlay/card.rs",
    "src/overlay/loader.rs",
    "src/overlay/perf.rs",
    "src/overlay/wordmark.rs",
    "src/pipeline/make.rs",
];

/// Files held to the stricter rule: no number with a decimal point at all (every size is a token or inside a
/// component).
const NO_FLOATS: &[&str] = &["src/overlay/v2.rs"];

/// Where the kit's own code is.
const KIT_DIR: &str = "src/overlay/kit";

/// A line with its comment and its string literals blanked.
fn blank(line: &str) -> String {
    let mut out = String::new();
    let (mut in_str, mut esc) = (false, false);
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_str {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                in_str = false;
                out.push('"');
            }
            continue;
        }
        if c == '/' && chars.peek() == Some(&'/') {
            break;
        }
        if c == '"' {
            in_str = true;
            out.push('"');
            continue;
        }
        out.push(c);
    }
    out
}

/// `[r, g, b]` with three whole numbers.
fn has_rgb_triple(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'[' {
            let mut j = i + 1;
            let mut numbers = 0;
            loop {
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                let start = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j == start || j - start > 3 {
                    break;
                }
                numbers += 1;
                while j < b.len() && b[j] == b' ' {
                    j += 1;
                }
                if j < b.len() && b[j] == b',' && numbers < 3 {
                    j += 1;
                    continue;
                }
                if numbers == 3 && j < b.len() && b[j] == b']' {
                    return true;
                }
                break;
            }
        }
        i += 1;
    }
    false
}

/// `0xRRGGBB`: a six-digit hex number.
fn has_hex_colour(s: &str) -> bool {
    let mut rest = s;
    while let Some(p) = rest.find("0x") {
        let digits: String = rest[p + 2..].chars().take_while(|c| c.is_ascii_hexdigit() || *c == '_').collect();
        let plain: String = digits.chars().filter(|c| *c != '_').collect();
        if plain.len() == 6 {
            return true;
        }
        rest = &rest[p + 2..];
    }
    false
}

/// A number with a decimal point: `1.5`, `12.0` (not `x.0` fields, not `1..2`).
fn has_float(s: &str) -> bool {
    let b = s.as_bytes();
    (1..b.len().saturating_sub(1)).any(|i| {
        b[i] == b'.'
            && b[i - 1].is_ascii_digit()
            && b[i + 1].is_ascii_digit()
            && !(i >= 2 && (b[i - 2].is_ascii_alphabetic() || b[i - 2] == b'_' || b[i - 2] == b'.'))
    })
}

/// What a line breaks, if anything.
fn violations(line: &str, raw: &str, no_floats: bool) -> Vec<&'static str> {
    let code = blank(line);
    let mut v = Vec::new();
    if has_rgb_triple(&code) {
        v.push("a colour literal ([r, g, b])");
    }
    if has_hex_colour(&code) {
        v.push("a hex colour literal (0xRRGGBB)");
    }
    if ["Bahnschrift", "Segoe UI", "\"Inter"].iter().any(|f| raw.contains(f)) && !raw.trim_start().starts_with("//") {
        v.push("a font face name");
    }
    if code.contains("Weight::") {
        v.push("a font weight (use a kit font role)");
    }
    if no_floats && has_float(&code) {
        v.push("a number with a decimal point (a size or a gap: make it a token or a component)");
    }
    v
}

/// The non-test code of a file's text.
fn non_test(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().take_while(|(_, l)| l.trim() != "#[cfg(test)]")
}

/// `(file, text, reason)` exceptions.
fn allowed() -> Vec<(String, String, String)> {
    let list = include_str!("lint-allow.txt");
    list.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let mut p = l.splitn(3, '|').map(str::trim);
            let (file, text, reason) = (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""));
            assert!(!reason.is_empty(), "lint-allow.txt: an exception needs a reason: {l}");
            (file.to_owned(), text.to_owned(), reason.to_owned())
        })
        .collect()
}

/// Every violation in the scanned files: `file:line: what: the line`.
fn scan(root: &Path) -> Vec<String> {
    let allow = allowed();
    let mut found = Vec::new();
    for file in FILES {
        let Ok(text) = std::fs::read_to_string(root.join(file)) else {
            found.push(format!("{file}: cannot be read (the lint's file list is out of date)"));
            continue;
        };
        for (n, line) in non_test(&text) {
            let what = violations(line, line, NO_FLOATS.contains(file));
            if what.is_empty() || allow.iter().any(|(f, t, _)| f == file && line.contains(t.as_str())) {
                continue;
            }
            found.push(format!("{file}:{}: {}: {}", n + 1, what.join(", "), line.trim()));
        }
    }
    found
}

#[test]
fn overlay_ui_code_outside_the_kit_holds_no_look() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    assert!(root.join(KIT_DIR).is_dir());
    let found = scan(root);
    assert!(
        found.is_empty(),
        "UI kit lint: these belong in the kit (overlay/kit/tokens.rs or a component), see AGENTS.md 'UI kit':\n{}",
        found.join("\n")
    );
}

#[test]
fn every_allowed_exception_still_matches_a_line() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (file, text, _) in allowed() {
        let body = std::fs::read_to_string(root.join(&file)).unwrap_or_default();
        assert!(non_test(&body).any(|(_, l)| l.contains(&text)), "lint-allow.txt: '{text}' is no longer in {file}: remove the exception");
    }
}

#[test]
fn the_lint_catches_each_kind_of_literal() {
    let bad = |s: &str, floats: bool| !violations(s, s, floats).is_empty();
    assert!(bad("let c = [12, 200, 7];", false));
    assert!(bad("let c: [u8; 3] = [ 255 , 79 , 163 ];", false));
    assert!(bad("let c = 0xFF4FA3;", false));
    assert!(bad("let f = \"Bahnschrift SemiBold\";", false));
    assert!(bad("t(x, Weight::Medium)", false));
    assert!(bad("y += 10.0;", true));
    // What is fine: arrays of other shapes, comments, strings, test-free numbers.
    assert!(!bad("let a = [1, 2];", false));
    assert!(!bad("let a = [0u8; 3];", false));
    assert!(!bad("let a = [x, y, z];", false));
    assert!(!bad("// [12, 200, 7] in a comment", false));
    assert!(!bad("let s = \"[12, 200, 7] 0.1% low\";", true));
    assert!(!bad("y += 10.0;", false));
    assert!(!bad("self.0.1", true));
    assert!(!bad("for i in 0..3 {}", true));
}
