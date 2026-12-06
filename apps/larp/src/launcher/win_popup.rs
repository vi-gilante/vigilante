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

/// The row under a client y (in pixels), if any.
fn row_at(y: i32, k: f32) -> Option<usize> {
    let (pad, row) = ((PAD as f32 * k).round() as i32, (ROW as f32 * k).round() as i32);
    (y >= pad).then(|| ((y - pad) / row.max(1)) as usize)
}

pub(super) unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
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
                    p.finish(at);
                });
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

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    // The corners are cut smooth by the layered window (`aa::present`).
    super::aa::present(hwnd, rc.right, rc.bottom, (8.0 * k).round() as i32, |mem| {
        let _ = with_ui(|ui| {
            let mut hits = Vec::new();
            let g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover: None };
            g.fill(rc, theme::BACKGROUND);
            g.round(RECT { left: 0, top: 0, right: rc.right - 1, bottom: rc.bottom - 1 }, 8, Some(theme::BACKGROUND), Some(theme::ACCENT_FROM));
            let _ = with_pop(|p| {
                let (pad, row) = (g.s(PAD), g.s(ROW));
                for (n, text) in p.items.iter().enumerate().skip(p.top).take(p.vis) {
                    let y = pad + (n - p.top) as i32 * row;
                    let r = RECT { left: g.s(6), top: y, right: rc.right - g.s(6), bottom: y + row };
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
                // A scroll bar when the list is longer than the box.
                if p.items.len() > p.vis {
                    let (h, n) = (rc.bottom - 2 * pad, p.items.len() as f32);
                    let th = ((h as f32 * p.vis as f32 / n) as i32).max(g.s(20));
                    let ty = pad + ((h - th) as f32 * p.top as f32 / (n - p.vis as f32)) as i32;
                    g.round(RECT { left: rc.right - g.s(7), top: ty, right: rc.right - g.s(4), bottom: ty + th }, 2, Some(theme::ACCENT_FROM), None);
                }
            });
        });
    });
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
        let w = (below.right - below.left).max(sc(text_w + 28 + 8 + 24 + if items.len() > vis { 8 } else { 0 })).max(sc(160));
        let h = sc(PAD * 2 + ROW * vis as i32);
        let mut at = POINT { x: below.left, y: below.bottom + sc(4) };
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
            let mut top = POINT { x: below.left, y: below.top - sc(4) };
            ClientToScreen(owner, &mut top);
            at.y = (top.y - h).max(wa.top);
        }
        at.x = at.x.min(wa.right - w).max(wa.left);

        POP.with(|p| *p.borrow_mut() = Some(Pop { items: items.to_vec(), checked, hover: checked, top: 0, vis, done: false, result: None }));
        with_pop(|p| {
            if let Some(c) = checked.filter(|&c| c >= p.vis) {
                p.top = (c + 1 - p.vis).min(p.items.len() - p.vis);
            }
        });
        let class = wide("LarpPopup");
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
