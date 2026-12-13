//! The SETTINGS page: the groups on the left with the help panel under
//! them, the rows of the chosen group on the right, a summary at the foot.

use super::chrome::PINK2;
use super::*;

/// The sidebar's rows: where the first starts, how far apart they are, how tall (before scaling).
const SIDE_TOP: i32 = 70;
const SIDE_PITCH: i32 = 44;
const SIDE_H: i32 = 40;

fn sidebar(g: &mut G, ui: &Ui) {
    for (n, grp) in ui.groups.iter().enumerate() {
        let r = g.r(28, SIDE_TOP + n as i32 * SIDE_PITCH, 250, SIDE_H);
        let on = ui.group == n;
        let a = Action::Group(n);
        if on || g.hovered(a) {
            let fill = if on { theme::SELECTED_BAND } else { theme::TITLE_BAND };
            g.item(r, 8, fill, fill);
        }
        if on {
            g.stripe(r);
        }
        // A new group carries a small pink pill left of its count.
        let mut name_right = r.right - g.s(50);
        if grp.new {
            let pill = RECT { left: r.right - g.s(46) - g.s(38), top: r.top + g.s(11), right: r.right - g.s(46), bottom: r.bottom - g.s(11) };
            g.grad_round(pill, 7, theme::ACCENT_FROM, PINK2);
            g.line(pill, g.f.small, "NEW", (255, 255, 255), DT_CENTER);
            name_right = pill.left - g.s(6);
        }
        g.line(RECT { left: r.left + g.s(18), right: name_right, ..r }, g.f.body, grp.name, if on { theme::MARK } else { theme::TEXT }, 0);
        g.line(RECT { right: r.right - g.s(14), ..r }, g.f.small, &grp.items.len().to_string(), theme::DIM, DT_RIGHT);
        g.hit(r, a);
    }
    // The help panel under the last group: the option the pointer was last on.
    let top = (SIDE_TOP + ui.groups.len() as i32 * SIDE_PITCH + 6).max(330);
    let help = g.r(28, top, 250, H - FOOT - top - 12);
    g.round(help, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(44, top + 12, 218, 20), g.f.small, "HELP", theme::ACCENT_FROM, 0);
    let focus = ui.focus.and_then(|(gi, i)| ui.groups.get(gi).and_then(|x| x.items.get(i).map(|item| (x.label(*item), item.about()))));
    if let Some((label, about)) = focus {
        g.line(g.r(44, top + 36, 218, 24), g.f.bold, label, theme::MARK, 0);
        g.text(g.r(44, top + 66, 218, H - FOOT - (top + 66) - 24), about, g.f.small, theme::TEXT, DT_WORDBREAK);
    } else {
        g.text(g.r(44, top + 36, 218, 120), "Point at an option to read what it does.", g.f.small, theme::DIM, DT_WORDBREAK);
    }
}

/// The width of a row's drop-down: the upscaler mode of Basics carries a render size in its words.
fn drop_w(item: Item, basics: bool) -> i32 {
    if basics && item.key() == Some("upscaler_mode") { 310 } else { 230 }
}

