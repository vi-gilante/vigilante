//! Windows functions the controls use directly: modules and exports, the window (focus, the
//! window procedure for the wheel and raw mouse input) and the async key state for mouse buttons.

use core::ffi::c_void;

use crate::win::{self, Lazy};

pub type Hwnd = *mut c_void;
pub const GWLP_WNDPROC: i32 = -4;
pub const WM_MOUSEWHEEL: u32 = 0x020A;

static GET_ASYNC_KEY_STATE: Lazy = Lazy::new("user32.dll", "GetAsyncKeyState");
static GET_FOREGROUND_WINDOW: Lazy = Lazy::new("user32.dll", "GetForegroundWindow");
static GET_WINDOW_THREAD_PROCESS_ID: Lazy = Lazy::new("user32.dll", "GetWindowThreadProcessId");
static GET_WINDOW_LONG_PTR_W: Lazy = Lazy::new("user32.dll", "GetWindowLongPtrW");
static SET_WINDOW_LONG_PTR_W: Lazy = Lazy::new("user32.dll", "SetWindowLongPtrW");
static CALL_WINDOW_PROC_W: Lazy = Lazy::new("user32.dll", "CallWindowProcW");
static GET_CURRENT_PROCESS_ID: Lazy = Lazy::new("kernel32.dll", "GetCurrentProcessId");
static GET_CURSOR_POS: Lazy = Lazy::new("user32.dll", "GetCursorPos");
static GET_CURSOR_INFO: Lazy = Lazy::new("user32.dll", "GetCursorInfo");
static SCREEN_TO_CLIENT: Lazy = Lazy::new("user32.dll", "ScreenToClient");
static GET_CLIENT_RECT: Lazy = Lazy::new("user32.dll", "GetClientRect");
static SHOW_CURSOR: Lazy = Lazy::new("user32.dll", "ShowCursor");
static SET_CURSOR: Lazy = Lazy::new("user32.dll", "SetCursor");
static LOAD_CURSOR_W: Lazy = Lazy::new("user32.dll", "LoadCursorW");
static CLIP_CURSOR: Lazy = Lazy::new("user32.dll", "ClipCursor");
static GET_CLIP_CURSOR: Lazy = Lazy::new("user32.dll", "GetClipCursor");
static SET_CURSOR_POS: Lazy = Lazy::new("user32.dll", "SetCursorPos");
static CLIENT_TO_SCREEN: Lazy = Lazy::new("user32.dll", "ClientToScreen");
static READ_PROCESS_MEMORY: Lazy = Lazy::new("kernel32.dll", "ReadProcessMemory");
static GET_CURRENT_PROCESS: Lazy = Lazy::new("kernel32.dll", "GetCurrentProcess");

/// A loaded module's base, by file name (case-insensitive).
///
/// # Safety
/// Walks the loader's module list.
pub unsafe fn find_module(name: &str) -> Option<*const u8> {
    let b = win::module(name);
    (b != 0).then_some(b as *const u8)
}

/// An export of the module at `module_base` (forwarders followed).
///
/// # Safety
/// `module_base` is a loaded module.
pub unsafe fn find_export(module_base: *const u8, name: &str) -> Option<*const c_void> {
    let a = win::exported(module_base as usize, name);
    (a != 0).then_some(a as *const c_void)
}

/// `GetAsyncKeyState(vk) < 0`.
pub fn async_key_down(vk: i32) -> bool {
    let f = GET_ASYNC_KEY_STATE.get();
    if f == 0 {
        return false;
    }
    // SAFETY: GetAsyncKeyState's documented signature.
    unsafe { core::mem::transmute::<usize, extern "system" fn(i32) -> i16>(f)(vk) < 0 }
}

/// The foreground window, if it belongs to this process.
pub fn focused_window() -> Option<Hwnd> {
    let (fg, tpid, pid) = (GET_FOREGROUND_WINDOW.get(), GET_WINDOW_THREAD_PROCESS_ID.get(), GET_CURRENT_PROCESS_ID.get());
    if fg == 0 || tpid == 0 || pid == 0 {
        return None;
    }
    // SAFETY: the documented signatures.
    unsafe {
        let hwnd = core::mem::transmute::<usize, extern "system" fn() -> Hwnd>(fg)();
        if hwnd.is_null() {
            return None;
        }
        let mut owner = 0u32;
        core::mem::transmute::<usize, extern "system" fn(Hwnd, *mut u32) -> u32>(tpid)(hwnd, &mut owner);
        (owner == core::mem::transmute::<usize, extern "system" fn() -> u32>(pid)()).then_some(hwnd)
    }
}

