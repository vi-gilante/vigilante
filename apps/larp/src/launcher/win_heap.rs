//! The NVIDIA shader heap row on the last settings group: the value read
//! off the UI thread, and the elevated `nv-profile --mb N` through UAC.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

use super::heap::{self, Heap};
use super::*;

/// The height of the row.
pub(super) const HEAP_H: i32 = 124;
/// Posted to the window when a read has finished.
pub(super) const WM_HEAP: u32 = 0x8001;

static RESULT: Mutex<Option<Heap>> = Mutex::new(None);
static MAIN: AtomicIsize = AtomicIsize::new(0);
const TITLE_EXE: &str = "game_scarlett_master.exe";

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(hwnd: *mut std::ffi::c_void, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

/// What the driver holds for this program and the title's executable.
fn read_now() -> Heap {
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    let names = crate::nvprofile::exe_names(own.as_deref(), &[TITLE_EXE.to_owned()]);
    let mut best: Option<Option<u32>> = None;
    for n in names {
        match crate::nvprofile::query_heap_mb(&n) {
            None => {}
            Some(None) => {
                best.get_or_insert(None);
            }
            Some(Some(mb)) => best = Some(Some(best.flatten().map_or(mb, |b| b.max(mb)))),
        }
    }
    Heap::from_query(best)
}

/// Reads the value on a thread of its own and posts `WM_HEAP`. With `expect`
/// it looks again each second (up to 25 s) until the heap is that size.
pub(super) fn start_read(hwnd: HWND, expect: Option<u32>) {
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    std::thread::spawn(move || {
        let tries = if expect.is_some() { 25 } else { 1 };
        let mut got = Heap::Unknown;
        for n in 0..tries {
            if n > 0 {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
            got = read_now();
            if expect.is_none() || got == Heap::Set(expect.unwrap_or(0)) {
                break;
            }
        }
        *RESULT.lock().unwrap_or_else(|e| e.into_inner()) = Some(got);
        // SAFETY: the window handle of this process; a failed post is harmless.
        unsafe { PostMessageW(MAIN.load(Ordering::SeqCst) as HWND, WM_HEAP, 0, 0) };
    });
}

/// A finished read arrives: store it and say what it shows.
pub(super) fn arrived() {
    let Some(h) = RESULT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    with_ui(|ui| {
        let was_waiting = ui.heap_waiting.take();
        ui.heap = h;
        match (was_waiting, h) {
            (Some(mb), Heap::Set(now)) if now == mb => ui.say(&format!("NVIDIA shader heap is now {now} MiB. Start the game again for it to apply."), true),
            (Some(_), _) => ui.say("The shader heap did not change (the admin prompt may have been refused). Press Refresh to look again.", false),
            _ => {}
        }
    });
}

/// Starts `vigilante.exe nv-profile --mb N` as Administrator; Windows asks first.
pub(super) fn set(hwnd: HWND) {
    let Some(mb) = with_ui(|ui| heap::CHOICES[ui.heap_choice.min(heap::CHOICES.len() - 1)]) else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&heap::args(mb, Some(TITLE_EXE))));
    // SAFETY: zero-ended strings that live through the call.
    let r = unsafe { ShellExecuteW(hwnd as *mut std::ffi::c_void, verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), 0) };
    if r > 32 {
        with_ui(|ui| {
            ui.heap_waiting = Some(mb);
            ui.say(&format!("Waiting for the admin step to set {mb} MiB..."), true);
        });
        start_read(hwnd, Some(mb));
    } else {
        with_ui(|ui| ui.say("Cancelled at the admin prompt: nothing was changed.", false));
    }
}

pub(super) fn refresh(hwnd: HWND) {
    with_ui(|ui| {
        if ui.heap.is_nvidia() {
            ui.heap = Heap::Unknown;
        }
    });
    start_read(hwnd, None);
}

/// The row: value, the size choice, the button, Refresh.
pub(super) fn heap_row(g: &mut G, ui: &Ui, y: i32, cx: i32, cwid: i32, area: RECT) {
    let clipped = |r: RECT| RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r };
    let row = g.r(cx, y, cwid - 14, HEAP_H);
    g.fill(RECT { top: row.bottom - 1, ..row }, theme::RULE);
    let on = ui.heap.is_nvidia();
    let (label, about) = ("NVIDIA shader heap", "Compiled pipelines live in a heap of 512 MiB by default; a bigger one avoids Device Lost crashes on NVIDIA cards.");
    g.line(g.r(cx + 14, y + 10, 300, 24), g.f.bold, label, if on { theme::MARK } else { theme::DIM }, 0);
    let col = if !on { theme::DIM } else if ui.heap.warn() { theme::LATER } else { theme::VALUE };
    g.line(g.r(cx + 14 + 210, y + 10, cwid - 260, 24), g.f.bold, &ui.heap.text(), col, 0);
    g.line(g.r(cx + 14, y + 38, cwid - 40, 22), g.f.small, about, theme::DIM, 0);
    let (by, bh) = (y + 74, 36);
    let mb = heap::CHOICES[ui.heap_choice.min(heap::CHOICES.len() - 1)];
    let ch = g.r(cx + 14, by, 120, bh);
    let btn = g.r(cx + 146, by, 270, bh);
    let rf = g.r(cx + 428, by, 100, bh);
    for (r, a) in [(ch, Action::HeapSize), (rf, Action::HeapRefresh)] {
        g.round(r, 8, Some(theme::BACKGROUND), Some(if on && g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
    }
    g.line(RECT { left: ch.left + g.s(14), ..ch }, g.f.body, &format!("{mb} MB"), if on { theme::VALUE } else { theme::DIM }, 0);
    g.line(RECT { right: ch.right - g.s(12), ..ch }, g.f.small, "\u{25be}", theme::DIM, DT_RIGHT);
    g.line(rf, g.f.body, "Refresh", if on { theme::TEXT } else { theme::DIM }, DT_CENTER);
    if on {
        g.grad_round(btn, 8, theme::ACCENT_FROM, super::chrome::PINK2);
    } else {
        g.round(btn, 8, Some(theme::BACKGROUND), Some(theme::BORDER));
    }
    g.line(btn, g.f.bold, &heap::button(mb), if on { (255, 255, 255) } else { theme::DIM }, DT_CENTER);
    if on {
        g.hit(clipped(ch), Action::HeapSize);
        g.hit(clipped(btn), Action::HeapSet);
        g.hit(clipped(rf), Action::HeapRefresh);
    }
}
