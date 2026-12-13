//! Full Mouse & Keyboard support for `vigilante` (`VIGILANTE_CONTROLS=auto|mnk|pad`).
//!
//! - Raw Input (`WM_INPUT`) mouse look mapped smoothly to the right analog stick
//! - Mouse buttons: LMB = Right Trigger (Shoot/Gas), RMB = Left Trigger (Aim/Brake),
//!   MMB = Right Stick Click, XButton1 = LB, XButton2 = RB
//! - Scroll wheel (`WM_MOUSEWHEEL`) for weapon/radio cycling (`VIGILANTE_WHEEL_SENS`, `VIGILANTE_WHEEL_SCROLL_INVERT`)
//! - Natural PC GTA keybinds + customizable `controls.ini` beside `vigilante`
//! - Auto cursor capture on window click (when in `mnk` mode or no controller used),
//!   auto release on focus loss, `F1` menu open, or `Alt+Tab`
//! - On the world map the mouse is let go and drives the map (`crate::mapmouse`:
//!   click = waypoint, drag = pan, wheel = zoom); it is taken back when the map closes

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::time::Instant;

use super::{
    A, B, DOWN, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK,
    UP, VIEW, X, Y, KeyState,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlsMode {
    Auto,
    Mnk,
    Pad,
}

pub fn controls_mode() -> ControlsMode {
    static MODE: OnceLock<ControlsMode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let v = std::env::var("VIGILANTE_CONTROLS")
            .or_else(|_| std::env::var("DARNER_CONTROLS"))
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match v.as_str() {
            "mnk" | "kbm" | "kb" | "mouse" | "keyboard" => ControlsMode::Mnk,
            "pad" | "controller" | "gamepad" => ControlsMode::Pad,
            _ => ControlsMode::Auto,
        }
    })
}

pub fn mnk_enabled() -> bool {
    controls_mode() != ControlsMode::Pad
}

static RAW_DX: AtomicI32 = AtomicI32::new(0);
static RAW_DY: AtomicI32 = AtomicI32::new(0);
static WHEEL_ACCUM: AtomicI32 = AtomicI32::new(0);
static MOUSE_BUTTONS: AtomicU32 = AtomicU32::new(0);
static CAPTURED: AtomicBool = AtomicBool::new(false);
static REGISTERED: AtomicBool = AtomicBool::new(false);
static SENS_BITS: AtomicU32 = AtomicU32::new(0);
/// The look sensitivity while aiming (`aim_sensitivity`; 0 bits: the normal one).
static AIM_SENS_BITS: AtomicU32 = AtomicU32::new(0);
/// Whether the aim trigger was held at the last pad state.
static AIMING: AtomicBool = AtomicBool::new(false);
static INVERT_Y: AtomicBool = AtomicBool::new(false);
/// Whether `controls.ini` or the environment says anything about `invert_y`.
static INVERT_Y_SET: AtomicBool = AtomicBool::new(false);
static WHEEL_INVERT: AtomicBool = AtomicBool::new(false);
static VEHICLE_AUTO_CENTER: AtomicBool = AtomicBool::new(true);
/// `keyboard_driving` / `VIGILANTE_KEYBOARD_DRIVING` (off by default; `crate::vehicle`).
static KEYBOARD_DRIVING: AtomicBool = AtomicBool::new(false);
/// The capture was let go because the world map opened; taken back when it closes.
static MAP_RELEASED: AtomicBool = AtomicBool::new(false);

const MB_LEFT: u32 = 1 << 0;
const MB_RIGHT: u32 = 1 << 1;
const MB_MIDDLE: u32 = 1 << 2;
const MB_X1: u32 = 1 << 3;
const MB_X2: u32 = 1 << 4;

/// The mouse wheel as two pseudo virtual keys (ported from Darner's `mnk.rs`). Real keyboards
/// have no VK 0x0E or 0x0F (both unassigned, above the mouse buttons 0x01-0x06), so they
/// cannot collide with a key. Bind them like any key: `dpad_up = UP, WheelUp`.
pub(crate) const WHEEL_UP: u8 = 0x0E;
pub(crate) const WHEEL_DOWN: u8 = 0x0F;
/// One wheel notch, as `WM_MOUSEWHEEL` counts (`WHEEL_DELTA`).
const WHEEL_DELTA: i32 = 120;
/// A notch presses its pseudo key this long, then lets go for `WHEEL_GAP_MS`: a few polls of a
/// title that reads the pad once a frame, so a press is not missed, and notches queued behind
/// each other are separate presses.
const WHEEL_PULSE_MS: u64 = 70;
const WHEEL_GAP_MS: u64 = 40;
/// Notches waiting to be pressed, at most: a wild spin is not played back for seconds.
const WHEEL_QUEUE_MAX: usize = 16;

/// Turns wheel deltas into key presses. A wheel has no held state, so each whole notch is one
/// short press of its pseudo key, played one after another.
#[derive(Default)]
struct Wheel {
    /// Delta short of a whole notch (smooth-scroll wheels and touchpads send fractions).
    rest: i32,
    queue: std::collections::VecDeque<u8>,
    /// The key being pressed, and until when (ms).
    now: Option<(u8, u64)>,
    /// No new press before this time (ms).
    free_at: u64,
}

impl Wheel {
    /// Takes a wheel delta (positive: away from the user, up) and queues the notches it
    /// completes. A turn the other way drops what was left of the first.
    fn scroll(&mut self, delta: i32) {
        if delta != 0 && self.rest != 0 && (delta < 0) != (self.rest < 0) {
            self.rest = 0;
        }
        self.rest = self.rest.saturating_add(delta);
        let key = if self.rest > 0 { WHEEL_UP } else { WHEEL_DOWN };
        let n = (self.rest / WHEEL_DELTA).unsigned_abs() as usize;
        self.rest %= WHEEL_DELTA;
        for _ in 0..n {
            if self.queue.len() < WHEEL_QUEUE_MAX {
                self.queue.push_back(key);
            }
        }
    }

    /// The pseudo key pressed at time `ms` (rising), if any.
    fn poll(&mut self, ms: u64) -> Option<u8> {
        if let Some((key, until)) = self.now {
            if ms < until {
                return Some(key);
            }
            self.now = None;
            self.free_at = until + WHEEL_GAP_MS;
        }
        if ms >= self.free_at
            && let Some(key) = self.queue.pop_front()
        {
            self.now = Some((key, ms + WHEEL_PULSE_MS));
            return Some(key);
        }
        None
    }
}

fn wheel() -> std::sync::MutexGuard<'static, Wheel> {
    static WHEEL: OnceLock<Mutex<Wheel>> = OnceLock::new();
    WHEEL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

struct Bindings {
    // Map of virtual key code -> button bit
    buttons: Vec<(u8, u32)>,
    /// Triggers, left stick and look keys: every key bound to the way, any one held counts.
    left_trigger: Vec<u8>,
    right_trigger: Vec<u8>,
    move_up: Vec<u8>,
    move_down: Vec<u8>,
    move_left: Vec<u8>,
    move_right: Vec<u8>,
    look_up: Vec<u8>,
    look_down: Vec<u8>,
    look_left: Vec<u8>,
    look_right: Vec<u8>,
    /// The file's keys replace the built-in ones (extras, the hard-wired mouse buttons and
    /// wheel, the `I J K L` look keys): a control has only the keys the file names.
    only: bool,
}