/// The mouse cursor in `hwnd`'s client area as a share of its size (0..1 each way, clamped), and
/// whether the cursor is showing; None when user32 can't tell.
pub fn cursor_in_client(hwnd: Hwnd) -> Option<(f32, f32, bool)> {
    let (pos, info, s2c, rect) = (GET_CURSOR_POS.get(), GET_CURSOR_INFO.get(), SCREEN_TO_CLIENT.get(), GET_CLIENT_RECT.get());
    if pos == 0 || s2c == 0 || rect == 0 || hwnd.is_null() {
        return None;
    }
    // SAFETY: the documented signatures, into our own structures.
    unsafe {
        let mut p = [0i32; 2];
        let mut r = [0i32; 4];
        if core::mem::transmute::<usize, extern "system" fn(*mut i32) -> i32>(pos)(p.as_mut_ptr()) == 0
            || core::mem::transmute::<usize, extern "system" fn(Hwnd, *mut i32) -> i32>(s2c)(hwnd, p.as_mut_ptr()) == 0
            || core::mem::transmute::<usize, extern "system" fn(Hwnd, *mut i32) -> i32>(rect)(hwnd, r.as_mut_ptr()) == 0
            || r[2] <= 0
            || r[3] <= 0
        {
            return None;
        }
        // CURSORINFO: cbSize, flags (1 = showing), hCursor, ptScreenPos.
        let mut ci = [0u32; 6];
        ci[0] = 24;
        let showing = info != 0 && core::mem::transmute::<usize, extern "system" fn(*mut u32) -> i32>(info)(ci.as_mut_ptr()) != 0 && ci[1] & 1 != 0;
        Some(((p[0] as f32 / r[2] as f32).clamp(0.0, 1.0), (p[1] as f32 / r[3] as f32).clamp(0.0, 1.0), showing))
    }
}

pub const WM_SETCURSOR: u32 = 0x0020;

/// The Windows cursor let out for a menu (hosts hide it and pin it to the window's centre for the
/// mouse look): how many `ShowCursor(TRUE)` it took, and the clip rectangle it had.
static CURSOR_SHOWS: core::sync::atomic::AtomicI32 = core::sync::atomic::AtomicI32::new(0);
static CURSOR_CLIP: crate::lock::Lock<Option<[i32; 4]>> = crate::lock::Lock::new(None);

fn clip_now() -> Option<[i32; 4]> {
    let f = GET_CLIP_CURSOR.get();
    if f == 0 {
        return None;
    }
    let mut r = [0i32; 4];
    // SAFETY: GetClipCursor's documented signature.
    (unsafe { core::mem::transmute::<usize, extern "system" fn(*mut i32) -> i32>(f)(r.as_mut_ptr()) } != 0).then_some(r)
}

/// Whether the cursor is pinned (a clip a few pixels wide, as hosts set for the mouse look).
pub fn cursor_pinned() -> bool {
    clip_now().is_some_and(|r| r[2] - r[0] <= 4 || r[3] - r[1] <= 4)
}

/// Shows the cursor and lets it move over the whole screen (a menu). Call on the window's thread
/// (the show count is the thread's). Again while it is out only frees it again.
pub fn cursor_out() {
    let (show, clip) = (SHOW_CURSOR.get(), CLIP_CURSOR.get());
    if show == 0 || clip == 0 {
        return;
    }
    // SAFETY: the documented signatures.
    unsafe {
        let mut g = CURSOR_CLIP.lock();
        if g.is_none() {
            *g = clip_now();
        }
        core::mem::transmute::<usize, extern "system" fn(*const i32) -> i32>(clip)(core::ptr::null());
        let show = core::mem::transmute::<usize, extern "system" fn(i32) -> i32>(show);
        let mut n = 0;
        while show(1) < 0 && n < 64 {
            n += 1;
        }
        // The loop's last call left the count at >= 0 after one more than `n` steps when it was
        // below; the call that reached 0 counts too.
        CURSOR_SHOWS.fetch_add(n + 1, core::sync::atomic::Ordering::Relaxed);
    }
}

/// Puts the cursor back as the host had it: hidden again, pinned to the window's centre again.
pub fn cursor_back(hwnd: Hwnd) {
    let (show, clip, pos, c2s, rect) = (SHOW_CURSOR.get(), CLIP_CURSOR.get(), SET_CURSOR_POS.get(), CLIENT_TO_SCREEN.get(), GET_CLIENT_RECT.get());
    if show == 0 || clip == 0 {
        return;
    }
    // SAFETY: the documented signatures.
    unsafe {
        let mut r = [0i32; 4];
        if pos != 0 && c2s != 0 && rect != 0 && !hwnd.is_null() && core::mem::transmute::<usize, extern "system" fn(Hwnd, *mut i32) -> i32>(rect)(hwnd, r.as_mut_ptr()) != 0 {
            let mut p = [r[2] / 2, r[3] / 2];
            core::mem::transmute::<usize, extern "system" fn(Hwnd, *mut i32) -> i32>(c2s)(hwnd, p.as_mut_ptr());
            core::mem::transmute::<usize, extern "system" fn(i32, i32) -> i32>(pos)(p[0], p[1]);
        }
        if let Some(r) = CURSOR_CLIP.lock().take() {
            core::mem::transmute::<usize, extern "system" fn(*const i32) -> i32>(clip)(r.as_ptr());
        }
        let show = core::mem::transmute::<usize, extern "system" fn(i32) -> i32>(show);
        for _ in 0..CURSOR_SHOWS.swap(0, core::sync::atomic::Ordering::Relaxed) {
            show(0);
        }
    }
}

