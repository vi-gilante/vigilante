//! The launcher kit's stories: every component in every state, painted by the launcher's own drawing code (`G` over a
//! GDI memory bitmap, GDI+ for the rounded shapes) at 100 % and 200 %, plus whole pages. Real rendering, not an
//! approximation: it is the code the window paints with.
//!
//! `VIGILANTE_UIKIT_DIR=<dir> cargo test -p vigilante --bin vigilante kit_stories` writes `<dir>/launcher/<id>.bmp`,
//! `stories.json` (what each picture shows) and `tokens.json`; `node tools/ui-kit.mjs` turns them into the compressed
//! PNGs and pages of `docs/ui-kit/`. Without the variable the stories are still painted (they must not panic).

use super::*;

const SCALES: [f32; 2] = [1.0, 2.0];

struct Made {
    id: String,
    component: &'static str,
    state: &'static str,
    w: i32,
    h: i32,
}

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// Paints `draw` on the window's ground into a bitmap `w` x `h` window units at each scale and keeps it as
/// `<component>-<state>[-2x].bmp`.
fn specimen(list: &mut Vec<Made>, component: &'static str, state: &'static str, (w, h): (i32, i32), hover: Option<Action>, draw: impl Fn(&mut G)) {
    for scale in SCALES {
        let (pw, ph) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
        let fonts = startup::fonts_at(scale);
        // SAFETY: GDI objects made, used and freed here.
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: pw, biHeight: ph, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
            let bi = BITMAPINFO { bmiHeader: header, bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }] };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!bmp.is_null() && !bits.is_null());
            let old = SelectObject(dc, bmp);
            {
                let mut hits = Vec::new();
                let mut g = G { dc, k: scale, f: &fonts, hits: &mut hits, hover };
                g.fill(RECT { left: 0, top: 0, right: pw, bottom: ph }, theme::BACKGROUND);
                draw(&mut g);
            }
            if crate::launcher::i18n::rtl() {
                aa::flip_dc(dc, pw, ph);
            }
            GdiFlush();
            if let Some(out) = std::env::var_os("VIGILANTE_UIKIT_DIR") {
                let dir = std::path::Path::new(&out).join("launcher");
                std::fs::create_dir_all(&dir).unwrap();
                let size = (pw * ph * 4) as usize;
                let mut file = Vec::with_capacity(54 + size);
                file.extend_from_slice(b"BM");
                file.extend_from_slice(&((54 + size) as u32).to_le_bytes());
                file.extend_from_slice(&[0; 4]);
                file.extend_from_slice(&54u32.to_le_bytes());
                file.extend_from_slice(std::slice::from_raw_parts((&raw const header).cast::<u8>(), 40));
                file.extend_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), size));
                let suffix = if scale > 1.0 { "-2x" } else { "" };
                std::fs::write(dir.join(format!("{}-{}{suffix}.bmp", slug(component), slug(state))), file).unwrap();
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
    }
    list.push(Made { id: format!("{}-{}", slug(component), slug(state)), component, state, w, h });
}