pub(super) fn parse_vk(name: &str) -> Option<u8> {
    let s = name.trim().to_ascii_uppercase();
    if s.len() == 1 {
        let b = s.as_bytes()[0];
        if b.is_ascii_alphanumeric() {
            return Some(b);
        }
    }
    if let Some(hex) = s.strip_prefix("0X") {
        if let Ok(v) = u8::from_str_radix(hex, 16) {
            return Some(v);
        }
    }
    match s.as_str() {
        // Mouse buttons and the wheel, as Darner's `bindings.ini` names them.
        "MOUSE1" | "LMB" | "LEFTMOUSE" => Some(0x01),
        "MOUSE2" | "RMB" | "RIGHTMOUSE" => Some(0x02),
        "MOUSE3" | "MMB" => Some(0x04),
        "MOUSE4" | "XBUTTON1" => Some(0x05),
        "MOUSE5" | "XBUTTON2" => Some(0x06),
        "WHEELUP" => Some(WHEEL_UP),
        "WHEELDOWN" => Some(WHEEL_DOWN),
        "SPACE" | "SPACEBAR" => Some(0x20),
        "SHIFT" => Some(0x10),
        "LSHIFT" | "LEFT_SHIFT" | "LEFTSHIFT" => Some(0xA0),
        "RSHIFT" | "RIGHT_SHIFT" | "RIGHTSHIFT" => Some(0xA1),
        "CTRL" | "CONTROL" => Some(0x11),
        "LCTRL" | "LCONTROL" | "LEFT_CTRL" | "LEFTCTRL" => Some(0xA2),
        "RCTRL" | "RCONTROL" | "RIGHT_CTRL" | "RIGHTCTRL" => Some(0xA3),
        "ALT" | "MENU" => Some(0x12),
        "LALT" | "LMENU" | "LEFT_ALT" | "LEFTALT" => Some(0xA4),
        "RALT" | "RMENU" | "RIGHT_ALT" | "RIGHTALT" => Some(0xA5),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "BACKSPACE" | "BACK" => Some(0x08),
        "UP" | "ARROW_UP" => Some(0x26),
        "DOWN" | "ARROW_DOWN" => Some(0x28),
        "LEFT" | "ARROW_LEFT" => Some(0x25),
        "RIGHT" | "ARROW_RIGHT" => Some(0x27),
        "CAPSLOCK" | "CAPS" => Some(0x14),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PAGEUP" | "PGUP" => Some(0x21),
        "PAGEDOWN" | "PGDN" => Some(0x22),
        "F1" => Some(0x70),
        "F2" => Some(0x71),
        "F3" => Some(0x72),
        "F4" => Some(0x73),
        "F5" => Some(0x74),
        "F6" => Some(0x75),
        "F7" => Some(0x76),
        "F8" => Some(0x77),
        "F9" => Some(0x78),
        "F10" => Some(0x79),
        "F11" => Some(0x7A),
        "F12" => Some(0x7B),
        "NUM0" | "NUMPAD0" => Some(0x60),
        "NUM1" | "NUMPAD1" => Some(0x61),
        "NUM2" | "NUMPAD2" => Some(0x62),
        "NUM3" | "NUMPAD3" => Some(0x63),
        "NUM4" | "NUMPAD4" => Some(0x64),
        "NUM5" | "NUMPAD5" => Some(0x65),
        "NUM6" | "NUMPAD6" => Some(0x66),
        "NUM7" | "NUMPAD7" => Some(0x67),
        "NUM8" | "NUMPAD8" => Some(0x68),
        "NUM9" | "NUMPAD9" => Some(0x69),
        "MINUS" | "-" => Some(0xBD),
        "EQUALS" | "PLUS" | "=" => Some(0xBB),
        "COMMA" | "," => Some(0xBC),
        "PERIOD" | "DOT" | "." => Some(0xBE),
        "SLASH" | "/" => Some(0xBF),
        "SEMICOLON" | ";" => Some(0xBA),
        "LBRACKET" | "[" => Some(0xDB),
        "RBRACKET" | "]" => Some(0xDD),
        "BACKSLASH" | "\\" => Some(0xDC),
        "GRAVE" | "TILDE" | "`" => Some(0xC0),
        "QUOTE" | "'" => Some(0xDE),
        _ => None,
    }
}

fn parse_ini_text(text: &str) -> HashMap<String, String> {
    let mut custom = HashMap::new();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let t = line.split([';', '#']).next().unwrap_or("").trim();
        if t.is_empty() || t.starts_with('[') {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let key = k.trim().trim_start_matches('\u{FEFF}').to_ascii_lowercase();
            let val = v.trim().to_owned();
            if !key.is_empty() && !val.is_empty() {
                custom.insert(key, val);
            }
        }
    }
    custom
}

fn key_held(keys: &[KeyState], vk: u8) -> bool {
    // `gameinput::host::keys()` intentionally omits generic VK_SHIFT/CONTROL/MENU
    // (0x10..=0x12) and reports left/right virtual keys (0xA0..=0xA5) instead.
    match vk {
        0x10 => keys.iter().any(|k| matches!(k.virtual_key, 0x10 | 0xA0 | 0xA1)),
        0x11 => keys.iter().any(|k| matches!(k.virtual_key, 0x11 | 0xA2 | 0xA3)),
        0x12 => keys.iter().any(|k| matches!(k.virtual_key, 0x12 | 0xA4 | 0xA5)),
        _ => keys.iter().any(|k| k.virtual_key == vk),
    }
}

/// The bindings in use. Each reading of `controls.ini` leaves one `Bindings` behind (a few
/// hundred bytes); rebinding from the menu reads the file again ([`reload_config`]).
static CONFIG: Mutex<Option<&'static Bindings>> = Mutex::new(None);

fn load_config() -> &'static Bindings {
    let mut held = CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    *held.get_or_insert_with(|| Box::leak(Box::new(build_config())))
}

/// Reads `controls.ini` again: new keys and the sensitivity take effect at once.
pub fn reload_config() {
    let fresh: &'static Bindings = Box::leak(Box::new(build_config()));
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(fresh);
}

/// A key's name as `controls.ini` writes it (the inverse of [`parse_vk`]).
pub fn vk_name(vk: u8) -> String {
    match vk {
        0x01 => "Mouse1".into(),
        0x02 => "Mouse2".into(),
        0x04 => "Mouse3".into(),
        0x05 => "Mouse4".into(),
        0x06 => "Mouse5".into(),
        WHEEL_UP => "WheelUp".into(),
        WHEEL_DOWN => "WheelDown".into(),
        0x20 => "Space".into(),
        0x10 => "Shift".into(),
        0xA0 => "LShift".into(),
        0xA1 => "RShift".into(),
        0x11 => "Ctrl".into(),
        0xA2 => "LCtrl".into(),
        0xA3 => "RCtrl".into(),
        0x12 => "Alt".into(),
        0xA4 => "LAlt".into(),
        0xA5 => "RAlt".into(),
        0x09 => "Tab".into(),
        0x0D => "Enter".into(),
        0x1B => "Esc".into(),
        0x08 => "Backspace".into(),
        0x26 => "Up".into(),
        0x28 => "Down".into(),
        0x25 => "Left".into(),
        0x27 => "Right".into(),
        0x14 => "CapsLock".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x70..=0x7B => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0xBD => "Minus".into(),
        0xBB => "Equals".into(),
        0xBC => "Comma".into(),
        0xBE => "Period".into(),
        0xBF => "Slash".into(),
        0xBA => "Semicolon".into(),
        0xDB => "LBracket".into(),
        0xDD => "RBracket".into(),
        0xDC => "Backslash".into(),
        0xC0 => "Grave".into(),
        0xDE => "Quote".into(),
        b if b.is_ascii_alphanumeric() => char::from(b).to_string(),
        b => format!("0x{b:02X}"),
    }
}

/// Buttons to press once for a moment, whatever is held (the menu's re-center view).
static PULSE: Mutex<Option<(u32, Instant, Instant)>> = Mutex::new(None);

/// Presses the pad buttons `bits` for about a tenth of a second, from a quarter of a second
/// on (the menu that asked is closed and has let go of the title's input by then).
pub(crate) fn pulse(bits: u32) {
    let from = Instant::now() + std::time::Duration::from_millis(250);
    *PULSE.lock().unwrap_or_else(|e| e.into_inner()) = Some((bits, from, from + std::time::Duration::from_millis(120)));
}

pub(super) fn pulsed() -> u32 {
    let mut p = PULSE.lock().unwrap_or_else(|e| e.into_inner());
    match *p {
        Some((bits, from, until)) if Instant::now() >= from && Instant::now() < until => bits,
        Some((_, _, until)) if Instant::now() < until => 0,
        Some(_) => {
            *p = None;
            0
        }
        None => 0,
    }
}

