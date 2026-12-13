//! Mouse and keyboard as a pad, from `bindings.ini` (`VIGILANTE_MNK_BINDINGS`,
//! the file's path; unset or a file that does not read: off). Ported from
//! Darner's `mnk.rs` (v2026.12.04.01): keys and mouse buttons press the
//! pad's buttons, triggers and left stick as the file binds them; the
//! mouse's motion is the right stick (the cursor kept at the window's
//! centre and hidden while the game window has the focus); each wheel notch
//! is a short press of `WheelUp` or `WheelDown`.
//!
//! This file is the one place the keys are read from. A file from before
//! 2.1.1 is brought up to date once, at the first start ([`migrate_file`]):
//! the keys `controls.ini` had and the look keys, `E` and `C` are written
//! into it ([`resolve`]) and it is marked [`VERSION`]. The F1 menu's Keys tab
//! writes it too ([`rebind`]) and it is read again at once.
//!
//! Keys are read from the keyboard state the poll already has, so the F10
//! menu, which takes the keys while open, takes these too; the mouse's look
//! rests while it is open.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::menumouse::UiMode;
use super::{
    A, B, DOWN, KeyState, LEFT, LEFT_SHOULDER, LEFT_STICK, MENU, PadState, RIGHT, RIGHT_SHOULDER, RIGHT_STICK, UP,
    VIEW, X, Y,
};

/// The settings menu (F10) takes the input: the mouse rests and the cursor
/// is left free. Set by the poll (`menu_input`).
pub(super) static MENU_OPEN: AtomicBool = AtomicBool::new(false);

/// Whether `vk` names a mouse button (`Mouse1`..`Mouse5` are the virtual
/// keys 1, 2, 4, 5 and 6).
fn is_mouse_button(vk: u8) -> bool {
    matches!(vk, 1..=6)
}

/// The mouse buttons the window's message loop has seen down, a bit per
/// virtual key: a press the 8 ms poll races with is still seen, and a
/// release is the real button-up.
static LATCHED: AtomicU32 = AtomicU32::new(0);

fn latched(vk: u8) -> bool {
    LATCHED.load(Relaxed) & (1 << vk) != 0
}

/// Forgets every button: the focus is gone, so no button-up is coming.
pub(crate) fn forget_buttons() {
    LATCHED.store(0, Relaxed);
}

/// A mouse message from the window's loop. Returns whether it was a button's.
pub(crate) fn note_button(message: u32, wparam: usize) -> bool {
    let (vk, held) = match message {
        wm::WM_LBUTTONDOWN => (1u8, true),
        wm::WM_LBUTTONUP => (1u8, false),
        wm::WM_RBUTTONDOWN => (2, true),
        wm::WM_RBUTTONUP => (2, false),
        wm::WM_MBUTTONDOWN => (4, true),
        wm::WM_MBUTTONUP => (4, false),
        // The high word of `wparam`: XBUTTON1 is Mouse4, XBUTTON2 Mouse5.
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONUP => {
            let which = ((wparam >> 16) & 0xffff) as u16;
            (if which == 2 { 6 } else { 5 }, message == wm::WM_XBUTTONDOWN)
        }
        _ => return false,
    };
    if held {
        LATCHED.fetch_or(1 << vk, Relaxed);
    } else {
        LATCHED.fetch_and(!(1 << vk), Relaxed);
    }
    true
}

const BUTTONS: &[(&str, u32)] = &[
    ("A", A),
    ("B", B),
    ("X", X),
    ("Y", Y),
    ("LB", LEFT_SHOULDER),
    ("RB", RIGHT_SHOULDER),
    ("LS", LEFT_STICK),
    ("RS", RIGHT_STICK),
    ("Menu", MENU),
    ("View", VIEW),
    ("DpadUp", UP),
    ("DpadDown", DOWN),
    ("DpadLeft", LEFT),
    ("DpadRight", RIGHT),
];
/// The triggers, the left stick's four ways and the right stick's (look,
/// beside the mouse).
const AXES: [&str; 10] =
    ["LT", "RT", "MoveLeft", "MoveRight", "MoveDown", "MoveUp", "LookLeft", "LookRight", "LookDown", "LookUp"];

/// The wheel as two pseudo virtual keys (0x0E and 0x0F are unassigned).
const WHEEL_UP: u8 = 0x0E;
const WHEEL_DOWN: u8 = 0x0F;
/// One notch, as `WM_MOUSEWHEEL` counts.
const WHEEL_DELTA: i32 = 120;
/// A notch presses its key this long, then lets go this long.
const WHEEL_PULSE_MS: u64 = 70;
const WHEEL_GAP_MS: u64 = 40;
/// Notches waiting, at most.
const WHEEL_QUEUE_MAX: usize = 16;

/// Wheel deltas as presses: each whole notch one short press, one after
/// another.
#[derive(Default)]
struct Wheel {
    /// Delta short of a whole notch.
    rest: i32,
    queue: VecDeque<u8>,
    /// The key being pressed, and until when (ms).
    now: Option<(u8, u64)>,
    /// No new press before this (ms).
    free_at: u64,
}

impl Wheel {
    /// A delta (positive: up); a turn the other way drops what was left.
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