/// The arrow cursor (for `WM_SETCURSOR` while the cursor is out).
pub fn cursor_arrow() {
    let (set, load) = (SET_CURSOR.get(), LOAD_CURSOR_W.get());
    if set == 0 || load == 0 {
        return;
    }
    // SAFETY: LoadCursorW(NULL, IDC_ARROW = 32512) and SetCursor.
    unsafe {
        let arrow = core::mem::transmute::<usize, extern "system" fn(usize, usize) -> usize>(load)(0, 32512);
        core::mem::transmute::<usize, extern "system" fn(usize) -> usize>(set)(arrow);
    }
}

/// Copies `out.len()` bytes at `at` of this process through `ReadProcessMemory`: a page that isn't
/// there makes it return false instead of faulting.
pub fn read_memory(at: usize, out: &mut [u8]) -> bool {
    let (rpm, gcp) = (READ_PROCESS_MEMORY.get(), GET_CURRENT_PROCESS.get());
    if rpm == 0 || gcp == 0 || at < 0x1_0000 || (at as u64 >> 47) != 0 || out.is_empty() {
        return false;
    }
    let mut done = 0usize;
    // SAFETY: the documented signatures; the copy goes into our own buffer.
    unsafe {
        let process = core::mem::transmute::<usize, extern "system" fn() -> isize>(gcp)();
        core::mem::transmute::<usize, extern "system" fn(isize, usize, *mut u8, usize, *mut usize) -> i32>(rpm)(process, at, out.as_mut_ptr(), out.len(), &mut done) != 0
            && done == out.len()
    }
}

/// `GetWindowLongPtrW` (0 when user32 isn't there).
///
/// # Safety
/// `hwnd` is a window.
pub unsafe fn get_window_long_ptr(hwnd: Hwnd, index: i32) -> isize {
    let f = GET_WINDOW_LONG_PTR_W.get();
    if f == 0 {
        return 0;
    }
    core::mem::transmute::<usize, extern "system" fn(Hwnd, i32) -> isize>(f)(hwnd, index)
}

/// `SetWindowLongPtrW` (0 when user32 isn't there).
///
/// # Safety
/// `hwnd` is a window; `value` fits `index`.
pub unsafe fn set_window_long_ptr(hwnd: Hwnd, index: i32, value: isize) -> isize {
    let f = SET_WINDOW_LONG_PTR_W.get();
    if f == 0 {
        return 0;
    }
    core::mem::transmute::<usize, extern "system" fn(Hwnd, i32, isize) -> isize>(f)(hwnd, index, value)
}

/// `CallWindowProcW`.
///
/// # Safety
/// `proc_` is the window's previous procedure.
pub unsafe fn call_window_proc(proc_: isize, hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize {
    let f = CALL_WINDOW_PROC_W.get();
    if f == 0 {
        return 0;
    }
    core::mem::transmute::<usize, extern "system" fn(isize, Hwnd, u32, usize, isize) -> isize>(f)(proc_, hwnd, msg, wparam, lparam)
}

/// Memory-protection and instruction-cache functions, for code patches.
pub struct Api {
    pub virtual_protect: unsafe extern "system" fn(*const c_void, usize, u32, *mut u32) -> i32,
    pub flush_instruction_cache: unsafe extern "system" fn(*mut c_void, *const c_void, usize) -> i32,
    pub get_current_process: unsafe extern "system" fn() -> *mut c_void,
}

static API: crate::lock::Lock<Option<&'static Api>> = crate::lock::Lock::new(None);

pub fn api() -> Option<&'static Api> {
    let mut g = API.lock();
    if g.is_none() {
        let (vp, fic, gcp) = (win::VIRTUAL_PROTECT.get(), win::FLUSH_INSTRUCTION_CACHE.get(), win::GET_CURRENT_PROCESS.get());
        if vp == 0 || fic == 0 || gcp == 0 {
            return None;
        }
        // SAFETY: the documented signatures of the three functions.
        let api = unsafe {
            Api {
                virtual_protect: core::mem::transmute::<usize, _>(vp),
                flush_instruction_cache: core::mem::transmute::<usize, _>(fic),
                get_current_process: core::mem::transmute::<usize, _>(gcp),
            }
        };
        *g = Some(alloc::boxed::Box::leak(alloc::boxed::Box::new(api)));
    }
    *g
}
