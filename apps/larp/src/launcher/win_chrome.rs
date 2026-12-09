//! The painting of a frame, the top bar and the footer.

use super::*;

pub(super) const PINK2: Rgb = (214, 70, 210);
/// Where the first tab's word starts, and the space between two words (window units).
const TAB_FIRST: i32 = 216;
const TAB_GAP: i32 = 36;

/// Paints the whole window into a memory bitmap and copies it to `target`;
/// the places that react to the mouse are listed on the way.
pub(super) fn paint(ui: &mut Ui, target: HDC) {
    let k = ui.scale;
    let (pw, ph) = ((W as f32 * k).round() as i32, (H as f32 * k).round() as i32);
    let mut hits = std::mem::take(&mut ui.hits);
    hits.clear();
    ui.bar = None;
    // SAFETY: GDI objects made here live until freed at the end.
    unsafe {
        let dc = CreateCompatibleDC(target);
        let bmp = CreateCompatibleBitmap(target, pw, ph);
        let old = SelectObject(dc, bmp);
        {
            // The fonts are copied out so that the page functions can change the state.
            let fonts = Fonts { ..ui.fonts };
            let mut g = G { dc, k, f: &fonts, hits: &mut hits, hover: ui.hover };
            g.fill(RECT { left: 0, top: 0, right: pw, bottom: ph }, theme::BACKGROUND);
            match ui.page {
                Page::Play => page_play(&mut g, ui),
                Page::Settings => page_settings(&mut g, ui),
                Page::Mods => page_mods(&mut g, ui),
                Page::Profiles => page_profiles(&mut g, ui),
                Page::Saves => page_saves(&mut g, ui),
                Page::Setup => page_setup(&mut g, ui),
                Page::Advanced => page_advanced(&mut g, ui),
            }
            footer(&mut g, ui);
            top_bar(&mut g, ui);
            // The window's one-pixel edge.
            g.round(RECT { left: 0, top: 0, right: pw - 1, bottom: ph - 1 }, 0, None, Some(theme::BORDER));
        }
        BitBlt(target, 0, 0, pw, ph, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old);
        DeleteObject(bmp);
        DeleteDC(dc);
    }
    ui.hits = hits;
}

fn top_bar(g: &mut G, ui: &Ui) {
    g.fill(g.r(0, 0, W, TOP), theme::TITLE_BAND);
    g.grad(g.r(0, 0, W, 3), theme::ACCENT_FROM, theme::ACCENT_TO, false);
    let name_w = g.width(g.f.brand, "VIgilante");
    g.line(g.r(26, 6, name_w + 4, TOP - 6), g.f.brand, "VIgilante", theme::MARK, 0);
    g.line(g.r(26 + name_w + 10, 14, 150, TOP - 14), g.f.small, &format!("v{}", env!("CARGO_PKG_VERSION")), theme::DIM, 0);
    // The tabs follow each other by their ink, so the space between two words is the same
    // for every pair, and the line under the open one is as wide as its word.
    // A language with longer words closes the gaps up (down to 12) so the tabs stay left of the GPU chip.
    let chip_w = {
        let shown = match ui.card().and_then(|c| ui.adapters.iter().position(|a| std::ptr::eq(a, c))) {
            Some(i) => ui.label(i),
            None => ui.gpu.clone(),
        };
        (g.width(g.f.small, &shown) + 60).min(340)
    };
    let room = g.s(W - 100 - chip_w - 12 - 20 - 24 - TAB_FIRST);
    let inks: i32 = PAGES.iter().map(|(_, n)| g.ink(g.f.tab, n).1).sum();
    let gap = g.s(TAB_GAP).min(((room - inks) / (PAGES.len() as i32 - 1)).max(g.s(12)));
    let mut x = g.s(TAB_FIRST);
    for (page, name) in PAGES.iter() {
        let (lead, width) = g.ink(g.f.tab, name);
        let (top, bottom) = (g.s(3), g.s(TOP));
        let on = ui.page == *page;
        let hot = g.hovered(Action::Tab(*page));
        let text = RECT { left: x - lead, right: x - lead + g.pixels(g.f.tab, name) + g.s(4), top, bottom };
        g.text(text, name, g.f.tab, if on || hot { theme::MARK } else { theme::DIM }, DT_SINGLELINE | DT_VCENTER);
        if on {
            let bar = RECT { left: x, top: bottom - g.s(4), right: x + width, bottom: bottom - g.s(1) };
            g.grad(bar, theme::ACCENT_FROM, PINK2, false);
        }
        // The mouse takes half the space on each side too.
        g.hit(RECT { left: x - gap / 2, right: x + width + gap - gap / 2, top, bottom }, Action::Tab(*page));
        x += width + gap;
    }
    // The GPU chip, then minimise and close.
    let shown = match ui.card().and_then(|c| ui.adapters.iter().position(|a| std::ptr::eq(a, c))) {
        Some(i) => ui.label(i),
        None => ui.gpu.clone(),
    };
    let cw = (g.width(g.f.small, &shown) + 60).min(340);
    let chip = g.r(W - 100 - cw - 12, 14, cw, 30);
    g.round(chip, 15, Some(theme::BACKGROUND), Some(theme::BORDER));
    let dot = RECT { left: chip.left + g.s(12), top: chip.top + g.s(11), right: chip.left + g.s(20), bottom: chip.top + g.s(19) };
    g.round(dot, 4, Some(theme::NOW), None);
    // The font sits a little low in its line: lift the text so it is centred beside the dot.
    let label = RECT { left: chip.left + g.s(28), top: chip.top + g.s(1), right: chip.right - g.s(26), bottom: chip.bottom + g.s(1) };
    g.line(label, g.f.small, &shown, theme::TEXT, 0);
    let caret = RECT { left: chip.right - g.s(24), top: chip.top + g.s(1), right: chip.right - g.s(8), bottom: chip.bottom + g.s(1) };
    g.line(caret, g.f.small, "\u{25be}", theme::DIM, DT_CENTER);
    g.hit(chip, Action::GpuChip);
    for (n, (label, a)) in [("\u{2013}", Action::Minimize), ("\u{d7}", Action::Close)].iter().enumerate() {
        let r = g.r(W - 100 + n as i32 * 50, 3, 50, TOP - 3);
        if g.hovered(*a) {
            g.fill(r, if *a == Action::Close { theme::CLOSE_HOT } else { theme::SELECTED_BAND });
        }
        g.line(r, g.f.tab, label, theme::MARK, DT_CENTER);
        g.hit(r, *a);
    }
}

fn footer(g: &mut G, ui: &Ui) {
    let y = H - FOOT;
    g.fill(g.r(1, y, W - 2, FOOT - 1), theme::TITLE_BAND);
    g.fill(g.r(1, y, W - 2, 1), theme::RULE);
    let (text, ok) = ui.status();
    let c = if ok { theme::NOW } else { theme::FIXED };
    g.round(g.r(28, y + 20, 10, 10), 5, Some(c), None);
    g.line(g.r(48, y + 12, 600, 26), g.f.bold, &text, c, 0);
    let shown = if ui.title.is_empty() { "No title chosen. Click to browse.".to_owned() } else { format!("Title: {}", ui.title) };
    let r = g.r(28, y + 42, 700, 24);
    g.line(r, g.f.small, &shown, if g.hovered(Action::Browse) { theme::MARK } else { theme::DIM }, 0);
    g.hit(r, Action::Browse);
    let ready = ui.current().is_some() && !ui.title.is_empty();
    g.button(g.r(W - 28 - 270, y + 16, 270, 54), "LAUNCH", Action::Launch, true, ready);
}