/// The mouse, put back as at the start of a look: the stick's filter and what was queued.
pub(crate) fn recenter_view() {
    discard_motion();
    pulse(RIGHT_STICK);
}

/// The lines of the first `controls.ini` there is, and the places looked at.
fn find_controls_ini() -> (HashMap<String, String>, Vec<String>) {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(explicit) = std::env::var("VIGILANTE_CONTROLS_INI") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            candidates.push(std::path::PathBuf::from(trimmed));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(root) = exe.parent().and_then(|p| p.parent()) {
            candidates.push(root.join("controls.ini"));
            candidates.push(root.join("data").join("7952987A").join("controls.ini"));
        }
        if let Some(bin) = exe.parent() {
            candidates.push(bin.join("controls.ini"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("controls.ini"));
    }
    let mut tried: Vec<String> = Vec::new();
    for path in &candidates {
        tried.push(path.display().to_string());
        if let Ok(text) = std::fs::read_to_string(path) {
            let custom = parse_ini_text(&text);
            tracing::info!(
                path = %path.display(),
                entries = custom.len(),
                "loaded custom controls.ini"
            );
            return (custom, tried);
        }
    }
    (HashMap::new(), tried)
}

/// What `controls.ini` has now (the keys `bindings.ini` may take over).
pub(super) fn controls_entries() -> HashMap<String, String> {
    find_controls_ini().0
}

fn build_config() -> Bindings {
    {
        // A variable that is set wins over controls.ini (the profile's ADVANCED page, a launch script).
        let set = |name: &str, old: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty()) || std::env::var_os(old).is_some_and(|v| !v.is_empty());
        let env_sens = std::env::var("VIGILANTE_MOUSE_SENS").or_else(|_| std::env::var("DARNER_MOUSE_SENS")).is_ok_and(|s| s.trim().parse::<f32>().is_ok_and(|v| v.is_finite() && v > 0.05));
        let env_invert = set("VIGILANTE_MOUSE_INVERT_Y", "DARNER_MOUSE_INVERT_Y");
        let env_wheel = set("VIGILANTE_WHEEL_SCROLL_INVERT", "DARNER_WHEEL_SCROLL_INVERT");
        let env_center = set("VIGILANTE_VEHICLE_AUTO_CENTER", "DARNER_VEHICLE_AUTO_CENTER");
        let env_driving = set("VIGILANTE_KEYBOARD_DRIVING", "VIGILANTE_KEYBOARD_DRIVING");
        let mut sens = std::env::var("VIGILANTE_MOUSE_SENS")
            .or_else(|_| std::env::var("DARNER_MOUSE_SENS"))
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.05)
            .unwrap_or(1.0);
        let mut invert_y = std::env::var("VIGILANTE_MOUSE_INVERT_Y")
            .or_else(|_| std::env::var("DARNER_MOUSE_INVERT_Y"))
            .is_ok_and(|v| v.trim() == "1");
        let mut wheel_inv = std::env::var("VIGILANTE_WHEEL_SCROLL_INVERT")
            .or_else(|_| std::env::var("DARNER_WHEEL_SCROLL_INVERT"))
            .is_ok_and(|v| v.trim() == "1");
        let mut auto_center = std::env::var("VIGILANTE_VEHICLE_AUTO_CENTER")
            .or_else(|_| std::env::var("DARNER_VEHICLE_AUTO_CENTER"))
            .map_or(true, |v| v.trim() != "0");
        let mut keyboard_driving = std::env::var("VIGILANTE_KEYBOARD_DRIVING").map_or(true, |v| v.trim() != "0");

        let (custom, tried) = find_controls_ini();
        if custom.is_empty() {
            tracing::warn!(
                searched = %tried.join("; "),
                "no controls.ini found (default keybinds in use). To customise keys, copy controls.example.ini to controls.ini in your VIgilante folder (next to options.ini), or set VIGILANTE_CONTROLS_INI to its full path"
            );
        }

        if let Some(v) = custom
            .get("sensitivity")
            .or_else(|| custom.get("mouse_sensitivity"))
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|_| !env_sens)
        {
            if v.is_finite() && v >= 0.01 {
                sens = v;
            }
        }
        if let Some(v) = custom.get("invert_y").filter(|_| !env_invert) {
            invert_y = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Some(v) = custom.get("wheel_invert").filter(|_| !env_wheel) {
            wheel_inv = v == "1" || v.eq_ignore_ascii_case("true");
        }
        if let Some(v) = custom.get("vehicle_auto_center").filter(|_| !env_center) {
            auto_center = !(v == "0" || v.eq_ignore_ascii_case("false"));
        }
        if let Some(v) = custom.get("keyboard_driving").filter(|_| !env_driving) {
            keyboard_driving = v == "1" || v.eq_ignore_ascii_case("true");
        }

        // Aiming has a sensitivity of its own (0.1 to 10); without the line it is the normal one.
        let aim_sens = custom
            .get("aim_sensitivity")
            .and_then(|s| s.parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v >= 0.01)
            .unwrap_or(sens);
        AIM_SENS_BITS.store(aim_sens.min(10.0).to_bits(), Ordering::Relaxed);
        SENS_BITS.store(sens.min(10.0).to_bits(), Ordering::Relaxed);
        INVERT_Y.store(invert_y, Ordering::Relaxed);
        INVERT_Y_SET.store(env_invert || custom.contains_key("invert_y"), Ordering::Relaxed);
        WHEEL_INVERT.store(wheel_inv, Ordering::Relaxed);
        VEHICLE_AUTO_CENTER.store(auto_center, Ordering::Relaxed);
        KEYBOARD_DRIVING.store(keyboard_driving, Ordering::Relaxed);

        let only = std::env::var("VIGILANTE_BINDINGS_ONLY")
            .or_else(|_| std::env::var("DARNER_BINDINGS_ONLY"))
            .map(|v| v.trim() == "1")
            .unwrap_or_else(|_| {
                custom
                    .get("bindings_only")
                    .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            });

        // The keys the file names for a control (comma-separated, any one counts); the
        // built-in `default` when it names none, or no key at all with `bindings_only`.
        let key_for = |names: &[&str], default: u8| -> Vec<u8> {
            for &name in names {
                if let Some(raw) = custom.get(name) {
                    let parsed: Vec<u8> = raw
                        .split(',')
                        .filter_map(|part| parse_vk(part.trim()))
                        .collect();
                    if !parsed.is_empty() {
                        return parsed;
                    }
                }
            }
            if only { Vec::new() } else { vec![default] }
        };

        // Supports both VIgilante controls.ini names (sprint, jump, enter_vehicle, ...)
        // and Darner bindings.ini names (A, X, Y, B, LB, RB, LS, RS, Menu, View, DpadUp, MoveUp, ...),
        // including comma-separated multi-key binds (e.g. `A = Shift, Enter`).
        let mut buttons: Vec<(u8, u32)> = Vec::new();
        let mut push_bind = |names: &[&str], default: u8, bit: u32| {
            for vk in key_for(names, default) {
                buttons.push((vk, bit));
            }
        };
        push_bind(&["menu", "start"], 0x1B, MENU);
        push_bind(&["pause"], b'P', MENU);
        push_bind(&["view", "back", "select"], b'V', VIEW);
        push_bind(&["map"], b'M', MENU);
        push_bind(&["a", "sprint"], 0x10, A);
        push_bind(&["confirm"], 0x0D, A);
        push_bind(&["x", "jump", "melee"], 0x20, X);
        push_bind(&["b", "reload"], b'R', B);
        push_bind(&["cancel"], 0x08, B);
        push_bind(&["y", "enter_vehicle"], b'F', Y);
        push_bind(&["interact"], b'E', RIGHT);
        push_bind(&["lb", "weapon_wheel"], 0x09, LEFT_SHOULDER);
        push_bind(&["rb", "cover"], b'Q', RIGHT_SHOULDER);
        push_bind(&["ls", "crouch"], 0x11, LEFT_STICK);
        push_bind(&["rs", "look_behind"], b'C', RIGHT_STICK);
        push_bind(&["dpadup", "dpad_up"], 0x26, UP);
        push_bind(&["dpaddown", "dpad_down"], 0x28, DOWN);
        push_bind(&["dpadleft", "dpad_left"], 0x25, LEFT);
        push_bind(&["dpadright", "dpad_right"], 0x27, RIGHT);
        if !only {
            buttons.push((b'1', UP));
            buttons.push((b'2', DOWN));
            buttons.push((b'3', LEFT));
            buttons.push((b'4', RIGHT));
        }

        tracing::info!(
            sensitivity = sens,
            invert_y,
            wheel_invert = wheel_inv,
            binds = buttons.len(),
            "mouse & keyboard config ready"
        );

        Bindings {
            buttons,
            left_trigger: key_for(&["lt", "aim_key"], b'Z'),
            right_trigger: key_for(&["rt", "shoot_key"], b'X'),
            move_up: key_for(&["moveup", "move_up"], b'W'),
            move_down: key_for(&["movedown", "move_down"], b'S'),
            move_left: key_for(&["moveleft", "move_left"], b'A'),
            move_right: key_for(&["moveright", "move_right"], b'D'),
            // The `I J K L` look keys are a built-in extra: with `only` they are the file's.
            look_up: key_for(&["lookup", "look_up"], b'I'),
            look_down: key_for(&["lookdown", "look_down"], b'K'),
            look_left: key_for(&["lookleft", "look_left"], b'J'),
            look_right: key_for(&["lookright", "look_right"], b'L'),
            only,
        }
    }
}

