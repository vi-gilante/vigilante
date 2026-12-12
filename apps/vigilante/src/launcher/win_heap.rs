//! The NVIDIA shader heap in the window: the value read off the UI thread,
//! the warning on the PLAY page, the row on the last settings group, and the
//! elevated `nv-profile --mb N` through UAC.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_CANCELLED, GetLastError, WAIT_OBJECT_0};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW, ShellExecuteW};

use super::heap::{self, Heap, Outcome};
use super::*;

/// The height of the settings row.
pub(super) const HEAP_H: i32 = 124;
/// The height of the PLAY page's warning.
pub(super) const WARN_H: i32 = 72;
/// Posted to the window when a read or an elevated run has finished.
pub(super) const WM_HEAP: u32 = 0x8001;
/// How long the elevated run is waited for once Windows has started it.
const WAIT_MS: u32 = 60_000;

/// A reading, and the size asked for and what became of the run, if one was made.
type Reading = (Heap, Option<(u32, Outcome)>);

static RESULTS: Mutex<Vec<Reading>> = Mutex::new(Vec::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);
const TITLE_EXE: &str = "game_scarlett_master.exe";

/// What the driver holds for the program that runs the game: this one, under
/// the name it has on disk (the title runs inside it).
fn read_now() -> Heap {
    let own = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    Heap::from_query(crate::nvprofile::query_heap_mb(own.as_deref().unwrap_or("vigilante.exe")))
}

fn deliver(r: Reading) {
    RESULTS.lock().unwrap_or_else(|e| e.into_inner()).push(r);
    // SAFETY: the window handle of this process; a failed post is harmless.
    unsafe { PostMessageW(MAIN.load(Ordering::SeqCst) as HWND, WM_HEAP, 0, 0) };
}

/// Reads the value on a thread of its own and posts `WM_HEAP`.
pub(super) fn start_read(hwnd: HWND) {
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    std::thread::spawn(|| deliver((read_now(), None)));
}

/// Runs `file` with `params` as Administrator (Windows asks first) and waits for it.
pub(super) fn elevated(owner: HWND, file: &std::path::Path, params: &str, wait_ms: u32, show: i32) -> Outcome {
    let (verb, file, params) = (wide("runas"), wide(&file.to_string_lossy()), wide(params));
    // SAFETY: the strings and the struct live through the calls; the process handle is closed here.
    unsafe {
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC;
        info.hwnd = owner;
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = show;
        let out = if ShellExecuteExW(&mut info) == 0 {
            match GetLastError() {
                ERROR_CANCELLED => Outcome::Declined,
                e => Outcome::NotStarted(e),
            }
        } else if info.hProcess.is_null() {
            Outcome::StillRunning
        } else {
            let mut code = 1u32;
            let ended = WaitForSingleObject(info.hProcess, wait_ms) == WAIT_OBJECT_0 && GetExitCodeProcess(info.hProcess, &mut code) != 0;
            CloseHandle(info.hProcess);
            if ended { Outcome::Ended(code as i32) } else { Outcome::StillRunning }
        };
        if com >= 0 {
            CoUninitialize();
        }
        out
    }
}

/// A finished read arrives: store it and, after a run, say what it shows.
pub(super) fn arrived() {
    let got = std::mem::take(&mut *RESULTS.lock().unwrap_or_else(|e| e.into_inner()));
    with_ui(|ui| {
        for (h, run) in got {
            apply(ui, h, run);
        }
    });
}

pub(super) fn apply(ui: &mut Ui, h: Heap, run: Option<(u32, Outcome)>) {
    ui.heap = h;
    if let Some((mb, outcome)) = run {
        ui.heap_waiting = None;
        let (text, ok) = heap::result(outcome, mb, h);
        ui.say(&text, ok);
        ui.heap_note = (!ok).then_some(text);
    }
}

/// Sets `mb` MiB through an elevated run; only ever from a click.
fn set(hwnd: HWND, mb: u32) {
    let go = with_ui(|ui| {
        if ui.heap_waiting.is_some() {
            return false;
        }
        ui.heap_waiting = Some(mb);
        ui.heap_note = None;
        ui.say(&format!("Waiting for Windows to set the shader heap to {mb} MiB..."), true);
        true
    });
    if go != Some(true) {
        return;
    }
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    std::thread::spawn(move || {
        let owner = MAIN.load(Ordering::SeqCst) as HWND;
        let outcome = match std::env::current_exe() {
            Ok(exe) => elevated(owner, &exe, &heap::args(mb, Some(TITLE_EXE)), WAIT_MS, SW_HIDE),
            Err(_) => Outcome::NotStarted(0),
        };
        deliver((read_now(), Some((mb, outcome))));
    });
}

