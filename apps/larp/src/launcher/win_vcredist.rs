//! The Visual C++ runtime in the window: the files' versions, the warning on
//! the PLAY page, and on a click the question, the download from Microsoft, the
//! check of its signature and the elevated install. Nothing without the click.

use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

use super::heap::Outcome as Ran;
use super::super::trust;
use super::super::vcredist::{self, Found, Outcome, Version};
use super::*;

/// How long the installer is waited for.
const WAIT_MS: u32 = 15 * 60 * 1000;

/// A file's version, from `version.dll` of System32 itself: the program does not import it,
/// so that a proxy of that name beside it is not loaded by the launcher.
pub(super) fn file_version(path: &Path) -> Option<Version> {
    type Size = unsafe extern "system" fn(*const u16, *mut u32) -> u32;
    type Read = unsafe extern "system" fn(*const u16, u32, u32, *mut std::ffi::c_void) -> i32;
    type Query = unsafe extern "system" fn(*const std::ffi::c_void, *const u16, *mut *const u32, *mut u32) -> i32;
    let dll = system_dir().join("version.dll");
    let (dll, name, root) = (wide(&dll.to_string_lossy()), wide(&path.to_string_lossy()), wide("\\"));
    // SAFETY: the three functions with their documented signatures; the buffer is as long as
    // asked for and outlives the pointer into it.
    unsafe {
        let module = LoadLibraryExW(dll.as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let size: Size = std::mem::transmute(GetProcAddress(module, c"GetFileVersionInfoSizeW".as_ptr().cast())?);
        let read: Read = std::mem::transmute(GetProcAddress(module, c"GetFileVersionInfoW".as_ptr().cast())?);
        let query: Query = std::mem::transmute(GetProcAddress(module, c"VerQueryValueW".as_ptr().cast())?);
        let mut unused = 0;
        let n = size(name.as_ptr(), &mut unused);
        if n == 0 {
            return None;
        }
        let mut data = vec![0u8; n as usize];
        if read(name.as_ptr(), 0, n, data.as_mut_ptr().cast()) == 0 {
            return None;
        }
        // VS_FIXEDFILEINFO: signature, structure version, file version high, file version low.
        let (mut info, mut len) = (null(), 0u32);
        if query(data.as_ptr().cast(), root.as_ptr(), &mut info, &mut len) == 0 || info.is_null() || len < 16 {
            return None;
        }
        let (high, low) = (info.add(2).read_unaligned(), info.add(3).read_unaligned());
        Some([(high >> 16) as u16, high as u16, (low >> 16) as u16, low as u16])
    }
}

fn system_dir() -> PathBuf {
    let mut buf = [0u16; 260];
    // SAFETY: a buffer of the length given.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    match n {
        0 => PathBuf::from("C:\\Windows\\System32"),
        n => PathBuf::from(String::from_utf16_lossy(&buf[..n.min(buf.len())])),
    }
}

/// The runtime the game would get, as the files are now.
pub(super) fn read_now() -> Vec<Found> {
    vcredist::find(&super::super::bin_dir(), &system_dir(), file_version)
}

/// Downloads the redistributable into `folder`, checks it and runs it elevated.
fn install(hwnd: isize, folder: &Path, busy: &updatebox::Busy) -> Outcome {
    let file = folder.join("vc_redist.x64.exe");
    busy.set("Downloading from Microsoft\u{2026}", None);
    let got = std::fs::create_dir_all(folder)
        .map_err(anyhow::Error::from)
        .and_then(|()| super::super::http::download(vcredist::URL, &file, 60, &mut |bytes| busy.set(&format!("Downloading from Microsoft   {:.1} MB", bytes as f64 / f64::from(1 << 20)), None)));
    if let Err(e) = got {
        return Outcome::NoDownload(format!("{e:#}"));
    }
    // Held open for reading only: nothing can change the file between the check and the run.
    let Ok(_held) = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file) else { return Outcome::NoDownload("the file cannot be opened".to_owned()) };
    busy.set("Checking Microsoft's signature\u{2026}", None);
    if !trust::signed_by_microsoft(&file) {
        return Outcome::NotTrusted;
    }
    busy.set("Installing (Windows asks for administrator rights)\u{2026}", None);
    match elevated(hwnd as HWND, &file, vcredist::ARGS, WAIT_MS, SW_SHOWNORMAL) {
        Ran::Declined => Outcome::Declined,
        Ran::NotStarted(e) => Outcome::NotStarted(e),
        Ran::Ended(code) => Outcome::Ended(code),
        Ran::StillRunning => Outcome::StillRunning,
    }
}

