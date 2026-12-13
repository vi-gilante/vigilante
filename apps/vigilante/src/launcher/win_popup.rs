//! The launcher's drop-down list, drawn in the launcher's own look (plum box, pink accent,
//! cyan current value) in place of the system's popup menu. A small window opened under the
//! control; it closes on a choice, Escape or a click elsewhere. Keys: Up, Down, Enter, Esc;
//! the wheel scrolls a long list. It never takes the focus: it holds the mouse (capture), so a
//! click inside chooses and one outside cancels, and the loop that runs it reads the keys and the
//! wheel itself.

use super::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};

/// Rows shown at most before the list scrolls.
const MAX_ROWS: usize = 12;
const ROW: i32 = 30;
const PAD: i32 = 6;

struct Pop {
    items: Vec<String>,
    checked: Option<usize>,
    hover: Option<usize>,
    top: usize,
    vis: usize,
    /// Where in the thumb a drag took hold.
    grab: Option<i32>,
    done: bool,
    result: Option<usize>,
}

thread_local! {
    static POP: RefCell<Option<Pop>> = const { RefCell::new(None) };
}

fn with_pop<R>(f: impl FnOnce(&mut Pop) -> R) -> Option<R> {
    POP.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Pop {
    /// The first answer stands: letting go of the mouse afterwards says "capture changed", which
    /// must not turn a choice into a cancel.
    fn finish(&mut self, result: Option<usize>) {
        if !self.done {
            self.result = result;
            self.done = true;
        }
    }

    fn wheel(&mut self, delta: i32) {
        let max = self.items.len().saturating_sub(self.vis);
        self.top = (self.top as i32 - delta.signum() * 2).clamp(0, max as i32) as usize;
    }

    fn view(&self) -> View {
        View { first: self.top as i64, shown: self.vis as i64, total: self.items.len() as i64, line: 1 }
    }

    fn key(&mut self, key: u32) {
        match key {
            k if k == VK_ESCAPE as u32 => self.finish(None),
            k if k == VK_RETURN as u32 => {
                let h = self.hover;
                self.finish(h);
            }
            0x26 => self.step(-1),
            0x28 => self.step(1),
            _ => {}
        }
    }

    fn step(&mut self, by: isize) {
        let n = self.items.len() as isize;
        let at = self.hover.map_or(if by > 0 { -1 } else { n }, |h| h as isize);
        let to = (at + by).clamp(0, n - 1) as usize;
        self.hover = Some(to);
        if to < self.top {
            self.top = to;
        } else if to >= self.top + self.vis {
            self.top = to + 1 - self.vis;
        }
    }
}

/// The scrollbar's track in a list window of `rc` (pixels), at the scale `k`.
fn track(rc: RECT, k: f32) -> RECT {
    let s = |v: i32| (v as f32 * k).round() as i32;
    RECT { left: rc.right - s(wscroll::WIDTH + 2), top: s(PAD), right: rc.right - s(2), bottom: rc.bottom - s(PAD) }
}

/// The row under a client y (in pixels), if any.
fn row_at(y: i32, k: f32) -> Option<usize> {
    let (pad, row) = ((PAD as f32 * k).round() as i32, (ROW as f32 * k).round() as i32);
    (y >= pad).then(|| ((y - pad) / row.max(1)) as usize)
}

pub(super) unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let l = if (0x200..=0x209).contains(&msg) { super::aa::mirror_mouse(hwnd, l) } else { l };
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let _ = dc;
                paint(hwnd);
                EndPaint(hwnd, &ps);
                0
            }
            WM_MOUSEMOVE => {
                let y = ((l >> 16) & 0xFFFF) as i16 as i32;
                let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
                let changed = with_pop(|p| {
                    if let Some(grab) = p.grab {
                        let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                        GetClientRect(hwnd, &mut rc);
                        let t = track(rc, k);
                        let Some(first) = p.view().at(y - grab - t.top, t.bottom - t.top, wscroll::thumb_least(k)) else { return false };
                        p.top = first as usize;
                        return true;
                    }
                    let at = row_at(y, k).map(|r| r + p.top).filter(|&i| i < p.items.len() && i < p.top + p.vis);
                    let c = at != p.hover;
                    p.hover = at;
                    c
                });
                if changed == Some(true) {
                    paint(hwnd);
                }
                0
            }
            WM_MOUSEWHEEL => {
                let delta = (w >> 16) as u16 as i16 as i32;
                with_pop(|p| p.wheel(delta));
                paint(hwnd);
                0
            }
            // The mouse is held, so a press anywhere comes here: inside it chooses, outside cancels.
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let (x, y) = (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32);
                let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut rc);
                let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
                let within = x >= rc.left && x < rc.right && y >= rc.top && y < rc.bottom;
                with_pop(|p| {
                    let at = if within && msg == WM_LBUTTONDOWN { row_at(y, k).map(|r| r + p.top).filter(|&i| i < p.items.len() && i < p.top + p.vis) } else { None };
                    // On the scrollbar a press scrolls; it chooses nothing.
                    let t = track(rc, k);
                    if msg == WM_LBUTTONDOWN
                        && inside(&t, x, y)
                        && let Some(press) = p.view().press(y - t.top, t.bottom - t.top, wscroll::thumb_least(k))
                    {
                        match press {
                            Press::Page(first) => p.top = first as usize,
                            Press::Grab(by) => p.grab = Some(by),
                        }
                        p.hover = None;
                        return;
                    }
                    p.finish(at);
                });
                paint(hwnd);
                0
            }
            WM_LBUTTONUP => {
                if with_pop(|p| p.grab.take()).flatten().is_some() {
                    paint(hwnd);
                }
                0
            }
            // Capture taken away (another window, Alt-Tab): the list closes.
            WM_CAPTURECHANGED => {
                with_pop(|p| p.finish(None));
                0
            }
            WM_MOUSEACTIVATE => 3, // MA_NOACTIVATE
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// The list's face: the box, its rows and the bar, in the left-to-right layout (`aa::present` turns it over).
fn draw_list(g: &mut G, rc: RECT, p: &Pop) {
    g.fill(rc, theme::ACCENT_FROM);
    g.round(RECT { left: 0, top: 0, right: rc.right - 1, bottom: rc.bottom - 1 }, 8, Some(theme::BACKGROUND), Some(theme::ACCENT_FROM));
    let (pad, row) = (g.s(PAD), g.s(ROW));
    for (n, text) in p.items.iter().enumerate().skip(p.top).take(p.vis) {
        let y = pad + (n - p.top) as i32 * row;
        let r = RECT { left: g.s(6), top: y, right: rc.right - g.s(if p.items.len() > p.vis { wscroll::WIDTH + 4 } else { 6 }), bottom: y + row };
        let hot = p.hover == Some(n);
        let now = p.checked == Some(n);
        if hot {
            g.round(RECT { top: r.top + g.s(1), bottom: r.bottom - g.s(1), ..r }, 6, Some(theme::SELECTED_BAND), Some(theme::BORDER));
        }
        if now {
            let d = g.s(8);
            let cy = (r.top + r.bottom) / 2;
            g.round(RECT { left: r.left + g.s(10), top: cy - d / 2, right: r.left + g.s(10) + d, bottom: cy + d / 2 }, 4, Some(theme::ACCENT_FROM), None);
        }
        let c = if now { theme::VALUE } else if hot { theme::MARK } else { theme::TEXT };
        g.line(RECT { left: r.left + g.s(28), right: r.right - g.s(8), ..r }, g.f.body, text, c, 0);
    }
    let bar = track(rc, g.k);
    wscroll::draw(g, bar, p.view(), p.grab.is_some(), theme::TITLE_BAND);
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    // The corners are cut smooth by the layered window (`aa::present`).
    super::aa::present(hwnd, rc.right, rc.bottom, (8.0 * k).round() as i32, |mem| {
        let _ = with_ui(|ui| {
            let mut hits = Vec::new();
            let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover: None };
            let _ = with_pop(|p| draw_list(&mut g, rc, p));
        });
    });
}