/// The settings row's button: the size chosen there.
pub(super) fn set_chosen(hwnd: HWND) {
    if let Some(mb) = with_ui(|ui| heap::CHOICES[ui.heap_choice.min(heap::CHOICES.len() - 1)]) {
        set(hwnd, mb);
    }
}

/// The warning's button: the size that suits the card.
pub(super) fn set_recommended(hwnd: HWND) {
    if let Some(mb) = with_ui(|ui| recommended_for(ui)) {
        set(hwnd, mb);
    }
}

pub(super) fn recommended_for(ui: &Ui) -> u32 {
    heap::recommended(heap::card_mib(&ui.adapters, ui.card()))
}

pub(super) fn refresh(hwnd: HWND) {
    let go = with_ui(|ui| {
        if ui.heap_waiting.is_some() {
            return false;
        }
        if ui.heap.is_nvidia() {
            ui.heap = Heap::Unknown;
        }
        ui.heap_note = None;
        true
    });
    if go == Some(true) {
        start_read(hwnd);
    }
}

/// A warning across the top of the PLAY page, `y` down from the window's top: a title, a line
/// under it, and a button (its words, what it does, whether it can be pressed).
pub(super) fn strip(g: &mut G, y: i32, title: &str, detail: (&str, Rgb), button: Option<(&str, Action, bool)>) {
    let (x, w) = (28, W - 56);
    g.round(g.r(x, y, w, WARN_H), 12, Some(theme::SELECTED_BAND), Some(theme::LATER));
    g.round(g.r(x + 14, y + 14, 6, WARN_H - 28), 3, Some(theme::LATER), None);
    let bw = if button.is_some() { 280 } else { 0 };
    let tw = w - bw - 70;
    g.line(g.r(x + 34, y + 11, tw, 24), g.f.bold, title, theme::LATER, DT_END_ELLIPSIS);
    g.line(g.r(x + 34, y + 39, tw, 22), g.f.small, detail.0, detail.1, DT_END_ELLIPSIS);
    if let Some((words, action, on)) = button {
        g.button(g.r(x + w - bw - 18, y + (WARN_H - 40) / 2, bw, 40), words, action, true, on);
    }
}

/// The shader heap's warning.
pub(super) fn warning(g: &mut G, ui: &Ui, y: i32) {
    let detail = match &ui.heap_note {
        Some(t) => (t.as_str(), theme::FIXED),
        None => ("The game can crash with a lost device (0x887A0005). A driver update puts the heap back to 512 MiB.", theme::TEXT),
    };
    let busy = ui.heap_waiting.is_some();
    let label = if busy { "Waiting for Windows\u{2026}".to_owned() } else { heap::button(recommended_for(ui)) };
    strip(g, y, "NVIDIA shader heap is at the 512 MiB default", detail, Some((&label, Action::HeapFix, !busy)));
}

/// The driver warning's button. Opens the page; nothing is downloaded or installed.
pub(super) fn open_driver_page(hwnd: HWND) {
    let (verb, page) = (wide("open"), wide(super::super::driver::PAGE));
    // SAFETY: zero-ended strings that live through the call.
    let done = unsafe { ShellExecuteW(hwnd, verb.as_ptr(), page.as_ptr(), null(), null(), SW_SHOWNORMAL) };
    with_ui(|ui| {
        if done as usize > 32 {
            ui.say("NVIDIA's driver page is opening in your browser.", true);
        } else {
            ui.say(&format!("The browser did not open. The page is {}", super::super::driver::PAGE), false);
        }
    });
}

/// The settings row: value, the size choice, the button, Refresh.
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
    let busy = ui.heap_waiting.is_some();
    if on && !busy {
        g.grad_round(btn, 8, theme::ACCENT_FROM, super::chrome::PINK2);
    } else {
        g.round(btn, 8, Some(theme::BACKGROUND), Some(theme::BORDER));
    }
    let words = if busy { "Waiting for Windows\u{2026}".to_owned() } else { heap::button(mb) };
    g.line(btn, g.f.bold, &words, if on && !busy { (255, 255, 255) } else { theme::DIM }, DT_CENTER);
    if on {
        g.hit(clipped(ch), Action::HeapSize);
        g.hit(clipped(btn), Action::HeapSet);
        g.hit(clipped(rf), Action::HeapRefresh);
    }
}
