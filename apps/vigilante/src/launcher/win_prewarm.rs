//! The pre-warm box: a small window in the launcher's look that runs `vigilante shaders precompile`
//! and shows its progress. Launch (once it is done) starts the game; Skip stops the compile and
//! starts the game at once, so the game's own warm-up does the rest; Esc or the close key stops
//! it and does not start the game.

use super::*;
use std::io::Read;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Outcome {
    Launch,
    Skip,
    Cancel,
}

/// What the reader thread learns from the child's output.
#[derive(Default)]
struct Shared {
    done: AtomicU64,
    total: AtomicU64,
    end: AtomicBool,
    last: Mutex<String>,
}

struct Pre {
    shared: Arc<Shared>,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    ready: bool,
    status: String,
    outcome: Option<Outcome>,
}

thread_local! {
    static PRE: RefCell<Option<Pre>> = const { RefCell::new(None) };
}

fn with_pre<R>(f: impl FnOnce(&mut Pre) -> R) -> Option<R> {
    PRE.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// `precompiling   12 / 345 (3%)` -> (12, 345).
fn parse_progress(line: &str) -> Option<(u64, u64)> {
    let rest = line.trim().strip_prefix("precompiling")?;
    let mut parts = rest.split_whitespace();
    let done = parts.next()?.parse().ok()?;
    parts.next().filter(|s| *s == "/")?;
    let total = parts.next()?.parse().ok()?;
    Some((done, total))
}

fn read_output(mut out: impl Read, shared: Arc<Shared>) {
    let mut line = Vec::new();
    let mut buf = [0u8; 512];
    let mut take = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line).trim().to_owned();
        line.clear();
        if let Some((d, t)) = parse_progress(&text) {
            shared.total.store(t, Relaxed);
            shared.done.store(d, Relaxed);
        } else if !text.is_empty() && let Ok(mut l) = shared.last.lock() {
            *l = text;
        }
    };
    while let Ok(n) = out.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if b == b'\r' || b == b'\n' {
                take(&mut line);
            } else {
                line.push(b);
            }
        }
    }
    take(&mut line);
    shared.end.store(true, Relaxed);
}

const BOX_W: i32 = 500;
const BOX_H: i32 = 214;

pub(super) unsafe extern "system" fn prewarm_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let Some(r) = wframe::message(hwnd, msg, l) {
        return r;
    }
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
            WM_TIMER => {
                paint(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32);
                let changed = with_pre(|p| {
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
                with_pre(|p| {
                    let at = p.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, a)| *a);
                    match at {
                        Some(Action::PrewarmLaunch) if p.ready => p.outcome = Some(Outcome::Launch),
                        Some(Action::PrewarmSkip) => p.outcome = Some(Outcome::Skip),
                        Some(Action::FrameClose) => p.outcome = Some(Outcome::Cancel),
                        _ => {}
                    }
                });
                0
            }
            WM_KEYDOWN => {
                with_pre(|p| match w as u32 {
                    k if k == VK_ESCAPE as u32 => p.outcome = Some(Outcome::Cancel),
                    k if k == VK_RETURN as u32 && p.ready => p.outcome = Some(Outcome::Launch),
                    _ => {}
                });
                0
            }
            WM_CLOSE => {
                with_pre(|p| p.outcome = Some(Outcome::Cancel));
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    super::aa::present(hwnd, rc.right, rc.bottom, 0, |mem| {
        let _ = with_ui(|ui| {
            let (hover, shared, ready, status) = with_pre(|p| (p.hover, p.shared.clone(), p.ready, p.status.clone())).unwrap_or_default();
            let mut hits = Vec::new();
            {
                let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover };
                wframe::draw(&mut g, rc, BOX_W, "Pre-warming the shader cache", true);
                let (done, total) = (shared.done.load(Relaxed), shared.total.load(Relaxed));
                let line = if !status.is_empty() {
                    status
                } else if total == 0 {
                    "Starting…".to_owned()
                } else {
                    format!("Compiling pipelines  {done} / {total}")
                };
                g.line(g.r(26, 56, BOX_W - 52, 22), g.f.body, &line, theme::TEXT, 0);
                // The bar: a dark track, a pink-to-cyan fill, the percent at its right.
                let track = g.r(26, 90, BOX_W - 52 - 56, 14);
                g.round(track, 7, Some(theme::TITLE_BAND), Some(theme::BORDER));
                let frac = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else if ready { 1.0 } else { 0.0 };
                let width = ((track.right - track.left) as f32 * frac) as i32;
                if width > g.s(10) {
                    g.grad_round(RECT { right: track.left + width, ..track }, 7, theme::ACCENT_FROM, theme::ACCENT_TO);
                }
                g.line(g.r(BOX_W - 26 - 50, 86, 50, 22), g.f.bold, &format!("{}%", (frac * 100.0).round() as i32), theme::VALUE, DT_RIGHT);
                let hint = if ready { "Done." } else { "Skip starts the game now; the game's own warm-up does the rest." };
                g.line(g.r(26, 118, BOX_W - 52, 20), g.f.small, hint, theme::DIM, 0);
                let (bw, bh, by) = (128, 34, BOX_H - 26 - 34);
                g.button(g.r(BOX_W - 26 - bw * 2 - 12, by, bw, bh), "Skip", Action::PrewarmSkip, false, true);
                g.button(g.r(BOX_W - 26 - bw, by, bw, bh), "Launch", Action::PrewarmLaunch, true, ready);
            }
            let _ = with_pre(|p| p.hits = hits);
        });
    });
}

