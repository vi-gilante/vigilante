//! The window procedure: painting, the mouse, the wheel.

use super::*;

fn invalidate(hwnd: HWND) {
    // SAFETY: our own window.
    unsafe { InvalidateRect(hwnd, null(), 0) };
}

/// The action under a point (the last of the hits that holds it, the
/// topmost, a settings row only if nothing else is there) and the settings
/// row under it, if any.
pub(super) fn top_hit(ui: &Ui, x: i32, y: i32) -> (Option<Action>, Option<(usize, usize)>) {
    let mut act = None;
    let mut row = None;
    for (r, a) in ui.hits.iter().rev() {
        if !inside(r, x, y) {
            continue;
        }
        if let Action::Row(g, i) = a {
            row.get_or_insert((*g, *i));
            if act.is_none() {
                act = Some(*a);
            }
        } else if act.is_none() || matches!(act, Some(Action::Row(..))) {
            act = Some(*a);
        }
    }
    (act, row)
}

fn xy(l: LPARAM) -> (i32, i32) {
    ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32)
}

/// The shortest the log's thumb is drawn, in window units.
pub(super) const THUMB_LEAST: i32 = 36;

fn thumb_least(ui: &Ui) -> i32 {
    (THUMB_LEAST as f32 * ui.scale).round() as i32
}

/// A press on the log's scrollbar: take hold of the thumb, or move a page towards the press.
fn press_bar(hwnd: HWND, y: i32) {
    let held = with_ui(|ui| {
        let track = ui.log_track;
        let (at, len) = ui.log.thumb(track.bottom - track.top, thumb_least(ui))?;
        let top = track.top + at;
        if y < top {
            ui.log.page(true);
        } else if y >= top + len {
            ui.log.page(false);
        } else {
            ui.log_grab = Some(y - top);
        }
        ui.log_grab
    });
    if held.flatten().is_some() {
        // SAFETY: our own window.
        unsafe { SetCapture(hwnd) };
    }
}

/// The PLAY page's keys while the log shows. True when the key was one of them.
fn log_key(ui: &mut Ui, key: u16) -> bool {
    if !(ui.page == Page::Play && ui.show_log) {
        return false;
    }
    match key {
        VK_UP => ui.log.scroll_by(-1),
        VK_DOWN => ui.log.scroll_by(1),
        VK_PRIOR => ui.log.page(true),
        VK_NEXT => ui.log.page(false),
        VK_HOME => ui.log.home(),
        VK_END => ui.log.end(),
        _ => return false,
    }
    true
}

fn mouse_move(hwnd: HWND, l: LPARAM) {
    let (x, y) = xy(l);
    let dragged = with_ui(|ui| {
        let grab = ui.log_grab?;
        let track = ui.log_track;
        let least = thumb_least(ui);
        ui.log.drag_to(y - grab - track.top, track.bottom - track.top, least);
        Some(())
    });
    if dragged.flatten().is_some() {
        invalidate(hwnd);
        return;
    }
    let changed = with_ui(|ui| {
        if !ui.tracking {
            ui.tracking = true;
            let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            // SAFETY: a filled struct that lives through the call.
            unsafe { TrackMouseEvent(&mut t) };
        }
        let (hover, row) = top_hit(ui, x, y);
        let mut changed = hover != ui.hover;
        ui.hover = hover;
        if let Some(r) = row.filter(|r| ui.focus != Some(*r)) {
            ui.focus = Some(r);
            changed = true;
        }
        changed
    });
    if changed == Some(true) {
        invalidate(hwnd);
    }
}

