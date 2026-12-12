//! Hardware-accelerated GPU scheduling (HAGS) as Windows has it, read once when the host device is made and
//! logged, so a profile says which scheduler the run had (it changes how queues are scheduled and how DLSS frame
//! generation and present pacing behave). Read only; nothing here changes a system setting.
//!
//! Two sources, because D3D12 has no query for it:
//! - the user's setting, `HwSchMode` under `HKLM\SYSTEM\CurrentControlSet\Control\GraphicsDrivers` (2 on, 1 off,
//!   missing: the default of the PC);
//! - what the kernel says of the adapter, `D3DKMTQueryAdapterInfo` with `KMTQAITYPE_WDDM_2_7_CAPS`
//!   (`D3DKMT_WDDM_2_7_CAPS`: bit 0 HwSchSupported, bit 1 HwSchEnabled, bit 2 HwSchEnabledByDefault). The query
//!   number (70) is from memory of the SDK header and was not checked on a PC: a refused query reads as unknown
//!   and the line says so.

use std::sync::OnceLock;

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};

const WDDM_2_7_CAPS: u32 = 70;

/// What the kernel says of the adapter (`D3DKMT_WDDM_2_7_CAPS`' bits).
pub(crate) const SUPPORTED: u32 = 1;
pub(crate) const ENABLED: u32 = 2;
pub(crate) const ENABLED_BY_DEFAULT: u32 = 4;

/// The state of the run's scheduling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    On,
    /// The card and driver support it and it is off.
    Off,
    NotSupported,
    /// The kernel did not answer.
    Unknown,
}

impl State {
    /// The word in the log and in the readings line.
    pub(crate) fn token(self) -> &'static str {
        match self {
            State::On => "on",
            State::Off => "off",
            State::NotSupported => "unsupported",
            State::Unknown => "unknown",
        }
    }
}

/// The effective state from the kernel's bits (`None`: it did not answer).
pub(crate) fn state(caps: Option<u32>) -> State {
    match caps {
        None => State::Unknown,
        Some(c) if c & ENABLED != 0 => State::On,
        Some(c) if c & SUPPORTED != 0 => State::Off,
        Some(_) => State::NotSupported,
    }
}

/// The user's `HwSchMode` in words.
pub(crate) fn setting(mode: Option<u32>) -> String {
    match mode {
        Some(2) => "on (2)".to_owned(),
        Some(1) => "off (1)".to_owned(),
        Some(n) => format!("{n}"),
        None => "not set (the PC's default)".to_owned(),
    }
}

/// The line of the log.
pub(crate) fn line(caps: Option<u32>, mode: Option<u32>) -> String {
    let by_default = caps.is_some_and(|c| c & ENABLED_BY_DEFAULT != 0);
    format!(
        "hardware GPU scheduling (HAGS): {}; kernel caps {}, setting HwSchMode {}{}",
        state(caps).token(),
        caps.map_or_else(|| "not answered".to_owned(), |c| format!("{c:#x}")),
        setting(mode),
        if by_default { ", on by default for this card" } else { "" }
    )
}

static STATE: OnceLock<State> = OnceLock::new();

/// The state read by [`log`]; `unknown` before it.
pub(crate) fn token() -> &'static str {
    STATE.get().copied().unwrap_or(State::Unknown).token()
}

fn registry_mode() -> Option<u32> {
    let key: Vec<u16> = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers".encode_utf16().chain([0]).collect();
    let name: Vec<u16> = "HwSchMode".encode_utf16().chain([0]).collect();
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: NUL-terminated strings that outlive the call, room for a DWORD.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut size)
    };
    (status == ERROR_SUCCESS).then_some(value)
}

#[repr(C)]
struct Open {
    luid: [u32; 2],
    handle: u32,
}
#[repr(C)]
struct Query {
    handle: u32,
    kind: u32,
    data: *mut std::ffi::c_void,
    size: u32,
}

