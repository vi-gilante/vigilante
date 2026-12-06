//! The update box: a small window in the launcher's look, over the launcher, that stays up while an update
//! downloads and is put in place, so even a download of a second or two is seen. It has no buttons: the
//! program is being replaced, which is not something to stop half way. It closes when the work is done.

use super::super::update;
use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const BOX_W: i32 = 500;
const BOX_H: i32 = 150;

struct Upd {
    tag: String,
    progress: Arc<update::Progress>,
}

thread_local! {
    static UPD: RefCell<Option<Upd>> = const { RefCell::new(None) };
}

fn with_upd<R>(f: impl FnOnce(&Upd) -> R) -> Option<R> {
    UPD.with(|p| p.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
}

pub(super) unsafe extern "system" fn updatebox_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                paint(hwnd);
                EndPaint(hwnd, &ps);
                0
            }
            WM_TIMER => {
                paint(hwnd);
                0
            }
            // Nothing closes it from outside: the work ends it.
            WM_CLOSE | WM_KEYDOWN | WM_LBUTTONDOWN => 0,
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// `3.4 MB`: one decimal, from bytes.
fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1u64 << 20) as f64)
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    super::aa::present(hwnd, rc.right, rc.bottom, (10.0 * k).round() as i32, |mem| {
        let _ = with_ui(|ui| {
            let Some((tag, stage, done, total)) = with_upd(|u| (u.tag.clone(), u.progress.stage.load(Relaxed), u.progress.done.load(Relaxed), u.progress.total.load(Relaxed))) else { return };
            let mut hits = Vec::new();
            let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover: None };
            g.fill(rc, theme::BACKGROUND);
            g.round(RECT { left: 0, top: 0, right: rc.right - 1, bottom: rc.bottom - 1 }, 10, Some(theme::BACKGROUND), Some(theme::ACCENT_FROM));
            g.line(g.r(26, 14, BOX_W - 52, 36), g.f.title, "Updating VIgilante", theme::ACCENT_FROM, 0);
            let (line, frac) = match stage {
                update::STAGE_DOWNLOAD if total > 0 => (format!("Downloading {tag}   {} / {}", mb(done), mb(total)), (done as f32 / total as f32).clamp(0.0, 0.99)),
                update::STAGE_DOWNLOAD => (format!("Downloading {tag}\u{2026}"), 0.0),
                update::STAGE_UNPACK => ("Unpacking\u{2026}".to_owned(), 1.0),
                _ => ("Putting the new version in place\u{2026}".to_owned(), 1.0),
            };
            g.line(g.r(26, 56, BOX_W - 52, 22), g.f.body, &line, theme::TEXT, 0);
            // The bar: a dark track, a pink-to-cyan fill, the percent at its right.
            let track = g.r(26, 92, BOX_W - 52 - 56, 14);
            g.round(track, 7, Some(theme::TITLE_BAND), Some(theme::BORDER));
            let width = ((track.right - track.left) as f32 * frac) as i32;
            if width > g.s(10) {
                g.grad_round(RECT { right: track.left + width, ..track }, 7, theme::ACCENT_FROM, theme::ACCENT_TO);
            }
            g.line(g.r(BOX_W - 26 - 50, 88, 50, 22), g.f.bold, &format!("{}%", (frac * 100.0).round() as i32), theme::VALUE, DT_RIGHT);
        });
    });
}

/// Shows the box over `owner` until `finished` is set (by the thread doing the update).
pub(super) fn run(owner: HWND, tag: &str, progress: Arc<update::Progress>, finished: &AtomicBool) {
    UPD.with(|p| *p.borrow_mut() = Some(Upd { tag: tag.to_owned(), progress }));
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let sc = |v: i32| (v as f32 * k).round() as i32;
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    unsafe {
        let (w, h) = (sc(BOX_W), sc(BOX_H));
        let mut at = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(owner, &mut at);
        let x = (at.left + (at.right - at.left - w) / 2).max(0);
        let y = (at.top + (at.bottom - at.top - h) / 2).max(0);
        let class = wide("LarpUpdateBox");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            // No box: wait for the work here, as the update did before the box.
            while !finished.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            UPD.with(|p| p.borrow_mut().take());
            return;
        }
        EnableWindow(owner, 0);
        ShowWindow(win, SW_SHOW);
        paint(win);
        SetTimer(win, 1, 40, None);
        let mut msg: MSG = std::mem::zeroed();
        // At least a short moment on screen, so a fast download is still seen.
        let shown = std::time::Instant::now();
        while !(finished.load(Relaxed) && shown.elapsed() >= std::time::Duration::from_millis(900)) {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(win, 1);
        EnableWindow(owner, 1);
        DestroyWindow(win);
        SetForegroundWindow(owner);
        InvalidateRect(owner, null(), 0);
        UpdateWindow(owner);
    }
    UPD.with(|p| p.borrow_mut().take());
}
