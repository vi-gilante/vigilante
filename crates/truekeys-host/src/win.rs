//! Windows functions by name. VIgilante's replacement for the upstream module: TrueKeys ran
//! with no imports of its own inside the game and walked the PEB; inside the layer the system
//! loader answers.

use core::sync::atomic::{AtomicUsize, Ordering};

use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;

/// A system function looked up on first use and kept (a miss is retried on later calls).
pub struct Lazy {
    module: &'static str,
    name: &'static str,
    addr: AtomicUsize,
}

impl Lazy {
    pub const fn new(module: &'static str, name: &'static str) -> Self {
        Lazy { module, name, addr: AtomicUsize::new(0) }
    }
    pub fn get(&self) -> usize {
        let a = self.addr.load(Ordering::Relaxed);
        if a != 0 {
            return a;
        }
        // SAFETY: a module handle from the loader, or 0.
        let a = unsafe {
            let b = module(self.module);
            if b == 0 { 0 } else { exported(b, self.name) }
        };
        self.addr.store(a, Ordering::Relaxed);
        a
    }
}

/// The base of the loaded module `name` (0 = not loaded).
///
/// # Safety
/// None needed; unsafe to keep the upstream signature.
pub unsafe fn module(name: &str) -> usize {
    let mut w = [0u16; 64];
    for (i, c) in name.encode_utf16().take(63).enumerate() {
        w[i] = c;
    }
    // SAFETY: a null-terminated name.
    unsafe { GetModuleHandleW(w.as_ptr()) as usize }
}

/// The address of export `name` of the module at `base` (0 = none).
///
/// # Safety
/// `base` is a handle of a loaded module.
pub unsafe fn exported(base: usize, name: &str) -> usize {
    let mut a = [0u8; 96];
    if name.len() >= a.len() {
        return 0;
    }
    a[..name.len()].copy_from_slice(name.as_bytes());
    // SAFETY: a loaded module and a null-terminated name.
    unsafe { GetProcAddress(base as _, a.as_ptr()).map_or(0, |f| f as usize) }
}

macro_rules! kernel32 {
    ($($id:ident = $name:literal;)*) => {
        $(pub static $id: Lazy = Lazy::new("kernel32.dll", $name);)*
    };
}

kernel32! {
    CREATE_FILE_W = "CreateFileW";
    WRITE_FILE = "WriteFile";
    READ_FILE = "ReadFile";
    CLOSE_HANDLE = "CloseHandle";
    GET_FILE_SIZE_EX = "GetFileSizeEx";
    GET_FILE_ATTRIBUTES_EX_W = "GetFileAttributesExW";
    QUERY_PERFORMANCE_COUNTER = "QueryPerformanceCounter";
    QUERY_PERFORMANCE_FREQUENCY = "QueryPerformanceFrequency";
    GET_CURRENT_PROCESS = "GetCurrentProcess";
    VIRTUAL_ALLOC = "VirtualAlloc";
    VIRTUAL_PROTECT = "VirtualProtect";
    VIRTUAL_QUERY = "VirtualQuery";
    FLUSH_INSTRUCTION_CACHE = "FlushInstructionCache";
}

/// Milliseconds since boot.
pub fn now_ms() -> u64 {
    // SAFETY: no arguments.
    unsafe { GetTickCount64() }
}