    /// The pseudo key pressed at `ms`, if any.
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

fn wheel() -> MutexGuard<'static, Wheel> {
    static WHEEL: OnceLock<Mutex<Wheel>> = OnceLock::new();
    WHEEL.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// A `WM_MOUSEWHEEL` delta from the window procedure: counted while mouse
/// and keyboard is on, the window has the focus and F10 is closed.
pub(crate) fn wheel_scroll(hwnd: HWND, delta: i32) {
    if enabled() && !MENU_OPEN.load(Relaxed) && !super::cursor_free() && unsafe { wm::GetForegroundWindow() } == hwnd {
        wheel().scroll(if super::mouse::wheel_inverted() { -delta } else { delta });
    }
}

/// The native look's settings (`crate::mouselook`): `NativeAim` (1, or 0
/// for the right stick only), `AimSensitivity` (radians per mouse count,
/// unset: 0.0015), `InvertY` (0 or 1) and `MenuMouse` (1, or 0 for the
/// pad's way on menus and the map).
#[derive(Clone, Copy, Debug)]
pub(crate) struct AimSettings {
    pub native: bool,
    pub sensitivity: Option<f32>,
    pub invert_y: bool,
    pub menus: bool,
}

impl Default for AimSettings {
    fn default() -> Self {
        Self { native: true, sensitivity: None, invert_y: false, menus: true }
    }
}

/// The native look's settings; `None` while mouse and keyboard is off.
pub(crate) fn aim_settings() -> Option<AimSettings> {
    config().map(|b| b.aim)
}

fn flag(input: &str) -> Option<bool> {
    match input.trim().to_ascii_lowercase().as_str() {
        "1" | "on" | "true" | "yes" => Some(true),
        "0" | "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

struct Bindings {
    buttons: Vec<(u8, u32)>,
    axes: [Vec<u8>; 10],
    sensitivity: f32,
    /// Keys that sprint: the left stick clicked as the player starts moving with one held.
    sprint: Vec<u8>,
    sprint_mode: SprintMode,
    aim: AimSettings,
}

/// Every control a line of the file can name: the buttons, then [`AXES`], then `Sprint`.
const TARGETS: usize = BUTTONS.len() + AXES.len() + 1;
const SPRINT: usize = TARGETS - 1;

fn target(name: &str) -> Option<usize> {
    let name = name.trim();
    BUTTONS
        .iter()
        .map(|(n, _)| *n)
        .chain(AXES)
        .chain(["Sprint"])
        .position(|n| n.eq_ignore_ascii_case(name))
}

fn target_name(at: usize) -> &'static str {
    BUTTONS.iter().map(|(n, _)| *n).chain(AXES).chain(["Sprint"]).nth(at).unwrap_or("")
}

/// The keys a fresh file has for a control.
fn shipped(name: &str) -> &'static [u8] {
    match name {
        "MoveUp" => b"W",
        "MoveDown" => b"S",
        "MoveLeft" => b"A",
        "MoveRight" => b"D",
        "LookUp" => b"I",
        "LookDown" => b"K",
        "LookLeft" => b"J",
        "LookRight" => b"L",
        "RT" => &[1],
        "LT" => &[2],
        "A" => &[0x10, 0x0D],
        "B" => &[b'R', 0x08],
        "X" => &[0x20],
        "Y" => b"F",
        "LB" => &[0x09],
        "RB" => b"Q",
        "LS" => &[0x11],
        "RS" => &[b'C', 0x04],
        "Menu" => &[0x1B],
        "View" => b"V",
        "DpadUp" => &[0x26],
        "DpadDown" => &[0x28],
        "DpadLeft" => &[0x25],
        "DpadRight" => &[b'E', 0x27],
        _ => &[],
    }
}

/// What files written before 2.1.1 have where [`shipped`] has more.
fn shipped_before(name: &str) -> &'static [u8] {
    match name {
        "RS" => &[0x04],
        "DpadRight" => &[0x27],
        _ => shipped(name),
    }
}

/// The keys added to a control the player has not chosen, where nothing else uses them.
const EXTRAS: [(&str, u8); 6] =
    [("LookUp", b'I'), ("LookDown", b'K'), ("LookLeft", b'J'), ("LookRight", b'L'), ("DpadRight", b'E'), ("RS", b'C')];

/// The `controls.ini` names of a control, each group with the key it has there without a line.
fn controls_names(name: &str) -> &'static [(&'static [&'static str], &'static [u8])] {
    match name {
        "MoveUp" => &[(&["moveup", "move_up"], b"W")],
        "MoveDown" => &[(&["movedown", "move_down"], b"S")],
        "MoveLeft" => &[(&["moveleft", "move_left"], b"A")],
        "MoveRight" => &[(&["moveright", "move_right"], b"D")],
        "LookUp" => &[(&["lookup", "look_up"], b"I")],
        "LookDown" => &[(&["lookdown", "look_down"], b"K")],
        "LookLeft" => &[(&["lookleft", "look_left"], b"J")],
        "LookRight" => &[(&["lookright", "look_right"], b"L")],
        "RT" => &[(&["rt", "shoot_key"], b"X")],
        "LT" => &[(&["lt", "aim_key"], b"Z")],
        "A" => &[(&["a", "sprint"], &[0x10]), (&["confirm"], &[0x0D])],
        "B" => &[(&["b", "reload"], b"R"), (&["cancel"], &[0x08])],
        "X" => &[(&["x", "jump", "melee"], &[0x20])],
        "Y" => &[(&["y", "enter_vehicle"], b"F")],
        "LB" => &[(&["lb", "weapon_wheel"], &[0x09])],
        "RB" => &[(&["rb", "cover"], b"Q")],
        "LS" => &[(&["ls", "crouch"], &[0x11])],
        "RS" => &[(&["rs", "look_behind"], b"C")],
        "Menu" => &[(&["menu", "start"], &[0x1B]), (&["pause"], &[]), (&["map"], &[])],
        "View" => &[(&["view", "back", "select"], b"V")],
        "DpadUp" => &[(&["dpadup", "dpad_up"], &[0x26])],
        "DpadDown" => &[(&["dpaddown", "dpad_down"], &[0x28])],
        "DpadLeft" => &[(&["dpadleft", "dpad_left"], &[0x25])],
        "DpadRight" => &[(&["interact"], b"E"), (&["dpadright", "dpad_right"], &[0x27])],
        _ => &[],
    }
}

/// The keys `controls.ini` gives a control; `None` when it names none of them.
fn from_controls(name: &str, controls: &HashMap<String, String>) -> Option<Vec<u8>> {
    let mut any = false;
    let mut keys = Vec::new();
    for (names, default) in controls_names(name) {
        let set = names.iter().find_map(|n| {
            let found: Vec<u8> = controls.get(*n)?.split(',').filter_map(key).collect();
            (!found.is_empty()).then_some(found)
        });
        any |= set.is_some();
        for k in set.unwrap_or_else(|| default.to_vec()) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
    }
    if !any {
        return None;
    }
    // The mouse button that does the same there stays.
    let mouse_too = match name {
        "RT" => Some(1),
        "LT" => Some(2),
        "RS" => Some(4),
        _ => None,
    };
    if let Some(button) = mouse_too
        && !keys.iter().any(|k| is_mouse_button(*k))
    {
        keys.push(button);
    }
    Some(keys)
}

/// One control as the file has it.
#[derive(Default)]
struct Line {
    keys: Vec<u8>,
    /// Written by the F1 menu, or with `None`: kept as it is.
    marked: bool,
}

/// What F1 writes after a line it set.
const MARK: &str = "set in F1";

/// The comment line of a file that holds all its keys itself.
const VERSION: &str = "vigilante-bindings: 2";

fn migrated(file: &str) -> bool {
    file.trim_start_matches('\u{FEFF}')
        .lines()
        .any(|l| l.trim().strip_prefix('#').is_some_and(|c| c.trim() == VERSION))
}

fn same_keys(a: &[u8], b: &[u8]) -> bool {
    a.iter().all(|k| b.contains(k)) && b.iter().all(|k| a.contains(k))
}