/// `D3DKMT_WDDM_2_7_CAPS` of the adapter with this LUID; `None` where Windows has no such call or refuses it.
fn kernel_caps(luid: [u32; 2]) -> Option<u32> {
    let name: Vec<u16> = "gdi32.dll\0".encode_utf16().collect();
    // SAFETY: the three documented calls with their structures; the handle is closed here.
    unsafe {
        let module = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if module.is_null() {
            return None;
        }
        let open = GetProcAddress(module, c"D3DKMTOpenAdapterFromLuid".as_ptr().cast())?;
        let query = GetProcAddress(module, c"D3DKMTQueryAdapterInfo".as_ptr().cast())?;
        let close = GetProcAddress(module, c"D3DKMTCloseAdapter".as_ptr().cast())?;
        let open: unsafe extern "system" fn(*mut Open) -> i32 = std::mem::transmute(open);
        let query: unsafe extern "system" fn(*mut Query) -> i32 = std::mem::transmute(query);
        let close: unsafe extern "system" fn(*const u32) -> i32 = std::mem::transmute(close);
        let mut adapter = Open { luid, handle: 0 };
        if open(&mut adapter) < 0 {
            return None;
        }
        let mut bits = 0u32;
        let mut q = Query { handle: adapter.handle, kind: WDDM_2_7_CAPS, data: (&raw mut bits).cast(), size: 4 };
        let answered = query(&mut q) >= 0;
        close(&adapter.handle);
        answered.then_some(bits)
    }
}

/// Where the two readings come from (a fake one in the tests).
pub(crate) trait Source {
    fn caps(&self, luid: [u32; 2]) -> Option<u32>;
    fn mode(&self) -> Option<u32>;
}

/// This PC: the kernel and the registry.
struct Windows;

impl Source for Windows {
    fn caps(&self, luid: [u32; 2]) -> Option<u32> {
        kernel_caps(luid)
    }
    fn mode(&self) -> Option<u32> {
        registry_mode()
    }
}

/// The state and the log line from `source`.
pub(crate) fn read(source: &impl Source, luid: [u32; 2]) -> (State, String) {
    let (caps, mode) = (source.caps(luid), source.mode());
    (state(caps), line(caps, mode))
}

/// Reads and logs the scheduling state of the adapter `luid` (the host device's).
pub(crate) fn log(luid: [u32; 2]) {
    let (state, line) = read(&Windows, luid);
    let _ = STATE.set(state);
    tracing::info!("{line}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_kernels_bits_give_the_state() {
        assert_eq!(state(None), State::Unknown);
        assert_eq!(state(Some(0)), State::NotSupported);
        assert_eq!(state(Some(SUPPORTED)), State::Off);
        assert_eq!(state(Some(SUPPORTED | ENABLED)), State::On);
        assert_eq!(state(Some(SUPPORTED | ENABLED | ENABLED_BY_DEFAULT)), State::On);
        assert_eq!(state(Some(ENABLED_BY_DEFAULT)), State::NotSupported);
    }

    #[test]
    fn the_setting_is_named() {
        assert_eq!(setting(Some(2)), "on (2)");
        assert_eq!(setting(Some(1)), "off (1)");
        assert_eq!(setting(Some(7)), "7");
        assert!(setting(None).starts_with("not set"));
    }

    #[test]
    fn the_line_says_what_was_read_and_what_was_not() {
        let on = line(Some(SUPPORTED | ENABLED), Some(2));
        assert!(on.contains("HAGS): on;") && on.contains("kernel caps 0x3") && on.contains("HwSchMode on (2)"), "{on}");
        let none = line(None, None);
        assert!(none.contains("unknown") && none.contains("not answered") && none.contains("not set"), "{none}");
        assert!(line(Some(SUPPORTED | ENABLED_BY_DEFAULT), None).contains("on by default"));
    }

    #[test]
    fn the_token_is_unknown_before_the_log_and_never_empty() {
        assert!(!token().is_empty());
        for s in [State::On, State::Off, State::NotSupported, State::Unknown] {
            assert!(s.token().chars().all(|c| c.is_ascii_lowercase()));
        }
    }

    struct Fake(Option<u32>, Option<u32>);
    impl Source for Fake {
        fn caps(&self, luid: [u32; 2]) -> Option<u32> {
            assert_eq!(luid, [7, 9], "the adapter asked about is the one given");
            self.0
        }
        fn mode(&self) -> Option<u32> {
            self.1
        }
    }

    #[test]
    fn a_fake_source_gives_each_state_and_its_line() {
        for (caps, mode, want) in [
            (Some(SUPPORTED | ENABLED), Some(2), State::On),
            (Some(SUPPORTED), Some(1), State::Off),
            (Some(0), None, State::NotSupported),
            (None, Some(2), State::Unknown),
        ] {
            let (got, line) = read(&Fake(caps, mode), [7, 9]);
            assert_eq!(got, want);
            assert!(line.contains(want.token()), "{line}");
        }
    }

    #[test]
    fn a_luid_nothing_has_gives_no_caps() {
        assert_eq!(kernel_caps([0xDEAD_BEEF, 0x1234]), None);
    }
}
