//! The MODS page: the mods on the left, the chosen one on the right with its switch, what it is,
//! who made it and its settings (`modlist.rs`).

use windows_sys::Win32::UI::Shell::ShellExecuteW;

use super::super::modlist::{self, Kind, MODS};
use super::chrome::PINK2;
use super::*;

/// A setting's row at most this high; with more settings than fit above the note, lower.
const ROW: i32 = 62;
const ROWS_Y: i32 = 236;

/// The row height for a mod with `n` settings (and its file row), so all stay above the note.
fn row_height(n: usize) -> i32 {
    let room = H - FOOT - 86 - 8 - ROWS_Y;
    (room / (n as i32 + 1)).min(ROW)
}

/// An OFF / ON switch of 150 by 36 at (x, y).
fn switch(g: &mut G, x: i32, y: i32, on: bool, enabled: bool, action: impl Fn(bool) -> Action) {
    let sw = g.r(x, y, 150, 36);
    g.round(sw, 8, Some(theme::BACKGROUND), Some(theme::BORDER));
    let half = (sw.right - sw.left) / 2;
    let (l, r) = (RECT { right: sw.left + half, ..sw }, RECT { left: sw.left + half, ..sw });
    let lit = if on { r } else { l };
    if enabled {
        g.grad_round(RECT { left: lit.left + 2, top: lit.top + 2, right: lit.right - 2, bottom: lit.bottom - 2 }, 6, theme::ACCENT_FROM, PINK2);
    }
    let ink = |this: bool| if enabled && this { (255, 255, 255) } else { theme::DIM };
    g.line(l, g.f.bold, "OFF", ink(!on), DT_CENTER);
    g.line(r, g.f.bold, "ON", ink(on), DT_CENTER);
    if enabled {
        g.hit(l, action(false));
        g.hit(r, action(true));
    }
}