/// Each control's keys. A line of the player's own (not one VIgilante wrote)
/// stands. Otherwise `controls.ini`'s keys for the control are taken, and the
/// [`EXTRAS`] are added unless the player uses the key for something else.
fn resolve(lines: &[Option<Line>], controls: &HashMap<String, String>) -> [Vec<u8>; TARGETS] {
    let own: [bool; TARGETS] = std::array::from_fn(|t| {
        let name = target_name(t);
        lines[t].as_ref().is_some_and(|l| {
            l.marked || !(same_keys(&l.keys, shipped(name)) || same_keys(&l.keys, shipped_before(name)))
        })
    });
    let mut keys: [Vec<u8>; TARGETS] =
        std::array::from_fn(|t| lines[t].as_ref().map(|l| l.keys.clone()).unwrap_or_default());
    // Chosen by the player, in either file.
    let mut chosen = own;
    let own_keys: Vec<(usize, u8)> =
        (0..TARGETS).filter(|&t| own[t]).flat_map(|t| keys[t].iter().map(move |&k| (t, k))).collect();
    for t in (0..TARGETS).filter(|&t| !own[t]) {
        let Some(mut carried) = from_controls(target_name(t), controls) else { continue };
        carried.retain(|k| !own_keys.iter().any(|(o, used)| *o != t && used == k));
        if !carried.is_empty() {
            keys[t] = carried;
            chosen[t] = true;
        }
    }
    for (name, extra) in EXTRAS {
        let Some(t) = target(name) else { continue };
        if chosen[t] {
            continue;
        }
        let used = (0..TARGETS).any(|o| o != t && chosen[o] && keys[o].contains(&extra));
        let used_at_all = (0..TARGETS).any(|o| o != t && keys[o].contains(&extra));
        if used {
            keys[t].retain(|k| *k != extra);
        } else if !used_at_all && !keys[t].contains(&extra) {
            keys[t].insert(0, extra);
        }
    }
    keys
}

fn key(name: &str) -> Option<u8> {
    let name = name.trim().to_ascii_uppercase();
    if name.len() == 1 && name.as_bytes()[0].is_ascii_alphanumeric() {
        return Some(name.as_bytes()[0]);
    }
    if let Some(hex) = name.strip_prefix("0X") {
        return u8::from_str_radix(hex, 16).ok().filter(|v| *v > 0 && *v < 255);
    }
    Some(match name.as_str() {
        "MOUSE1" => 1,
        "MOUSE2" => 2,
        "MOUSE3" => 4,
        "MOUSE4" => 5,
        "MOUSE5" => 6,
        "WHEELUP" => WHEEL_UP,
        "WHEELDOWN" => WHEEL_DOWN,
        "BACKSPACE" => 8,
        "TAB" => 9,
        "ENTER" => 13,
        "SHIFT" => 16,
        "CTRL" => 17,
        "ALT" => 18,
        "ESC" => 27,
        "SPACE" => 32,
        "LEFT" => 37,
        "UP" => 38,
        "RIGHT" => 39,
        "DOWN" => 40,
        // The names the F1 menu writes (`LShift`, `CapsLock`, `F5`, ...).
        _ => return super::mouse::parse_vk(&name),
    })
}