/// The left edge of a list `w` wide opened under the field `below` (client pixels of an owner `owner_w`
/// wide, as the left-to-right layout drew it). A mirrored window shows that layout turned over, so the
/// field is where its mirror image is, and the list hangs from the field's right edge.
fn list_left(below: RECT, owner_w: i32, w: i32, rtl: bool) -> i32 {
    if rtl { owner_w - below.left - w } else { below.left }
}

/// A drop-down under `below` (client pixels of `owner`); the chosen index.
pub(super) fn drop_down(owner: HWND, below: RECT, items: &[String], checked: Option<usize>) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    let vis = items.len().min(MAX_ROWS);
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    unsafe {
        // The widest text, in pixels, or the control's width if that is more.
        let dc = GetDC(owner);
        let (k, text_w) = with_ui(|ui| {
            let g = G { dc, k: ui.scale, f: &ui.fonts, hits: &mut Vec::new(), hover: None };
            (ui.scale, items.iter().map(|s| g.width(g.f.body, s)).max().unwrap_or(0))
        })
        .unwrap_or((1.0, 100));
        ReleaseDC(owner, dc);
        let sc = |v: i32| (v as f32 * k).round() as i32;
        let w = (below.right - below.left).max(sc(text_w + 28 + 8 + 24 + if items.len() > vis { wscroll::WIDTH } else { 0 })).max(sc(160));
        let h = sc(PAD * 2 + ROW * vis as i32);
        let (owner_w, rtl) = {
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(owner, &mut rc);
            (rc.right, crate::launcher::i18n::rtl())
        };
        let left = list_left(below, owner_w, w, rtl);
        let mut at = POINT { x: left, y: below.bottom + sc(4) };
        ClientToScreen(owner, &mut at);
        // The work area of the monitor the launcher is on (not the primary one's size).
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        let wa = if GetMonitorInfoW(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST), &mut mi) != 0 {
            mi.rcWork
        } else {
            RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) }
        };
        if at.y + h > wa.bottom {
            let mut top = POINT { x: left, y: below.top - sc(4) };
            ClientToScreen(owner, &mut top);
            at.y = (top.y - h).max(wa.top);
        }
        at.x = at.x.min(wa.right - w).max(wa.left);

        POP.with(|p| *p.borrow_mut() = Some(Pop { items: items.to_vec(), checked, hover: checked, top: 0, vis, grab: None, done: false, result: None }));
        with_pop(|p| {
            if let Some(c) = checked.filter(|&c| c >= p.vis) {
                p.top = (c + 1 - p.vis).min(p.items.len() - p.vis);
            }
        });
        let class = wide("VigilantePopup");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, at.x, at.y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            POP.with(|p| *p.borrow_mut() = None);
            return None;
        }
        ShowWindow(win, SW_SHOWNOACTIVATE);
        paint(win);
        SetCapture(win);
        let mut msg: MSG = std::mem::zeroed();
        while !with_pop(|p| p.done).unwrap_or(true) {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                break;
            }
            // The keys and the wheel go to the focused window, not to this one: taken here.
            match msg.message {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    with_pop(|p| p.key(msg.wParam as u32));
                    paint(win);
                    continue;
                }
                WM_KEYUP | WM_SYSKEYUP | WM_CHAR => continue,
                WM_MOUSEWHEEL => {
                    let delta = (msg.wParam >> 16) as u16 as i16 as i32;
                    with_pop(|p| p.wheel(delta));
                    paint(win);
                    continue;
                }
                _ => {}
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        ReleaseCapture();
        DestroyWindow(win);
        // The window under it is drawn again: the list leaves nothing behind.
        InvalidateRect(owner, null(), 0);
        UpdateWindow(owner);
        POP.with(|p| p.borrow_mut().take()).and_then(|p| p.result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mirrored_list_hangs_from_the_fields_right_edge() {
        let field = RECT { left: 700, top: 100, right: 930, bottom: 130 };
        // Left to right: unchanged.
        assert_eq!(list_left(field, 1000, 230, false), 700);
        // Mirrored: the field is at 70..300; a list as wide ends where it ends, a wider one grows leftwards.
        assert_eq!(list_left(field, 1000, 230, true), 70);
        assert_eq!(list_left(field, 1000, 300, true), 0);
    }

    #[test]
    fn a_long_drop_down_scrolls_by_its_bar_without_choosing() {
        // SAFETY: a window of this thread, never shown, destroyed at the end.
        unsafe {
            let inst = GetModuleHandleW(null());
            let name = wide("VigilantePopupTest");
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(popup_proc);
            wc.hInstance = inst;
            wc.lpszClassName = name.as_ptr();
            assert!(RegisterClassExW(&wc) != 0);
            let hwnd = CreateWindowExW(0, name.as_ptr(), null(), WS_POPUP, 0, 0, 200, PAD * 2 + ROW * 12, null_mut(), null_mut(), inst, null());
            assert!(!hwnd.is_null());
            let items = (0..40).map(|n| n.to_string()).collect();
            POP.with(|p| *p.borrow_mut() = Some(Pop { items, checked: None, hover: None, top: 0, vis: 12, grab: None, done: false, result: None }));
            let point = |x: i32, y: i32| ((y as u32) << 16 | (x as u32 & 0xFFFF)) as LPARAM;
            let state = || with_pop(|p| (p.top, p.done, p.result)).unwrap();
            let x = 200 - 9;

            // Under the thumb: a page down, nothing chosen.
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, PAD + ROW * 12 - 3));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, PAD + ROW * 12 - 3));
            assert_eq!(state(), (11, false, None));
            // The thumb, dragged to the bottom.
            let (at, _) = with_pop(|p| p.view().thumb(ROW * 12, 36)).flatten().unwrap();
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, PAD + at + 3));
            SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(x, 2000));
            assert_eq!(state(), (28, false, None));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, 2000));
            // Let go: the mouse over a row only lights it, and a press on it chooses it.
            SendMessageW(hwnd, WM_MOUSEMOVE, 0, point(40, PAD + 5));
            assert_eq!(with_pop(|p| (p.top, p.hover)), Some((28, Some(28))));
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(40, PAD + 5));
            assert_eq!(state(), (28, true, Some(28)));

            POP.with(|p| *p.borrow_mut() = None);
            DestroyWindow(hwnd);
        }
    }
}

/// A drop-down painted off-screen.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND, items: &[&str]) {
    let items: Vec<String> = items.iter().map(|s| (*s).to_owned()).collect();
    let vis = items.len().min(MAX_ROWS);
    POP.with(|p| *p.borrow_mut() = Some(Pop { items, checked: Some(0), hover: Some(1), top: 0, vis, grab: None, done: false, result: None }));
    paint(hwnd);
    POP.with(|p| p.borrow_mut().take());
}

/// A drop-down list drawn into `rc` for the kit's pictures (the second row lit, the first chosen).
pub(super) fn story_list(g: &mut G, rc: RECT, items: &[&str]) {
    let items: Vec<String> = items.iter().map(|s| (*s).to_owned()).collect();
    let vis = items.len().min(MAX_ROWS);
    draw_list(g, rc, &Pop { items, checked: Some(0), hover: Some(1), top: 0, vis, grab: None, done: false, result: None });
}