fn stories() -> Vec<Made> {
    let mut v = Vec::new();

    // Panel.
    specimen(&mut v, "Panel", "rest", (300, 100), None, |g| {
        g.panel(g.r(20, 16, 260, 68), theme::radius::PANEL);
        g.line(g.r(36, 30, 230, 20), g.f.bold, "A panel", theme::MARK, 0);
        g.line(g.r(36, 54, 230, 20), g.f.small, "Title band fill, border", theme::DIM, 0);
    });
    specimen(&mut v, "Panel", "hot", (300, 100), None, |g| {
        g.panel_hot(g.r(20, 16, 260, 68), theme::radius::PANEL, true);
        g.line(g.r(36, 30, 230, 20), g.f.bold, "Under the pointer", theme::MARK, 0);
        g.line(g.r(36, 54, 230, 20), g.f.small, "The outline turns pink", theme::DIM, 0);
    });

    // Buttons.
    specimen(&mut v, "Primary button", "rest and hot", (520, 70), Some(Action::Close), |g| {
        g.primary_button(g.r(20, 16, 220, 40), "LAUNCH", false);
        g.primary_button(g.r(260, 16, 220, 40), "LAUNCH", true);
    });
    specimen(&mut v, "Secondary button", "rest, hot and disabled", (700, 70), None, |g| {
        g.secondary_button(g.r(20, 16, 200, 40), "Rename", false, true);
        g.secondary_button(g.r(240, 16, 200, 40), "Rename", true, true);
        g.secondary_button(g.r(460, 16, 200, 40), "Rename", false, false);
    });

    // Toggle.
    specimen(&mut v, "Toggle", "off, on and disabled", (540, 70), None, |g| {
        g.switch(g.r(20, 16, 150, 36), false, true);
        g.switch(g.r(190, 16, 150, 36), true, true);
        g.switch(g.r(360, 16, 150, 36), true, false);
    });
    specimen(&mut v, "Checkbox", "off, on and hot", (300, 50), None, |g| {
        g.checkbox(g.r(20, 14, 18, 18), false, false);
        g.checkbox(g.r(110, 14, 18, 18), true, false);
        g.checkbox(g.r(200, 14, 18, 18), true, true);
    });

    // Field.
    specimen(&mut v, "Field", "search rest and focused", (560, 70), None, |g| {
        g.field(g.r(20, 16, 240, 36), theme::radius::CONTROL, false);
        g.line(g.r(34, 16, 200, 36), g.f.body, "Search variables\u{2026}", theme::DIM, 0);
        g.field(g.r(290, 16, 240, 36), theme::radius::CONTROL, true);
        g.line(g.r(304, 16, 200, 36), g.f.body, "VIGILANTE_AG", theme::MARK, 0);
    });
    specimen(&mut v, "Drop-down value", "default, changed and hot", (780, 70), None, |g| {
        g.dropdown_value(g.r(20, 16, 230, 36), false, "Automatic", false, "\u{25be}");
        g.dropdown_value(g.r(270, 16, 230, 36), false, "DLSS", true, "\u{25be}");
        g.dropdown_value(g.r(520, 16, 230, 36), true, "DLSS", true, "\u{25be}");
    });

    // Chip.
    specimen(&mut v, "Chip", "rest, chosen and hot", (620, 60), None, |g| {
        for (n, (words, fill, edge)) in [("All options (40)", false, false), ("Overrides (3)", true, true), ("All options (40)", false, true)].iter().enumerate() {
            let r = g.r(20 + n as i32 * 200, 14, 180, 28);
            g.chip(r, theme::radius::CONTROL, *fill, *edge);
            g.line(r, g.f.small, words, if *fill { theme::ACCENT_FROM } else { theme::TEXT }, DT_CENTER);
        }
    });
    specimen(&mut v, "Chip", "accent outlined", (440, 70), None, |g| {
        let (r1, r2) = (g.r(20, 16, 190, 36), g.r(230, 16, 190, 36));
        g.accent_chip(r1, theme::radius::PILL, theme::BACKGROUND, false, theme::MARK);
        g.line(r1, g.f.body, "Profile  X190", theme::MARK, DT_CENTER);
        g.accent_chip(r2, theme::radius::PILL, theme::SELECTED_BAND, true, theme::MARK);
        g.line(r2, g.f.body, "Profile  X190", theme::MARK, DT_CENTER);
    });

    // Icon button.
    specimen(&mut v, "Icon button", "bare and boxed", (300, 60), None, |g| {
        g.icon_button(g.r(20, 14, 26, 26), "\u{d7}", IconStyle::Bare, false);
        g.icon_button(g.r(70, 14, 26, 26), "\u{d7}", IconStyle::Bare, true);
        g.icon_button(g.r(150, 10, 38, 34), "\u{d7}", IconStyle::Boxed, false);
        g.icon_button(g.r(210, 10, 38, 34), "\u{d7}", IconStyle::Boxed, true);
    });

    // List items.
    specimen(&mut v, "List item", "sidebar row: rest, hot and chosen", (300, 190), None, |g| {
        for (n, (on, hot, name)) in [(false, false, "Basics"), (false, true, "Display"), (true, false, "Graphics")].iter().enumerate() {
            let r = g.r(20, 16 + n as i32 * 56, 250, 40);
            g.list_row(r, *on, *hot);
            g.line(RECT { left: r.left + g.s(18), ..r }, g.f.body, name, if *on { theme::MARK } else { theme::TEXT }, 0);
            g.line(RECT { right: r.right - g.s(14), ..r }, g.f.small, "12", theme::DIM, DT_RIGHT);
        }
    });
    specimen(&mut v, "List item", "card: rest, hot and chosen", (480, 190), None, |g| {
        for (n, (on, hot, name)) in [(false, false, "Default"), (false, true, "Quality"), (true, false, "X190 measure")].iter().enumerate() {
            let r = g.r(20, 16 + n as i32 * 56, 440, 40);
            g.list_card(r, *on, *hot);
            g.line(RECT { left: r.left + g.s(20), ..r }, g.f.bold, name, theme::MARK, 0);
        }
    });

    // Progress bar.
    specimen(&mut v, "Progress bar", "empty, half, full and unknown", (520, 200), None, |g| {
        for (n, frac) in [0.0f32, 0.45, 1.0].iter().enumerate() {
            let y = 16 + n as i32 * 40;
            let track = g.r(20, y, 400, 14);
            g.progress_bar(track, *frac);
            g.progress_percent(g.r(430, y - 4, 60, 22), *frac);
        }
        let track = g.r(20, 140, 400, 14);
        g.progress_bar(track, 0.0);
        g.progress_piece(track, track.left + g.s(120), g.s(100));
    });

    // Badge.
    specimen(&mut v, "Badge", "NEW", (200, 60), None, |g| {
        g.new_badge(g.r(20, 14, 38, 24));
        g.line(g.r(70, 14, 120, 24), g.f.body, "Display", theme::TEXT, 0);
    });

    // Titles.
    specimen(&mut v, "Section title", "page title and caption", (460, 110), None, |g| {
        g.page_title(g.r(20, 10, 420, 36), "Environment variables");
        g.caption_label(g.r(20, 56, 300, 20), "Streaming");
        g.line(g.r(20, 78, 400, 22), g.f.small, "A caption is small accent upper case", theme::DIM, 0);
    });

    // Value row (an environment variable): built of kit parts.
    specimen(&mut v, "Value row", "set and unset", (960, 150), Some(Action::EnvRow(0)), |g| {
        for (n, (name, value)) in [("VIGILANTE_AGILITY", Some("0")), ("VIGILANTE_BYTE_VIEWS", None)].iter().enumerate() {
            let y = 10 + n as i32 * 66;
            let r = g.r(20, y, 920, 54);
            g.row_card(r, value.is_some(), n == 0);
            g.line(g.r(36, y + 6, 520, 24), g.f.bold, name, theme::MARK, 0);
            g.line(g.r(560, y + 8, 250, 20), g.f.small, "Mods, Workarounds", theme::DIM, 0);
            g.line(g.r(36, y + 31, 600, 20), g.f.small, "0 runs on Windows' own D3D12 runtime; [0, 1]", theme::DIM, 0);
            let pill = g.r(640, y + 10, 220, 34);
            g.field(pill, theme::radius::CONTROL, false);
            g.line(RECT { right: pill.right - g.s(10), ..pill }, g.f.small, "\u{25be}", theme::DIM, DT_RIGHT);
            match value {
                Some(val) => {
                    g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(28), ..pill }, g.f.body, val, theme::VALUE, DT_END_ELLIPSIS);
                    g.icon_button(g.r(870, y + 10, 38, 34), "\u{d7}", IconStyle::Boxed, false);
                }
                None => g.line(RECT { left: pill.left + g.s(12), right: pill.right - g.s(28), ..pill }, g.f.body, "unset", theme::DIM, 0),
            }
        }
    });

    // Status footer.
    for (state, ok, title, ready) in [("ready", true, "Title.exe", true), ("no title", false, "", false)] {
        specimen(&mut v, "Status footer", state, (W, FOOT), None, move |g| {
            g.status_footer_at(0, if ok { "Ready to launch" } else { "Choose a title first" }, ok, title, ready);
        });
    }
    // Right to left: the same components under an Arabic, a Persian and a Hebrew UI. Laid out left to right and turned
    // over as a whole, text drawn the right way round.
    for (code, lang, label, hint) in [
        ("ar", crate::launcher::i18n::Lang::Ar, "\u{627}\u{644}\u{625}\u{639}\u{62F}\u{627}\u{62F}\u{627}\u{62A} VIgilante 3.1.1", "\u{644}\u{644}\u{644}\u{639}\u{628}\u{629} 144 fps (F1)"),
        ("fa", crate::launcher::i18n::Lang::Fa, "\u{62A}\u{646}\u{638}\u{6CC}\u{645}\u{627}\u{62A} VIgilante 3.1.1", "\u{628}\u{631}\u{627}\u{6CC} \u{628}\u{627}\u{632}\u{6CC} 144 fps (F1)"),
        ("he", crate::launcher::i18n::Lang::He, "\u{5D4}\u{5D2}\u{5D3}\u{5E8}\u{5D5}\u{5EA} VIgilante 3.1.1", "\u{5DC}\u{5DE}\u{5E9}\u{5D7}\u{5E7} 144 fps (F1)"),
    ] {
        crate::launcher::i18n::set(lang);
        specimen(&mut v, "Right to left", code, (420, 150), None, |g| {
            g.panel(g.r(20, 12, 380, 126), theme::radius::PANEL);
            g.line(g.r(36, 24, 348, 22), g.f.bold, label, theme::MARK, 0);
            g.line(g.r(36, 50, 348, 20), g.f.small, hint, theme::DIM, 0);
            g.list_row(g.r(36, 78, 348, 44), true, false);
            g.line(g.r(52, 88, 220, 22), g.f.body, label, theme::MARK, 0);
            g.line(RECT { right: g.s(36 + 348 - 26), ..g.r(36, 88, 348, 22) }, g.f.small, "12", theme::DIM, DT_RIGHT);
        });
        crate::launcher::i18n::set(crate::launcher::i18n::Lang::En);
    }
    // An open drop-down under a Hebrew UI: the field is turned over with the page, the list hangs from its right edge.
    crate::launcher::i18n::set(crate::launcher::i18n::Lang::He);
    specimen(&mut v, "Drop-down list", "open, right to left", (420, 190), None, |g| {
        let field = g.r(20, 16, 230, 36);
        g.dropdown_value(field, false, "\u{5D1}\u{5E8}\u{5D9}\u{5E8}\u{5EA} \u{5DE}\u{5D7}\u{5D3}\u{5DC}", false, "\u{25be}");
        let items = ["default", "Series X", "Series S"];
        let (w, h) = (field.right - field.left, g.s(12 + 30 * items.len() as i32));
        // Drawn left to right under the field; the whole picture is then turned over like the window.
        // SAFETY: moves the DC's origin for the list and puts it back.
        unsafe {
            SetViewportOrgEx(g.dc, field.left, field.bottom + g.s(4), null_mut());
            popup::story_list(g, RECT { left: 0, top: 0, right: w, bottom: h }, &items);
            SetViewportOrgEx(g.dc, 0, 0, null_mut());
        }
    });
    crate::launcher::i18n::set(crate::launcher::i18n::Lang::En);
    v
}