fn parse(file: &str, controls: &HashMap<String, String>) -> Result<Bindings, String> {
    let mut lines: [Option<Line>; TARGETS] = Default::default();
    let mut b = Bindings { buttons: Vec::new(), axes: Default::default(), sensitivity: 0.045, sprint: Vec::new(), sprint_mode: SprintMode::default(), aim: AimSettings::default() };
    for (i, line) in file.trim_start_matches('\u{FEFF}').lines().enumerate() {
        let (line, comment) = line.split_once('#').unwrap_or((line, ""));
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let err = || format!("line {}: {}", i + 1, line);
        let (out, input) = line.split_once('=').ok_or_else(err)?;
        let out = out.trim();
        if out.eq_ignore_ascii_case("Sensitivity") {
            b.sensitivity =
                input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("AimSensitivity") {
            b.aim.sensitivity = Some(
                input.trim().parse::<f32>().ok().filter(|s| s.is_finite() && *s > 0.0).ok_or_else(err)?,
            );
            continue;
        }
        if out.eq_ignore_ascii_case("NativeAim") {
            b.aim.native = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("MenuMouse") {
            b.aim.menus = flag(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("SprintMode") {
            b.sprint_mode = SprintMode::parse(input).ok_or_else(err)?;
            continue;
        }
        if out.eq_ignore_ascii_case("InvertY") {
            b.aim.invert_y = flag(input).ok_or_else(err)?;
            continue;
        }
        let line = lines[target(out).ok_or_else(err)?].get_or_insert_default();
        line.marked |= comment.contains(MARK);
        for word in input.split(',').map(str::trim) {
            if word.is_empty() || word.eq_ignore_ascii_case("None") {
                line.marked = true;
            } else {
                line.keys.push(key(word).ok_or_else(err)?);
            }
        }
    }
    let mut keys = if migrated(file) {
        lines.map(|l| l.map(|l| l.keys).unwrap_or_default())
    } else {
        resolve(&lines, controls)
    };
    for (t, (_, bit)) in BUTTONS.iter().enumerate() {
        b.buttons.extend(keys[t].iter().map(|&k| (k, *bit)));
    }
    for (i, axis) in b.axes.iter_mut().enumerate() {
        *axis = std::mem::take(&mut keys[BUTTONS.len() + i]);
    }
    b.sprint = std::mem::take(&mut keys[SPRINT]);
    Ok(b)
}

impl Bindings {
    /// The keys of the control `name`, as the file names it.
    fn of(&self, name: &str) -> Vec<u8> {
        let Some(t) = target(name) else { return Vec::new() };
        if t < BUTTONS.len() {
            self.buttons.iter().filter(|(_, bit)| *bit == BUTTONS[t].1).map(|(k, _)| *k).collect()
        } else if t < SPRINT {
            self.axes[t - BUTTONS.len()].clone()
        } else {
            self.sprint.clone()
        }
    }
}

/// The keys of each gamepad control, first choice first, for the key-cap prompts.
fn bound_keys_of(b: &Bindings) -> Vec<(vg_core::pad::PadControl, Vec<u8>)> {
    use vg_core::pad::PadControl as C;
    [
        (C::A, "A"),
        (C::B, "B"),
        (C::X, "X"),
        (C::Y, "Y"),
        (C::LeftShoulder, "LB"),
        (C::RightShoulder, "RB"),
        (C::LeftStick, "LS"),
        (C::RightStick, "RS"),
        (C::Menu, "Menu"),
        (C::View, "View"),
        (C::Up, "DpadUp"),
        (C::Down, "DpadDown"),
        (C::Left, "DpadLeft"),
        (C::Right, "DpadRight"),
        (C::LeftTrigger, "LT"),
        (C::RightTrigger, "RT"),
        (C::LeftStickUp, "MoveUp"),
        (C::LeftStickDown, "MoveDown"),
        (C::LeftStickLeft, "MoveLeft"),
        (C::LeftStickRight, "MoveRight"),
        (C::RightStickUp, "LookUp"),
        (C::RightStickDown, "LookDown"),
        (C::RightStickLeft, "LookLeft"),
        (C::RightStickRight, "LookRight"),
    ]
    .into_iter()
    .map(|(control, name)| (control, b.of(name)))
    .collect()
}

/// [`bound_keys_of`] the file in use; `None` while this mouse and keyboard is off.
pub(super) fn bound_keys() -> Option<Vec<(vg_core::pad::PadControl, Vec<u8>)>> {
    config().map(bound_keys_of)
}

/// Whether this mouse and keyboard is the one in use: what the F1 menu reads and writes.
pub(crate) fn active() -> bool {
    super::kbm_experimental() && enabled()
}

/// The keys of the control `name` as they are read now.
pub(crate) fn keys_of(name: &str) -> Vec<u8> {
    config().map(|b| b.of(name)).unwrap_or_default()
}

/// A key as the file is written: the names 2.1.0 reads, else the key's code,
/// so that going back to 2.1.0 does not turn mouse and keyboard off.
fn file_name(vk: u8) -> String {
    match vk {
        b'0'..=b'9' | b'A'..=b'Z' | 1 | 2 | 4 | 5 | 6 | WHEEL_UP | WHEEL_DOWN => super::mouse::vk_name(vk),
        8 | 9 | 13 | 0x10 | 0x11 | 0x12 | 27 | 32 | 37..=40 => super::mouse::vk_name(vk),
        _ => format!("0x{vk:02X}"),
    }
}

/// `text` with the line of `name` set to `keys`, every other line and comment
/// kept; `mark`: as the F1 menu's.
fn set_line(text: &str, name: &str, keys: &[u8], mark: bool) -> String {
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bom = if text.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    let value = keys.iter().map(|&k| file_name(k)).collect::<Vec<_>>().join(", ");
    let line_for = |said: &str| {
        // A control without a key is a comment: an empty value does not read in 2.1.0.
        let start = if keys.is_empty() { format!("# {name}: no key") } else { format!("{name} = {value}") };
        let note: Vec<&str> = [if mark { MARK } else { "" }, said].into_iter().filter(|s| !s.is_empty()).collect();
        match (note.is_empty(), keys.is_empty()) {
            (true, _) => start,
            (false, true) => format!("{start}; {}", note.join("; ")),
            (false, false) => format!("{start}  # {}", note.join("; ")),
        }
    };
    let mut written = false;
    let mut out = Vec::new();
    for line in text.trim_start_matches('\u{FEFF}').lines() {
        let (code, comment) = line.split_once('#').map_or((line, None), |(c, m)| (c, Some(m)));
        if !code.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(name)) {
            out.push(line.to_owned());
            continue;
        }
        // The player's own words on the line stay; the mark is not written twice.
        let said = comment.map(|c| c.replace(MARK, "")).unwrap_or_default();
        let said = said.trim_matches([' ', ';']);
        if written {
            if !said.is_empty() {
                out.push(format!("# {said}"));
            }
            continue;
        }
        written = true;
        out.push(line_for(said));
    }
    if !written && !keys.is_empty() {
        out.push(line_for(""));
    }
    format!("{bom}{}{eol}", out.join(eol))
}

/// A file from before 2.1.1 with the keys in use written into it and marked
/// [`VERSION`].
fn migrate(text: &str, controls: &HashMap<String, String>) -> Result<String, String> {
    let written = parse(&format!("{text}\n# {VERSION}"), controls)?;
    let used = parse(text, controls)?;
    let mut out = text.to_owned();
    for t in 0..TARGETS {
        let name = target_name(t);
        let keys = used.of(name);
        if keys != written.of(name) {
            out = set_line(&out, name, &keys, false);
        }
    }
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let bom = if out.starts_with('\u{FEFF}') { "\u{FEFF}" } else { "" };
    Ok(format!("{bom}# {VERSION}{eol}{}", out.trim_start_matches('\u{FEFF}')))
}

/// Replaces the file at `path`, whole or not at all: a half-written file would
/// turn mouse and keyboard off.
fn replace(path: &Path, text: &str) -> Result<(), String> {
    let part = path.with_extension("ini.part");
    std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, path)).map_err(|e| e.to_string())
}

/// [`migrate`] on the file at `path`, once, the old file kept beside it as
/// `<name>.before-2.1.1`. True when it was rewritten.
fn migrate_file(path: &Path, controls: &HashMap<String, String>) -> Result<bool, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    if migrated(&text) {
        return Ok(false);
    }
    let new = migrate(&text, controls)?;
    let mut backup = path.as_os_str().to_owned();
    backup.push(".before-2.1.1");
    let backup = PathBuf::from(backup);
    if !backup.exists() {
        std::fs::write(&backup, &text).map_err(|e| e.to_string())?;
    }
    replace(path, &new)?;
    Ok(true)
}

/// The keys of a control once `vk` is bound to it: `vk` takes the first key's
/// place and the others stay. A trigger keeps its mouse button beside a
/// keyboard key.
fn with_key(name: &str, mut keys: Vec<u8>, vk: u8) -> Vec<u8> {
    keys.retain(|k| *k != vk);
    let trigger = matches!(name, "LT" | "RT") && !is_mouse_button(vk);
    match keys.iter().position(|&k| !(trigger && is_mouse_button(k))) {
        Some(at) => keys[at] = vk,
        None => keys.push(vk),
    }
    keys
}

/// Writes the control `name` into the file at `path`: bound to `vk`, or with
/// `None` back to the keys a fresh file has.
fn write_bind(path: &Path, controls: &HashMap<String, String>, name: &str, vk: Option<u8>) -> Result<(), String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let now = parse(&text, controls)?.of(name);
    let keys = match vk {
        Some(vk) => with_key(name, now, vk),
        None => shipped(name).to_vec(),
    };
    replace(path, &set_line(&text, name, &keys, true))
}

/// [`write_bind`] on the file in use, which is read again at once.
pub(crate) fn rebind(name: &str, vk: Option<u8>) -> Result<(), String> {
    let path = file().ok_or("no bindings.ini")?;
    write_bind(&path, &super::mouse::controls_entries(), name, vk)?;
    let fresh: &'static Bindings = Box::leak(Box::new(read(&path)?));
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()) = Some(Some(fresh));
    Ok(())
}