pub(super) unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let dc = BeginPaint(hwnd, &mut ps);
                let _ = with_ui(|ui| paint(ui, dc));
                EndPaint(hwnd, &ps);
                0
            }
            WM_NCHITTEST => {
                // The top bar drags the window, except where something is.
                let (x, y) = xy(l);
                let mut p = POINT { x, y };
                ScreenToClient(hwnd, &mut p);
                let over = with_ui(|ui| p.y < (TOP as f32 * ui.scale) as i32 && !ui.hits.iter().any(|(r, _)| inside(r, p.x, p.y))).unwrap_or(false);
                if over { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT }
            }
            WM_SETCURSOR => {
                if loword(l as usize) == HTCLIENT {
                    let hand = with_ui(|ui| ui.hover.is_some_and(|a| !matches!(a, Action::Row(..)))).unwrap_or(false);
                    SetCursor(LoadCursorW(null_mut(), if hand { IDC_HAND } else { IDC_ARROW }));
                    return 1;
                }
                DefWindowProcW(hwnd, msg, w, l)
            }
            WM_MOUSEMOVE => {
                mouse_move(hwnd, l);
                0
            }
            WM_MOUSELEAVE => {
                with_ui(|ui| {
                    ui.tracking = false;
                    ui.hover = None;
                });
                invalidate(hwnd);
                0
            }
            WM_MOUSEWHEEL => {
                let delta = (w >> 16) as u16 as i16 as i32;
                with_ui(|ui| {
                    let by = -delta * 60 / 120;
                    match ui.page {
                        Page::Settings => {
                            let g = ui.group.min(ui.scroll.len() - 1);
                            ui.scroll[g] += by;
                        }
                        Page::Profiles => ui.pscroll += by,
                        Page::Advanced => ui.escroll += by,
                        Page::Setup => ui.sscroll += by,
                        Page::Play if ui.show_log => ui.log.wheel(delta),
                        Page::Play | Page::Saves => {}
                    }
                });
                invalidate(hwnd);
                0
            }
            WM_CHAR => {
                let c = w as u32;
                let used = with_ui(|ui| {
                    if !(ui.efocus && ui.page == Page::Advanced) {
                        return false;
                    }
                    let owner = hwnd.cast::<std::ffi::c_void>();
                    match c {
                        // Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V reach the window as these control characters.
                        1 => {
                            ui.esel = !ui.efilter.is_empty();
                            return true;
                        }
                        3 => {
                            clip::set_text(owner, &ui.efilter);
                            return false;
                        }
                        24 => {
                            clip::set_text(owner, &ui.efilter);
                            ui.efilter.clear();
                            ui.esel = false;
                        }
                        22 => {
                            if let Some(text) = clip::get_text(owner) {
                                if ui.esel {
                                    ui.efilter.clear();
                                }
                                let line = text.lines().next().unwrap_or("");
                                ui.efilter.extend(line.chars().filter(|c| !c.is_control()));
                            }
                            ui.esel = false;
                        }
                        8 => {
                            if ui.esel {
                                ui.efilter.clear();
                            } else {
                                ui.efilter.pop();
                            }
                            ui.esel = false;
                        }
                        27 | 13 => {
                            ui.efocus = false;
                            ui.esel = false;
                        }
                        _ if c >= 32 && c != 127 => {
                            if let Some(ch) = char::from_u32(c) {
                                if ui.esel {
                                    ui.efilter.clear();
                                }
                                ui.esel = false;
                                ui.efilter.push(ch);
                            }
                        }
                        _ => return false,
                    }
                    ui.escroll = 0;
                    true
                });
                if used == Some(true) {
                    invalidate(hwnd);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(l);
                with_ui(|ui| {
                    ui.efocus = false;
                    ui.esel = false;
                });
                if let Some(Some(a)) = with_ui(|ui| top_hit(ui, x, y).0) {
                    if a == Action::LogBar {
                        press_bar(hwnd, y);
                    } else {
                        click(hwnd, a);
                    }
                }
                invalidate(hwnd);
                0
            }
            WM_LBUTTONUP => {
                if with_ui(|ui| ui.log_grab.take()).flatten().is_some() {
                    ReleaseCapture();
                }
                0
            }
            WM_CAPTURECHANGED => {
                with_ui(|ui| ui.log_grab = None);
                0
            }
            WM_KEYDOWN => {
                if with_ui(|ui| log_key(ui, w as u16)) == Some(true) {
                    invalidate(hwnd);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, w, l)
            }
            WM_TIMER => {
                if wsaves::tick() {
                    invalidate(hwnd);
                }
                0
            }
            WM_HEAP => {
                arrived();
                invalidate(hwnd);
                0
            }
            WM_SETUP => {
                wsetup::arrived(hwnd);
                invalidate(hwnd);
                0
            }
            WM_CLOSE => {
                DestroyWindow(hwnd);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}