/// The keys mouse & keyboard binds to each gamepad control (`controls.ini`,
/// or the defaults), first choice first: what the key-cap prompts show
/// (`vg_game::prompts::use_bound_keys`) while this mouse and keyboard is
/// the one in use. A look way with no key keeps the stick's picture.
pub fn bound_keys() -> Vec<(vg_core::pad::PadControl, Vec<u8>)> {
    bound_keys_of(load_config())
}

fn bound_keys_of(cfg: &Bindings) -> Vec<(vg_core::pad::PadControl, Vec<u8>)> {
    use vg_core::pad::PadControl as C;
    // Virtual keys of the mouse buttons, as `prompts::key_label` names them.
    const VK_LBUTTON: u8 = 0x01;
    const VK_RBUTTON: u8 = 0x02;
    const VK_MBUTTON: u8 = 0x04;
    const VK_XBUTTON1: u8 = 0x05;
    const VK_XBUTTON2: u8 = 0x06;

    // The hard-wired mouse buttons, none with `bindings_only`: the file binds them.
    let builtin = |keys: &'static [u8]| -> &'static [u8] { if cfg.only { &[] } else { keys } };
    // In the order `load_config` binds them, which puts a control's named
    // action (sprint, enter_vehicle, interact, ...) before its extra keys.
    let keys = |bit: u32| -> Vec<u8> {
        let mut found: Vec<u8> = Vec::new();
        for &(vk, bound) in &cfg.buttons {
            if bound == bit && !found.contains(&vk) {
                found.push(vk);
            }
        }
        found
    };
    let then = |mut first: Vec<u8>, more: &[u8]| -> Vec<u8> {
        for &vk in more {
            if !first.contains(&vk) {
                first.push(vk);
            }
        }
        first
    };
    vec![
        (C::Menu, keys(MENU)),
        (C::View, keys(VIEW)),
        (C::A, keys(A)),
        (C::B, keys(B)),
        (C::X, keys(X)),
        (C::Y, keys(Y)),
        (C::Up, keys(UP)),
        (C::Down, keys(DOWN)),
        (C::Left, keys(LEFT)),
        (C::Right, keys(RIGHT)),
        (C::LeftShoulder, then(keys(LEFT_SHOULDER), builtin(&[VK_XBUTTON1]))),
        (C::RightShoulder, then(keys(RIGHT_SHOULDER), builtin(&[VK_XBUTTON2]))),
        (C::LeftStick, keys(LEFT_STICK)),
        (C::RightStick, then(keys(RIGHT_STICK), builtin(&[VK_MBUTTON]))),
        // The mouse buttons are the triggers first (`mnk_pad`): aim and shoot.
        (C::LeftTrigger, then(builtin(&[VK_RBUTTON]).to_vec(), &cfg.left_trigger)),
        (C::RightTrigger, then(builtin(&[VK_LBUTTON]).to_vec(), &cfg.right_trigger)),
        (C::LeftStickUp, cfg.move_up.clone()),
        (C::LeftStickDown, cfg.move_down.clone()),
        (C::LeftStickLeft, cfg.move_left.clone()),
        (C::LeftStickRight, cfg.move_right.clone()),
    ]
    .into_iter()
    // A look way with no key stays the mouse's in the prompts.
    .chain(
        [
            (C::RightStickUp, &cfg.look_up),
            (C::RightStickDown, &cfg.look_down),
            (C::RightStickLeft, &cfg.look_left),
            (C::RightStickRight, &cfg.look_right),
        ]
        .into_iter()
        .filter(|(_, keys)| !keys.is_empty())
        .map(|(control, keys)| (control, keys.clone())),
    )
    .collect()
}

pub fn mouse_captured() -> bool {
    CAPTURED.load(Ordering::Relaxed)
}

pub(super) fn discard_motion() {
    RAW_DX.store(0, Ordering::Relaxed);
    RAW_DY.store(0, Ordering::Relaxed);
    WHEEL_ACCUM.store(0, Ordering::Relaxed);
    crate::mousehook::clear_motion();
    let mut f = LOOK_FILTER.lock().unwrap_or_else(|e| e.into_inner());
    f.vx = 0.0;
    f.vy = 0.0;
    f.last = None;
    f.last_motion = None;
}

/// The look sensitivity (`controls.ini` `sensitivity`, `VIGILANTE_MOUSE_SENS`; 1.0 by default),
/// also the direct camera's multiplier (`mousehook`).
pub fn look_sensitivity() -> f32 {
    let _ = load_config();
    active_sensitivity()
}

/// Whether the aim trigger is held (the experimental mouse and keyboard reports it: `mnk`).
pub(crate) fn set_aiming(on: bool) {
    AIMING.store(on, Ordering::Relaxed);
}

/// The sensitivity now: the aim one while the aim trigger is held, else the normal one.
fn active_sensitivity() -> f32 {
    let bits = if AIMING.load(Ordering::Relaxed) { &AIM_SENS_BITS } else { &SENS_BITS };
    f32::from_bits(bits.load(Ordering::Relaxed)).max(0.01)
}

/// Whether the title's vehicle camera auto-center stays (`vehicle_auto_center`,
/// `VIGILANTE_VEHICLE_AUTO_CENTER`; on by default). Off, `crate::vehicle` holds
/// the camera where the player left it.
pub fn vehicle_auto_center() -> bool {
    let _ = load_config();
    VEHICLE_AUTO_CENTER.load(Ordering::Relaxed)
}

/// Whether keyboard driving is asked for (`keyboard_driving`,
/// `VIGILANTE_KEYBOARD_DRIVING`; off by default). `crate::vehicle::keyboard_driving`
/// says whether it is on.
pub fn keyboard_driving_wanted() -> bool {
    let _ = load_config();
    KEYBOARD_DRIVING.load(Ordering::Relaxed)
}

/// Whether the mouse's vertical look is inverted (`invert_y`).
pub fn look_invert_y() -> bool {
    let _ = load_config();
    INVERT_Y.load(Ordering::Relaxed)
}

/// [`look_invert_y`] when `controls.ini` (the F1 menu) or the environment says;
/// `None`: `bindings.ini`'s `InvertY` decides.
pub(crate) fn look_invert_y_choice() -> Option<bool> {
    let on = look_invert_y();
    INVERT_Y_SET.load(Ordering::Relaxed).then_some(on)
}

/// Whether the wheel is inverted (`wheel_invert`).
pub(crate) fn wheel_inverted() -> bool {
    let _ = load_config();
    WHEEL_INVERT.load(Ordering::Relaxed)
}

