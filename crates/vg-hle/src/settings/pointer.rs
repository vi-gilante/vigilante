//! The mouse in the settings menu, and the keys it rebinds. While the menu (F1) is open the
//! mouse is let go (`gameinput::mouse`), its messages come here, and the new look's zones
//! (`look::zones`, the places the last picture has things) say what each click does:
//! tabs, rows, the arrows, switches, sliders (dragged), the list of values at the right and
//! the buttons at the foot. The wheel moves the row picked. A right click is back.
//!
//! The keys of the "Keys" tab are written to the file of the mouse and keyboard in use
//! (`bindings.ini`, or `controls.ini` with `VIGILANTE_KBM_EXPERIMENTAL=0`) and read again at once;
//! while a row waits for its key, the next key, mouse button or wheel notch is the binding.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::look::{self, Hit};
use super::menu::{self, BACK, CONFIRM, DOWN, NEXT_PAGE, RESET, RESET_ALL, UP};
use super::{State, extra, state};
use crate::modules::gameinput::{mnk, mouse};

/// Whether a row waits for its key.
pub fn listening() -> bool {
    state().as_ref().is_some_and(|s| s.menu.open && s.menu.look.listening.is_some())
}

/// The key `vk` pressed while a row waits for its key (Esc leaves). True if it was taken.
pub fn bind_key(vk: u8) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return false };
    let Some(b) = s.menu.look.listening else { return false };
    s.menu.look.listening = None;
    if vk != 0x1B {
        set_bind(s, b, vk);
    }
    menu::show(s);
    true
}

/// Row `b` bound to `vk` in the file in use. In `controls.ini` the other names the layer
/// reads first for it are taken out so that this one is read.
fn set_bind(s: &mut State, b: usize, vk: u8) {
    let (names, _, label) = look::binds()[b];
    let key = mouse::vk_name(vk);
    let (file, written) = if mnk::active() {
        ("bindings.ini", mnk::rebind(names[1], Some(vk)))
    } else {
        for alias in &names[1..] {
            let _ = extra::unset_controls_value(alias);
        }
        let written = extra::set_controls_value(names[0], &key).map_err(|e| e.to_string());
        mouse::reload_config();
        ("controls.ini", written)
    };
    if let Err(e) = written {
        println!("settings       menu: {file} not written ({e})");
        s.menu.note = Some(format!("{file} not written ({e})"));
        return;
    }
    println!("settings       menu: {} -> {key} ({file})", names[0]);
    // The key works at once; the pictures on screen were drawn when the game started.
    s.menu.note = Some(match look::also_used_by(b).first() {
        Some(other) => format!("{label}: {key}. Also used by: {other}"),
        None => format!("{label}: {key}. Restart to update the key pictures."),
    });
}

/// Row `b` back to its default in the file in use.
fn default_bind(b: usize) -> Result<(), String> {
    let names = look::binds()[b].0;
    if mnk::active() {
        return mnk::rebind(names[1], None);
    }
    for name in names {
        extra::unset_controls_value(name).map_err(|e| e.to_string())?;
    }
    mouse::reload_config();
    Ok(())
}

pub(super) fn reset_bind(s: &mut State, b: usize) {
    s.menu.note = default_bind(b).err().map(|e| format!("Key not reset ({e})"));
}

/// The button `ACTIONS[a]` pressed.
pub(super) fn run_action(s: &mut State, a: usize) {
    match look::ACTIONS[a].0 {
        "recenter" => {
            menu::close(s);
            mouse::recenter_view();
            println!("settings       menu: view re-centered");
        }
        "reset_mouse" => {
            for (key, value) in [("sensitivity", "1"), ("aim_sensitivity", "1"), ("invert_y", "0"), ("wheel_invert", "0")] {
                let _ = extra::set_controls_value(key, value);
            }
            mouse::reload_config();
            s.menu.note = Some("Mouse settings reset.".to_owned());
        }
        "reset_keys" => {
            let failed = (0..look::binds().len()).filter_map(|b| default_bind(b).err()).last();
            s.menu.note = Some(match failed {
                Some(e) => format!("Keys not reset ({e})"),
                None => "Keys reset to their defaults.".to_owned(),
            });
        }
        _ => {}
    }
}

/// Where a message's mouse position falls in the picture (its pixels), given the window's
/// client size.
fn picture_point(hwnd: HWND, lparam: isize, width: u32) -> Option<(f32, f32)> {
    let mut rect = windows_sys::Win32::Foundation::RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a plain query of the window the message came for.
    if unsafe { wm::GetClientRect(hwnd, &mut rect) } == 0 || rect.right <= 0 || width == 0 {
        return None;
    }
    let x = f32::from((lparam & 0xFFFF) as u16 as i16);
    let y = f32::from(((lparam >> 16) & 0xFFFF) as u16 as i16);
    let k = width as f32 / rect.right as f32;
    Some((x * k, y * k))
}

/// The hit under a point: the last zone that holds it.
fn hit_at(zones: &[look::Zone], (x, y): (f32, f32)) -> Option<Hit> {
    zones.iter().rev().find(|z| x >= z.x0 && x < z.x1 && y >= z.y0 && y < z.y1).map(|z| z.hit)
}

/// A slider's value at the pointer's `x`, set; true if it changed.
fn slide(s: &mut State, row: usize, (x0, x1): (f32, f32), x: f32) -> bool {
    let Some((item, count, now)) = look::slider_at(s, row) else { return false };
    let to = (((x - x0) / (x1 - x0)).clamp(0.0, 1.0) * (count - 1) as f32).round() as usize;
    if to == now {
        return false;
    }
    look::set_item(s, item, to);
    true
}