/// With `VIGILANTE_KBM_EXPERIMENTAL=1` and no `VIGILANTE_MNK_BINDINGS`: `bindings.ini` beside larp.exe, written from
/// the default (`bindings.default.ini`) when it is not there.
fn default_file() -> Option<std::ffi::OsString> {
    // Tests do not write beside their own executable.
    if cfg!(test) || !super::kbm_experimental() {
        return None;
    }
    let path = std::env::current_exe().ok()?.parent()?.join("bindings.ini");
    if !path.is_file() {
        let _ = std::fs::write(&path, include_str!("bindings.default.ini"));
    }
    Some(path.into_os_string())
}

/// The file in use (`VIGILANTE_MNK_BINDINGS`, else the one beside the executable).
fn file() -> Option<PathBuf> {
    std::env::var_os("VIGILANTE_MNK_BINDINGS").or_else(default_file).map(PathBuf::from)
}

fn read(path: &Path) -> Result<Bindings, String> {
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    parse(&text, &super::mouse::controls_entries())
}

/// The bindings in use: unset until first read, then `None` while off. Each
/// rebinding from the menu leaves one `Bindings` behind (a few hundred bytes).
static CONFIG: Mutex<Option<Option<&'static Bindings>>> = Mutex::new(None);

/// The bindings; `None`: off.
fn config() -> Option<&'static Bindings> {
    *CONFIG.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| {
        let path = file()?;
        // A file that cannot be written is read as it would have been brought up to date.
        if super::kbm_experimental() {
            match migrate_file(&path, &super::mouse::controls_entries()) {
                Ok(true) => tracing::info!(
                    file = %path.display(),
                    "mouse and keyboard: bindings.ini brought up to date (the old one is kept as .before-2.1.1)"
                ),
                Ok(false) => {}
                Err(e) => tracing::warn!("mouse and keyboard: bindings.ini not brought up to date: {e}"),
            }
        }
        match read(&path) {
            Ok(b) => {
                tracing::info!(
                    file = %path.display(),
                    buttons = b.buttons.len(),
                    sensitivity = b.sensitivity,
                    sprint = ?b.sprint_mode,
                    "mouse and keyboard: on, as bindings.ini binds them"
                );
                Some(Box::leak(Box::new(b)))
            }
            Err(e) => {
                tracing::warn!("mouse and keyboard: off, bindings.ini does not read: {e}");
                None
            }
        }
    })
}

pub(crate) fn enabled() -> bool {
    config().is_some()
}

/// The cursor is hidden: mouse and keyboard on, F10 closed, the cursor held
/// at the window's centre for the look.
pub(crate) fn hides_cursor() -> bool {
    enabled() && !MENU_OPEN.load(Relaxed) && (crate::mouselook::captured() || mouse().centered)
}

#[derive(Default)]
struct Mouse {
    window: usize,
    velocity: [f32; 2],
    stick: [f32; 2],
    last: Option<Instant>,
    last_motion: Option<Instant>,
    centered: bool,
}

fn mouse() -> MutexGuard<'static, Mouse> {
    static STATE: OnceLock<Mutex<Mouse>> = OnceLock::new();
    STATE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The cursor's displacement from the client area's centre, and the cursor
/// put back there; `None` without the focus, or with the cursor outside
/// the client area before the look has it.
fn recenter(hwnd: HWND, centered: bool) -> Option<[i32; 2]> {
    if crate::mouselook::leave_alone() {
        return None;
    }
    let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: plain Win32 queries on a window of this process.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right <= 0 || rect.bottom <= 0 {
            return None;
        }
        let mut top_left = POINT { x: 0, y: 0 };
        let mut bottom_right = POINT { x: rect.right, y: rect.bottom };
        if windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut top_left) == 0
            || windows_sys::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut bottom_right) == 0
            || wm::GetCursorPos(&mut cursor) == 0
            || wm::GetForegroundWindow() != hwnd
        {
            return None;
        }
        // Not pulled from the title bar or outside before the look has it.
        if !centered
            && (cursor.x < top_left.x || cursor.x >= bottom_right.x || cursor.y < top_left.y || cursor.y >= bottom_right.y)
        {
            return None;
        }
        let center = POINT {
            x: top_left.x + (bottom_right.x - top_left.x) / 2,
            y: top_left.y + (bottom_right.y - top_left.y) / 2,
        };
        let delta = [cursor.x - center.x, cursor.y - center.y];
        if delta != [0, 0] && wm::SetCursorPos(center.x, center.y) == 0 {
            return None;
        }
        Some(delta)
    }
}

impl Mouse {
    fn update_look(&mut self, delta: [i32; 2], now: Instant, elapsed: Duration, sensitivity: f32) {
        if delta != [0, 0] {
            self.last_motion = Some(now);
        }
        if self.last_motion.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(40)) {
            self.velocity = [0.0; 2];
            self.stick = [0.0; 2];
            return;
        }
        let seconds = elapsed.as_secs_f32().max(0.001);
        let weight = 1.0 - (-seconds / 0.020).exp();
        // Velocity filtered before it is limited: clamping bursts first
        // loses motion at low frame rates.
        for (v, d) in self.velocity.iter_mut().zip([delta[0] as f32, -(delta[1] as f32)]) {
            let target = d * sensitivity * 0.008 / seconds;
            *v += weight * (target - *v);
        }
        let length = self.velocity[0].hypot(self.velocity[1]);
        if length <= 0.001 {
            self.stick = [0.0; 2];
        } else {
            // Small movements past the controller's dead zone, direction kept.
            let gain = (0.24 + 0.76 * length.min(1.0)) / length;
            self.stick = self.velocity.map(|v| v * gain);
        }
    }
}

