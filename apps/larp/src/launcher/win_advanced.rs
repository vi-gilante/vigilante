//! The ADVANCED page: every `LARP_*` variable (`envvars.rs`), set per profile, so a debug
//! configuration is one profile. A row opens a box for the value; the cross puts the variable
//! back to unset. The profile's values are given to the game as they are when it starts, after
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
    let f = ui.efilter.to_lowercase();
    all.retain(|r| {
        (!ui.eonly || r.value.is_some())
            && (f.is_empty() || r.name.to_lowercase().contains(&f) || r.about.to_lowercase().contains(&f) || r.group.to_lowercase().contains(&f))
    });
    all
}

pub(super) fn page_advanced(g: &mut G, ui: &mut Ui) {
    let list = rows(ui);
    let (set, total) = ui.current().map_or((0, 0), |s| (s.profile.env.len(), ENV.len()));
    g.line(g.r(28, 66, 520, 36), g.f.title, "Environment variables", theme::ACCENT_FROM, 0);
    g.line(g.r(560, 70, W - 28 - 560, 28), g.f.small, &format!("{} shown of {} \u{b7} {} set in this profile", list.len(), total, set), theme::DIM, DT_RIGHT);
    // The tools: filter, only the set ones, add one of your own.
    let filter = if ui.efilter.is_empty() { "Filter\u{2026}".to_owned() } else { format!("Filter: {}", ui.efilter) };
    g.button(g.r(28, 108, 300, 36), &filter, Action::EnvFilter, false, true);
    g.button(g.r(336, 108, 120, 36), "Clear", Action::EnvFilterClear, false, !ui.efilter.is_empty());
    g.button(g.r(464, 108, 190, 36), if ui.eonly { "Only set: ON" } else { "Only set: OFF" }, Action::EnvOnlySet, ui.eonly, true);
    g.button(g.r(662, 108, 190, 36), "Add variable\u{2026}", Action::EnvAdd, false, ui.current().is_some());
    g.button(g.r(860, 108, W - 28 - 860, 36), "Clear all", Action::EnvClearAll, false, set > 0);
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
        match &row.value {
            Some(v) => {
                g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(8), ..pill }, g.f.body, v, theme::VALUE, DT_END_ELLIPSIS);
                let x = g.r(W - 28 - 14 - 44, y + 10, 38, 34);
                let ca = Action::EnvClear(i);
                g.round(x, 8, Some(if g.hovered(ca) { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(theme::BORDER));
                g.line(x, g.f.bold, "\u{d7}", theme::MARK, DT_CENTER);
                g.hit(clipped(x), ca);
            }
            None => g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(8), ..pill }, g.f.body, "unset", theme::DIM, 0),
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

/// A valid variable name: `LARP_` and upper-case letters, digits, underscores.
pub(super) fn valid_name(name: &str) -> bool {
    name.len() > 5 && name.starts_with("LARP_") && name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

/// "NAME=value" or "NAME" (then 1), as the Add box takes it.
pub(super) fn parse_added(text: &str) -> Option<(String, String)> {
    let (name, value) = text.split_once('=').map_or((text, "1"), |(n, v)| (n, v));
    let name = name.trim().to_ascii_uppercase();
    let value = value.trim();
    (valid_name(&name) && !value.is_empty()).then(|| (name, value.to_owned()))
}

pub(super) fn edit_row(hwnd: HWND, i: usize) {
    let Some(Some((name, hint, initial))) = with_ui(|ui| {
        rows(ui).get(i).map(|r| {
            let mut hint = String::new();
            if !r.values.is_empty() {
                hint = format!("values: {}", r.values);
            }
            if !r.default.is_empty() {
                hint = format!("{hint} (default {})", r.default);
            }
            (r.name.clone(), hint, r.value.clone().unwrap_or_default())
        })
    }) else {
        return;
    };
    let label = if hint.trim().is_empty() { "Value (set it to 0 or 1 for a switch):".to_owned() } else { hint.trim().to_owned() };
    let Some(value) = ask(hwnd, &name, &label, &initial, false) else { return };
    with_ui(|ui| {
        if let Some(sel) = ui.sel {
            ui.profiles[sel].profile.env.insert(name, value);
            ui.save_current();
        }
    });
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
    let Some(text) = ask(hwnd, "Add variable", "NAME or NAME=value (LARP_ and capitals; no value means 1):", "LARP_", false) else { return };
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
            with_ui(|ui| ui.say("Not a variable: write LARP_NAME or LARP_NAME=value", false));
        }
    }
}

pub(super) fn filter(hwnd: HWND) {
    let now = with_ui(|ui| ui.efilter.clone()).unwrap_or_default();
    if let Some(text) = ask(hwnd, "Filter", "Show the variables whose name, group or text has:", &now, false) {
        with_ui(|ui| {
            ui.efilter = text;
            ui.escroll = 0;
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn added_variables_are_checked() {
        assert_eq!(parse_added("larp_foo=2"), Some(("LARP_FOO".to_owned(), "2".to_owned())));
        assert_eq!(parse_added(" LARP_BAR "), Some(("LARP_BAR".to_owned(), "1".to_owned())));
        assert_eq!(parse_added("PATH=x"), None);
        assert_eq!(parse_added("LARP_=1"), None);
        assert_eq!(parse_added("LARP_A B=1"), None);
        assert_eq!(parse_added("LARP_A="), None);
    }
}