/// The folder of one download: new and empty, so nothing lies beside the installer.
fn download_folder() -> PathBuf {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!("vigilante-runtime-{}-{stamp}", std::process::id()))
}

/// Takes the download away again (a running installer keeps its own file).
fn clean_up(folder: &Path) {
    let _ = std::fs::remove_file(folder.join("vc_redist.x64.exe"));
    let _ = std::fs::remove_dir(folder);
}

/// What is asked before anything is downloaded.
pub(super) fn question() -> String {
    format!(
        "Download Microsoft's Visual C++ x64 runtime (about {} MB) and install it?\n\nFrom {}\n\nIts signature is checked first, then Windows asks for administrator rights.",
        vcredist::MB,
        vcredist::URL
    )
}

/// The warning's button.
pub(super) fn offer(hwnd: HWND) {
    // Yes / No, with the question sign.
    if message(hwnd, &question(), "Visual C++ runtime", 0x4 | 0x20) != 6 {
        return;
    }
    let (busy, done) = (updatebox::Busy::new("Starting\u{2026}"), Arc::new(AtomicBool::new(false)));
    let owner = hwnd as isize;
    let (theirs, finished) = (busy.clone(), done.clone());
    let worker = std::thread::spawn(move || {
        let folder = download_folder();
        let outcome = install(owner, &folder, &theirs);
        clean_up(&folder);
        finished.store(true, Ordering::Relaxed);
        outcome
    });
    updatebox::run_job(hwnd, "Visual C++ runtime", busy, &done);
    let outcome = worker.join().unwrap_or(Outcome::NotStarted(0));
    let after = read_now();
    let (text, ok) = vcredist::result(&outcome, &after);
    with_ui(|ui| {
        ui.runtime = after;
        ui.runtime_note = (!ok).then(|| text.clone());
        ui.say(&text, ok);
    });
    message(hwnd, &text, "Visual C++ runtime", if ok { 0x40 } else { 0x30 });
}

/// The warning across the top of the PLAY page, `y` down from the window's top.
pub(super) fn warning(g: &mut G, ui: &Ui, w_: &vcredist::Warning, y: i32) {
    let (x, w) = (28, W - 56);
    g.round(g.r(x, y, w, WARN_H), 12, Some(theme::SELECTED_BAND), Some(theme::LATER));
    g.round(g.r(x + 14, y + 14, 6, WARN_H - 28), 3, Some(theme::LATER), None);
    let bw = if w_.install { 280 } else { 0 };
    let tw = w - bw - 70;
    g.line(g.r(x + 34, y + 11, tw, 24), g.f.bold, w_.title, theme::LATER, 0);
    let (text, colour) = match &ui.runtime_note {
        Some(t) => (t.as_str(), theme::FIXED),
        None => (w_.detail.as_str(), theme::TEXT),
    };
    g.line(g.r(x + 34, y + 39, tw, 22), g.f.small, text, colour, DT_END_ELLIPSIS);
    if w_.install {
        g.button(g.r(x + w - bw - 18, y + (WARN_H - 40) / 2, bw, 40), "Download and install\u{2026}", Action::RuntimeFix, true, true);
    }
}
