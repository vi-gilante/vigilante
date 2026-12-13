//! A small modal box asking for text, one line or several, in the launcher's own look: a
//! smooth-cornered face with the title, the question, a dark field and two buttons. The text
//! itself is typed into a plain edit window laid over the field (a layered window cannot hold
//! child controls), so it keeps the system's editing: selection, copy and paste, the caret.

use super::*;

struct Pr {
    title: String,
    label: String,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    /// The field, in window units: left, top, width, height.
    field: (i32, i32, i32, i32),
}

thread_local! {
    static PR: RefCell<Option<Pr>> = const { RefCell::new(None) };
    static FIELD_BRUSH: Cell<HBRUSH> = const { Cell::new(std::ptr::null_mut()) };
    static EDIT: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

fn with_pr<R>(f: impl FnOnce(&mut Pr) -> R) -> Option<R> {
    PR.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn get_text(h: HWND) -> String {
    // SAFETY: the buffer is as long as the length asked for, plus the end.
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..got])
    }
}

const BOX_W: i32 = 480;

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    super::aa::present(hwnd, rc.right, rc.bottom, 0, |mem| {
        let _ = with_ui(|ui| {
            let Some((title, label, hover, field)) = with_pr(|p| (p.title.clone(), p.label.clone(), p.hover, p.field)) else { return };
            let mut hits = Vec::new();
            {
                let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover };
                wframe::draw(&mut g, rc, BOX_W, &title, true);
                g.text(g.r(26, 56, BOX_W - 52, 44), &label, g.f.body, theme::TEXT, DT_WORDBREAK);
                g.round(g.r(field.0, field.1, field.2, field.3), 8, Some(theme::TITLE_BAND), Some(theme::ACCENT_FROM));
                let (bw, bh) = (120, 34);
                let by = field.1 + field.3 + 24;
                g.button(g.r(BOX_W - 26 - bw * 2 - 12, by, bw, bh), "Cancel", Action::PromptCancel, false, true);
                g.button(g.r(BOX_W - 26 - bw, by, bw, bh), "OK", Action::PromptOk, true, true);
            }
            let _ = with_pr(|p| p.hits = hits);
        });
    });
}