#[cfg(windows)]
pub fn register_raw_mouse(hwnd: windows_sys::Win32::Foundation::HWND) {
    use windows_sys::Win32::UI::Input::{RAWINPUTDEVICE, RegisterRawInputDevices};
    if !mnk_enabled() || REGISTERED.swap(true, Ordering::Relaxed) {
        return;
    }
    let _ = load_config();
    let rid = RAWINPUTDEVICE {
        usUsagePage: 0x01, // HID_USAGE_PAGE_GENERIC
        usUsage: 0x02,     // HID_USAGE_GENERIC_MOUSE
        dwFlags: 0,
        hwndTarget: hwnd,
    };
    let ok = unsafe { RegisterRawInputDevices(&rid, 1, size_of::<RAWINPUTDEVICE>() as u32) };
    if ok == 0 {
        tracing::warn!("mouse: RegisterRawInputDevices failed");
    } else {
        tracing::info!("mouse: Raw Input registered for KB+M camera control");
    }
}

#[cfg(windows)]
pub fn set_capture(hwnd: windows_sys::Win32::Foundation::HWND, capture: bool) {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ClipCursor, GetClientRect, ShowCursor};
    let capture = capture && !crate::mouselook::leave_alone();
    let prev = CAPTURED.swap(capture, Ordering::Relaxed);
    if prev == capture {
        return;
    }
    unsafe {
        if capture {
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc) != 0 {
                let mut tl = windows_sys::Win32::Foundation::POINT { x: rc.left, y: rc.top };
                let mut br = windows_sys::Win32::Foundation::POINT { x: rc.right, y: rc.bottom };
                ClientToScreen(hwnd, &mut tl);
                ClientToScreen(hwnd, &mut br);
                let clip = RECT { left: tl.x, top: tl.y, right: br.x, bottom: br.y };
                ClipCursor(&clip);
            }
            while ShowCursor(0) >= 0 {}
            tracing::debug!("mouse: captured for camera look");
        } else {
            ClipCursor(std::ptr::null());
            while ShowCursor(1) < 0 {}
            MOUSE_BUTTONS.store(0, Ordering::Relaxed);
            discard_motion();
            tracing::debug!("mouse: released");
        }
    }
}

#[cfg(windows)]
pub fn handle_window_message(
    hwnd: windows_sys::Win32::Foundation::HWND,
    message: u32,
    wparam: usize,
    lparam: isize,
) -> bool {
    use windows_sys::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEMOUSE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    // The settings menu (F1) is open: the mouse is let go and its messages drive the menu.
    if crate::settings::is_open() {
        if CAPTURED.load(Ordering::Relaxed) {
            set_capture(hwnd, false);
            MAP_RELEASED.store(true, Ordering::Relaxed);
        }
        if crate::settings::mouse_message(hwnd, message, wparam, lparam) {
            return true;
        }
    }
    if !mnk_enabled() {
        return false;
    }
    if !REGISTERED.load(Ordering::Relaxed) {
        register_raw_mouse(hwnd);
    }

    // The world map (`crate::mapmouse`, build 1.0.2.1): while it is open the
    // mouse is let go and its messages drive the map; the capture comes back
    // with the first mouse move after the map closes.
    let on_map = crate::mapmouse::is_map_active();
    if on_map {
        if CAPTURED.load(Ordering::Relaxed) {
            set_capture(hwnd, false);
            MAP_RELEASED.store(true, Ordering::Relaxed);
        }
        if matches!(
            message,
            wm::WM_MOUSEMOVE
                | wm::WM_LBUTTONDOWN
                | wm::WM_LBUTTONUP
                | wm::WM_RBUTTONDOWN
                | wm::WM_RBUTTONUP
                | wm::WM_MBUTTONDOWN
                | wm::WM_MBUTTONUP
                | wm::WM_XBUTTONDOWN
                | wm::WM_MOUSEWHEEL
        ) {
            crate::mapmouse::on_message(hwnd, message, wparam, lparam);
            return false;
        }
    } else if MAP_RELEASED.load(Ordering::Relaxed)
        && matches!(message, wm::WM_MOUSEMOVE | wm::WM_INPUT)
        && !crate::settings::is_open()
    {
        MAP_RELEASED.store(false, Ordering::Relaxed);
        set_capture(hwnd, true);
    }

    match message {
        wm::WM_KILLFOCUS => {
            MAP_RELEASED.store(false, Ordering::Relaxed);
            crate::mapmouse::on_focus_lost();
            set_capture(hwnd, false);
            false
        }
        wm::WM_ACTIVATE => {
            if (wparam & 0xFFFF) == 0 {
                MAP_RELEASED.store(false, Ordering::Relaxed);
                crate::mapmouse::on_focus_lost();
                set_capture(hwnd, false);
            }
            false
        }
        wm::WM_LBUTTONDOWN => {
            if !CAPTURED.load(Ordering::Relaxed) && super::maps_keys() {
                set_capture(hwnd, true);
                return true;
            }
            MOUSE_BUTTONS.fetch_or(MB_LEFT, Ordering::Relaxed);
            false
        }
        wm::WM_LBUTTONUP => {
            MOUSE_BUTTONS.fetch_and(!MB_LEFT, Ordering::Relaxed);
            false
        }
        wm::WM_RBUTTONDOWN => {
            MOUSE_BUTTONS.fetch_or(MB_RIGHT, Ordering::Relaxed);
            false
        }
        wm::WM_RBUTTONUP => {
            MOUSE_BUTTONS.fetch_and(!MB_RIGHT, Ordering::Relaxed);
            false
        }
        wm::WM_MBUTTONDOWN => {
            MOUSE_BUTTONS.fetch_or(MB_MIDDLE, Ordering::Relaxed);
            false
        }
        wm::WM_MBUTTONUP => {
            MOUSE_BUTTONS.fetch_and(!MB_MIDDLE, Ordering::Relaxed);
            false
        }
        wm::WM_XBUTTONDOWN => {
            let hi = (wparam >> 16) as u16;
            if hi == 1 {
                MOUSE_BUTTONS.fetch_or(MB_X1, Ordering::Relaxed);
            } else if hi == 2 {
                MOUSE_BUTTONS.fetch_or(MB_X2, Ordering::Relaxed);
            }
            false
        }
        wm::WM_XBUTTONUP => {
            let hi = (wparam >> 16) as u16;
            if hi == 1 {
                MOUSE_BUTTONS.fetch_and(!MB_X1, Ordering::Relaxed);
            } else if hi == 2 {
                MOUSE_BUTTONS.fetch_and(!MB_X2, Ordering::Relaxed);
            }
            false
        }
        wm::WM_MOUSEWHEEL => {
            if CAPTURED.load(Ordering::Relaxed) {
                let delta = ((wparam >> 16) as u16) as i16;
                let signed = if WHEEL_INVERT.load(Ordering::Relaxed) {
                    -i32::from(delta)
                } else {
                    i32::from(delta)
                };
                WHEEL_ACCUM.fetch_add(signed, Ordering::Relaxed);
                // The same notches as `WheelUp` / `WheelDown` presses, for bindings.
                wheel().scroll(signed);
            }
            false
        }
        wm::WM_KEYDOWN => {
            // F1 releases mouse capture cleanly; F5 toggles force on-foot mode (keyboard driving
            // off for now) and F6 toggles the cursor capture.
            if wparam == 0x70 /* VK_F1 */ {
                set_capture(hwnd, false);
            } else if (lparam & (1 << 30)) == 0 && !crate::settings::is_open() {
                if wparam == 0x74 /* VK_F5 */ {
                    let on = !FORCE_ON_FOOT_MODE.fetch_xor(true, Ordering::SeqCst);
                    tracing::info!(active = on, "mouse: force on-foot mode toggled (F5)");
                    return true;
                } else if wparam == 0x75 /* VK_F6 */ {
                    set_capture(hwnd, !CAPTURED.load(Ordering::Relaxed));
                    return true;
                }
            }
            false
        }
        wm::WM_INPUT => {
            if !CAPTURED.load(Ordering::Relaxed) {
                return false;
            }
            let mut raw = std::mem::MaybeUninit::<RAWINPUT>::zeroed();
            let mut size = size_of::<RAWINPUT>() as u32;
            let got = unsafe {
                GetRawInputData(
                    lparam as HRAWINPUT,
                    RID_INPUT,
                    raw.as_mut_ptr().cast(),
                    &mut size,
                    size_of::<RAWINPUTHEADER>() as u32,
                )
            };
            if got != u32::MAX {
                let raw = unsafe { raw.assume_init() };
                if raw.header.dwType == RIM_TYPEMOUSE as u32 {
                    let m = unsafe { raw.data.mouse };
                    if (m.usFlags & 1) == 0 {
                        // Relative motion
                        RAW_DX.fetch_add(m.lLastX, Ordering::Relaxed);
                        RAW_DY.fetch_add(m.lLastY, Ordering::Relaxed);
                        // The direct camera's share (VIGILANTE_MOUSE_CAMERA=direct; nothing otherwise).
                        crate::mousehook::add_motion(m.lLastX, m.lLastY);
                    }
                }
            }
            false
        }
        _ => false,
    }
}

