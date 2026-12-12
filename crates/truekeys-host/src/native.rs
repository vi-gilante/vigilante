//! No native (non-Windows) host in VIgilante: the layer always runs on Windows. Upstream's
//! `native` module (PengVIn, a Linux host) is not ported; this stub keeps its callers compiling.

/// Whether the process runs on a native host: never here.
#[inline]
pub fn on() -> bool {
    false
}

/// The native host's pointer: nothing here (the Windows layer takes the mouse from window messages).
pub mod pointer {
    pub fn button_down(_vk: i32) -> Option<bool> {
        None
    }
    pub fn focused() -> bool {
        false
    }
    pub fn start() -> Result<&'static str, &'static str> {
        Err("no native host")
    }
    pub fn poll() {}
    pub fn take_motion() -> (i32, i32) {
        (0, 0)
    }
    pub fn take_wheel() -> i32 {
        0
    }
    pub fn events() -> u32 {
        0
    }
}
