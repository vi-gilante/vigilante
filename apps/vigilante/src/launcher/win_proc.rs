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

fn mouse_move(hwnd: HWND, l: LPARAM) {
    let (x, y) = xy(l);
    let held = with_ui(|ui| {
        if ui.search.dragging {
            ui.search.drag(x);
            return true;
        }
        if ui.command.dragging {
            ui.command.drag(x);
            return true;
        }
        wscroll::drag(ui, y)
    });
    if held == Some(true) {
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
    let l = if (0x200..=0x209).contains(&msg) { super::aa::mirror_mouse(hwnd, l) } else { l };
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
                p.x = super::aa::mirror_x(hwnd, p.x);
                let over = with_ui(|ui| p.y < (TOP as f32 * ui.scale) as i32 && !ui.hits.iter().any(|(r, _)| inside(r, p.x, p.y))).unwrap_or(false);
                if over { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT }
            }
            WM_SETCURSOR => {
                if loword(l as usize) == HTCLIENT {
                    let cursor = with_ui(|ui| match ui.hover {
                        _ if ui.search.dragging || ui.command.dragging => IDC_IBEAM,
                        Some(Action::EnvFilter | Action::CommandBox) => IDC_IBEAM,
                        Some(Action::Row(..)) | None => IDC_ARROW,
                        Some(_) => IDC_HAND,
                    });
                    SetCursor(LoadCursorW(null_mut(), cursor.unwrap_or(IDC_ARROW)));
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
                        Page::Sessions => ui.sess_scroll += by,
                        Page::Setup => ui.sscroll += by,
                        Page::Play if ui.show_log => ui.log.wheel(delta),
                        Page::Play | Page::Saves | Page::Mods => {}
                    }
                });
                invalidate(hwnd);
                0
            }
            WM_CHAR => {
                let c = w as u32;
                let used = with_ui(|ui| {
                    // The server's command box on the PLAY page: Enter sends, Escape leaves.
                    if ui.cfocus && ui.page == Page::Play {
                        if c == 27 {
                            ui.cfocus = false;
                            ui.command.leave();
                            return true;
                        }
                        if c == 13 {
                            wsaves::send_command(ui);
                            return true;
                        }
                        if c == 9 {
                            if let Some(done) = vg_online::commands::complete(ui.command.field.text()) {
                                ui.command.field.set(&done);
                            }
                            return true;
                        }
                        return !matches!(ui.command.character(c, hwnd, 200, |c| !c.is_control()), Typed::No);
                    }
                    if !(ui.efocus && ui.page == Page::Advanced) {
                        return false;
                    }
                    // Escape and Enter leave the box.
                    if c == 27 || c == 13 {
                        ui.efocus = false;
                        ui.search.leave();
                        return true;
                    }
                    match ui.search.character(c, hwnd, usize::MAX, |c| !c.is_control()) {
                        Typed::Changed => ui.escroll = 0,
                        Typed::Used => {}
                        Typed::No => return false,
                    }
                    true
                });
                if used == Some(true) {
                    invalidate(hwnd);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = xy(l);
                let hit = with_ui(|ui| top_hit(ui, x, y).0).flatten();
                with_ui(|ui| {
                    if hit != Some(Action::EnvFilter) {
                        ui.efocus = false;
                        ui.search.leave();
                    }
                    if hit != Some(Action::CommandBox) {
                        ui.cfocus = false;
                        ui.command.leave();
                    }
                });
                if let Some(a) = hit {
                    if a == Action::CommandBox {
                        let drags = with_ui(|ui| {
                            ui.cfocus = true;
                            ui.command.press(x);
                            ui.command.dragging
                        });
                        if drags == Some(true) {
                            SetCapture(hwnd);
                        }
                    } else if a == Action::EnvFilter {
                        let drags = with_ui(|ui| {
                            ui.efocus = true;
                            ui.search.press(x);
                            ui.search.dragging
                        });
                        if drags == Some(true) {
                            SetCapture(hwnd);
                        }
                    } else if a == Action::ScrollBar {
                        wscroll::press(hwnd, y);
                    } else {
                        click(hwnd, a);
                    }
                }
                invalidate(hwnd);
                0
            }
            WM_LBUTTONUP => {
                let held = with_ui(|ui| std::mem::take(&mut ui.search.dragging) | std::mem::take(&mut ui.command.dragging) | ui.bar_grab.take().is_some());
                if held == Some(true) {
                    ReleaseCapture();
                }
                0
            }
            WM_CAPTURECHANGED => {
                with_ui(|ui| {
                    ui.bar_grab = None;
                    ui.search.dragging = false;
                    ui.command.dragging = false;
                });
                0
            }
            WM_KEYDOWN => {
                // While the search box has the typing, its editing keys come before the list's.
                let used = with_ui(|ui| (ui.page == Page::Advanced && ui.efocus && ui.search.key(w as u16))
                        || (ui.page == Page::Play && ui.cfocus && ui.command.key(w as u16))
                        || wscroll::key(ui, w as u16));
                if used == Some(true) {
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
            WM_SESSIONS => {
                with_ui(wsessions::arrived);
                invalidate(hwnd);
                0
            }
            WM_MIGRATE => {
                with_ui(|ui| ui.mig.arrived());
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
