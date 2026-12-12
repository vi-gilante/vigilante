//! The SETTINGS page: the groups on the left with the help panel under
//! them, the rows of the chosen group on the right, a summary at the foot.

use super::chrome::PINK2;
use super::*;

fn sidebar(g: &mut G, ui: &Ui) {
    for (n, grp) in ui.groups.iter().enumerate() {
        let r = g.r(28, 70 + n as i32 * 50, 250, 46);
        let on = ui.group == n;
        let a = Action::Group(n);
        if on || g.hovered(a) {
            let fill = if on { theme::SELECTED_BAND } else { theme::TITLE_BAND };
            g.item(r, 8, fill, fill);
        }
        if on {
            g.stripe(r);
        }
        g.line(RECT { left: r.left + g.s(18), right: r.right - g.s(50), ..r }, g.f.body, grp.name, if on { theme::MARK } else { theme::TEXT }, 0);
        g.line(RECT { right: r.right - g.s(14), ..r }, g.f.small, &grp.items.len().to_string(), theme::DIM, DT_RIGHT);
        g.hit(r, a);
    }
    // The help panel: the option the pointer was last on.
    let help = g.r(28, 330, 250, H - FOOT - 330 - 12);
    g.round(help, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(44, 342, 218, 20), g.f.small, "HELP", theme::ACCENT_FROM, 0);
    let focus = ui.focus.and_then(|(gi, i)| ui.groups.get(gi).and_then(|x| x.items.get(i)).copied());
    if let Some(item) = focus {
        g.line(g.r(44, 366, 218, 24), g.f.bold, item.label(), theme::MARK, 0);
        g.text(g.r(44, 396, 218, H - FOOT - 396 - 24), item.about(), g.f.small, theme::TEXT, DT_WORDBREAK);
    } else {
        g.text(g.r(44, 366, 218, 120), "Point at an option to read what it does.", g.f.small, theme::DIM, DT_WORDBREAK);
    }
}