/// Whole pages, as the window paints them (real windows' code, a blank state).
fn pages(list: &mut Vec<Made>) {
    for (rtl, (page, name)) in [false, true].into_iter().flat_map(|rtl| PAGES.iter().map(move |p| (rtl, p))) {
        // Right to left: the Arabic window, for the pages that show words.
        if rtl && !matches!(page, Page::Play | Page::Settings | Page::Mods) {
            continue;
        }
        crate::launcher::i18n::set(if rtl { crate::launcher::i18n::Lang::Ar } else { crate::launcher::i18n::Lang::En });
        let scale = 1.0;
        let mut ui = test_ui_for_pages(scale);
        ui.page = *page;
        let (w, h) = ((W as f32 * scale).round() as i32, (H as f32 * scale).round() as i32);
        // SAFETY: GDI objects made, used and freed here.
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB, biSizeImage: 0, biXPelsPerMeter: 0, biYPelsPerMeter: 0, biClrUsed: 0, biClrImportant: 0 };
            let bi = BITMAPINFO { bmiHeader: header, bmiColors: [RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }] };
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            assert!(!bmp.is_null() && !bits.is_null());
            let old = SelectObject(dc, bmp);
            paint(&mut ui, dc);
            GdiFlush();
            if let Some(out) = std::env::var_os("VIGILANTE_UIKIT_DIR") {
                let dir = std::path::Path::new(&out).join("launcher");
                std::fs::create_dir_all(&dir).unwrap();
                let size = (w * h * 4) as usize;
                let mut file = Vec::with_capacity(54 + size);
                file.extend_from_slice(b"BM");
                file.extend_from_slice(&((54 + size) as u32).to_le_bytes());
                file.extend_from_slice(&[0; 4]);
                file.extend_from_slice(&54u32.to_le_bytes());
                file.extend_from_slice(std::slice::from_raw_parts((&raw const header).cast::<u8>(), 40));
                file.extend_from_slice(std::slice::from_raw_parts(bits.cast::<u8>(), size));
                let tag = if rtl { "-rtl" } else { "" };
                std::fs::write(dir.join(format!("page-{}{tag}.bmp", slug(name))), file).unwrap();
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
        }
        list.push(Made { id: format!("page-{}{}", slug(name), if rtl { "-rtl" } else { "" }), component: "Window", state: if rtl { rtl_name(name) } else { name }, w: W, h: H });
        crate::launcher::i18n::set(crate::launcher::i18n::Lang::En);
    }
}