/// Runs the pre-warm in its box over `owner`; what the person chose.
pub(super) fn run(owner: HWND, profile: &Profile, title: &str, orig: Option<&[String]>) -> Outcome {
    let mut child = match super::super::prewarm(profile, std::path::Path::new(title), orig) {
        Ok(c) => c,
        Err(e) => {
            message(owner, &format!("The pre-warm did not run: {e:#}. The game starts anyway."), "Pre-warm", 0x30);
            return Outcome::Skip;
        }
    };
    let shared = Arc::new(Shared::default());
    match child.stdout.take() {
        Some(out) => {
            let s = shared.clone();
            std::thread::spawn(move || read_output(out, s));
        }
        None => shared.end.store(true, Relaxed),
    }
    PRE.with(|p| *p.borrow_mut() = Some(Pre { shared: shared.clone(), hits: Vec::new(), hover: None, ready: false, status: String::new(), outcome: None }));
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let sc = |v: i32| (v as f32 * k).round() as i32;
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    let outcome = unsafe {
        let (w, h) = (sc(BOX_W), sc(BOX_H));
        let (x, y) = wframe::place(owner, w, h);
        let class = wide("VigilantePrewarm");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED, class.as_ptr(), null(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            let _ = child.kill();
            let _ = child.wait();
            PRE.with(|p| p.borrow_mut().take());
            return Outcome::Skip;
        }
        EnableWindow(owner, 0);
        ShowWindow(win, SW_SHOW);
        SetForegroundWindow(win);
        SetFocus(win);
        paint(win);
        SetTimer(win, 1, 120, None);
        let mut finished = false;
        let mut msg: MSG = std::mem::zeroed();
        loop {
            if with_pre(|p| p.outcome.is_some()).unwrap_or(true) {
                break;
            }
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                with_pre(|p| p.outcome = Some(Outcome::Cancel));
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if !finished && shared.end.load(Relaxed) {
                finished = true;
                let status = child.wait().ok();
                let last = shared.last.lock().map(|l| l.clone()).unwrap_or_default();
                with_pre(|p| {
                    p.ready = true;
                    p.status = match status {
                        Some(s) if s.success() && !last.is_empty() => last.clone(),
                        Some(s) if s.success() => "Cache pre-warmed".to_owned(),
                        Some(s) => format!("The pre-warm stopped ({s}); the game's own warm-up will do it"),
                        None => "The pre-warm stopped".to_owned(),
                    };
                    if shared.total.load(Relaxed) > 0 && status.is_some_and(|s| s.success()) {
                        shared.done.store(shared.total.load(Relaxed), Relaxed);
                    }
                    // At 100%, with nothing wrong, the game starts by itself.
                    if status.is_some_and(|s| s.success()) && p.outcome.is_none() {
                        p.outcome = Some(Outcome::Launch);
                    }
                });
                paint(win);
            }
        }
        KillTimer(win, 1);
        let outcome = with_pre(|p| p.outcome).flatten().unwrap_or(Outcome::Cancel);
        if !finished {
            let _ = child.kill();
            let _ = child.wait();
        }
        EnableWindow(owner, 1);
        DestroyWindow(win);
        SetForegroundWindow(owner);
        InvalidateRect(owner, null(), 0);
        UpdateWindow(owner);
        outcome
    };
    PRE.with(|p| p.borrow_mut().take());
    outcome
}

/// The pre-warm box half way, painted off-screen; then its close button is pressed.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND) -> Option<Outcome> {
    let shared = Arc::new(Shared::default());
    shared.done.store(1234, Relaxed);
    shared.total.store(2900, Relaxed);
    PRE.with(|p| *p.borrow_mut() = Some(Pre { shared, hits: Vec::new(), hover: None, ready: false, status: String::new(), outcome: None }));
    paint(hwnd);
    let close = with_pre(|p| p.hits.iter().find(|h| h.1 == Action::FrameClose).map(|h| h.0)).flatten()?;
    // SAFETY: the box's own procedure on a window of this thread.
    unsafe { prewarm_proc(hwnd, WM_LBUTTONDOWN, 1, super::window_tests::point(close.left + 3, close.top + 3)) };
    PRE.with(|p| p.borrow_mut().take()).and_then(|p| p.outcome)
}
