//! The progress box: a small window in the launcher's look, over the launcher, that stays up while a job on
//! another thread runs (an update downloading and being put in place, the save library being fetched), so
//! the launcher does not look frozen even when the job takes a second or two. It has no buttons: an update
//! replaces the program, which is not something to stop half way. It closes when the job is done.

use super::super::update;
use super::*;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

const BOX_W: i32 = 500;
const BOX_H: i32 = 150;

/// What a job says to the box: a line, and how far it is (`None`: not known, a moving bar is drawn).
pub(super) struct Busy {
    line: Mutex<String>,
    permille: AtomicU32,
}

const UNKNOWN: u32 = u32::MAX;

impl Busy {
    pub(super) fn new(line: &str) -> Arc<Busy> {
        Arc::new(Busy { line: Mutex::new(line.to_owned()), permille: AtomicU32::new(UNKNOWN) })
    }

    pub(super) fn set(&self, line: &str, frac: Option<f32>) {
        if let Ok(mut l) = self.line.lock() {
            *l = line.to_owned();
        }
        self.permille.store(frac.map_or(UNKNOWN, |f| (f.clamp(0.0, 1.0) * 1000.0) as u32), Relaxed);
    }
}

enum Source {
    Update { tag: String, progress: Arc<update::Progress> },
    Job { title: String, busy: Arc<Busy> },
}

thread_local! {
    static SRC: RefCell<Option<Source>> = const { RefCell::new(None) };
}

fn with_src<R>(f: impl FnOnce(&Source) -> R) -> Option<R> {
    SRC.with(|p| p.try_borrow().ok().and_then(|g| g.as_ref().map(f)))
}

pub(super) unsafe extern "system" fn updatebox_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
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

/// The title, the line and how far (`None`: not known) of what the box is showing.
fn say() -> Option<(String, String, Option<f32>)> {
    with_src(|s| match s {
        Source::Update { tag, progress } => {
            let (stage, done, total) = (progress.stage.load(Relaxed), progress.done.load(Relaxed), progress.total.load(Relaxed));
            let (line, frac) = match stage {
                update::STAGE_DOWNLOAD if total > 0 => (format!("Downloading {tag}   {} / {}", mb(done), mb(total)), Some((done as f32 / total as f32).clamp(0.0, 0.99))),
                update::STAGE_DOWNLOAD => (format!("Downloading {tag}\u{2026}"), None),
                update::STAGE_UNPACK => ("Unpacking\u{2026}".to_owned(), Some(1.0)),
                _ => ("Putting the new version in place\u{2026}".to_owned(), Some(1.0)),
            };
            ("Updating VIgilante".to_owned(), line, frac)
        }
        Source::Job { title, busy } => {
            let p = busy.permille.load(Relaxed);
            (title.clone(), busy.line.lock().map(|l| l.clone()).unwrap_or_default(), (p != UNKNOWN).then_some(p as f32 / 1000.0))
        }
    })
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    super::aa::present(hwnd, rc.right, rc.bottom, 0, |mem| {
        let _ = with_ui(|ui| {
            let Some((title, line, frac)) = say() else { return };
            let mut hits = Vec::new();
            let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover: None };
            wframe::draw(&mut g, rc, BOX_W, &title, false);
            g.line(g.r(26, 56, BOX_W - 52, 22), g.f.body, &line, theme::TEXT, 0);
            // The bar: a dark track, a pink-to-cyan fill, the percent at its right. Not knowing how far, a
            // piece of the fill moves along the track.
            let track = g.r(26, 92, BOX_W - 52 - 56, 14);
            g.round(track, 7, Some(theme::TITLE_BAND), Some(theme::BORDER));
            let span = track.right - track.left;
            match frac {
                Some(f) => {
                    let width = (span as f32 * f) as i32;
                    if width > g.s(10) {
                        g.grad_round(RECT { right: track.left + width, ..track }, 7, theme::ACCENT_FROM, theme::ACCENT_TO);
                    }
                    g.line(g.r(BOX_W - 26 - 50, 88, 50, 22), g.f.bold, &format!("{}%", (f * 100.0).round() as i32), theme::VALUE, DT_RIGHT);
                }
                None => {
                    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
                    let t = (ms % 1400) as f32 / 1400.0;
                    let piece = span / 4;
                    let left = track.left + ((span - piece) as f32 * (1.0 - (2.0 * t - 1.0).abs())) as i32;
                    g.grad_round(RECT { left, right: left + piece, ..track }, 7, theme::ACCENT_FROM, theme::ACCENT_TO);
                }
            }
        });
    });
}

fn show(owner: HWND, source: Source, finished: &AtomicBool) {
    SRC.with(|p| *p.borrow_mut() = Some(source));
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let sc = |v: i32| (v as f32 * k).round() as i32;
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    unsafe {
        let (w, h) = (sc(BOX_W), sc(BOX_H));
        let (x, y) = wframe::place(owner, w, h);
        let class = wide("VigilanteUpdateBox");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            // No box: wait for the work here, as before the box.
            while !finished.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(40));
            }
            SRC.with(|p| p.borrow_mut().take());
            return;
        }
        EnableWindow(owner, 0);
        ShowWindow(win, SW_SHOW);
        paint(win);
        SetTimer(win, 1, 40, None);
        let mut msg: MSG = std::mem::zeroed();
        // At least a short moment on screen, so a fast job is still seen.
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
    SRC.with(|p| p.borrow_mut().take());
}

/// The update box over `owner` until `finished` is set (by the thread doing the update).
pub(super) fn run(owner: HWND, tag: &str, progress: Arc<update::Progress>, finished: &AtomicBool) {
    show(owner, Source::Update { tag: tag.to_owned(), progress }, finished);
}

/// A box for a job of any kind: `title`, and what the job says through `busy`.
pub(super) fn run_job(owner: HWND, title: &str, busy: Arc<Busy>, finished: &AtomicBool) {
    show(owner, Source::Job { title: title.to_owned(), busy }, finished);
}

/// The progress box of a job half done, painted off-screen.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND) {
    let busy = Busy::new("Downloading the save library   3.4 MB / 7.9 MB");
    busy.set("Downloading the save library   3.4 MB / 7.9 MB", Some(0.43));
    SRC.with(|p| *p.borrow_mut() = Some(Source::Job { title: "Fetching saves".to_owned(), busy }));
    paint(hwnd);
    SRC.with(|p| p.borrow_mut().take());
}
