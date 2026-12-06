//! The ADVANCED page: every `LARP_*` variable (`envvars.rs`), set per profile, so a debug
//! configuration is one profile. A row with a fixed set of values opens a drop-down of them
//! (with "unset" first and "Custom value" last); any other opens a box for the value. The
//! cross puts the variable back to unset. The profile's values are given to the game as they are when it starts, after
//! everything the launcher sets itself.

use super::super::envvars::ENV;
use super::*;

/// A row of the list: a known variable or one the profile has that the list does not.
pub(super) struct Row {
    pub(super) name: String,
    pub(super) group: String,
    pub(super) values: String,
    pub(super) default: String,
    pub(super) about: String,
    pub(super) value: Option<String>,
}

/// The values a variable takes when the text names some ("0, 1", "auto, mnk, pad", "0 to
/// disable", "low, high, <1..32>": the words in it, a leading 0 or 1 too); none when it names
/// none ("float (e.g. 1.0)", "<folder>", "RRGGBB hex or off", "2..8").
pub(super) fn choices(values: &str) -> Option<Vec<String>> {
    let word = |v: &str| !v.is_empty() && !v.contains("..") && v.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-'));
    let mut list: Vec<String> = Vec::new();
    for tok in values.split(',').map(str::trim) {
        let piece = tok.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
        let keep = if word(tok) { Some(tok) } else if matches!(piece, "0" | "1") { Some(piece) } else { None };
        if let Some(k) = keep
            && !list.iter().any(|x| x == k)
        {
            list.push(k.to_owned());
        }
    }
    (!list.is_empty()).then_some(list)
}

/// The list a row offers: its documented values, else for a variable the code only names a
/// plain 1 / 0 (unless it holds a place or a name), else none: the value is typed.
fn offered(row: &Row) -> Option<Vec<String>> {
    if let Some(l) = choices(&row.values) {
        return Some(l);
    }
    let typed = ["PATH", "DIR", "FILE", "NAME", "_INI", "ROOT", "FROM"];
    (row.values.is_empty() && row.group != "Added by you" && !typed.iter().any(|t| row.name.contains(t))).then(|| vec!["1".to_owned(), "0".to_owned()])
}

/// The rows the filter lets through, the known variables first in the list's order.
pub(super) fn rows(ui: &Ui) -> Vec<Row> {
    let env = ui.current().map(|s| &s.profile.env);
    let value = |name: &str| env.and_then(|e| e.get(name)).cloned();
    let mut all: Vec<Row> = ENV
        .iter()
        .map(|v| Row {
            name: v.name.to_owned(),
            group: v.group.to_owned(),
            values: v.values.to_owned(),
            default: v.default.to_owned(),
            about: v.about.to_owned(),
            value: value(v.name),
        })
        .collect();
    if let Some(env) = env {
        for (k, v) in env {
            if !ENV.iter().any(|e| e.name == k) {
                all.push(Row {
                    name: k.clone(),
                    group: "Added by you".to_owned(),
                    values: String::new(),
                    default: String::new(),
                    about: "A variable you added; the game reads it if it knows it.".to_owned(),
                    value: Some(v.clone()),
                });
            }
        }
    }
    // Every word typed must be in the name, the text or the group.
    let words: Vec<String> = ui.efilter.to_lowercase().split_whitespace().map(str::to_owned).collect();
    all.retain(|r| {
        let hay = format!("{} {} {}", r.name, r.about, r.group).to_lowercase();
        (!ui.eonly || r.value.is_some()) && (ui.egroup.is_empty() || r.group == ui.egroup) && words.iter().all(|w| hay.contains(w.as_str()))
    });
    all
}

/// The groups of the list, in its order, and the one the profile adds its own to.
pub(super) fn group_names(ui: &Ui) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in ENV {
        if !v.iter().any(|g| g == e.group) {
            v.push(e.group.to_owned());
        }
    }
    if ui.current().is_some_and(|s| s.profile.env.keys().any(|k| !ENV.iter().any(|e| e.name == k))) {
        v.push("Added by you".to_owned());
    }
    v
}