/// A blank window state as the tests of the pages use.
fn test_ui_for_pages(scale: f32) -> Ui {
    let dir = std::env::temp_dir().join(format!("vig-kit-stories-{}", std::process::id()));
    let mut ui = startup::blank_ui(scale, startup::fonts_at(scale), null_mut(), ProfileStore::new(dir), layout::groups());
    ui.gpu = "NVIDIA GeForce RTX 4070".to_owned();
    ui.gpus = vec![ui.gpu.clone()];
    ui
}

/// The state name of a page painted right to left.
fn rtl_name(name: &'static str) -> &'static str {
    match name {
        "PLAY" => "PLAY (right to left)",
        "SETTINGS" => "SETTINGS (right to left)",
        _ => "MODS (right to left)",
    }
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[test]
fn kit_stories() {
    let _turn = crate::launcher::i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = stories();
    pages(&mut all);
    assert!(all.len() >= 20, "{} stories", all.len());
    let mut ids = std::collections::BTreeSet::new();
    for s in &all {
        assert!(ids.insert(s.id.clone()), "two stories are called {}", s.id);
    }
    let Some(out) = std::env::var_os("VIGILANTE_UIKIT_DIR") else { return };
    let dir = std::path::Path::new(&out).join("launcher");
    std::fs::create_dir_all(&dir).unwrap();
    let list: Vec<String> = all
        .iter()
        .map(|s| format!("  {{\"id\": {}, \"component\": {}, \"state\": {}, \"width\": {}, \"height\": {}}}", json_str(&s.id), json_str(s.component), json_str(s.state), s.w, s.h))
        .collect();
    std::fs::write(dir.join("stories.json"), format!("[\n{}\n]\n", list.join(",\n"))).unwrap();
    let toks: Vec<String> = theme::token_table()
        .iter()
        .map(|(group, name, value, about)| format!("  {{\"group\": {}, \"name\": {}, \"value\": {}, \"about\": {}}}", json_str(group), json_str(name), json_str(value), json_str(about)))
        .collect();
    std::fs::write(dir.join("tokens.json"), format!("[\n{}\n]\n", toks.join(",\n"))).unwrap();
}