/// A row's control on the right: an OFF/ON switch or a drop-down.
fn control(g: &mut G, item: Item, p: &Profile, (gi, i): (usize, usize), y: i32, right: i32, area: RECT) {
    let clipped = |r: RECT| RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
    if let Some((_, on_i)) = item.switch() {
        let sw = g.r(right - 150, y + 16, 150, 36);
        let on = item.current(p) == on_i;
        g.round(sw, 8, Some(theme::BACKGROUND), Some(theme::BORDER));
        let half = (sw.right - sw.left) / 2;
        let (l, r) = (RECT { right: sw.left + half, ..sw }, RECT { left: sw.left + half, ..sw });
        let lit = if on { r } else { l };
        g.grad_round(RECT { left: lit.left + 2, top: lit.top + 2, right: lit.right - 2, bottom: lit.bottom - 2 }, 6, theme::ACCENT_FROM, PINK2);
        g.line(l, g.f.bold, "OFF", if on { theme::DIM } else { (255, 255, 255) }, DT_CENTER);
        g.line(r, g.f.bold, "ON", if on { (255, 255, 255) } else { theme::DIM }, DT_CENTER);
        for (rect, to_on) in [(l, false), (r, true)] {
            g.hit(clipped(rect), Action::Seg(gi, i, to_on));
        }
        return;
    }
    let dr = g.r(right - 230, y + 16, 230, 36);
    let a = if item == Item::Bindings { Action::Bindings(gi, i) } else { Action::Drop(gi, i) };
    g.round(dr, 8, Some(theme::BACKGROUND), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
    let is_default = matches!(item, Item::Setting(_)) && item.current(p) == 0;
    let text = RECT { left: dr.left + g.s(14), right: dr.right - g.s(34), ..dr };
    g.line(text, g.f.body, &item.shown(p), if is_default { theme::DIM } else { theme::VALUE }, 0);
    g.line(RECT { right: dr.right - g.s(12), ..dr }, g.f.small, if item == Item::Bindings { "Edit" } else { "\u{25be}" }, theme::DIM, DT_RIGHT);
    g.hit(clipped(dr), a);
}

pub(super) fn page_settings(g: &mut G, ui: &mut Ui) {
    sidebar(g, ui);
    let gi = ui.group.min(ui.groups.len() - 1);
    let items = ui.groups[gi].items.clone();
    let (cx, cwid) = (300, W - 28 - 300);
    g.line(g.r(cx, 66, 520, 36), g.f.title, ui.groups[gi].name, theme::ACCENT_FROM, 0);
    match ui.current() {
        Some(s) if s.base.is_some() => {
            // The strip: where the values come from, and the filter.
            let (p, b) = (&s.profile, s.base.as_ref().expect("checked"));
            let count = p.overrides_vs(b);
            let name = s.profile.base.clone().unwrap_or_default();
            let (on, a) = (ui.only_over, Action::OverrideFilter);
            let pill = g.r(cx + cwid - 118, 70, 118, 28);
            g.round(pill, 8, Some(if on { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(if on || g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
            g.line(pill, g.f.small, &if on { format!("Overrides ({count})") } else { format!("All options ({})", items.len()) }, if on { theme::ACCENT_FROM } else { theme::TEXT }, DT_CENTER);
            g.hit(pill, a);
            g.line(g.r(cx + 300, 74, cwid - 300 - 128, 22), g.f.small, &format!("Based on {name} \u{b7} {count} override{}", if count == 1 { "" } else { "s" }), theme::ACCENT_FROM, DT_RIGHT | DT_END_ELLIPSIS);
        }
        Some(s) if s.profile.base.is_some() => {
            let name = s.profile.base.clone().unwrap_or_default();
            g.line(g.r(cx + 300, 74, cwid - 300, 22), g.f.small, &format!("Base \"{name}\" not found: its last values are kept"), theme::LATER, DT_RIGHT | DT_END_ELLIPSIS);
        }
        _ => g.line(g.r(cx + cwid - 200, 66, 200, 36), g.f.small, &format!("{} options", items.len()), theme::DIM, DT_RIGHT),
    }
    let (ry, rh) = (110, H - FOOT - 110 - 96);
    let extra = ui.groups[gi].name == "Game & Cache";
    // A derived profile: what it overrides, or every option.
    let pair = ui.current().and_then(|s| s.base.as_ref().map(|b| (s.profile.clone(), b.clone())));
    let only = ui.only_over && pair.is_some();
    let visible: Vec<usize> = (0..items.len()).filter(|&i| !only || pair.as_ref().is_some_and(|(p, b)| items[i].differs(p, b))).collect();
    let total = visible.len() as i32 * ROW_H + if extra { HEAP_H } else { 0 };
    let max = (total - rh).max(0);
    ui.scroll[gi] = ui.scroll[gi].clamp(0, max);
    let off = ui.scroll[gi];
    let area = g.r(cx, ry, cwid, rh);
    let profile = ui.current().map(|s| s.profile.clone());
    let base = ui.current().and_then(|s| s.base.clone());
    let rgn = g.clip(area);
    for (n, &i) in visible.iter().enumerate() {
        let item = &items[i];
        let y = ry + n as i32 * ROW_H - off + if extra { HEAP_H } else { 0 };
        if y + ROW_H < ry || y > ry + rh {
            continue;
        }
        let row = g.r(cx, y, cwid - 14, ROW_H);
        g.hit(RECT { top: row.top.max(area.top), bottom: row.bottom.min(area.bottom), ..row }, Action::Row(gi, i));
        if ui.focus == Some((gi, i)) {
            g.round(row, 8, Some((24, 18, 40)), None);
        }
        g.fill(RECT { top: row.bottom - 1, ..row }, theme::RULE);
        let label_w = if base.is_some() { cwid - 500 } else { cwid - 330 };
        g.line(g.r(cx + 14, y + 12, label_w, 24), g.f.bold, item.label(), theme::MARK, 0);
        match profile.as_ref().filter(|p| ui.mfg_hint(*item, p)) {
            // On, and nothing for it to load: say where the file comes from, in the row itself.
            Some(_) => g.line(g.r(cx + 14, y + 38, label_w, 22), g.f.small, "Not installed yet: the SETUP page downloads MFG Unlocker.", theme::FIXED, DT_END_ELLIPSIS),
            None => g.line(g.r(cx + 14, y + 38, label_w, 22), g.f.small, item.about(), theme::DIM, DT_END_ELLIPSIS),
        }
        if let Some(p) = &profile {
            control(g, *item, p, (gi, i), y, cx + cwid - 30, area);
            if let Some(b) = &base {
                // Where this value comes from: the base, or an override that can go back to it.
                let right = cx + cwid - 30 - if item.switch().is_some() { 150 } else { 230 } - 14;
                if item.differs(p, b) {
                    let a = Action::ResetRow(gi, i);
                    let chip = g.r(right - 112, y + 10, 112, 24);
                    g.round(chip, 8, Some(theme::SELECTED_BAND), Some(if g.hovered(a) { (255, 255, 255) } else { theme::ACCENT_FROM }));
                    g.line(chip, g.f.small, "override \u{21ba}", theme::ACCENT_FROM, DT_CENTER);
                    g.hit(RECT { top: chip.top.max(area.top), bottom: chip.bottom.min(area.bottom), ..chip }, a);
                    g.line(g.r(right - 190, y + 38, 190, 20), g.f.small, &format!("base: {}", item.shown(b)), theme::DIM, DT_RIGHT | DT_END_ELLIPSIS);
                } else {
                    g.line(g.r(right - 190, y + 24, 190, 20), g.f.small, "from base", theme::DIM, DT_RIGHT);
                }
            }
        }
    }
    if extra {
        heap_row(g, ui, ry - off, cx, cwid, area);
    }
    g.unclip(rgn);
    let view = View { first: off.into(), shown: rh.into(), total: (rh + max).into(), line: ROW_H.into() };
    let track = g.r(cx + cwid - wscroll::WIDTH, ry, wscroll::WIDTH, rh);
    wscroll::main_bar(g, ui, track, view);
    summary(g, ui, cx, cwid);
}

/// The box at the foot: output, render target, cache.
fn summary(g: &mut G, ui: &Ui, cx: i32, cwid: i32) {
    let sy = H - FOOT - 86;
    g.round(g.r(cx, sy, cwid, 74), 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    let col = (cwid - 20) / 3;
    let cache = ui.cache.split(" \u{b7} ").next().unwrap_or("").to_owned();
    for (n, (label, value)) in [("Output", ui.output_summary()), ("Render target", ui.render_summary()), ("Cache", cache)].iter().enumerate() {
        let x = cx + 20 + n as i32 * col;
        g.line(g.r(x, sy + 10, col - 10, 20), g.f.small, &super::super::i18n::tr(label).to_uppercase(), theme::ACCENT_FROM, 0);
        g.line(g.r(x, sy + 34, col - 10, 28), g.f.bold, value, theme::MARK, 0);
    }
}