pub(super) fn pick_group(hwnd: HWND) {
    let Some((r, names, cur)) = with_ui(|ui| {
        let r = ui.hits.iter().rev().find(|(_, x)| *x == Action::EnvGroup).map(|(r, _)| *r);
        let names = group_names(ui);
        let cur = if ui.egroup.is_empty() { 0 } else { names.iter().position(|n| *n == ui.egroup).map_or(0, |p| p + 1) };
        (r, names, cur)
    }) else {
        return;
    };
    let Some(r) = r else { return };
    let mut items = vec!["All groups".to_owned()];
    items.extend(names.iter().cloned());
    if let Some(n) = drop_down(hwnd, r, &items, Some(cur)) {
        with_ui(|ui| {
            ui.egroup = if n == 0 { String::new() } else { names[n - 1].clone() };
            ui.escroll = 0;
        });
    }
}

pub(super) fn page_advanced(g: &mut G, ui: &mut Ui) {
    let list = rows(ui);
    let (set, total) = ui.current().map_or((0, 0), |s| (s.profile.env.len(), ENV.len()));
    g.line(g.r(28, 66, 520, 36), g.f.title, "Environment variables", theme::ACCENT_FROM, 0);
    g.line(g.r(560, 70, W - 28 - 560, 28), g.f.small, &format!("{} shown of {} \u{b7} {} set in this profile", list.len(), total, set), theme::DIM, DT_RIGHT);
    // The tools: filter, only the set ones, add one of your own.
    // The search box: type straight into it; the cross inside clears it.
    let sr = g.r(28, 108, 420, 36);
    let hot = g.hovered(Action::EnvFilter);
    g.round(sr, 8, Some(theme::BACKGROUND), Some(if ui.efocus || hot { theme::ACCENT_FROM } else { theme::BORDER }));
    g.hit(sr, Action::EnvFilter);
    let inner = RECT { left: sr.left + g.s(14), right: sr.right - g.s(44), ..sr };
    if ui.efilter.is_empty() && !ui.efocus {
        g.line(inner, g.f.body, "Search variables\u{2026}  (words match name, text or group)", theme::DIM, DT_END_ELLIPSIS);
    } else {
        if ui.esel && ui.efocus {
            // Ctrl+A: the text sits on the accent band.
            let w = g.width(g.f.body, &ui.efilter).min(inner.right - inner.left);
            let band = RECT { left: inner.left - g.s(2), right: inner.left + w + g.s(2), top: inner.top + g.s(6), bottom: inner.bottom - g.s(6) };
            g.round(band, 3, Some(theme::SELECTED_BAND), None);
        }
        let shown = if ui.efocus && !ui.esel { format!("{}|", ui.efilter) } else { ui.efilter.clone() };
        g.line(inner, g.f.body, &shown, theme::MARK, DT_END_ELLIPSIS);
    }
    if !ui.efilter.is_empty() {
        let x = g.r(28 + 420 - 34, 113, 26, 26);
        let ca = Action::EnvFilterClear;
        g.round(x, 13, Some(if g.hovered(ca) { theme::SELECTED_BAND } else { theme::TITLE_BAND }), None);
        g.line(x, g.f.bold, "\u{d7}", theme::MARK, DT_CENTER);
        g.hit(x, ca);
    }
    let group = if ui.egroup.is_empty() { "Group: all \u{25be}".to_owned() } else { format!("{} \u{25be}", ui.egroup) };
    g.button(g.r(456, 108, 220, 36), &group, Action::EnvGroup, !ui.egroup.is_empty(), true);
    g.button(g.r(684, 108, 150, 36), if ui.eonly { "Only set: ON" } else { "Only set: OFF" }, Action::EnvOnlySet, ui.eonly, true);
    g.button(g.r(842, 108, 130, 36), "Add\u{2026}", Action::EnvAdd, false, ui.current().is_some());
    g.button(g.r(980, 108, W - 28 - 980, 36), "Clear all", Action::EnvClearAll, false, set > 0);
    let (ry, rh, row_h) = (156, H - FOOT - 156 - 12, 60);
    let max = (list.len() as i32 * row_h - rh).max(0);
    ui.escroll = ui.escroll.clamp(0, max);
    let off = ui.escroll;
    let area = g.r(28, ry, W - 56, rh);
    let rgn = g.clip(area);
    let clipped = |r: RECT| RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
    for (i, row) in list.iter().enumerate() {
        let y = ry + i as i32 * row_h - off;
        if y + row_h < ry || y > ry + rh {
            continue;
        }
        let r = g.r(28, y, W - 56 - 14, row_h - 6);
        let a = Action::EnvRow(i);
        g.round(r, 8, Some(if row.value.is_some() { theme::SELECTED_BAND } else { theme::TITLE_BAND }), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
        g.hit(clipped(r), a);
        let mut hint = row.about.clone();
        if !row.values.is_empty() {
            hint = format!("{}  [{}{}]", hint, row.values, if row.default.is_empty() { String::new() } else { format!("; default {}", row.default) });
        }
        g.line(g.r(44, y + 6, 520, 24), g.f.bold, &row.name, theme::MARK, 0);
        g.line(g.r(560, y + 8, 250, 20), g.f.small, &row.group, theme::DIM, 0);
        g.line(g.r(44, y + 31, 770, 20), g.f.small, &hint, theme::DIM, DT_END_ELLIPSIS);
        let pill = g.r(W - 28 - 14 - 270, y + 10, 220, 34);
        g.round(pill, 8, Some(theme::BACKGROUND), Some(theme::BORDER));
        g.line(RECT { right: pill.right - g.s(10), ..pill }, g.f.small, "\u{25be}", theme::DIM, DT_RIGHT);
        match &row.value {
            Some(v) => {
                g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(28), ..pill }, g.f.body, v, theme::VALUE, DT_END_ELLIPSIS);
                let x = g.r(W - 28 - 14 - 44, y + 10, 38, 34);
                let ca = Action::EnvClear(i);
                g.round(x, 8, Some(if g.hovered(ca) { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(theme::BORDER));
                g.line(x, g.f.bold, "\u{d7}", theme::MARK, DT_CENTER);
                g.hit(clipped(x), ca);
            }
            None => g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(28), ..pill }, g.f.body, "unset", theme::DIM, 0),
        }
    }
    if list.is_empty() {
        g.line(g.r(44, ry + 20, 700, 26), g.f.body, if ui.current().is_none() { "Make or pick a profile first." } else { "Nothing matches." }, theme::DIM, 0);
    }
    g.unclip(rgn);
    if max > 0 {
        g.round(g.r(W - 28 - 6, ry, 4, rh), 2, Some(theme::TITLE_BAND), None);
        let th = ((rh as f32 * rh as f32 / (rh + max) as f32) as i32).max(30);
        let ty = ry + ((rh - th) as f32 * off as f32 / max as f32) as i32;
        g.round(g.r(W - 28 - 6, ty, 4, th), 2, Some(theme::ACCENT_FROM), None);
    }
}

