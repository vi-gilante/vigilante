//! The launcher's look lives in `theme.rs` (colours, radii, fonts) and `win_kit.rs` (components). This test fails when
//! a screen file writes a colour, builds a font or draws a raw shape itself, so a style changed in the kit changes
//! everywhere. The known exceptions are in `kit-lint-allow.txt`, each with a reason; an entry that no longer matches
//! a line fails too, so the list only shrinks.

use std::path::{Path, PathBuf};

/// The files that make or test the look: not scanned.
const KIT_FILES: &[&str] = &["theme.rs", "win_kit.rs", "win_kit_stories.rs", "win_kit_lint.rs", "win_gfx.rs", "win_aa.rs", "win_tests.rs"];

/// Raw drawing calls a screen must reach through a kit component.
const RAW_CALLS: &[&str] = &[".round(", ".grad_round(", ".item(", ".stripe("];

fn dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("launcher")
}

/// The code of a file before its first test module.
fn code(text: &str) -> impl Iterator<Item = (usize, &str)> {
    text.lines().enumerate().map(|(i, l)| (i + 1, l)).take_while(|(_, l)| !l.trim_start().starts_with("#[cfg(test)]"))
}

/// A `(r, g, b)` written as three integer literals.
fn has_colour_triple(line: &str) -> bool {
    let b = line.as_bytes();
    for (i, _) in line.match_indices('(') {
        let mut at = i + 1;
        let mut n = 0;
        loop {
            let s = at;
            while at < b.len() && b[at].is_ascii_digit() {
                at += 1;
            }
            if at == s || at - s > 3 {
                break;
            }
            n += 1;
            if n == 3 {
                if at < b.len() && b[at] == b')' && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_')) {
                    return true;
                }
                break;
            }
            if line[at..].starts_with(", ") {
                at += 2;
            } else {
                break;
            }
        }
    }
    false
}

/// `0xRRGGBB` written inline.
fn has_hex_colour(line: &str) -> bool {
    line.match_indices("0x").any(|(i, _)| {
        let h = &line[i + 2..];
        let n = h.bytes().take_while(|c| c.is_ascii_hexdigit() || *c == b'_').count();
        n == 6 && !h.as_bytes().get(n).is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

fn problems(name: &str, line: &str) -> Vec<&'static str> {
    let mut out = Vec::new();
    if has_colour_triple(line) {
        out.push("a colour written as (r, g, b): add it to theme.rs");
    }
    if has_hex_colour(line) {
        out.push("a hex colour: add it to theme.rs");
    }
    if (line.contains("make_font(") || line.contains("CreateFontW(")) && name != "win_start.rs" {
        out.push("a font made outside win_start.rs: add the role to theme::FONTS");
    }
    if RAW_CALLS.iter().any(|c| line.match_indices(c).any(|(i, _)| !line[i + c.len()..].starts_with(')'))) {
        out.push("a raw shape call: use or add a component in win_kit.rs");
    }
    out
}

fn allowed() -> Vec<(String, String, String)> {
    let text = std::fs::read_to_string(dir().join("kit-lint-allow.txt")).expect("kit-lint-allow.txt");
    text.lines()
        .filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'))
        .map(|l| {
            let p: Vec<&str> = l.splitn(3, " | ").collect();
            assert_eq!(p.len(), 3, "kit-lint-allow.txt: want `file | line | reason`: {l}");
            assert!(!p[2].trim().is_empty(), "kit-lint-allow.txt: an exception needs a reason: {l}");
            (p[0].trim().to_string(), p[1].trim().to_string(), p[2].trim().to_string())
        })
        .collect()
}

fn files() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir()).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if (name.starts_with("win_") || name == "window.rs") && name.ends_with(".rs") && !KIT_FILES.contains(&name.as_str()) {
            out.push((name, std::fs::read_to_string(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn launcher_ui_code_outside_the_kit_holds_no_look() {
    let allow = allowed();
    let mut bad = Vec::new();
    for (name, text) in files() {
        for (n, line) in code(&text) {
            let t = line.trim();
            if t.starts_with("//") {
                continue;
            }
            for why in problems(&name, t) {
                if !allow.iter().any(|(f, l, _)| *f == name && *l == t) {
                    bad.push(format!("{name}:{n}: {why}\n    {t}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "the launcher look must come from the kit (docs/ui-kit/launcher.md):\n{}", bad.join("\n"));
}

#[test]
fn every_allowed_launcher_exception_still_matches_a_line() {
    let files = files();
    for (f, l, _) in allowed() {
        let hit = files.iter().filter(|(n, _)| *n == f).any(|(_, text)| code(text).any(|(_, line)| line.trim() == l));
        assert!(hit, "kit-lint-allow.txt: `{f} | {l}` matches no line any more: remove it");
    }
}

#[test]
fn the_launcher_lint_catches_each_kind_of_literal() {
    assert!(has_colour_triple("let c = (255, 255, 255);"));
    assert!(!has_colour_triple("g.r(28, y, 10)"));
    assert!(!has_colour_triple("foo(1, 2, 3)"));
    assert!(has_hex_colour("let c = 0x0A0A0A;"));
    assert!(!has_hex_colour("let m = 0x7fff;"));
    assert!(!problems("win_play.rs", "g.panel(r, 8);").iter().any(|_| true));
    assert!(!problems("win_play.rs", "g.round(r, 8, None, None);").is_empty());
    assert!(!problems("win_play.rs", "make_font(\"x\", 1, 400, 1.0)").is_empty());
}