/// What the menu does with a mouse message. True if it was the menu's: the title gets none.
pub fn mouse_message(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return false };
    if !s.menu.open {
        return false;
    }
    let mine = matches!(
        message,
        wm::WM_MOUSEMOVE
            | wm::WM_LBUTTONDOWN
            | wm::WM_LBUTTONUP
            | wm::WM_RBUTTONDOWN
            | wm::WM_RBUTTONUP
            | wm::WM_MBUTTONDOWN
            | wm::WM_MBUTTONUP
            | wm::WM_XBUTTONDOWN
            | wm::WM_XBUTTONUP
            | wm::WM_MOUSEWHEEL
            | wm::WM_SETCURSOR
    );
    if !mine {
        return false;
    }
    if message == wm::WM_SETCURSOR {
        // SAFETY: the system's arrow, set while the pointer is over the title's window.
        unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW)) };
        return true;
    }
    if menu::classic(s) {
        return true;
    }
    s.menu.look.pad = false;
    // A key waits: the button or the wheel is the binding.
    if let Some(b) = s.menu.look.listening {
        let vk = match message {
            wm::WM_LBUTTONDOWN => Some(0x01),
            wm::WM_RBUTTONDOWN => Some(0x02),
            wm::WM_MBUTTONDOWN => Some(0x04),
            wm::WM_XBUTTONDOWN => Some(if (wparam >> 16) as u16 == 1 { 0x05 } else { 0x06 }),
            // As it will be read: the other way round with the wheel inverted.
            wm::WM_MOUSEWHEEL => Some(if (((wparam >> 16) as u16 as i16) > 0) != mouse::wheel_inverted() { mouse::WHEEL_UP } else { mouse::WHEEL_DOWN }),
            _ => None,
        };
        if let Some(vk) = vk {
            s.menu.look.listening = None;
            set_bind(s, b, vk);
            menu::show(s);
        }
        return true;
    }
    let (width, _, zones) = look::zones();
    let wheel = (message == wm::WM_MOUSEWHEEL).then(|| ((wparam >> 16) as u16 as i16) > 0);
    if let Some(up) = wheel {
        look::act_on(s, if up { UP } else { DOWN });
        menu::show(s);
        return true;
    }
    let Some(at) = picture_point(hwnd, lparam, width) else { return true };
    let hit = hit_at(&zones, at);
    match message {
        wm::WM_MOUSEMOVE => {
            let mut changed = false;
            if let Some((row, x0, x1)) = s.menu.look.drag {
                if wparam & 1 == 0 {
                    s.menu.look.drag = None;
                } else {
                    changed = slide(s, row, (x0, x1), at.0);
                }
            } else if let Some(Hit::Row(i) | Hit::Step(i, _) | Hit::Toggle(i) | Hit::Slide(i, _, _)) = hit
                && s.menu.look.choosing.is_none()
                && !s.menu.look.ask_reset
            {
                let tab = s.menu.look.tab;
                if s.menu.look.row.get(tab).is_some_and(|&r| r != i) {
                    s.menu.look.row[tab] = i;
                    changed = true;
                }
            }
            if changed {
                menu::show(s);
            }
        }
        wm::WM_LBUTTONDOWN => {
            click(s, hit, at.0);
            if s.menu.open {
                menu::show(s);
            }
        }
        wm::WM_LBUTTONUP => s.menu.look.drag = None,
        wm::WM_RBUTTONDOWN => {
            look::act_on(s, BACK);
            if s.menu.open {
                menu::show(s);
            }
        }
        _ => {}
    }
    true
}

/// A left click on `hit`, the pointer at `x`.
fn click(s: &mut State, hit: Option<Hit>, x: f32) {
    let Some(hit) = hit else {
        // Outside everything: a list of values or the question closes.
        s.menu.look.choosing = None;
        return;
    };
    // While a list is open or the question asked, only those answer.
    if s.menu.look.ask_reset {
        match hit {
            Hit::Foot('A') => look::act_on(s, CONFIRM),
            Hit::Foot('B') => look::act_on(s, BACK),
            _ => {}
        }
        return;
    }
    let pick = |s: &mut State, i: usize| {
        let tab = s.menu.look.tab;
        if let Some(r) = s.menu.look.row.get_mut(tab) {
            *r = i;
        }
    };
    match hit {
        Hit::Tab(i) => {
            s.menu.look.choosing = None;
            s.menu.look.tab = i;
        }
        Hit::Row(i) => {
            s.menu.look.choosing = None;
            pick(s, i);
            look::act_on(s, CONFIRM);
        }
        Hit::Toggle(i) => {
            s.menu.look.choosing = None;
            pick(s, i);
            look::act_on(s, menu::RIGHT);
        }
        Hit::Step(i, dir) => {
            s.menu.look.choosing = None;
            pick(s, i);
            look::act_on(s, if dir < 0 { menu::LEFT } else { menu::RIGHT });
        }
        Hit::Slide(i, x0, x1) => {
            s.menu.look.choosing = None;
            pick(s, i);
            s.menu.look.drag = Some((i, x0, x1));
            slide(s, i, (x0, x1), x);
        }
        Hit::Option(n) => look::choose(s, n),
        Hit::Foot(key) => {
            let act = match key {
                'A' => CONFIRM,
                'B' => BACK,
                'X' => RESET,
                'Y' => RESET_ALL,
                _ => NEXT_PAGE,
            };
            look::act_on(s, act);
        }
    }
}