struct LookFilter {
    vx: f32,
    vy: f32,
    last: Option<Instant>,
    last_motion: Option<Instant>,
}

static LOOK_FILTER: Mutex<LookFilter> = Mutex::new(LookFilter {
    vx: 0.0,
    vy: 0.0,
    last: None,
    last_motion: None,
});

/// Converts raw mouse counts into a responsive right-stick vector using Darner's
/// velocity-filtered radial deadzone-clear curve (`0.24 + 0.76 * len.min(1.0)`).
/// Clearing the game's ~0.24 right-stick deadzone radially preserves exact aim
/// direction while keeping slow and fast mouse sweeps responsive (Issues #11, #30).
fn smooth_mouse_stick(dx: f32, dy: f32, sens: f32, invert_y: bool) -> (f32, f32) {
    let now = Instant::now();
    let (vx, vy) = {
        let mut f = LOOK_FILTER.lock().unwrap_or_else(|e| e.into_inner());
        let dt = f
            .last
            .replace(now)
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(0.004)
            .clamp(0.001, 0.05);
        if dx != 0.0 || dy != 0.0 {
            f.last_motion = Some(now);
        }
        if f.last_motion
            .is_none_or(|t| now.duration_since(t).as_millis() >= 40)
        {
            f.vx = 0.0;
            f.vy = 0.0;
            return (0.0, 0.0);
        }
        // Exponential smoothing (~20 ms tau, matching Darner's mnk.rs)
        let weight = 1.0 - (-dt / 0.020).exp();
        // Scale so `sensitivity = 1.0` maps ~800 counts/sec to full stick deflection
        // (responsive PC-like feel; scales linearly with `sensitivity` in controls.ini).
        let scale = sens * 0.00125 / dt;
        let y_sign = if invert_y { 1.0 } else { -1.0 };
        let target_x = dx * scale;
        let target_y = dy * y_sign * scale;
        f.vx += weight * (target_x - f.vx);
        f.vy += weight * (target_y - f.vy);
        (f.vx, f.vy)
    };

    let length = vx.hypot(vy);
    if length <= 0.001 {
        return (0.0, 0.0);
    }
    // Darner radial deadzone clear (0.24 floor, linear to 1.0) preserving exact angle.
    let gain = (0.24 + 0.76 * length.min(1.0)) / length;
    ((vx * gain).clamp(-1.0, 1.0), (vy * gain).clamp(-1.0, 1.0))
}

/// Whether `vk` is a mouse button (Mouse1..Mouse5), not a keyboard key.
fn is_mouse_vk(vk: u8) -> bool {
    matches!(vk, 0x01 | 0x02 | 0x04 | 0x05 | 0x06)
}

/// What the mouse buttons press by themselves, before the file's binds: the wheel click is RS,
/// Mouse4 LB, Mouse5 RB, the right button is the left trigger and the left button the right
/// trigger. A button the file binds to anything (a pad button, a trigger, a stick direction)
/// loses its own job, so `melee = Mouse4` does not also open the weapon wheel, and binding a
/// trigger to a mouse button frees LMB / RMB from their hard claim.
#[derive(Debug, Default, PartialEq, Eq)]
struct HardClaims {
    buttons: u32,
    left_trigger: bool,
    right_trigger: bool,
}

fn hard_mouse_claims(cfg: &Bindings, mb: u32) -> HardClaims {
    let bound = |vk: u8| {
        cfg.buttons.iter().any(|(k, _)| *k == vk)
            || [&cfg.left_trigger, &cfg.right_trigger, &cfg.move_up, &cfg.move_down, &cfg.move_left, &cfg.move_right, &cfg.look_up, &cfg.look_down, &cfg.look_left, &cfg.look_right]
                .iter()
                .any(|list| list.contains(&vk))
    };
    let mut c = HardClaims::default();
    if mb & MB_MIDDLE != 0 && !bound(0x04) {
        c.buttons |= RIGHT_STICK;
    }
    if mb & MB_X1 != 0 && !bound(0x05) {
        c.buttons |= LEFT_SHOULDER;
    }
    if mb & MB_X2 != 0 && !bound(0x06) {
        c.buttons |= RIGHT_SHOULDER;
    }
    c.left_trigger = mb & MB_RIGHT != 0 && !cfg.left_trigger.iter().any(|&v| is_mouse_vk(v));
    c.right_trigger = mb & MB_LEFT != 0 && !cfg.right_trigger.iter().any(|&v| is_mouse_vk(v));
    c
}

/// Builds a `PadState` from PC Mouse & Keyboard when `VIGILANTE_CONTROLS=mnk` or mouse is captured.
/// `F5` puts the on-foot bindings back while keyboard driving is on (for seats where the
/// title expects the normal prompts).
static FORCE_ON_FOOT_MODE: AtomicBool = AtomicBool::new(false);