/// A row's control on the right: an OFF/ON switch or a drop-down. `basics` is whether the row is in the
/// Basics group (its drop-downs may say more than the original's), `card` the card the game runs on.
fn control(g: &mut G, item: Item, p: &Profile, (gi, i): (usize, usize), y: i32, right: i32, area: RECT, basics: bool, card: Option<&vg_gpu::adapters::Adapter>) {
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
    let dw = drop_w(item, basics);
    let dr = g.r(right - dw, y + 16, dw, 36);
    let a = if item == Item::Bindings { Action::Bindings(gi, i) } else { Action::Drop(gi, i) };
    g.round(dr, 8, Some(theme::BACKGROUND), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
    let is_default = matches!(item, Item::Setting(_)) && item.current(p) == 0;
    let text = RECT { left: dr.left + g.s(14), right: dr.right - g.s(34), ..dr };
    g.line(text, g.f.body, &item.shown_in(basics, p, card), if is_default { theme::DIM } else { theme::VALUE }, 0);
    g.line(RECT { right: dr.right - g.s(12), ..dr }, g.f.small, if item == Item::Bindings { "Edit" } else { "\u{25be}" }, theme::DIM, DT_RIGHT);
    g.hit(clipped(dr), a);
}

/// The Basics memory row: what is suggested for this PC and the button that applies it. Drawing it
/// changes nothing; only the button's click does.
fn recommend_row(g: &mut G, ui: &Ui, p: &Profile, y: i32, cx: i32, cwid: i32, area: RECT) {
    use super::super::detect;
    let preset = ui.memory_preset();
    let label_w = cwid - 330;
    let (title, about, enabled) = match &preset {
        Some(pr) => {
            // English whole sentences with the values in: the launcher's tables match them by their pieces.
            let mb = |v: &str| if v.is_empty() { "default".to_owned() } else { format!("{v} MB") };
            let card = ui.card().and_then(|c| c.memory_mib).map_or_else(|| "unknown".to_owned(), detect::gb);
            let ram = ui.ram_mib.map_or_else(|| "unknown".to_owned(), detect::gb);
            let have = detect::matches(p, pr);
            let about = if have { "This profile has these values already.".to_owned() } else { format!("Streaming {} \u{b7} card {} (card {} \u{b7} RAM {}). Suggestion only: press Apply preset to use it.", mb(pr.stream), mb(pr.card), card, ram) };
            (format!("Recommended for this PC: {}", pr.name), about, !have)
        }
        None => ("Recommended for this PC: not known".to_owned(), "The card's memory could not be read, so no preset is suggested.".to_owned(), false),
    };
    g.line(g.r(cx + 14, y + 12, label_w, 24), g.f.bold, &title, theme::MARK, 0);
    g.line(g.r(cx + 14, y + 38, label_w, 22), g.f.small, &about, theme::DIM, DT_END_ELLIPSIS);
    let btn = g.r(cx + cwid - 30 - 150, y + 16, 150, 36);
    let before = g.hits.len();
    g.button(btn, "Apply preset", Action::ApplyPreset, true, enabled);
    // The button's click place stays inside the rows' area, like the other controls'.
    if g.hits.len() > before
        && let Some((r, a)) = g.hits.pop()
    {
        let r = RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
        if r.bottom > r.top {
            g.hit(r, a);
        }
    }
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
    let basics = ui.groups[gi].is_basics();
    // A derived profile: what it overrides, or every option.
    let pair = ui.current().and_then(|s| s.base.as_ref().map(|b| (s.profile.clone(), b.clone())));
    let only = ui.only_over && pair.is_some();
    let visible: Vec<usize> = (0..items.len()).filter(|&i| !only || pair.as_ref().is_some_and(|(p, b)| items[i].differs(p, b))).collect();
    // Rows keep ROW_H; a group with section titles (Basics) adds their height between the sections.
    let placed = ui.groups[gi].place(&visible, ROW_H);
    let total = placed.total + if extra { HEAP_H } else { 0 };
    let max = (total - rh).max(0);
    ui.scroll[gi] = ui.scroll[gi].clamp(0, max);
    let off = ui.scroll[gi];
    let area = g.r(cx, ry, cwid, rh);
    let profile = ui.current().map(|s| s.profile.clone());
    let base = ui.current().and_then(|s| s.base.clone());
    let card = ui.card().cloned();
    let rgn = g.clip(area);
    for (at, title) in &placed.heads {
        let y = ry + at - off;
        if y + layout::HEAD_H >= ry && y <= ry + rh {
            g.line(g.r(cx + 14, y + 10, cwid - 60, 20), g.f.small, &super::super::i18n::tr(title).to_uppercase(), theme::ACCENT_FROM, 0);
        }
    }
    for (n, &i) in visible.iter().enumerate() {
        let item = &items[i];
        let y = ry + placed.rows[n] - off + if extra { HEAP_H } else { 0 };
        if y + ROW_H < ry || y > ry + rh {
            continue;
        }
        let row = g.r(cx, y, cwid - 14, ROW_H);
        g.hit(RECT { top: row.top.max(area.top), bottom: row.bottom.min(area.bottom), ..row }, Action::Row(gi, i));
        if ui.focus == Some((gi, i)) {
            g.round(row, 8, Some((24, 18, 40)), None);
        }
        g.fill(RECT { top: row.bottom - 1, ..row }, theme::RULE);
        if *item == Item::Recommend {
            if let Some(p) = &profile {
                recommend_row(g, ui, p, y, cx, cwid, area);
            }
            continue;
        }
        let label_w = (if base.is_some() { cwid - 500 } else { cwid - 330 }) - (drop_w(*item, basics) - 230);
        let label = ui.groups[gi].label(*item);
        g.line(g.r(cx + 14, y + 12, label_w, 24), g.f.bold, label, theme::MARK, 0);
        // A Basics row says where its original is, and the words take you there.
        if basics && let Some(home) = layout::home_group(&ui.groups, *item) {
            let at = cx + 14 + g.width(g.f.bold, label) + 12;
            let a = Action::Group(home);
            let tag = format!("also in {}", ui.groups[home].name);
            let r = g.r(at, y + 12, (label_w - (at - cx - 14)).max(0), 24);
            let w = g.width(g.f.small, &tag);
            let hot = g.hovered(a);
            g.line(r, g.f.small, &tag, if hot { theme::ACCENT_FROM } else { theme::DIM }, 0);
            let click = RECT { right: r.left + g.s(w + 4), top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
            if click.right > click.left && click.bottom > click.top {
                g.hit(click, a);
            }
        }
        match profile.as_ref().filter(|p| ui.mfg_hint(*item, p)) {
            // On, and nothing for it to load: say where the file comes from, in the row itself.
            Some(_) => g.line(g.r(cx + 14, y + 38, label_w, 22), g.f.small, "Not installed yet: the SETUP page downloads MFG Unlocker.", theme::FIXED, DT_END_ELLIPSIS),
            None => g.line(g.r(cx + 14, y + 38, label_w, 22), g.f.small, item.about(), theme::DIM, DT_END_ELLIPSIS),
        }
        if let Some(p) = &profile {
            control(g, *item, p, (gi, i), y, cx + cwid - 30, area, basics, card.as_ref());
            if let Some(b) = &base {
                // Where this value comes from: the base, or an override that can go back to it.
                let right = cx + cwid - 30 - if item.switch().is_some() { 150 } else { drop_w(*item, basics) } - 14;
                if item.differs(p, b) {
                    let a = Action::ResetRow(gi, i);
                    let chip = g.r(right - 112, y + 10, 112, 24);
                    g.round(chip, 8, Some(theme::SELECTED_BAND), Some(if g.hovered(a) { (255, 255, 255) } else { theme::ACCENT_FROM }));
                    g.line(chip, g.f.small, "override \u{21ba}", theme::ACCENT_FROM, DT_CENTER);
                    g.hit(RECT { top: chip.top.max(area.top), bottom: chip.bottom.min(area.bottom), ..chip }, a);
                    g.line(g.r(right - 190, y + 38, 190, 20), g.f.small, &format!("base: {}", item.shown_in(basics, b, card.as_ref())), theme::DIM, DT_RIGHT | DT_END_ELLIPSIS);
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

/// The box at the foot: output, render target, frame generation, cache.
fn summary(g: &mut G, ui: &Ui, cx: i32, cwid: i32) {
    let sy = H - FOOT - 86;
    g.round(g.r(cx, sy, cwid, 74), 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    let col = (cwid - 20) / 4;
    let cache = ui.cache.split(" \u{b7} ").next().unwrap_or("").to_owned();
    for (n, (label, value)) in [("Output", ui.output_summary()), ("Render target", ui.render_summary()), ("Frame generation", ui.frame_generation_summary()), ("Cache", cache)].iter().enumerate() {
        let x = cx + 20 + n as i32 * col;
        g.line(g.r(x, sy + 10, col - 10, 20), g.f.small, &super::super::i18n::tr(label).to_uppercase(), theme::ACCENT_FROM, 0);
        g.line(g.r(x, sy + 34, col - 10, 28), g.f.bold, value, theme::MARK, 0);
    }
}
