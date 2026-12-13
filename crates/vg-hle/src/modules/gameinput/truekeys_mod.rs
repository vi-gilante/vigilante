//! The TrueKeys mod (`crates/truekeys`, MIT): native keyboard and mouse. Off unless
//! `VIGILANTE_TRUEKEYS=1`.
//!
//! While it is on, TrueKeys wins over the layer's own mouse and keyboard: of the keys only a few
//! are still turned into controller buttons ([`stand_in`]), the layer's mouse look, map mouse, keyboard driving and (with its
//! key caps) button prompts are not installed. Before TrueKeys has started, and after Shift+F10
//! switches it off, the layer's own handling answers again.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

/// The one build TrueKeys' addresses are for (BLAKE3, as the layer's vehicle hooks).
const BUILD: &str = "b99f876b74d4a77f";

static INSTALLED: AtomicBool = AtomicBool::new(false);

fn flag(name: &str) -> Option<bool> {
    match std::env::var(name).ok()?.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

/// `VIGILANTE_TRUEKEYS_LOG_UNBOUND=1`: log the actions the game asks for that no key drives (off unless
/// it is exactly `1`).
fn log_unbound() -> bool {
    flag("VIGILANTE_TRUEKEYS_LOG_UNBOUND") == Some(true)
}

/// The exit log's summary of the actions read but not bound (nothing unless the option is on).
pub fn log_unbound_summary() {
    for line in truekeys::unbound_summary() {
        tracing::info!("{line}");
    }
}

/// A sensitivity from the environment (0.05 to 10).
fn factor(name: &str) -> Option<f32> {
    parse_factor(&std::env::var(name).ok()?)
}

fn parse_factor(text: &str) -> Option<f32> {
    let v: f32 = text.trim().parse().ok()?;
    v.is_finite().then(|| v.clamp(0.05, 10.0))
}

/// Whether TrueKeys is asked for and this is a build it fits.
pub fn wanted(blake3_hex: &str) -> bool {
    flag("VIGILANTE_TRUEKEYS") == Some(true) && blake3_hex.to_ascii_lowercase().starts_with(BUILD)
}

/// Whether its key caps are to replace the layer's button prompts (`VIGILANTE_TRUEKEYS_KEYCAPS=0`
/// leaves the prompts alone).
pub fn keycaps() -> bool {
    flag("VIGILANTE_TRUEKEYS_KEYCAPS").unwrap_or(true)
}

/// The keyboard layout asked for (`VIGILANTE_TRUEKEYS_LAYOUT`, the launcher's "Keyboard layout"): a
/// layout's id, or `auto` for the one Windows has now. Unset, empty, `en` or anything not known:
/// English, which changes nothing.
fn layout() -> &'static truekeys::layouts::Layout {
    use truekeys::layouts as l;
    let asked = std::env::var("VIGILANTE_TRUEKEYS_LAYOUT").unwrap_or_default();
    if asked.trim().eq_ignore_ascii_case("auto") {
        return l::from_language(windows_language());
    }
    match l::by_id(&asked) {
        Some(found) => found,
        None => {
            if !asked.trim().is_empty() {
                tracing::warn!("TrueKeys: the keyboard layout is not one of ours, English keys are used");
            }
            l::english()
        }
    }
}

/// The input language of the layout Windows has for this thread now (the low word of its handle).
fn windows_language() -> u16 {
    // SAFETY: no arguments but the thread (0: this one).
    let handle = unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout(0) };
    (handle as usize & 0xFFFF) as u16
}

/// What the keyboard layout asked for does to the keys the game is given: while TrueKeys runs, the
/// keys read by their place (the walking keys on AZERTY) become the English key of that place,
/// which is what `truekeys.ini` names. The scan codes stay as they were. English: the same list.
pub(super) fn map_layout(mut keys: Vec<super::KeyState>) -> Vec<super::KeyState> {
    if truekeys::layouts::translating() && running() {
        for key in &mut keys {
            key.virtual_key = truekeys::layouts::to_game(key.virtual_key);
        }
    }
    keys
}

/// Whether the hooks are in.
pub fn installed() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