/// The pad mouse and keyboard make now, `keys` the keyboard's held keys as
/// the poll has them; `None` while off.
pub(super) fn sample(keys: &[KeyState]) -> Option<PadState> {
    let b = config()?;
    let mut m = mouse();
    // SAFETY: plain Win32 queries.
    let hwnd = unsafe { wm::GetForegroundWindow() };
    let mut pid = 0;
    unsafe { wm::GetWindowThreadProcessId(hwnd, &mut pid) };
    if MENU_OPEN.load(Relaxed) || hwnd.is_null() || pid != std::process::id() {
        crate::mouselook::set_captured(hwnd, false);
        *m = Mouse::default();
        *wheel() = Wheel::default();
        return Some(PadState::default());
    }
    if m.window != hwnd as usize {
        *m = Mouse { window: hwnd as usize, ..Default::default() };
    }
    // GIMZZY: F2 freed the pointer: the mouse is not the game's at all (no look, no buttons, no wheel);
    // the keyboard still plays.
    let free = super::cursor_free();
    if free {
        crate::mouselook::set_captured(hwnd, false);
        *m = Mouse { window: hwnd as usize, ..Default::default() };
        *wheel() = Wheel::default();
    }
    // The title's look takes the mouse 1:1 in the world; on its menus the
    // cursor is free, and on the weapon wheel the mouse is the stick.
    let native = !free && crate::mouselook::installed() && crate::mouselook::menu_or_paused().is_none();
    crate::mouselook::set_captured(hwnd, native);
    let native = native && !crate::mouselook::radial_wheel_active();
    let now = Instant::now();
    let elapsed = m.last.map_or(Duration::from_millis(8), |last| now.duration_since(last));
    if native {
        m.velocity = [0.0; 2];
        m.stick = [0.0; 2];
        m.centered = false;
        m.last = Some(now);
    } else if free {
        // Nothing from the mouse.
    } else if crate::mouselook::installed() && !crate::mouselook::captured() {
        // A menu: the cursor is the title's and the player's, not the look's.
        *m = Mouse { window: hwnd as usize, ..Default::default() };
    } else if elapsed >= Duration::from_millis(8) {
        let displacement = recenter(hwnd, m.centered);
        let delta = if m.centered { displacement.unwrap_or_default() } else { [0, 0] };
        m.centered = displacement.is_some();
        // Where the stick is the look (no 1:1 hook) F1's sensitivity and invert
        // apply to it; with the hook the stick is only the weapon wheel's.
        let (sensitivity, delta) = if crate::mouselook::installed() {
            (b.sensitivity, delta)
        } else {
            let invert = super::mouse::look_invert_y_choice().unwrap_or(b.aim.invert_y);
            let delta = [delta[0], if invert { -delta[1] } else { delta[1] }];
            (b.sensitivity * super::mouse::look_sensitivity(), delta)
        };
        m.update_look(delta, now, elapsed, sensitivity);
        m.last = Some(now);
    }
    // The mouse buttons held now, a bit per virtual key.
    // SAFETY: plain Win32 queries.
    let physical = [1u8, 2, 4, 5, 6]
        .into_iter()
        .filter(|vk| !free && unsafe { GetAsyncKeyState((*vk).into()) } < 0)
        .fold(0u32, |v, vk| v | 1 << vk);
    // On the title's menus and map the mouse is theirs (`menumouse`): its
    // buttons and wheel are not the bindings'. Back in the world, a button
    // still held from a menu's click does nothing until let go.
    let ui = crate::mouselook::ui_mode();
    let was_ui = UI_WAS_ON.swap(ui != UiMode::None, Relaxed);
    if ui != UiMode::None && !was_ui {
        forget_buttons();
        *wheel() = Wheel::default();
    } else if ui == UiMode::None && was_ui {
        SWALLOWED.store(physical, Relaxed);
        forget_buttons();
    }
    let swallowed = SWALLOWED.fetch_and(physical, Relaxed) & physical;
    let ui_pad = super::menumouse::pad(ui, physical);
    static START: OnceLock<Instant> = OnceLock::new();
    let ms = now.duration_since(*START.get_or_init(|| now)).as_millis() as u64;
    let wheel_key = wheel().poll(ms);
    let held = |vk: u8| match vk {
        _ if ui != UiMode::None && (is_mouse_button(vk) || vk == WHEEL_UP || vk == WHEEL_DOWN) => false,
        WHEEL_UP | WHEEL_DOWN => wheel_key == Some(vk),
        _ if is_mouse_button(vk) => swallowed & (1 << vk) == 0 && (latched(vk) || physical & (1 << vk) != 0),
        _ => key_held(keys, vk),
    };
    let axes = b.axes.each_ref().map(|keys| u8::from(keys.iter().copied().any(held)) as f32);
    let moving = axes[2..6].iter().any(|a| *a != 0.0);
    let sprint_wanted = ui == UiMode::None && moving && b.sprint.iter().copied().any(held);
    let sprint_buttons = lock_sprint().step(sprint_wanted, now, b.sprint_mode);
    // Keyboard driving (`crate::vehicle`, on unless `VIGILANTE_KEYBOARD_DRIVING=0`): in the driver's seat of a car,
    // boat or bike W and S are gas and brake, A and D steer, Shift and Ctrl lean (the left stick up and down),
    // Space is the handbrake (A) and the left mouse button is RB; the keys' on-foot jobs (sprint, crouch) rest.
    let driving = ui == UiMode::None && crate::vehicle::keyboard_driving() && crate::vehicle::seat() == crate::vehicle::Seat::Driver;
    let lean_key = |vk: u8| matches!(vk, 0x10 | 0x11 | 0x20 | 0xA0..=0xA3);
    let mut buttons = b
        .buttons
        .iter()
        .filter(|(vk, _)| !(driving && lean_key(*vk)) && held(*vk))
        .fold(ui_pad.buttons, |v, (_, bit)| v | bit)
        | if driving { 0 } else { sprint_buttons }
        | super::mouse::pulsed();
    let (mut left_trigger, mut right_trigger) = (axes[0].max(ui_pad.left_trigger), axes[1].max(ui_pad.right_trigger));
    let mut left_y = axes[5] - axes[4];
    if driving {
        left_trigger = left_trigger.max(axes[4]);
        right_trigger = right_trigger.max(axes[5]);
        left_y = f32::from(u8::from(key_held(keys, 0x10))) - f32::from(u8::from(key_held(keys, 0x11)));
        if key_held(keys, 0x20) {
            buttons |= A;
        }
        if !crate::mouselook::radial_wheel_active() && held(1) {
            buttons |= RIGHT_SHOULDER;
        }
    }
    super::mouse::set_aiming(left_trigger > 0.3);
    // One line when LB (the weapon wheel's key) goes down or up and when the title shows or hides its wheel.
    static LB_WAS: AtomicBool = AtomicBool::new(false);
    static WHEEL_WAS: AtomicBool = AtomicBool::new(false);
    let lb = buttons & LEFT_SHOULDER != 0;
    if LB_WAS.swap(lb, Relaxed) != lb {
        tracing::info!(down = lb, driving, "mouse and keyboard: LB (weapon wheel key)");
    }
    let wheel_shown = crate::mouselook::radial_wheel_active();
    if WHEEL_WAS.swap(wheel_shown, Relaxed) != wheel_shown {
        tracing::info!(shown = wheel_shown, "mouse and keyboard: the title's wheel");
    }
    Some(PadState {
        buttons,
        left_trigger,
        right_trigger,
        left_x: axes[3] - axes[2],
        left_y,
        // The look keys over the mouse while one is held.
        right_x: if axes[7] - axes[6] != 0.0 { axes[7] - axes[6] } else { m.stick[0] },
        right_y: if axes[9] - axes[8] != 0.0 { axes[9] - axes[8] } else { m.stick[1] },
    })
}