pub(super) fn page_mods(g: &mut G, ui: &mut Ui) {
    let env = ui.current().map(|s| s.profile.env.clone());
    let chosen = ui.msel.min(MODS.len() - 1);
    for (n, m) in MODS.iter().enumerate() {
        let r = g.r(28, 70 + n as i32 * 50, 250, 46);
        let on = n == chosen;
        let a = Action::ModPick(n);
        if on || g.hovered(a) {
            let fill = if on { theme::SELECTED_BAND } else { theme::TITLE_BAND };
            g.item(r, 8, fill, fill);
        }
        if on {
            g.stripe(r);
        }
        let running = env.as_ref().is_some_and(|e| modlist::is_on(e, m));
        g.line(RECT { left: r.left + g.s(18), right: r.right - g.s(60), ..r }, g.f.body, m.name, if on { theme::MARK } else { theme::TEXT }, 0);
        g.line(RECT { right: r.right - g.s(14), ..r }, g.f.small, if running { "on" } else { "off" }, if running { theme::ACCENT_FROM } else { theme::DIM }, DT_RIGHT);
        g.hit(r, a);
    }
    let note = g.r(28, H - FOOT - 150, 250, 138);
    g.round(note, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.text(g.r(44, H - FOOT - 138, 218, 118), "Mods are built into VIgilante. Each is off until you switch it on, and is saved in the profile.", g.f.small, theme::DIM, DT_WORDBREAK);

    let m = &MODS[chosen];
    let (cx, cwid) = (300, W - 28 - 300);
    let running = env.as_ref().is_some_and(|e| modlist::is_on(e, m));
    g.line(g.r(cx, 66, 520, 36), g.f.title, m.name, theme::ACCENT_FROM, 0);
    switch(g, cx + cwid - 150, 66, running, env.is_some(), |to| Action::ModSwitch(chosen, to));
    g.text(g.r(cx, 112, cwid, 66), m.about, g.f.body, theme::TEXT, DT_WORDBREAK);
    let by = format!("By {} \u{b7} {} licence", m.author, m.licence);
    g.line(g.r(cx, 190, 600, 30), g.f.small, &by, theme::DIM, DT_END_ELLIPSIS);
    let link = g.r(cx + cwid - 360, 190, 360, 30);
    let a = Action::ModLink(chosen);
    g.line(link, g.f.small, m.link.trim_start_matches("https://"), if g.hovered(a) { theme::MARK } else { theme::ACCENT_FROM }, DT_RIGHT);
    g.hit(link, a);
    g.fill(g.r(cx, ROWS_Y - 8, cwid, 1), theme::RULE);

    let extra = usize::from(m.download);
    let row = row_height(m.settings.len() + extra);
    // The text and controls sit a little higher in a lower row.
    let d = ROW - row;
    if m.download {
        download_row(g, ui, chosen, cx, cwid, row, d);
    }
    for (i, s) in m.settings.iter().enumerate() {
        let y = ROWS_Y + (i + extra) as i32 * row;
        g.line(g.r(cx + 14, y + 8 - d * 2 / 3, cwid - 280, 24), g.f.bold, s.label, theme::MARK, 0);
        g.line(g.r(cx + 14, y + 34 - d * 5 / 6, cwid - 280, 22), g.f.small, s.about, theme::DIM, DT_END_ELLIPSIS);
        g.fill(g.r(cx, y + row - 1, cwid, 1), theme::RULE);
        let y = y - d / 2;
        let right = cx + cwid - 14;
        match s.kind {
            Kind::Switch { default } => {
                let on = env.as_ref().map_or(default, |e| modlist::switched(e, s));
                switch(g, right - 150, y + 13, on, env.is_some(), |to| Action::ModSet(chosen, i, to));
            }
            Kind::Choice { .. } | Kind::Named { .. } => {
                let (unset, options) = s.kind.options().unwrap_or(("", Vec::new()));
                let dr = g.r(right - 230, y + 13, 230, 36);
                let a = Action::ModDrop(chosen, i);
                g.round(dr, 8, Some(theme::BACKGROUND), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
                let value = env.as_ref().and_then(|e| e.get(s.env));
                let text = RECT { left: dr.left + g.s(14), right: dr.right - g.s(34), ..dr };
                let shown = value.map_or(unset, |v| options.iter().find(|o| o.0 == v.as_str()).map_or(v.as_str(), |o| o.1));
                g.line(text, g.f.body, shown, if value.is_some() { theme::VALUE } else { theme::DIM }, 0);
                g.line(RECT { right: dr.right - g.s(12), ..dr }, g.f.small, "\u{25be}", theme::DIM, DT_RIGHT);
                if env.is_some() {
                    g.hit(dr, a);
                }
            }
        }
    }
    if let Some((name, _)) = m.file {
        let y = ROWS_Y + (m.settings.len() + extra) as i32 * row;
        g.line(g.r(cx + 14, y + 8 - d * 2 / 3, cwid - 280, 24), g.f.bold, "Keys and the rest", theme::MARK, 0);
        g.line(g.r(cx + 14, y + 34 - d * 5 / 6, cwid - 280, 22), g.f.small, &format!("{name}, beside vigilante.exe, shared by all profiles. Saved changes apply in the running game."), theme::DIM, DT_END_ELLIPSIS);
        g.button(g.r(cx + cwid - 244, y + 13 - d / 2, 230, 36), &format!("Open {name}"), Action::ModFile(chosen), false, true);
    }

    let sy = H - FOOT - 86;
    g.round(g.r(cx, sy, cwid, 74), 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.text(g.r(cx + 20, sy + 14, cwid - 40, 52), m.takes_over, g.f.small, theme::TEXT, DT_WORDBREAK);
}

/// Changes the selected profile's `[env]` and saves it.
fn change(f: impl FnOnce(&mut std::collections::BTreeMap<String, String>)) {
    with_ui(|ui| {
        if let Some(sel) = ui.sel {
            f(&mut ui.profiles[sel].profile.env);
            ui.save_current();
        }
    });
}

pub(super) fn switch_mod(n: usize, on: bool) {
    if let Some(m) = MODS.get(n) {
        change(|env| modlist::set_on(env, m, on));
        if on {
            hint_after_switch(m);
        }
    }
}

/// What to say when a mod is switched on: VISE with no files yet (the game would start without it), and the
/// two mods that both hook the script thread.
fn hint_after_switch(m: &modlist::Mod) {
    use super::super::vise_install::Status;
    with_ui(|ui| {
        if m.download && ui.vise == Status::NotInstalled {
            ui.say("VISE is on, but not downloaded yet: press Get VISE below. Until then the game starts without it.", false);
        } else if let Some(env) = ui.current().map(|s| s.profile.env.clone()) {
            let on = |name: &str| MODS.iter().find(|x| x.name == name).is_some_and(|x| modlist::is_on(&env, x));
            if (m.name == "VISE" && on("Kerosene")) || (m.name == "Kerosene" && on("VISE")) {
                ui.say("VISE and Kerosene both hook the game's script thread: use one at a time.", false);
            }
        }
    });
}

/// The download row of a mod with a third-party download: what is in place, and the button.
fn download_row(g: &mut G, ui: &Ui, n: usize, cx: i32, cwid: i32, row: i32, d: i32) {
    use super::super::vise_install as vise;
    let y = ROWS_Y;
    g.line(g.r(cx + 14, y + 8 - d * 2 / 3, cwid - 280, 24), g.f.bold, "VISE files", theme::MARK, 0);
    let busy = ui.installing.is_some();
    let r = vise::row(&ui.vise, &vise_dir_text());
    let shown = if busy { ui.installing.clone().unwrap_or_default() } else { r.text };
    g.line(g.r(cx + 14, y + 34 - d * 5 / 6, cwid - 280, 22), g.f.small, &shown, if busy { theme::VALUE } else { theme::DIM }, DT_END_ELLIPSIS);
    g.fill(g.r(cx, y + row - 1, cwid, 1), theme::RULE);
    g.button(g.r(cx + cwid - 244, y + 13 - d / 2, 230, 36), r.label, Action::ModGet(n), r.accent, r.enabled && !busy);
}

fn vise_dir_text() -> String {
    crate::vise::root(crate::vise::local_dir().as_deref()).map_or_else(|| r"%LOCALAPPDATA%\VIgilante\vise".to_owned(), |p| p.display().to_string())
}

/// The button of a download row: ask first, then fetch on a thread of its own.
pub(super) fn get(hwnd: HWND, n: usize) {
    use super::super::vise_install as vise;
    if !MODS.get(n).is_some_and(|m| m.download) {
        return;
    }
    if with_ui(|ui| ui.installing.is_some()) != Some(false) {
        return;
    }
    let text = super::super::i18n::tr(&vise::confirm_text(&vise_dir_text())).into_owned();
    if super::msgbox::show(hwnd, &text, "VISE", 0x4 | 0x20) != 6 {
        return;
    }
    super::wsetup::start_vise(hwnd);
}


pub(super) fn switch_setting(n: usize, i: usize, on: bool) {
    if let Some(s) = MODS.get(n).and_then(|m| m.settings.get(i)) {
        change(|env| modlist::set_switch(env, s, on));
    }
}

pub(super) fn choose(hwnd: HWND, n: usize, i: usize) {
    let Some(s) = MODS.get(n).and_then(|m| m.settings.get(i)) else { return };
    let Some((unset, values)) = s.kind.options() else { return };
    if matches!(s.kind, Kind::Switch { .. }) {
        return;
    }
    let Some(Some((r, now))) = with_ui(|ui| {
        let r = ui.hits.iter().rev().find(|(_, a)| *a == Action::ModDrop(n, i)).map(|(r, _)| *r);
        r.map(|r| (r, ui.current().and_then(|s2| s2.profile.env.get(s.env).cloned())))
    }) else {
        return;
    };
    let mut items = vec![unset.to_owned()];
    items.extend(values.iter().map(|v| v.1.to_owned()));
    let checked = now.map_or(Some(0), |v| values.iter().position(|x| x.0 == v).map(|p| p + 1));
    let Some(picked) = drop_down(hwnd, r, &items, checked) else { return };
    change(|env| match picked.checked_sub(1).and_then(|p| values.get(p)) {
        Some(v) => {
            env.insert(s.env.to_owned(), v.0.to_owned());
        }
        None => {
            env.remove(s.env);
        }
    });
}

/// Opens an address or a file with what Windows has for it.
fn open(hwnd: HWND, target: &str) -> bool {
    let (verb, target) = (wide("open"), wide(target));
    // SAFETY: zero-ended strings that live through the call.
    unsafe { ShellExecuteW(hwnd, verb.as_ptr(), target.as_ptr(), null(), null(), SW_SHOWNORMAL) as usize > 32 }
}

pub(super) fn open_link(hwnd: HWND, n: usize) {
    let Some(m) = MODS.get(n) else { return };
    let done = open(hwnd, m.link);
    with_ui(|ui| {
        if done {
            ui.say(&format!("{}'s page is opening in your browser.", m.name), true);
        } else {
            ui.say(&format!("The browser did not open. The page is {}", m.link), false);
        }
    });
}

/// Opens the mod's settings file, writing the default first when there is none.
pub(super) fn open_file(hwnd: HWND, n: usize) {
    let Some((name, default)) = MODS.get(n).and_then(|m| m.file) else { return };
    let Some(path) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name))) else { return };
    if !path.is_file()
        && let Err(e) = std::fs::write(&path, default)
    {
        with_ui(|ui| ui.say(&format!("{name} was not written: {e}"), false));
        return;
    }
    if !open(hwnd, &path.to_string_lossy()) {
        with_ui(|ui| ui.say(&format!("Nothing opened {name}. It is beside vigilante.exe."), false));
    }
}
