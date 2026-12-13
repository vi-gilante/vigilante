//! The launcher's message box: the question or the news in the launcher's own look (smooth
//! corners, plum face, pink buttons), in place of the system's `MessageBoxW`. It takes the
//! same flags: buttons 0 OK, 1 OK / Cancel, 3 Yes / No / Cancel, 4 Yes / No; icon 0x10 error, 0x20 question,
//! 0x30 warning, 0x40 information; 0x100 makes the second button the one Enter presses. It answers
//! as the system does: 1 OK, 2 Cancel, 6 Yes, 7 No.

use super::*;

struct Mb {
    title: String,
    text: String,
    icon: u32,
    buttons: Vec<(&'static str, i32)>,
    default: usize,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    /// The text's height in window units.
    text_h: i32,
    result: Option<i32>,
}

thread_local! {
    static MB: RefCell<Option<Mb>> = const { RefCell::new(None) };
}

fn with_mb<R>(f: impl FnOnce(&mut Mb) -> R) -> Option<R> {
    MB.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

const BOX_W: i32 = 480;
const TEXT_TOP: i32 = wframe::BAR + 20;

/// Where the text starts: past the sign, if the box has one.
fn text_left(icon: u32) -> i32 {
    if matches!(icon, 0x10 | 0x20 | 0x30 | 0x40) { 70 } else { 26 }
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    super::aa::present(hwnd, rc.right, rc.bottom, 0, |mem| {
        let _ = with_ui(|ui| {
            let Some((title, text, icon, buttons, default, hover, text_h)) = with_mb(|m| (m.title.clone(), m.text.clone(), m.icon, m.buttons.clone(), m.default, m.hover, m.text_h)) else { return };
            let mut hits = Vec::new();
            {
                let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover };
                wframe::draw(&mut g, rc, BOX_W, &title, true);
                // The icon: a coloured disc with its sign.
                let (sign, colour) = match icon {
                    0x10 => ("\u{d7}", theme::LATER),
                    0x20 => ("?", theme::VALUE),
                    0x30 => ("!", theme::FIXED),
                    0x40 => ("i", theme::VALUE),
                    _ => ("", theme::ACCENT_FROM),
                };
                if !sign.is_empty() {
                    g.round(g.r(26, TEXT_TOP, 30, 30), 15, Some(colour), None);
                    g.line(g.r(26, TEXT_TOP, 30, 30), g.f.bold, sign, theme::BACKGROUND, DT_CENTER);
                }
                let left = text_left(icon);
                g.text(g.r(left, TEXT_TOP + 4, BOX_W - left - 26, text_h), &text, g.f.body, theme::TEXT, DT_WORDBREAK);
                let (bw, bh) = (116, 34);
                let by = TEXT_TOP + text_h + 24;
                let n = buttons.len() as i32;
                for (i, (label, _)) in buttons.iter().enumerate() {
                    let x = BOX_W - 26 - (n - i as i32) * bw - (n - 1 - i as i32) * 12;
                    g.button(g.r(x, by, bw, bh), label, Action::MsgButton(i), i == default, true);
                }
            }
            let _ = with_mb(|m| m.hits = hits);
        });
    });
}

pub(super) unsafe extern "system" fn msgbox_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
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
            WM_MOUSEMOVE => {
                let (x, y) = (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32);
                let changed = with_mb(|p| {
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
                with_mb(|p| {
                    match p.hits.iter().find(|(r, _)| inside(r, x, y)).map(|(_, a)| *a) {
                        Some(Action::MsgButton(i)) => p.result = p.buttons.get(i).map(|b| b.1),
                        Some(Action::FrameClose) => p.result = Some(p.cancel_value()),
                        _ => {}
                    }
                });
                0
            }
            WM_CLOSE => {
                with_mb(|p| p.result = Some(p.cancel_value()));
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

impl Mb {
    /// What Esc and the close answer: Cancel, else No, else OK.
    fn cancel_value(&self) -> i32 {
        [2, 7, 1].into_iter().find(|v| self.buttons.iter().any(|b| b.1 == *v)).unwrap_or(1)
    }
}

/// Shows the box over `owner`; the answer as `MessageBoxW` gives it.
pub(super) fn show(owner: HWND, text: &str, title: &str, flags: u32) -> i32 {
    let buttons = buttons_for(flags);
    let default = if flags & 0x100 != 0 && buttons.len() > 1 { 1 } else { 0 };
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let px = |v: i32| (v as f32 * k).round() as i32;
    // The text's height at the box's width, measured with the body font.
    let text_h = with_ui(|ui| {
        let w = wide(text);
        let mut r = RECT { left: 0, top: 0, right: px(BOX_W - text_left(flags & 0xF0) - 26), bottom: 0 };
        // SAFETY: a screen DC taken and given back; the string lives through the call.
        unsafe {
            let dc = GetDC(null_mut());
            let old = SelectObject(dc, ui.fonts.body);
            DrawTextW(dc, w.as_ptr(), -1, &mut r, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
            SelectObject(dc, old);
            ReleaseDC(null_mut(), dc);
        }
        ((r.bottom as f32 / k).ceil() as i32 + 6).clamp(34, 420)
    })
    .unwrap_or(40);
    MB.with(|p| *p.borrow_mut() = Some(Mb { title: title.to_owned(), text: text.to_owned(), icon: flags & 0xF0, buttons, default, hits: Vec::new(), hover: None, text_h, result: None }));
    let box_h = TEXT_TOP + text_h + 24 + 34 + 26;
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    let answer = unsafe {
        let have_owner = !owner.is_null();
        let (w, h) = (px(BOX_W), px(box_h));
        let (x, y) = wframe::place(owner, w, h);
        let class = wide("VigilanteMsg");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST, class.as_ptr(), null(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            MB.with(|p| p.borrow_mut().take());
            return with_mb_default(flags);
        }
        if have_owner {
            EnableWindow(owner, 0);
        }
        ShowWindow(win, SW_SHOW);
        paint(win);
        SetForegroundWindow(win);
        let mut msg: MSG = std::mem::zeroed();
        while with_mb(|m| m.result.is_none()).unwrap_or(false) {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                with_mb(|m| m.result = Some(m.cancel_value()));
                break;
            }
            if msg.message == WM_KEYDOWN {
                let key = msg.wParam as u32;
                with_mb(|m| {
                    if key == VK_ESCAPE as u32 {
                        m.result = Some(m.cancel_value());
                    } else if key == VK_RETURN as u32 {
                        m.result = m.buttons.get(m.default).map(|b| b.1);
                    } else if let Some(answer) = letter_answer(&m.buttons, key) {
                        m.result = Some(answer);
                    }
                });
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let result = with_mb(|m| m.result).flatten().unwrap_or(1);
        if have_owner {
            EnableWindow(owner, 1);
        }
        DestroyWindow(win);
        if have_owner {
            SetForegroundWindow(owner);
            InvalidateRect(owner, null(), 0);
            UpdateWindow(owner);
        }
        result
    };
    MB.with(|p| p.borrow_mut().take());
    answer
}

/// The buttons the flags ask for, left to right, each with its answer.
fn buttons_for(flags: u32) -> Vec<(&'static str, i32)> {
    match flags & 0xF {
        1 => vec![("OK", 1), ("Cancel", 2)],
        3 => vec![("Yes", 6), ("No", 7), ("Cancel", 2)],
        4 => vec![("Yes", 6), ("No", 7)],
        _ => vec![("OK", 1)],
    }
}

/// Y and N answer a box that has those buttons.
fn letter_answer(buttons: &[(&'static str, i32)], key: u32) -> Option<i32> {
    let wanted = match u8::try_from(key) {
        Ok(b'Y') => 6,
        Ok(b'N') => 7,
        _ => return None,
    };
    buttons.iter().any(|b| b.1 == wanted).then_some(wanted)
}

/// With no window to show: what Enter would have answered. A three-way question is cancelled instead,
/// so nothing is downloaded or remembered without an answer.
fn with_mb_default(flags: u32) -> i32 {
    match flags & 0xF {
        3 => 2,
        4 => 6,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_three_way_question_has_yes_no_and_cancel() {
        let b = buttons_for(0x3 | 0x20);
        assert_eq!(b.iter().map(|b| b.1).collect::<Vec<_>>(), [6, 7, 2]);
        assert_eq!(letter_answer(&b, u32::from(b'Y')), Some(6));
        assert_eq!(letter_answer(&b, u32::from(b'N')), Some(7));
        assert_eq!(letter_answer(&buttons_for(0), u32::from(b'Y')), None);
        assert_eq!(with_mb_default(0x3), 2);
    }
}

/// A sample box painted off-screen; then its close button is pressed. The answer that gives.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND, text: &str, title: &str, flags: u32, text_h: i32) -> Option<i32> {
    let buttons = buttons_for(flags);
    MB.with(|p| *p.borrow_mut() = Some(Mb { title: title.to_owned(), text: text.to_owned(), icon: flags & 0xF0, buttons, default: 0, hits: Vec::new(), hover: None, text_h, result: None }));
    paint(hwnd);
    let close = with_mb(|m| m.hits.iter().find(|h| h.1 == Action::FrameClose).map(|h| h.0)).flatten()?;
    // SAFETY: the box's own procedure on a window of this thread.
    unsafe { msgbox_proc(hwnd, WM_LBUTTONDOWN, 1, super::window_tests::point(close.left + 3, close.top + 3)) };
    MB.with(|p| p.borrow_mut().take()).and_then(|m| m.result)
}