/// Whether `vk` is held in `keys`. The poll reports Shift, Ctrl and Alt by
/// side only (`0xA0`..=`0xA5`, as devices do), so their generic keys
/// (`0x10`..=`0x12`, the names Shift, Ctrl and Alt) are either side's.
fn key_held(keys: &[KeyState], vk: u8) -> bool {
    let sides = match vk {
        0x10 => [0xA0, 0xA1],
        0x11 => [0xA2, 0xA3],
        0x12 => [0xA4, 0xA5],
        _ => [vk, vk],
    };
    keys.iter().any(|k| sides.contains(&k.virtual_key))
}

/// A sprint click starts this long after the player starts moving (the
/// stick already pushed when the game sees it in), and holds this long.
const SPRINT_DELAY: Duration = Duration::from_millis(60);
const SPRINT_CLICK: Duration = Duration::from_millis(120);
/// `tap`: A pressed this long, then let go this long, over and over.
const SPRINT_TAP_ON: Duration = Duration::from_millis(70);
const SPRINT_TAP_OFF: Duration = Duration::from_millis(90);

/// How the pad sprints (`SprintMode` in bindings.ini).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SprintMode {
    /// The left stick clicked once as the player starts moving.
    #[default]
    Click,
    /// The left stick held in while moving.
    HoldLs,
    /// A tapped over and over while moving (GTA V's way).
    TapA,
    /// A held while moving.
    HoldA,
}

impl SprintMode {
    fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "click" => Self::Click,
            "hold" | "holdls" => Self::HoldLs,
            "tap" | "tapa" => Self::TapA,
            "holda" => Self::HoldA,
            _ => return None,
        })
    }
}

/// Sprint as the pad does it, while the player moves with a sprint key held
/// (never standing still, where the stick's click is another action).
#[derive(Default)]
struct Sprint {
    /// Since when sprint has been wanted.
    since: Option<Instant>,
}

impl Sprint {
    /// The pad buttons sprint presses now.
    fn step(&mut self, wanted: bool, now: Instant, mode: SprintMode) -> u32 {
        if !wanted {
            self.since = None;
            return 0;
        }
        let since = *self.since.get_or_insert(now);
        let t = now.duration_since(since);
        match mode {
            SprintMode::Click => {
                if t >= SPRINT_DELAY && t < SPRINT_DELAY + SPRINT_CLICK {
                    LEFT_STICK
                } else {
                    0
                }
            }
            SprintMode::HoldLs => LEFT_STICK,
            SprintMode::HoldA => A,
            SprintMode::TapA => {
                let period = (SPRINT_TAP_ON + SPRINT_TAP_OFF).as_micros();
                if t.as_micros() % period < SPRINT_TAP_ON.as_micros() { A } else { 0 }
            }
        }
    }
}

fn lock_sprint() -> MutexGuard<'static, Sprint> {
    static SPRINT: OnceLock<Mutex<Sprint>> = OnceLock::new();
    SPRINT.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The mouse was the menus' at the last poll.
static UI_WAS_ON: AtomicBool = AtomicBool::new(false);
/// Mouse buttons held since a menu let the mouse go: ignored until let go.
static SWALLOWED: AtomicU32 = AtomicU32::new(0);