/// The few keys that still press the controller while TrueKeys runs: Enter (A), Backspace (B), Y
/// and the arrows (D-pad).
///
/// The title's start-up screens listen to a controller only, so without these a keyboard cannot
/// get past them. TrueKeys expects a host to do this and keeps these same buttons away from the
/// game's controls while the key is down (its `STAND_IN` list), so nothing acts twice.
pub(super) fn stand_in(keys: &[super::KeyState]) -> super::PadState {
    use super::{A, B, DOWN, LEFT, RIGHT, UP, Y};
    let mut pad = super::PadState::default();
    for key in keys {
        pad.buttons |= match key.virtual_key {
            0x0D => A,
            0x08 => B,
            0x59 => Y,
            0x26 => UP,
            0x27 => RIGHT,
            0x28 => DOWN,
            0x25 => LEFT,
            _ => 0,
        };
    }
    pad
}

/// Whether TrueKeys is driving the game now.
pub fn running() -> bool {
    installed() && truekeys::active()
}

/// The layer's own menu or a loading hold has the input.
pub(super) fn set_blocked(blocked: bool) {
    if installed() {
        truekeys::set_suspended(blocked);
    }
}

/// Puts the hooks in when asked for.
///
/// # Safety
/// `base` is the mapped title image and no title thread runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    if flag("VIGILANTE_TRUEKEYS") != Some(true) {
        return;
    }
    if !wanted(blake3_hex) {
        tracing::warn!("TrueKeys: not for this build, it stays off");
        return;
    }
    // truekeys.ini lives beside the executable, as bindings.ini does.
    let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_owned())) else {
        tracing::warn!("TrueKeys: no folder for truekeys.ini, it stays off");
        return;
    };
    let dir: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(dir.as_os_str()).collect();
    let overrides = truekeys::Overrides {
        sensitivity: factor("VIGILANTE_TRUEKEYS_SENS"),
        aim_sensitivity: factor("VIGILANTE_TRUEKEYS_AIM_SENS"),
        vehicle_sensitivity: factor("VIGILANTE_TRUEKEYS_VEHICLE_SENS"),
        invert_y: flag("VIGILANTE_TRUEKEYS_INVERT_Y"),
        menus: flag("VIGILANTE_TRUEKEYS_MENUS"),
        log_unbound: log_unbound(),
    };
    // The keyboard layout (before the key caps are made from it).
    let layout = layout();
    truekeys::layouts::set_active(layout);
    // SAFETY: the caller's promise; every site's bytes are checked before it is written.
    if unsafe { truekeys::install(base, &dir, keycaps(), overrides) } {
        INSTALLED.store(true, Ordering::Relaxed);
        tracing::info!("TrueKeys: on (keyboard and mouse drive the game's own controls; Shift+F10 switches)");
        if truekeys::layouts::translating() {
            tracing::info!("TrueKeys: keyboard layout {} (the keys in the places of W A S D and the left hand stay there)", layout.name());
        }
    } else {
        tracing::warn!("TrueKeys: the game's code is not as expected, it stays off");
    }
}

/// The player clicked into the window, so the mouse may be held for looking around.
static CLICKED: AtomicBool = AtomicBool::new(false);
static PINNED: AtomicBool = AtomicBool::new(false);
static PIN_AGAIN_MS: AtomicU64 = AtomicU64::new(0);
static RAW_ASKED: AtomicBool = AtomicBool::new(false);

fn release() {
    if PINNED.swap(false, Ordering::Relaxed) {
        // SAFETY: no rectangle frees the cursor.
        unsafe { wm::ClipCursor(std::ptr::null()) };
    }
}

/// Holds the cursor on the middle of the window. TrueKeys reads a clip this small as "the mouse
/// is looking around".
fn pin(hwnd: HWND) {
    let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: the title's window and a rectangle to fill.
    if unsafe { wm::GetClientRect(hwnd, &mut client) } == 0 {
        return;
    }
    let mut middle = POINT { x: client.right / 2, y: client.bottom / 2 };
    // SAFETY: as above.
    unsafe { ClientToScreen(hwnd, &mut middle) };
    let clip = RECT { left: middle.x - 1, top: middle.y - 1, right: middle.x + 1, bottom: middle.y + 1 };
    // SAFETY: a rectangle that lives for the call.
    unsafe { wm::ClipCursor(&clip) };
    PINNED.store(true, Ordering::Relaxed);
}