pub(super) unsafe extern "system" fn prompt_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let l = if (0x200..=0x209).contains(&msg) { super::aa::mirror_mouse(hwnd, l) } else { l };
    if let Some(r) = wframe::message(hwnd, msg, l) {
        return r;
    }
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
                paint(hwnd);
                0
            }
            // The edit window's colours: the field's dark plum and the light text.
            0x0133 => {
                SetTextColor(w as HDC, rgb(theme::MARK));
                SetBkColor(w as HDC, rgb(theme::TITLE_BAND));
                if FIELD_BRUSH.with(Cell::get).is_null() {
                    FIELD_BRUSH.with(|b| b.set(CreateSolidBrush(rgb(theme::TITLE_BAND))));
                }
                FIELD_BRUSH.with(Cell::get) as LRESULT
            }
            WM_MOUSEMOVE => {
                let (x, y) = (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32);
                let changed = with_pr(|p| {
                    let at = p.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, a)| *a);
                    let c = at != p.hover;
                    p.hover = at;
                    c
                });
                if changed == Some(true) {
                    paint(hwnd);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32);
                let at = with_pr(|p| p.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, a)| *a)).flatten();
                match at {
                    Some(Action::PromptOk) => answer(true),
                    Some(Action::PromptCancel | Action::FrameClose) => answer(false),
                    // A press on the face leaves the typing in the field.
                    _ => {
                        SetFocus(EDIT.with(Cell::get));
                    }
                }
                0
            }
            // The field is a window of its own over the box: it goes where the box goes.
            WM_MOVE => {
                follow(hwnd);
                0
            }
            // After a drag the typing is the field's again.
            WM_EXITSIZEMOVE => {
                SetFocus(EDIT.with(Cell::get));
                0
            }
            WM_CLOSE => {
                answer(false);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Where the field's window is over a box at `(x, y)`: left, top, width, height (pixels).
fn field_at(x: i32, y: i32, field: (i32, i32, i32, i32), k: f32) -> (i32, i32, i32, i32) {
    let px = |v: i32| (v as f32 * k).round() as i32;
    let multi = field.3 > 38;
    (x + px(field.0 + 12), y + px(field.1 + if multi { 10 } else { 8 }), px(field.2 - 24), px(field.3 - if multi { 20 } else { 16 }))
}

fn follow(dlg: HWND) {
    let edit = EDIT.with(Cell::get);
    let Some(field) = with_pr(|p| p.field) else { return };
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our two windows.
    unsafe {
        if edit.is_null() || GetWindowRect(dlg, &mut at) == 0 {
            return;
        }
        let (x, y, _, _) = field_at(at.left, at.top, field, k);
        SetWindowPos(edit, null_mut(), x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The box is answered: OK keeps the field's text, Cancel nothing.
fn answer(ok: bool) {
    let edit = EDIT.with(Cell::get);
    if ok && !edit.is_null() {
        let text = get_text(edit);
        PROMPT.with(|p| *p.borrow_mut() = Some(text));
    }
    PROMPT_DONE.with(|d| d.set(true));
}

/// Asks for text (several lines if `multi`). `None` if cancelled; an empty
/// answer is `None` too unless `multi`.
pub(super) fn ask(owner: HWND, title: &str, label: &str, initial: &str, multi: bool) -> Option<String> {
    let scale = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let field = (26, 108, BOX_W - 52, if multi { 170 } else { 38 });
    let box_h = field.1 + field.3 + 24 + 34 + 26;
    PROMPT.with(|p| *p.borrow_mut() = None);
    PROMPT_DONE.with(|d| d.set(false));
    PR.with(|p| *p.borrow_mut() = Some(Pr { title: title.to_owned(), label: label.to_owned(), hits: Vec::new(), hover: None, field }));
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    unsafe {
        let (class, t) = (wide("VigilantePrompt"), wide(title));
        let (w, h) = (px(BOX_W), px(box_h));
        let (x, y) = wframe::place(owner, w, h);
        let dlg = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, class.as_ptr(), t.as_ptr(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if dlg.is_null() {
            PR.with(|p| p.borrow_mut().take());
            return None;
        }
        // The edit window, over the field, in the launcher's body font.
        let style = WS_POPUP | WS_VISIBLE | WS_TABSTOP | if multi { (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL } else { ES_AUTOHSCROLL as u32 };
        let (ex, ey, ew, eh) = field_at(x, y, field, scale);
        let (ec, et) = (wide("EDIT"), wide(initial));
        // A right-to-left language types from the right (WS_EX_RIGHT | WS_EX_RTLREADING).
        let edit_ex = if crate::launcher::i18n::rtl() { 0x1000 | 0x2000 } else { 0 };
        let edit = CreateWindowExW(edit_ex, ec.as_ptr(), et.as_ptr(), style, ex, ey, ew, eh, dlg, null_mut(), GetModuleHandleW(null()), null());
        EDIT.with(|e| e.set(edit));
        if let Some(font) = with_ui(|ui| ui.fonts.body) {
            SendMessageW(edit, WM_SETFONT, font as usize, 1);
        }
        SetWindowTheme(edit, wide("DarkMode_CFD").as_ptr(), null());
        EnableWindow(owner, 0);
        ShowWindow(dlg, SW_SHOW);
        paint(dlg);
        SetForegroundWindow(edit);
        SetFocus(edit);
        // Select it all, so typing replaces it.
        SendMessageW(edit, 0x00B1, 0, -1);
        let mut msg: MSG = std::mem::zeroed();
        while !PROMPT_DONE.with(Cell::get) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let (esc, ret) = (msg.wParam == VK_ESCAPE as usize, msg.wParam == VK_RETURN as usize);
            if msg.message == WM_KEYDOWN && (esc || (!multi && ret)) {
                answer(ret);
                continue;
            }
            // A system field takes a word on a double click; the launcher's take all.
            if !multi && msg.message == WM_LBUTTONDBLCLK && msg.hwnd == edit {
                SendMessageW(edit, 0x00B1, 0, -1);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        EnableWindow(owner, 1);
        DestroyWindow(edit);
        DestroyWindow(dlg);
        EDIT.with(|e| e.set(null_mut()));
        PR.with(|p| p.borrow_mut().take());
        SetForegroundWindow(owner);
        InvalidateRect(owner, null(), 0);
        UpdateWindow(owner);
    }
    let got = PROMPT.with(|p| p.borrow_mut().take())?;
    if multi { Some(got) } else { Some(got.trim().to_owned()).filter(|s| !s.is_empty()) }
}

/// A sample prompt painted off-screen (the typed text is a system window, not painted
/// here); then its close button is pressed. True when that cancelled it.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND, title: &str, label: &str) -> bool {
    PR.with(|p| *p.borrow_mut() = Some(Pr { title: title.to_owned(), label: label.to_owned(), hits: Vec::new(), hover: None, field: (26, 108, BOX_W - 52, 38) }));
    PROMPT_DONE.with(|d| d.set(false));
    paint(hwnd);
    let Some(close) = with_pr(|p| p.hits.iter().find(|h| h.1 == Action::FrameClose).map(|h| h.0)).flatten() else { return false };
    // SAFETY: the box's own procedure on a window of this thread.
    unsafe { prompt_proc(hwnd, WM_LBUTTONDOWN, 1, super::window_tests::point(close.left + 3, close.top + 3)) };
    PR.with(|p| p.borrow_mut().take());
    PROMPT_DONE.with(Cell::get)
}