pub(super) fn mnk_pad(keys: &[KeyState]) -> PadState {
    let cfg = load_config();
    // Keyboard driving (`crate::vehicle`, opt-in): at the wheel Shift / Ctrl
    // lean (below) instead of pressing what they are bound to.
    let driving = !FORCE_ON_FOOT_MODE.load(Ordering::Relaxed)
        && crate::vehicle::keyboard_driving()
        && crate::vehicle::seat() == crate::vehicle::Seat::Driver;
    // At the wheel Shift / Ctrl lean and Space is the A handbrake, not their on-foot bindings.
    let lean_key = |vk: u8| matches!(vk, 0x10 | 0x11 | 0x20 | 0xA0..=0xA3);
    let mb = if CAPTURED.load(Ordering::Relaxed) {
        MOUSE_BUTTONS.load(Ordering::Relaxed)
    } else {
        0
    };
    // The wheel's pressed pseudo key now (a notch is a short pulse), also when no binding
    // reads it: the queue must not back up behind a title that is not listening.
    static START: OnceLock<Instant> = OnceLock::new();
    let start = *START.get_or_init(Instant::now);
    let wheel_key = wheel().poll(start.elapsed().as_millis() as u64);
    let held = |vk: u8| key_down(keys, mb, wheel_key, vk);
    let any = |vks: &[u8]| -> f32 { f32::from(u8::from(vks.iter().any(|&vk| held(vk)))) };

    let mut buttons = cfg
        .buttons
        .iter()
        .filter(|(vk, _)| !(driving && lean_key(*vk)) && held(*vk))
        .fold(0u32, |all, (_, bit)| all | bit);

    buttons |= pulsed();
    if driving && key_held(keys, 0x20) {
        buttons |= A;
    }

    // The hard-wired mouse buttons and wheel: `bindings_only` leaves them to the file
    // (`Mouse3 = RS`, `WheelUp = DpadLeft`, ...). A mouse button the file binds to anything
    // does only that (see [`hard_mouse_claims`]).
    let claims = hard_mouse_claims(&cfg, mb);
    if !cfg.only {
        buttons |= claims.buttons;
        let wheel = WHEEL_ACCUM.swap(0, Ordering::Relaxed);
        if wheel > 0 {
            buttons |= LEFT;
        } else if wheel < 0 {
            buttons |= RIGHT;
        }
    } else {
        WHEEL_ACCUM.store(0, Ordering::Relaxed);
    }

    let mut left_trigger = if !cfg.only && claims.left_trigger { 1.0 } else { any(&cfg.left_trigger) };
    let mut right_trigger = if !cfg.only && claims.right_trigger { 1.0 } else { any(&cfg.right_trigger) };
    let mut left_y = any(&cfg.move_up) - any(&cfg.move_down);
    if driving {
        // Move up / down are gas / brake, Shift / Ctrl lean, Space is A; the left mouse button
        // is RB (none while the weapon wheel is open). The right button is not LB: it would
        // strobe the wheel.
        left_trigger = any(&cfg.left_trigger).max(any(&cfg.move_down));
        right_trigger = any(&cfg.right_trigger).max(any(&cfg.move_up));
        left_y = any(&[0x10]) - any(&[0x11]);
        if !crate::mousehook::is_radial_wheel_active() {
            if mb & MB_LEFT != 0 {
                buttons |= RIGHT_SHOULDER;
            }
        }
    }

    // The world map's clicks (`crate::mapmouse`): short presses of A, B, X,
    // LB, RB and the triggers.
    let map = crate::mapmouse::pad();
    for (pressed, bit) in [
        (map.a, A),
        (map.b, B),
        (map.x, X),
        (map.left_shoulder, LEFT_SHOULDER),
        (map.right_shoulder, RIGHT_SHOULDER),
    ] {
        if pressed {
            buttons |= bit;
        }
    }
    if map.left_trigger {
        left_trigger = 1.0;
    }
    if map.right_trigger {
        right_trigger = 1.0;
    }

    let dx = RAW_DX.swap(0, Ordering::Relaxed) as f32;
    let dy = RAW_DY.swap(0, Ordering::Relaxed) as f32;
    AIMING.store(left_trigger > 0.3, Ordering::Relaxed);
    let sens = active_sensitivity();
    // With the direct camera (VIGILANTE_MOUSE_CAMERA=direct) live, the mouse turns the camera
    // itself (`mousehook`), not the stick; in menus, the map and the weapon wheel it stays here.
    let (mut rx, mut ry) = if crate::mousehook::camera_live() {
        (0.0, 0.0)
    } else {
        smooth_mouse_stick(dx, dy, sens, INVERT_Y.load(Ordering::Relaxed))
    };

    // If vehicle auto-center is disabled, keep tiny deadzone-breaking nudge only when moving
    if !VEHICLE_AUTO_CENTER.load(Ordering::Relaxed) && rx.abs() < 0.02 && ry.abs() < 0.02 {
        // Leave stick neutral
    }

    // The look keys (`I J K L` unless the file names others): the mouse's when it is moving,
    // the keys' otherwise. With `bindings_only` they are Darner's: over the mouse while held
    // (car jack and fishing need the stick pushed and held).
    let key_x = any(&cfg.look_right) - any(&cfg.look_left);
    let key_y = any(&cfg.look_up) - any(&cfg.look_down);
    rx = look(key_x, rx, cfg.only);
    ry = look(key_y, ry, cfg.only);

    PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x: any(&cfg.move_right) - any(&cfg.move_left),
        left_y,
        right_x: rx,
        right_y: ry,
    }
}

/// Whether `vk` is down: a mouse button (`mb`, `MB_*` bits, only while captured), the wheel's
/// pulse (`wheel_key`) or a keyboard key.
fn key_down(keys: &[KeyState], mb: u32, wheel_key: Option<u8>, vk: u8) -> bool {
    match vk {
        0x01 => mb & MB_LEFT != 0,
        0x02 => mb & MB_RIGHT != 0,
        0x04 => mb & MB_MIDDLE != 0,
        0x05 => mb & MB_X1 != 0,
        0x06 => mb & MB_X2 != 0,
        WHEEL_UP | WHEEL_DOWN => wheel_key == Some(vk),
        _ => key_held(keys, vk),
    }
}

