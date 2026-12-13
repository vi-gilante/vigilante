//! The program's side of the shim: what the C++ calls, and the install.

use std::ffi::{CStr, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

unsafe extern "C" {
    fn vg_kero_bind(base: *mut c_void) -> *mut c_void;
    fn vg_kero_tick(context: *mut c_void);
    fn vg_kero_original(original: *mut c_void);
    fn vg_kero_register();
    fn vg_kero_online_register();
}

/// The first instructions of the native the tick goes on (PLAYER_PED_ID, build 1.0.2.1):
/// `push rsi; push rdi; push rbx; sub rsp, 30h`.
const ENTRY: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x30];

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static FOLDER: OnceLock<Vec<u16>> = OnceLock::new();

/// Puts Kerosene in: reads the natives of the title mapped at `base`, writes its lists under
/// `dir` and detours its tick. Whether it is in; every reason it is not goes to the log.
///
/// # Safety
/// `base` is the title's mapped image and no title code runs yet.
pub unsafe fn install(base: usize, dir: &Path) -> bool {
    if let Err(e) = super::write_data(dir) {
        tracing::warn!("Kerosene is off: its folder could not be written: {e}");
        return false;
    }
    let mut folder: Vec<u16> = dir.as_os_str().encode_wide().collect();
    folder.extend([u16::from(b'\\'), 0]);
    let _ = FOLDER.set(folder);
    // SAFETY: by contract.
    if !unsafe { hook(base) } {
        return false;
    }
    // SAFETY: the detour is in and no title code runs yet.
    unsafe { vg_kero_register() };
    tracing::info!("Kerosene is on (F9, or RB + d-pad left); its files are in {}", dir.display());
    true
}

static HOOKED: AtomicBool = AtomicBool::new(false);

/// Puts only the script tick in (the natives read, the tick detoured), for a mod that runs its
/// own script on it. Done once: a second call, from Kerosene or another mod, answers as the first.
///
/// # Safety
/// `base` is the title's mapped image and no title code runs yet.
pub unsafe fn hook(base: usize) -> bool {
    if HOOKED.load(Ordering::Acquire) {
        return true;
    }
    // SAFETY: the mapped image, by contract.
    let target = unsafe { vg_kero_bind(base as *mut c_void) } as usize;
    if target == 0 {
        tracing::warn!("the script tick is off: this game build lacks the natives it needs");
        return false;
    }
    // SAFETY: `target` is that function's start in the mapped image; the bytes are compared
    // before anything is written; no title code runs yet; the hook has the handler's signature.
    if let Err(e) = unsafe { vg_loader::detour(target, &ENTRY, &[], vg_kero_tick as *const () as usize, &ORIGINAL) } {
        tracing::warn!("the script tick was not placed: {e}");
        return false;
    }
    // SAFETY: the detour is in and no title code runs yet.
    unsafe { vg_kero_original(ORIGINAL.load(Ordering::Acquire) as *mut c_void) };
    HOOKED.store(true, Ordering::Release);
    true
}

/// Registers the online mod's script (`shim/bridge.cpp`), after `hook` has answered true.
///
/// # Safety
/// No title code runs yet.
pub unsafe fn register_online() {
    // SAFETY: by contract.
    unsafe { vg_kero_online_register() };
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_online_role() -> i32 {
    crate::online::driver().map_or(0, |d| d.role())
}

/// The next command for the game, as text in `buf` (`cap` bytes): its length, 0 when none.
#[unsafe(no_mangle)]
unsafe extern "C" fn vg_kero_online_poll(buf: *mut c_char, cap: i32) -> i32 {
    let Some(text) = crate::online::driver().and_then(|d| d.poll()) else { return 0 };
    let bytes = text.as_bytes();
    let n = bytes.len().min((cap.max(1) as usize) - 1);
    // SAFETY: the shim gives `cap` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), buf.cast::<u8>(), n);
        *buf.add(n) = 0;
    }
    n as i32
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vg_kero_online_send(text: *const c_char) {
    // SAFETY: the shim gives a NUL-terminated line.
    let line = unsafe { string(text) };
    if let Some(d) = crate::online::driver() {
        d.emit(&line);
    }
}

/// # Safety
/// `text` is null or NUL-terminated.
unsafe fn string(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: by contract.
    unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned()
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_data_dir() -> *const u16 {
    FOLDER.get().map_or([0u16].as_ptr(), |f| f.as_ptr())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vg_kero_log(text: *const c_char) {
    // SAFETY: the shim passes a NUL-terminated string.
    tracing::info!("Kerosene: {}", unsafe { string(text) });
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vg_kero_notice(text: *const c_char) {
    // SAFETY: as above.
    crate::panel::notice(unsafe { string(text) });
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_block(what: u32) {
    vg_hle::modinput::block(what);
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_panel_begin() {
    crate::panel::begin();
}

#[unsafe(no_mangle)]
unsafe extern "C" fn vg_kero_panel_row(kind: i32, left: *const c_char, right: *const c_char, tone: i32) {
    // SAFETY: as above.
    unsafe { crate::panel::row(kind, &string(left), &string(right), tone) };
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_panel_end() {
    crate::panel::end();
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_panel_hide() {
    crate::panel::hide();
}

#[unsafe(no_mangle)]
extern "C" fn vg_kero_frame() {
    crate::panel::publish();
}