/// A valid variable name: `VIGILANTE_` (or the older `LARP_`) and upper-case letters, digits, underscores.
pub(super) fn valid_name(name: &str) -> bool {
    let prefix = if name.starts_with(larp_core::envnames::NEW) { larp_core::envnames::NEW } else { larp_core::envnames::LEGACY };
    name.len() > prefix.len() && name.starts_with(prefix) && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// "NAME=value" or "NAME" (then 1), as the Add box takes it.
pub(super) fn parse_added(text: &str) -> Option<(String, String)> {
    let (name, value) = text.split_once('=').map_or((text, "1"), |(n, v)| (n, v));
    let name = name.trim().to_ascii_uppercase();
    let value = value.trim();
    (valid_name(&name) && !value.is_empty()).then(|| (larp_core::envnames::new_name(&name), value.to_owned()))
}

pub(super) fn edit_row(hwnd: HWND, i: usize) {
    let Some(Some((r, row))) = with_ui(|ui| {
        let rect = ui.hits.iter().rev().find(|(_, x)| *x == Action::EnvRow(i)).map(|(r, _)| *r);
        rows(ui).into_iter().nth(i).zip(rect).map(|(row, r)| (r, row))
    }) else {
        return;
    };
    let name = row.name.clone();
    let set = |value: Option<String>| {
        with_ui(|ui| {
            if let Some(sel) = ui.sel {
                match value {
                    Some(v) => ui.profiles[sel].profile.env.insert(name.clone(), v),
                    None => ui.profiles[sel].profile.env.remove(&name),
                };
                ui.save_current();
            }
        });
    };
    let typed = |hwnd: HWND| {
        let mut hint = String::new();
        if !row.values.is_empty() {
            hint = format!("values: {}", row.values);
        }
        if !row.default.is_empty() {
            hint = format!("{hint} (default {})", row.default);
        }
        let label = if hint.trim().is_empty() { "Value (set it to 0 or 1 for a switch):".to_owned() } else { hint.trim().to_owned() };
        ask(hwnd, &row.name, &label, row.value.as_deref().unwrap_or_default(), false)
    };
    let Some(list) = offered(&row) else {
        // A free value: the box (cancel leaves it as it is).
        if let Some(v) = typed(hwnd) {
            set(Some(v));
        }
        return;
    };
    // unset, the values (the default marked), then a value of your own.
    let default = row.default.split_whitespace().next().unwrap_or("");
    let mut items = vec!["unset".to_owned()];
    items.extend(list.iter().map(|v| if !default.is_empty() && v == default { format!("{v}  \u{b7} default") } else { v.clone() }));
    items.push("Custom value\u{2026}".to_owned());
    let custom = items.len() - 1;
    let checked = match &row.value {
        None => 0,
        Some(v) => list.iter().position(|x| x == v).map_or(custom, |p| p + 1),
    };
    match drop_down(hwnd, r, &items, Some(checked)) {
        Some(0) => set(None),
        Some(n) if n == custom => {
            if let Some(v) = typed(hwnd) {
                set(Some(v));
            }
        }
        Some(n) => set(Some(list[n - 1].clone())),
        None => {}
    }
}

pub(super) fn clear_row(i: usize) {
    with_ui(|ui| {
        let Some(name) = rows(ui).get(i).map(|r| r.name.clone()) else { return };
        if let Some(sel) = ui.sel {
            ui.profiles[sel].profile.env.remove(&name);
            ui.save_current();
        }
    });
}

pub(super) fn add_row(hwnd: HWND) {
    let Some(text) = ask(hwnd, "Add variable", "NAME or NAME=value (VIGILANTE_ and capitals; no value means 1):", "VIGILANTE_", false) else { return };
    match parse_added(&text) {
        Some((name, value)) => {
            with_ui(|ui| {
                if let Some(sel) = ui.sel {
                    ui.profiles[sel].profile.env.insert(name, value);
                    ui.save_current();
                }
            });
        }
        None => {
            with_ui(|ui| ui.say("Not a variable: write VIGILANTE_NAME or VIGILANTE_NAME=value", false));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_value_lists_become_choices() {
        assert_eq!(choices("0, 1"), Some(vec!["0".to_owned(), "1".to_owned()]));
        assert_eq!(choices("auto, mnk, pad").map(|v| v.len()), Some(3));
        assert_eq!(choices("0 to disable"), Some(vec!["0".to_owned()]));
        assert_eq!(choices("low, medium, high, max, <1..32>").map(|v| v.len()), Some(4));
        assert_eq!(choices("-2.0 .. +2.0"), None);
        assert_eq!(choices("float (e.g. 1.0, 1.5)"), None);
        assert_eq!(choices("<folder>"), None);
        assert_eq!(choices("RRGGBB hex or off"), None);
        assert_eq!(choices("2..8"), None);
        // Most of the documented variables get a list.
        let doc = ENV.iter().filter(|v| !v.values.is_empty()).count();
        let n = ENV.iter().filter(|v| choices(v.values).is_some()).count();
        assert!(n * 10 >= doc * 6, "{n} of {doc}");
    }

    #[test]
    fn the_texture_ahead_sizes_are_pick_lists() {
        assert_eq!(choices("512, 1024, 1536"), Some(vec!["512".to_owned(), "1024".to_owned(), "1536".to_owned()]));
        for (name, default) in [("VIGILANTE_TEXTURE_AHEAD_MB", "1536"), ("VIGILANTE_TEXTURE_AHEAD_MAX", "16"), ("VIGILANTE_TEXTURE_AHEAD_LET_GO_S", "300")] {
            let v = ENV.iter().find(|v| v.name == name).expect(name);
            let list = choices(v.values).unwrap_or_default();
            assert!(list.len() >= 4, "{name} offers {list:?}");
            assert!(list.iter().any(|x| x == default), "{name} lacks its default {default}");
            assert_eq!(v.default, default);
        }
    }

    #[test]
    fn added_variables_are_checked() {
        assert_eq!(parse_added("larp_foo=2"), Some(("VIGILANTE_FOO".to_owned(), "2".to_owned())));
        assert_eq!(parse_added(" LARP_BAR "), Some(("VIGILANTE_BAR".to_owned(), "1".to_owned())));
        assert_eq!(parse_added("PATH=x"), None);
        assert_eq!(parse_added("LARP_=1"), None);
        assert_eq!(parse_added("VIGILANTE_=1"), None);
        assert_eq!(parse_added("vigilante_x=3"), Some(("VIGILANTE_X".to_owned(), "3".to_owned())));
        assert_eq!(parse_added("LARP_A B=1"), None);
        assert_eq!(parse_added("LARP_A="), None);
    }
}