/// One right-stick axis from the look keys (`keys`, -1 to 1) and the mouse. Default: the mouse
/// while it moves, the keys otherwise; `keys_first` (`bindings_only`): the keys while one is held.
fn look(keys: f32, mouse: f32, keys_first: bool) -> f32 {
    if keys_first {
        if keys != 0.0 { keys } else { mouse }
    } else if mouse != 0.0 {
        mouse
    } else {
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_written_by_the_menu_reads_back_as_the_same_key() {
        let keys = [
            0x01, 0x02, 0x04, 0x05, 0x06, WHEEL_UP, WHEEL_DOWN, 0x20, 0x10, 0xA0, 0xA1, 0x11, 0xA2, 0x12, 0xA4, 0x09, 0x0D,
            0x1B, 0x08, 0x26, 0x28, 0x25, 0x27, 0x14, 0x2D, 0x2E, 0x24, 0x23, 0x21, 0x22, 0x70, 0x7B, 0x60, 0x69, 0xBD,
            0xBB, 0xBC, 0xBE, 0xBF, 0xBA, 0xDB, 0xDD, 0xDC, 0xC0, 0xDE, b'A', b'Z', b'0', b'9',
        ];
        for vk in keys {
            assert_eq!(parse_vk(&vk_name(vk)), Some(vk), "{vk:#x} as {}", vk_name(vk));
        }
    }

    fn ks(vk: u8) -> KeyState {
        KeyState {
            virtual_key: vk,
            ..Default::default()
        }
    }

    #[test]
    fn ini_parses_with_utf8_bom_comments_and_sections() {
        let raw = "\u{FEFF}sensitivity = 2.5 ; fast\r\n[Controls]\r\njump = E # remap jump\r\nsprint = LSHIFT\r\n";
        let map = parse_ini_text(raw);
        assert_eq!(map.get("sensitivity").map(String::as_str), Some("2.5"));
        assert_eq!(map.get("jump").map(String::as_str), Some("E"));
        assert_eq!(map.get("sprint").map(String::as_str), Some("LSHIFT"));
    }

    #[test]
    fn modifier_vks_match_left_and_right_host_keys() {
        // Host reports VK_LSHIFT (0xA0), VK_RCONTROL (0xA3), VK_LMENU (0xA4)
        let keys = [ks(0xA0), ks(0xA3), ks(0xA4)];
        assert!(key_held(&keys, 0x10), "generic SHIFT must match VK_LSHIFT");
        assert!(key_held(&keys, 0xA0), "explicit LSHIFT must match VK_LSHIFT");
        assert!(!key_held(&keys, 0xA1), "explicit RSHIFT must not match VK_LSHIFT");
        assert!(key_held(&keys, 0x11), "generic CTRL must match VK_RCONTROL");
        assert!(key_held(&keys, 0x12), "generic ALT must match VK_LMENU");
    }

    #[test]
    fn a_bound_mouse_button_does_only_what_it_is_bound_to() {
        let plain = default_bindings();
        let all = MB_MIDDLE | MB_X1 | MB_X2;
        assert_eq!(hard_mouse_claims(&plain, all).buttons, RIGHT_STICK | LEFT_SHOULDER | RIGHT_SHOULDER);
        // `melee = Mouse4`: Mouse4 is X (through the buttons list), no longer LB.
        let mut b = default_bindings();
        b.buttons.push((0x05, X));
        assert_eq!(hard_mouse_claims(&b, MB_X1).buttons, 0);
        assert_eq!(hard_mouse_claims(&b, MB_X2).buttons, RIGHT_SHOULDER);
        // `rt = Mouse4`: the trigger list holds it, Mouse4 is not LB, and the left button is free.
        let mut b = default_bindings();
        b.right_trigger = vec![0x05];
        assert_eq!(hard_mouse_claims(&b, MB_X1).buttons, 0);
        assert!(!hard_mouse_claims(&b, MB_LEFT).right_trigger, "rt bound to a mouse button frees LMB");
        assert!(hard_mouse_claims(&b, MB_RIGHT).left_trigger, "the other trigger keeps its claim");
        assert!(hard_mouse_claims(&plain, MB_LEFT).right_trigger);
    }

    #[test]
    fn mouse_names_the_file_may_use() {
        for (name, vk) in [("Mouse1", 0x01), ("LMB", 0x01), ("LeftMouse", 0x01), ("Mouse2", 0x02), ("RightMouse", 0x02), ("XButton1", 0x05), ("XButton2", 0x06)] {
            assert_eq!(parse_vk(name), Some(vk), "{name}");
        }
    }

    fn default_bindings() -> Bindings {
        Bindings {
            buttons: vec![
                (0x1B, MENU),
                (b'V', VIEW),
                (0x10, A),
                (0x0D, A),
                (0x20, X),
                (b'R', B),
                (0x08, B),
                (b'F', Y),
                (b'E', RIGHT),
                (0x27, RIGHT),
                (0x09, LEFT_SHOULDER),
                (b'Q', RIGHT_SHOULDER),
                (0x11, LEFT_STICK),
                (b'C', RIGHT_STICK),
            ],
            left_trigger: vec![b'Z'],
            right_trigger: vec![b'X'],
            move_up: vec![b'W'],
            move_down: vec![b'S'],
            move_left: vec![b'A'],
            move_right: vec![b'D'],
            look_up: vec![b'I'],
            look_down: vec![b'K'],
            look_left: vec![b'J'],
            look_right: vec![b'L'],
            only: false,
        }
    }

    fn keys_of(
        bound: &[(vg_core::pad::PadControl, Vec<u8>)],
        control: vg_core::pad::PadControl,
    ) -> Vec<u8> {
        bound
            .iter()
            .find(|(c, _)| *c == control)
            .map(|(_, keys)| keys.clone())
            .unwrap_or_default()
    }

    #[test]
    fn prompts_get_the_keys_that_drive_each_control() {
        use vg_core::pad::PadControl as C;
        let bound = bound_keys_of(&default_bindings());
        // Issue #62: the prompts named the stand-in pad's keys (Y, X, C, F, ...)
        // while mouse & keyboard reads these.
        assert_eq!(keys_of(&bound, C::Y), vec![b'F']);
        assert_eq!(keys_of(&bound, C::X), vec![0x20]);
        assert_eq!(keys_of(&bound, C::A), vec![0x10, 0x0D]);
        assert_eq!(keys_of(&bound, C::Right), vec![b'E', 0x27]);
        assert_eq!(keys_of(&bound, C::LeftStick), vec![0x11]);
        assert_eq!(keys_of(&bound, C::RightStick), vec![b'C', 0x04]);
        assert_eq!(keys_of(&bound, C::LeftShoulder), vec![0x09, 0x05]);
        assert_eq!(keys_of(&bound, C::RightTrigger), vec![0x01, b'X']);
        assert_eq!(keys_of(&bound, C::LeftTrigger), vec![0x02, b'Z']);
        assert_eq!(keys_of(&bound, C::LeftStickUp), vec![b'W']);
        // The look keys this mouse and keyboard reads (2.1.1).
        assert_eq!(keys_of(&bound, C::RightStickUp), vec![b'I']);
    }

    #[test]
    fn a_key_bound_twice_to_one_control_is_listed_once() {
        use vg_core::pad::PadControl as C;
        let mut cfg = default_bindings();
        cfg.buttons.push((b'F', Y));
        cfg.right_trigger = vec![0x01];
        let bound = bound_keys_of(&cfg);
        assert_eq!(keys_of(&bound, C::Y), vec![b'F']);
        assert_eq!(keys_of(&bound, C::RightTrigger), vec![0x01]);
    }

    #[test]
    fn mouse_and_wheel_names_parse_like_darners_bindings_ini() {
        assert_eq!(parse_vk("Mouse1"), Some(1));
        assert_eq!(parse_vk("mouse2"), Some(2));
        assert_eq!(parse_vk("MOUSE3"), Some(4));
        assert_eq!(parse_vk("Mouse4"), Some(5));
        assert_eq!(parse_vk("Mouse5"), Some(6));
        assert_eq!(parse_vk("WheelUp"), Some(WHEEL_UP));
        assert_eq!(parse_vk("wheeldown"), Some(WHEEL_DOWN));
        // No real key is 0x0E or 0x0F.
        assert_eq!(parse_vk("0x0E"), Some(WHEEL_UP));
    }

    #[test]
    fn mouse_buttons_and_wheel_count_as_held_keys() {
        let none: [KeyState; 0] = [];
        assert!(key_down(&none, MB_LEFT, None, 0x01));
        assert!(!key_down(&none, MB_LEFT, None, 0x02));
        assert!(key_down(&none, MB_X2, None, 0x06));
        assert!(key_down(&none, 0, Some(WHEEL_UP), WHEEL_UP));
        assert!(!key_down(&none, 0, Some(WHEEL_UP), WHEEL_DOWN));
        assert!(key_down(&[ks(b'F')], 0, None, b'F'));
    }

    #[test]
    fn look_keys_follow_the_mode() {
        // Default: the mouse while it moves, the keys otherwise.
        assert_eq!(look(1.0, 0.5, false), 0.5);
        assert_eq!(look(1.0, 0.0, false), 1.0);
        // bindings_only: the keys while one is held.
        assert_eq!(look(1.0, 0.5, true), 1.0);
        assert_eq!(look(0.0, 0.5, true), 0.5);
    }

    #[test]
    fn bindings_only_leaves_the_mouse_and_look_keys_to_the_file() {
        use vg_core::pad::PadControl as C;
        let mut cfg = default_bindings();
        cfg.only = true;
        cfg.right_trigger = vec![0x01];
        cfg.look_up = vec![b'I'];
        cfg.look_down = vec![];
        let bound = bound_keys_of(&cfg);
        // No hard-wired Mouse4 / Mouse3 / right button in the prompts.
        assert_eq!(keys_of(&bound, C::LeftShoulder), vec![0x09]);
        assert_eq!(keys_of(&bound, C::RightStick), vec![b'C']);
        assert_eq!(keys_of(&bound, C::LeftTrigger), vec![b'Z']);
        assert_eq!(keys_of(&bound, C::RightTrigger), vec![0x01]);
        // A look way the file names is a key in the prompts; one it does not stays the mouse's.
        assert_eq!(keys_of(&bound, C::RightStickUp), vec![b'I']);
        assert!(bound.iter().all(|(c, _)| *c != C::RightStickDown));
    }

    #[test]
    fn wheel_notch_is_one_pulse_then_gap() {
        let mut w = Wheel::default();
        w.scroll(120);
        assert_eq!(w.poll(1000), Some(WHEEL_UP));
        assert_eq!(w.poll(1069), Some(WHEEL_UP));
        assert_eq!(w.poll(1070), None);
        w.scroll(-240);
        // Two queued notches are two presses, with a gap between.
        assert_eq!(w.poll(1080), None);
        assert_eq!(w.poll(1110), Some(WHEEL_DOWN));
        assert_eq!(w.poll(1179), Some(WHEEL_DOWN));
        assert_eq!(w.poll(1180), None);
        assert_eq!(w.poll(1219), None);
        assert_eq!(w.poll(1220), Some(WHEEL_DOWN));
        assert_eq!(w.poll(1290), None);
        assert_eq!(w.poll(2000), None);
    }

    #[test]
    fn wheel_fractions_add_up_and_reversal_drops_them() {
        let mut w = Wheel::default();
        w.scroll(60);
        assert_eq!(w.poll(0), None);
        w.scroll(60);
        assert_eq!(w.poll(0), Some(WHEEL_UP));
        let mut w = Wheel::default();
        w.scroll(100);
        w.scroll(-100);
        assert_eq!(w.poll(0), None);
        let mut w = Wheel::default();
        w.scroll(120 * 100);
        assert_eq!(w.queue.len(), WHEEL_QUEUE_MAX);
    }

    #[test]
    fn parse_vk_supports_extended_keys() {
        assert_eq!(parse_vk("SHIFT"), Some(0x10));
        assert_eq!(parse_vk("LSHIFT"), Some(0xA0));
        assert_eq!(parse_vk("RCTRL"), Some(0xA3));
        assert_eq!(parse_vk("F5"), Some(0x74));
        assert_eq!(parse_vk("NUM0"), Some(0x60));
        assert_eq!(parse_vk("0x45"), Some(0x45));
    }
}