/// The windows' message handler (`vg_gpu::on_window_input`): mouse
/// buttons and the wheel noted, the buttons forgotten with the focus, and
/// the cursor hidden over the client area while the look holds it. Every
/// message but a hidden cursor's goes on to the window as before.
pub(crate) fn window_message(hwnd: *mut std::ffi::c_void, message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    // Without bindings.ini: the window goes on to the layer's own mouse and keyboard.
    if !enabled() {
        return None;
    }
    // The F1 settings overlay is open: its pointer takes the mouse messages (the title gets none).
    if crate::settings::is_open() && crate::settings::mouse_message(hwnd, message, wparam, lparam) {
        return Some(if message == wm::WM_SETCURSOR { 1 } else { 0 });
    }
    crate::mouselook::window_message(hwnd, message, lparam);
    // The title's menus and map: the cursor shows and is theirs.
    let ui = crate::mouselook::ui_mode();
    if ui != UiMode::None {
        match message {
            wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT => {
                // SAFETY: plain Win32 calls on the window's thread; a system cursor.
                unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
                return Some(1);
            }
            wm::WM_KILLFOCUS => forget_buttons(),
            _ => {
                super::menumouse::window_message(ui, hwnd, message, wparam, lparam);
            }
        }
        return None;
    }
    match message {
        wm::WM_MOUSEWHEEL => wheel_scroll(hwnd, i32::from((wparam >> 16) as u16 as i16)),
        wm::WM_KILLFOCUS => forget_buttons(),
        wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT && hides_cursor() => {
            // SAFETY: a plain Win32 call on the window's thread.
            unsafe { wm::SetCursor(std::ptr::null_mut()) };
            return Some(1);
        }
        _ => {
            note_button(message, wparam);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_bindings_file_reads_and_binds_wasd_and_the_mouse() {
        let b = parse(include_str!("bindings.default.ini"), &HashMap::new()).unwrap();
        // MoveUp = W (index 5), RT = Mouse1.
        assert_eq!(b.axes[5], vec![b'W']);
        assert!(b.buttons.iter().any(|(k, bit)| *k == b'F' && *bit == Y));
        assert!(b.axes[1].contains(&1));
        assert!(b.aim.native && b.aim.menus);
    }

    #[test]
    fn a_line_that_does_not_read_is_an_error() {
        assert!(parse("Nonsense = W", &HashMap::new()).is_err());
        assert!(parse("A = Notakey", &HashMap::new()).is_err());
    }

    /// The file every install before 2.1.1 has.
    const BEFORE: &str = "# mine\nSensitivity = 0.135\nMoveUp = W\nRS = Mouse3\nRB = Q\nDpadRight = Right\n";

    fn controls(lines: &[(&str, &str)]) -> HashMap<String, String> {
        lines.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
    }

    fn bound(text: &str) -> Bindings {
        parse(text, &HashMap::new()).unwrap()
    }

    #[test]
    fn a_fresh_file_and_an_old_one_have_the_look_keys_e_and_c() {
        for text in [include_str!("bindings.default.ini"), BEFORE, ""] {
            let b = bound(text);
            assert_eq!(b.of("LookUp"), b"I");
            assert_eq!(b.of("LookDown"), b"K");
            assert_eq!(b.of("LookLeft"), b"J");
            assert_eq!(b.of("LookRight"), b"L");
            assert_eq!(b.of("DpadRight").first(), Some(&b'E'));
            assert_eq!(b.of("RS").first(), Some(&b'C'));
        }
        assert_eq!(bound(BEFORE).of("DpadRight"), [b'E', 0x27]);
        assert_eq!(bound(BEFORE).of("RS"), [b'C', 4]);
    }

    #[test]
    fn a_key_the_player_set_or_uses_elsewhere_wins() {
        let b = bound("LookUp = O\nRS = Mouse4\nDpadRight = Right, None\nRB = I\nLB = J");
        assert_eq!(b.of("LookUp"), b"O");
        assert_eq!(b.of("LookLeft"), b"");
        assert_eq!(b.of("RS"), [5]);
        assert_eq!(b.of("DpadRight"), [0x27]);
        // Also over the keys written out before the file is marked as holding all its keys.
        let own = include_str!("bindings.default.ini").replace(VERSION, "").replace("RB = Q", "RB = E");
        assert_eq!(bound(&own).of("DpadRight"), [0x27]);
        assert_eq!(bound("LookUp =").of("LookUp"), b"");
    }

    #[test]
    fn controls_ini_keys_are_carried_where_the_file_has_no_choice() {
        let c = controls(&[("jump", "G"), ("cover", "H"), ("aim_key", "CapsLock"), ("interact", "T")]);
        let b = parse("X = Space\nRB = Z\nLT = Mouse2\nDpadRight = Right", &c).unwrap();
        assert_eq!(b.of("X"), b"G");
        assert_eq!(b.of("RB"), b"Z", "the file's own key stands");
        assert_eq!(b.of("LT"), [0x14, 2]);
        assert_eq!(b.of("DpadRight"), [b'T', 0x27]);
        let marked = parse("X = Space # set in F1", &c).unwrap();
        assert_eq!(marked.of("X"), [0x20]);
    }

    #[test]
    fn the_prompts_name_the_keys_this_file_reads() {
        use vg_core::pad::PadControl as C;
        let keys = bound_keys_of(&bound(BEFORE));
        let first = |c: C| keys.iter().find(|(k, _)| *k == c).and_then(|(_, v)| v.first().copied());
        assert_eq!(first(C::RightStickUp), Some(b'I'));
        assert_eq!(first(C::RightStickDown), Some(b'K'));
        assert_eq!(first(C::RightStickLeft), Some(b'J'));
        assert_eq!(first(C::RightStickRight), Some(b'L'));
        assert_eq!(first(C::Right), Some(b'E'));
        assert_eq!(first(C::RightStick), Some(b'C'));
        assert_eq!(first(C::RightShoulder), Some(b'Q'));
        let own = bound_keys_of(&bound("RB = G"));
        assert!(own.contains(&(C::RightShoulder, vec![b'G'])));
    }

    /// A player's report on 2.1.0: `J` worked, the prompt still showed the
    /// right stick pushed left (icon 23).
    #[test]
    fn the_right_stick_icons_are_labelled_with_the_look_keys() {
        use vg_game::prompts::icon_labels;
        // Their file, with the look lines they added, and one without them.
        let added = format!("{BEFORE}LookUp = I\nLookDown = K\nLookLeft = J\nLookRight = L");
        for text in [added.as_str(), BEFORE, include_str!("bindings.default.ini")] {
            let keys = bound_keys_of(&bound(text));
            let all = Some(vec!["I", "J", "K", "L"]);
            for (icon, labels) in [
                (21, Some(vec!["I"])),
                (22, Some(vec!["K"])),
                (23, Some(vec!["J"])),
                (24, Some(vec!["L"])),
                (25, Some(vec!["C"])),
                (26, all.clone()),
                (27, Some(vec!["I", "K"])),
                (28, Some(vec!["J", "L"])),
                (29, all.clone()),
                (59, all.clone()),
            ] {
                assert_eq!(icon_labels(&keys, icon), labels, "icon {icon}");
            }
        }
    }

    #[test]
    fn the_first_start_writes_every_key_into_the_file_and_then_only_the_file_counts() {
        let path = std::env::temp_dir().join(format!("vigilante-migrate-{}.ini", std::process::id()));
        let backup = PathBuf::from(format!("{}.before-2.1.1", path.display()));
        let _ = std::fs::remove_file(&backup);
        let old = "# mine\r\nX = Space\r\nRS = Mouse3\r\nRB = Q\r\nLB = J\r\nDpadRight = Right\r\nLookLeft = J\r\nLookUp = I\r\n";
        // `LB = J` is the player's own, so the written-out `LookLeft = J` gives way.
        std::fs::write(&path, old).unwrap();
        let theirs = controls(&[("jump", "G"), ("crouch", "CapsLock")]);
        assert_eq!(migrate_file(&path, &theirs), Ok(true));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), old);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# vigilante-bindings: 2\r\n# mine\r\n"), "{text}");
        for line in ["X = G", "RS = C, Mouse3", "DpadRight = E, Right", "LS = 0x14", "LookDown = K", "# LookLeft: no key"] {
            assert!(text.contains(&format!("\r\n{line}\r\n")), "{line} in {text}");
        }
        // Only the file now: `controls.ini` changes nothing, and it is not written again.
        let now = parse(&text, &controls(&[("jump", "H"), ("cover", "T")])).unwrap();
        assert_eq!(now.of("X"), b"G");
        assert_eq!(now.of("RB"), b"Q");
        assert_eq!(now.of("LookLeft"), b"");
        assert_eq!(now.of("LS"), [0x14]);
        assert_eq!(migrate_file(&path, &theirs), Ok(false));
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&backup);
    }

    #[test]
    fn the_f1_menu_writes_the_file_and_keeps_the_rest_of_it() {
        let path = std::env::temp_dir().join(format!("vigilante-bind-{}.ini", std::process::id()));
        std::fs::write(&path, "# mine\r\nSensitivity = 0.2\r\nRB = Q # cover\r\nLT = Mouse2\r\nA = Shift, Enter\r\n").unwrap();
        let none = HashMap::new();
        write_bind(&path, &none, "RB", Some(b'G')).unwrap();
        write_bind(&path, &none, "LT", Some(0x14)).unwrap();
        write_bind(&path, &none, "A", Some(0xA0)).unwrap();
        write_bind(&path, &none, "LookUp", Some(b'O')).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# mine\r\nSensitivity = 0.2\r\nRB = G  # set in F1; cover\r\n"), "{text}");
        assert!(text.contains("\r\nLookUp = O  # set in F1\r\n"), "{text}");
        let b = bound(&text);
        assert_eq!(b.of("RB"), b"G");
        assert_eq!(b.of("LT"), [2, 0x14], "the mouse button stays");
        assert_eq!(b.of("A"), [0xA0, 0x0D], "the second key stays");
        assert_eq!(b.of("LookUp"), b"O");
        write_bind(&path, &none, "RB", None).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        // Back to the default, and `controls.ini` does not take it over again.
        assert_eq!(parse(&text, &controls(&[("cover", "H")])).unwrap().of("RB"), b"Q");
        assert_eq!(text.matches("set in F1").count(), 4, "{text}");
        let _ = std::fs::remove_file(&path);
    }
}
