//! A small modal box asking for text, one line or several.

use super::*;

fn get_text(h: HWND) -> String {
    // SAFETY: the buffer is as long as the length asked for, plus the end.
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 1];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..got])
    }
}

pub(super) unsafe extern "system" fn prompt_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_COMMAND => {
                match loword(w) {
                    1 => {
                        let edit = GetDlgItem(hwnd, 10);
                        PROMPT.with(|p| *p.borrow_mut() = Some(get_text(edit)));
                        PROMPT_DONE.with(|d| d.set(true));
                    }
                    2 => PROMPT_DONE.with(|d| d.set(true)),
                    _ => {}
                }
                0
            }
            0x0132..=0x0138 => {
                SetTextColor(w as HDC, rgb(theme::MARK));
                SetBkColor(w as HDC, rgb(theme::BACKGROUND));
                SetBkMode(w as HDC, 1);
                with_ui(|ui| ui.brush_bg).unwrap_or(null_mut()) as LRESULT
            }
            WM_CLOSE => {
                PROMPT_DONE.with(|d| d.set(true));
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

unsafe fn child(class: &str, text: &str, style: u32, ex: u32, r: (i32, i32, i32, i32), parent: HWND, id: usize, font: *mut std::ffi::c_void) -> HWND {
    let (c, t) = (wide(class), wide(text));
    // SAFETY: zero-ended strings that live through the call; `parent` is ours.
    unsafe {
        let h = CreateWindowExW(ex, c.as_ptr(), t.as_ptr(), style | WS_CHILD | WS_VISIBLE, r.0, r.1, r.2, r.3, parent, id as *mut _, GetModuleHandleW(null()), null());
        SendMessageW(h, WM_SETFONT, font as usize, 1);
        h
    }
}

/// Asks for text (several lines if `multi`). `None` if cancelled; an empty
/// answer is `None` too unless `multi`.
pub(super) fn ask(owner: HWND, title: &str, label: &str, initial: &str, multi: bool) -> Option<String> {
    let scale = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let px = |v: i32| (v as f32 * scale).round() as i32;
    let (cw, ch) = (px(460), px(if multi { 340 } else { 130 }));
    PROMPT.with(|p| *p.borrow_mut() = None);
    PROMPT_DONE.with(|d| d.set(false));
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    unsafe {
        let (class, t) = (wide("LarpPrompt"), wide(title));
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let mut frame = RECT { left: 0, top: 0, right: cw, bottom: ch };
        AdjustWindowRect(&mut frame, style, 0);
        let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(owner, &mut at);
        let (x, y, w, h) = (at.left + px(200), at.top + px(180), frame.right - frame.left, frame.bottom - frame.top);
        let dlg = CreateWindowExW(WS_EX_DLGMODALFRAME, class.as_ptr(), t.as_ptr(), style, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if dlg.is_null() {
            return None;
        }
        let font = GetStockObject(DEFAULT_GUI_FONT);
        child("STATIC", label, 0, 0, (px(14), px(12), cw - px(28), px(22)), dlg, 0, font);
        let edit_h = if multi { ch - px(100) } else { px(26) };
        let es = if multi { ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | WS_VSCROLL } else { ES_AUTOHSCROLL };
        let edit = child("EDIT", initial, es | WS_TABSTOP, WS_EX_CLIENTEDGE, (px(14), px(40), cw - px(28), edit_h), dlg, 10, font);
        SetWindowTheme(edit, wide("DarkMode_CFD").as_ptr(), null());
        child("BUTTON", "OK", BS_DEFPUSHBUTTON | WS_TABSTOP, 0, (cw - px(196), ch - px(46), px(86), px(30)), dlg, 1, font);
        child("BUTTON", "Cancel", BS_PUSHBUTTON | WS_TABSTOP, 0, (cw - px(100), ch - px(46), px(86), px(30)), dlg, 2, font);
        EnableWindow(owner, 0);
        ShowWindow(dlg, SW_SHOW);
        SetFocus(edit);
        let mut msg: MSG = std::mem::zeroed();
        while !PROMPT_DONE.with(Cell::get) && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let (esc, ret) = (msg.wParam == VK_ESCAPE as usize, msg.wParam == VK_RETURN as usize);
            if msg.message == WM_KEYDOWN && (esc || (!multi && ret)) {
                SendMessageW(dlg, WM_COMMAND, if ret { 1 } else { 2 }, 0);
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        EnableWindow(owner, 1);
        DestroyWindow(dlg);
        SetForegroundWindow(owner);
    }
    let got = PROMPT.with(|p| p.borrow_mut().take())?;
    if multi { Some(got) } else { Some(got.trim().to_owned()).filter(|s| !s.is_empty()) }
}
