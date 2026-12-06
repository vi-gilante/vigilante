//! The PROFILES page: the list, the four buttons, the selected profile.

use super::*;

pub(super) fn page_profiles(g: &mut G, ui: &mut Ui) {
    g.line(g.r(28, 66, 400, 36), g.f.title, "Profiles", theme::ACCENT_FROM, 0);
    let (ly, lh, row) = (110, H - FOOT - 110 - 12, 52);
    let max = (ui.profiles.len() as i32 * row - lh).max(0);
    ui.pscroll = ui.pscroll.clamp(0, max);
    let area = g.r(28, ly, 440, lh);
    let rgn = g.clip(area);
    let order = ui.tree_order();
    for (pos, &(n, depth)) in order.iter().enumerate() {
        let s = &ui.profiles[n];
        let y = ly + pos as i32 * row - ui.pscroll;
        if y + row < ly || y > ly + lh {
            continue;
        }
        let r = g.r(28, y, 440, row - 6);
        let on = ui.sel == Some(n);
        let a = Action::ProfSel(n);
        g.round(r, 8, Some(if on { theme::SELECTED_BAND } else { theme::TITLE_BAND }), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
        if on {
            let bar = RECT { left: r.left + 1, top: r.top + g.s(8), right: r.left + g.s(5), bottom: r.bottom - g.s(8) };
            g.grad(bar, theme::ACCENT_FROM, theme::ACCENT_TO, true);
        }
        let indent = g.s(22) * depth as i32;
        let name = if depth > 0 { format!("\u{21b3} {}", s.profile.name) } else { s.profile.name.clone() };
        let note = match &s.base {
            Some(b) => {
                let n = s.profile.overrides_vs(b);
                format!("{n} override{}", if n == 1 { "" } else { "s" })
            }
            None => String::new(),
        };
        let note_w = if note.is_empty() { 0 } else { g.s(110) };
        g.line(RECT { left: r.left + g.s(20) + indent, right: r.right - g.s(12) - note_w, ..r }, g.f.bold, &name, theme::MARK, DT_END_ELLIPSIS);
        if !note.is_empty() {
            g.line(RECT { right: r.right - g.s(14), ..r }, g.f.small, &note, theme::DIM, DT_RIGHT);
        }
        g.hit(RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r }, a);
    }
    g.unclip(rgn);
    let has = ui.current().is_some();
    // A Default profile ships with the launcher: it can be duplicated, not renamed or deleted.
    let editable = has && !ui.current().is_some_and(|s| s.profile.default);
    g.button(g.r(500, 110, 210, 46), "New", Action::New, true, true);
    g.button(g.r(500, 166, 210, 46), "Rename", Action::Rename, false, editable);
    g.button(g.r(500, 222, 210, 46), "Duplicate", Action::Duplicate, false, has);
    g.button(g.r(500, 278, 210, 46), "Delete", Action::Delete, false, editable);
    g.button(g.r(500, 334, 210, 46), "Import…", Action::Import, false, true);
    g.button(g.r(500, 390, 210, 46), "Export…", Action::Export, false, has);
    g.button(g.r(740, 340, 230, 46), "New from this", Action::ProfDerive, false, has);
    g.button(g.r(980, 340, W - 28 - 980, 46), "Change base…", Action::ProfRebase, false, editable);
    let derived = ui.current().is_some_and(|s| s.profile.base.is_some());
    g.button(g.r(740, 396, 230, 46), "Make standalone", Action::ProfStandalone, false, editable && derived);
    g.round(g.r(740, 110, W - 28 - 740, 214), 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    let Some(s) = ui.current() else {
        g.line(g.r(760, 124, 300, 26), g.f.small, "No profile yet. Make one with New.", theme::DIM, 0);
        return;
    };
    let p = &s.profile;
    let (console, mode) = ui.target_summary();
    g.line(g.r(760, 124, 300, 26), g.f.small, "SELECTED", theme::ACCENT_FROM, 0);
    g.line(g.r(760, 150, 320, 30), g.f.bold, &p.name, theme::MARK, 0);
    let file = s.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lines = [
        match (&p.base, &s.base) {
            (Some(b), Some(base)) => format!("Based on: {b} \u{b7} {} overrides", p.overrides_vs(base)),
            (Some(b), None) => format!("Base \"{b}\" not found: last values kept"),
            _ => format!("{} picture settings, {} start options, {} controls, {} variables", p.settings.len(), p.menu.len(), p.controls.len(), p.env.len()),
        },
        format!("Target: {console} \u{b7} {mode}"),
        format!("Upscaler: {}", ui.render_summary()),
        format!("File: profiles/{file}"),
    ];
    for (n, l) in lines.iter().enumerate() {
        g.line(g.r(760, 188 + n as i32 * 28, W - 28 - 760 - 16, 24), g.f.small, l, theme::TEXT, 0);
    }
    if s.profile.default || super::super::profile::is_shipped(&s.path) {
        g.line(g.r(760, 300, W - 28 - 760 - 16, 22), g.f.small, "Default profile: replaced at every update, cannot be renamed or deleted. Duplicate it to keep changes.", theme::ACCENT_FROM, 0);
    }
}
