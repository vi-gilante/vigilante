//! The PLAY page: the banner and the four cells.

use super::*;

/// The space around the two pills in the banner's bottom left corner, and their height (window units).
pub(super) const PILL_MARGIN: i32 = 26;
pub(super) const PILL_H: i32 = 36;

/// The graphics card chosen, as a pill on the banner (it opens the list of cards).
fn gpu_pill(g: &mut G, shown: &str, at: RECT) {
    g.round(at, 18, Some(theme::BACKGROUND), Some(if g.hovered(Action::GpuChip) { theme::ACCENT_FROM } else { theme::BORDER }));
    let dot = RECT { left: at.left + g.s(18), top: at.top + g.s(14), right: at.left + g.s(26), bottom: at.top + g.s(22) };
    g.round(dot, 4, Some(theme::NOW), None);
    g.line(RECT { left: at.left + g.s(38), right: at.right - g.s(40), ..at }, g.f.body, shown, theme::TEXT, 0);
    g.line(RECT { right: at.right - g.s(16), ..at }, g.f.small, "\u{25be}", theme::DIM, DT_RIGHT);
    g.hit(at, Action::GpuChip);
}

fn cell(g: &mut G, x: i32, y: i32, w: i32, h: i32, label: &str, value: &str, sub: &str, a: Action) {
    let r = g.r(x, y, w, h);
    let hot = g.hovered(a);
    g.round(r, 10, Some(theme::TITLE_BAND), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
    g.line(g.r(x + 18, y + 12, w - 36, 20), g.f.small, &super::super::i18n::tr(label).to_uppercase(), theme::ACCENT_FROM, 0);
    g.line(g.r(x + 18, y + 38, w - 36, 30), g.f.bold, value, theme::MARK, 0);
    g.line(g.r(x + 18, y + 72, w - 36, 22), g.f.small, sub, theme::DIM, 0);
    g.hit(r, a);
}

/// The corners of the banner, in window units: the picture's and its border's.
pub(super) const BANNER_RADIUS: i32 = 12;

/// The VIgilante picture at the size it is drawn, made again only when that changes.
fn draw_banner(g: &G, ui: &mut Ui, br: RECT) {
    // One pixel wider and taller than the rectangle: the border is drawn on its right and bottom too.
    let (pw, ph) = (br.right - br.left + 1, br.bottom - br.top + 1);
    if ui.banner.as_ref().is_none_or(|b| b.0 != pw || b.1 != ph) {
        ui.banner = Some((pw, ph, theme::cover(&theme::banner(), theme::BANNER_W, theme::BANNER_H, pw as usize, ph as usize)));
    }
    let Some((w, h, px)) = &ui.banner else { return };
    let radius = g.s(BANNER_RADIUS);
    if super::aa::round_picture(g.dc, br, radius, (px, *w, *h)) {
        return;
    }
    // Without GDI+: the same picture in a stair-stepped region.
    super::aa::plain_rounded_clip(g.dc, br, radius, || {
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: *w, biHeight: -*h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
        let bi = BITMAPINFO { bmiHeader: header, bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }] };
        // SAFETY: `px` holds w*h pixels and lives through the call.
        unsafe { SetDIBitsToDevice(g.dc, br.left, br.top, *w as u32, *h as u32, 0, 0, 0, *h as u32, px.as_ptr().cast(), &bi, DIB_RGB_COLORS) };
    });
}