/// What the title's window procedure does with a message while TrueKeys runs.
///
/// `None`: TrueKeys is not running, the layer's own mouse handling takes it. `Some(None)`: it
/// goes on to the title. `Some(Some(result))`: it was answered here.
pub fn window_message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<Option<isize>> {
    if !running() {
        release();
        return None;
    }
    if !RAW_ASKED.swap(true, Ordering::Relaxed) {
        // Relative mouse movement for the camera (usage page 1, usage 2: mouse).
        let device = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: 0, hwndTarget: hwnd };
        // SAFETY: one device, and its size.
        if unsafe { RegisterRawInputDevices(&device, 1, size_of::<RAWINPUTDEVICE>() as u32) } == 0 {
            tracing::warn!("TrueKeys: raw mouse input refused, the camera will not follow the mouse");
        }
    }
    if matches!(message, wm::WM_KILLFOCUS | wm::WM_DESTROY) {
        CLICKED.store(false, Ordering::Relaxed);
        release();
        return Some(None);
    }
    if crate::settings::is_open() {
        release();
        return Some(crate::settings::mouse_message(hwnd, message, wparam, lparam).then_some(0));
    }
    if message == wm::WM_LBUTTONDOWN {
        CLICKED.store(true, Ordering::Relaxed);
    }
    let hold = CLICKED.load(Ordering::Relaxed) && !truekeys::cursor_wanted();
    if !hold {
        release();
        return Some(None);
    }
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!("TrueKeys: the window was clicked, the mouse is held for looking around");
    }
    // Moves of the window or other programs drop a clip: put it back twice a second.
    // SAFETY: no arguments.
    let now = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() };
    if !PINNED.load(Ordering::Relaxed) || now >= PIN_AGAIN_MS.load(Ordering::Relaxed) {
        PIN_AGAIN_MS.store(now + 500, Ordering::Relaxed);
        pin(hwnd);
    }
    if message == wm::WM_SETCURSOR && (lparam as u32 & 0xffff) == wm::HTCLIENT {
        // SAFETY: no cursor.
        unsafe { wm::SetCursor(std::ptr::null_mut()) };
        return Some(Some(1));
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_unless_asked_and_only_for_the_known_build() {
        // The test process has no VIGILANTE_TRUEKEYS.
        assert!(!wanted(BUILD));
        assert!(!installed() && !running());
        assert!(keycaps());
        assert_eq!(window_message(std::ptr::null_mut(), wm::WM_LBUTTONDOWN, 0, 0), None);
    }

    #[test]
    fn no_layout_asked_is_english_and_changes_no_key() {
        // The test process has no VIGILANTE_TRUEKEYS_LAYOUT.
        assert_eq!(layout().id, "en");
        let held = vec![super::super::KeyState { virtual_key: b'Z', scan_code: 0x2C, ..Default::default() }];
        assert_eq!(map_layout(held.clone()), held);
    }

    #[test]
    fn only_the_start_screen_keys_press_the_controller() {
        let held = |keys: &[u8]| {
            let keys: Vec<_> = keys.iter().map(|&virtual_key| super::super::KeyState { virtual_key, ..Default::default() }).collect();
            stand_in(&keys).buttons
        };
        assert_eq!(held(&[0x0D]), super::super::A);
        assert_eq!(held(&[0x08, 0x26]), super::super::B | super::super::UP);
        // Moving, jumping, sprinting and pausing are TrueKeys' alone.
        assert_eq!(held(&[b'W', b'A', b'S', b'D', 0x20, 0xA0, 0x1B, b'E', b'F']), 0);
    }

    #[test]
    fn unbound_log_is_off_unless_asked() {
        // The test process has no VIGILANTE_TRUEKEYS_LOG_UNBOUND.
        assert!(!log_unbound());
        assert!(truekeys::unbound_summary().is_empty());
    }

    #[test]
    fn sensitivities_are_numbers_within_bounds() {
        assert_eq!(parse_factor(" 1.5 "), Some(1.5));
        assert_eq!(parse_factor("100"), Some(10.0));
        assert_eq!(parse_factor("0"), Some(0.05));
        assert_eq!(parse_factor("NaN"), None);
        assert_eq!(parse_factor("fast"), None);
    }
}