pub(super) fn page_play(g: &mut G, ui: &mut Ui) {
    let dy = H - 720;
    // The warnings, when due, take the top of the space the banner and the log share.
    let mut drop = 0;
    if let Some(w) = super::super::vcredist::warning(&ui.runtime) {
        super::wruntime::warning(g, ui, &w, 70);
        drop += WARN_H + 10;
    }
    if let Some(w) = super::super::driver::warning(ui.card()) {
        strip(g, 70 + drop, &w.title, (w.detail, theme::TEXT), Some(("Open NVIDIA's driver page", Action::DriverPage, true)));
        drop += WARN_H + 10;
    }
    if super::heap::show_warning(ui.heap, ui.card()) {
        warning(g, ui, 70 + drop);
        drop += WARN_H + 10;
    }
    let (bx, by, bw, bh) = (28, 70 + drop, W - 56, 380 + dy - drop);
    let br = g.r(bx, by, bw, bh);
    if ui.show_log {
        super::wsaves::draw_log(g, ui, (bx, by, bw, bh));
    } else {
        draw_banner(g, ui, br);
        g.round(br, BANNER_RADIUS, None, Some(theme::BORDER));
    }
    // A log that was hidden comes back with a button on the banner, while there is one to show.
    if !ui.show_log && (ui.game.is_some() || !ui.log.is_empty()) {
        g.button(g.r(W - 28 - 20 - 120, by + 10, 120, 32), "Show log", Action::LogShow, false, true);
    }
    let name = ui.current().map_or("no profile".to_owned(), |s| s.profile.name.clone());
    // The two pills on the banner stack in its bottom left corner: the space to the left edge, to the
    // bottom edge and between them is the same (PILL_MARGIN).
    let shown_gpu = match ui.card().and_then(|c| ui.adapters.iter().position(|a| std::ptr::eq(a, c))) {
        Some(i) => ui.label(i),
        None => ui.gpu.clone(),
    };
    let pill_w = (g.width(g.f.small, &shown_gpu) + 60).clamp(360, 560).min(bw - 2 * PILL_MARGIN);
    let chip = g.r(bx + PILL_MARGIN, by + bh - PILL_MARGIN - PILL_H, pill_w, PILL_H);
    let hot = g.hovered(Action::ProfileChip);
    if !ui.show_log {
        gpu_pill(g, &shown_gpu, g.r(bx + PILL_MARGIN, by + bh - 2 * PILL_MARGIN - 2 * PILL_H, pill_w, PILL_H));
        g.round(chip, 18, Some(if hot { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(if hot { theme::MARK } else { theme::ACCENT_FROM }));
        g.line(RECT { left: chip.left + g.s(18), right: chip.right - g.s(40), ..chip }, g.f.body, &format!("Profile  {name}"), theme::MARK, 0);
        g.line(RECT { right: chip.right - g.s(16), ..chip }, g.f.small, "\u{25be}", theme::MARK, DT_RIGHT);
        g.hit(chip, Action::ProfileChip);
    }

    // About.
    let about = format!("VIgilante v{} \u{b7} GPL-3.0", env!("CARGO_PKG_VERSION"));
    let aw = g.width(g.f.small, &about);
    g.line(g.r(28, 592 + dy, aw + 8, 24), g.f.small, &about, theme::DIM, 0);
    // The button and the language box are as wide as their words (in the longest language too).
    let busy = ui.installing.is_some();
    let up_words = if busy { "Checking\u{2026}" } else { "Check for updates" };
    let up_w = (g.width(g.f.small, up_words) + 32).max(110);
    let up = g.r(28 + aw + 18, 591 + dy, up_w, 24);
    let uh = g.hovered(Action::UpdateCheck) && !busy;
    g.round(up, 12, Some(if uh { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(if uh { theme::ACCENT_FROM } else { theme::BORDER }));
    g.line(up, g.f.small, up_words, theme::MARK, DT_CENTER);
    if !busy {
        g.hit(up, Action::UpdateCheck);
    }
    // The language, after the update button.
    let code = super::super::i18n::saved();
    let lang_name = super::super::i18n::CHOICES.iter().find(|c| c.0 == code).map_or("", |c| c.1);
    let label = format!("{}: {}", super::super::i18n::tr("Language"), super::super::i18n::tr(lang_name));
    let lang_w = (g.width(g.f.small, &label) + 12 + 26 + 8).max(150);
    let lang = g.r(28 + aw + 18 + up_w + 10, 591 + dy, lang_w, 24);
    let lh = g.hovered(Action::LangDrop);
    g.round(lang, 12, Some(if lh { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(if lh { theme::ACCENT_FROM } else { theme::BORDER }));
    g.line(RECT { left: lang.left + g.s(12), right: lang.right - g.s(26), ..lang }, g.f.small, &label, theme::MARK, 0);
    g.line(RECT { right: lang.right - g.s(10), ..lang }, g.f.small, "▾", theme::DIM, DT_RIGHT);
    g.hit(lang, Action::LangDrop);
    // Skip the launcher next time.
    let check = |g: &mut G, y: i32, on: bool, a: Action, words: &str| {
        let sk = g.r(W - 28 - 400, y, 400, 24);
        let box_ = RECT { right: sk.left + g.s(18), top: sk.top + g.s(2), bottom: sk.top + g.s(20), ..sk };
        g.round(box_, 4, Some(theme::BACKGROUND), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
        if on {
            g.grad_round(RECT { left: box_.left + 3, top: box_.top + 3, right: box_.right - 3, bottom: box_.bottom - 3 }, 2, theme::ACCENT_FROM, super::chrome::PINK2);
        }
        g.line(RECT { left: box_.right + g.s(10), ..sk }, g.f.small, words, if on { theme::TEXT } else { theme::DIM }, 0);
        g.hit(sk, a);
    };
    let words = if ui.skip { "Skipped when the game starts \u{b7} the launcher opens it" } else { "Skip the launcher next time" };
    check(g, 578 + dy, ui.skip, Action::SkipLauncher, words);
    let keep = if ui.keep { "Stays open while the game runs \u{b7} live log here" } else { "Keep the launcher open while the game runs (live log)" };
    check(g, 604 + dy, ui.keep, Action::KeepOpen, keep);
    let (cy, ch, gap) = (462 + dy, 106, 12);
    let cw = (W - 56 - gap * 4) / 5;
    let custom = ui.current().map_or(0, |s| s.profile.settings.len() + s.profile.menu.len() + s.profile.controls.len());
    let (console, mode) = ui.target_summary();
    let (out, render) = (ui.output_summary(), ui.render_summary());
    let cache = ui.cache.clone();
    let plural = if custom == 1 { "" } else { "s" };
    cell(g, 28, cy, cw, ch, "Profile", &name, &format!("{custom} custom option{plural} \u{b7} click to switch"), Action::ProfileCell);
    cell(g, 28 + (cw + gap), cy, cw, ch, "Display & upscaling", &out, &format!("Upscaler: {render}"), Action::DisplayCell);
    let (c1, c2) = (cache.split(" \u{b7} ").next().unwrap_or(""), cache.split(" \u{b7} ").nth(1).unwrap_or(""));
    cell(g, 28 + (cw + gap) * 2, cy, cw, ch, "Shader & pipeline cache", c1, c2, Action::CacheCell);
    let warm = ui.current().is_some_and(|s| s.profile.menu.get("prewarm").is_some_and(|v| v == "1"));
    cell(g, 28 + (cw + gap) * 3, cy, cw, ch, "Pre-warm", if warm { "On" } else { "Off" }, if warm { "compiles before launch \u{b7} click to turn off" } else { "click to compile before launch" }, Action::PrewarmCell);
    cell(g, 28 + (cw + gap) * 4, cy, cw, ch, "Target", &console, &mode, Action::TargetCell);
}

/// The language dropdown: keeps the choice and uses it at once.
pub(super) fn choose_language(hwnd: HWND) {
    use super::super::i18n::{self, CHOICES};
    let Some(Some(r)) = with_ui(|ui| ui.hits.iter().rev().find(|(_, a)| *a == Action::LangDrop).map(|(r, _)| *r)) else { return };
    let items: Vec<String> = CHOICES.iter().map(|c| i18n::tr(c.1).into_owned()).collect();
    let now = i18n::saved();
    let checked = CHOICES.iter().position(|c| c.0 == now);
    if let Some(picked) = drop_down(hwnd, r, &items, checked) {
        i18n::save(CHOICES[picked].0);
    }
}
