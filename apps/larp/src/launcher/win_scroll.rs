//! The one scrollbar: how it looks, and for the main window what the mouse and
//! the keys do to it (the log on PLAY, the lists of SETTINGS and ADVANCED).
//! The drop-down list and the file picker draw the same bar and use the same
//! arithmetic (`scroll.rs`) in their own windows.

use super::*;

/// The width of the track that takes the mouse; it is drawn `INSET` narrower on each side.
pub(super) const WIDTH: i32 = 14;
const INSET: i32 = 3;
/// The shortest the thumb is drawn, in window units.
const THUMB_LEAST: i32 = 36;

/// The main window's scrollbar as last drawn.
#[derive(Clone, Copy)]
pub(super) struct Bar {
    /// In pixels.
    pub(super) track: RECT,
    pub(super) view: View,
}

pub(super) fn thumb_least(scale: f32) -> i32 {
    (THUMB_LEAST as f32 * scale).round() as i32
}

/// Draws track and thumb in `track` (pixels), the track in `groove`, which is the shade the
/// surface under it is not. Nothing, and no hit, when everything fits.
pub(super) fn draw(g: &mut G, track: RECT, view: View, held: bool, groove: (u8, u8, u8)) {
    let Some((at, len)) = view.thumb(track.bottom - track.top, thumb_least(g.k)) else { return };
    let (left, right) = (track.left + g.s(INSET), track.right - g.s(INSET));
    g.round(RECT { left, right, ..track }, 4, Some(groove), None);
    let hot = held || g.hovered(Action::ScrollBar);
    let thumb = RECT { left, right, top: track.top + at, bottom: track.top + at + len };
    g.round(thumb, 4, Some(if hot { theme::MARK } else { theme::ACCENT_FROM }), None);
    g.hit(track, Action::ScrollBar);
}

/// The main window's bar: drawn, and remembered for the mouse and the keys.
pub(super) fn main_bar(g: &mut G, ui: &mut Ui, track: RECT, view: View) {
    ui.bar = Some(Bar { track, view });
    // The log sits in a panel; the lists sit on the window itself.
    let groove = if ui.page == Page::Play { theme::BACKGROUND } else { theme::TITLE_BAND };
    draw(g, track, view, ui.bar_grab.is_some(), groove);
}

/// The offset of the page shown, where the page keeps one in window units.
fn offset(ui: &mut Ui) -> Option<&mut i32> {
    match ui.page {
        Page::Settings => {
            let g = ui.group.min(ui.scroll.len() - 1);
            Some(&mut ui.scroll[g])
        }
        Page::Advanced => Some(&mut ui.escroll),
        _ => None,
    }
}

/// What the page shown scrolls, as it is now.
fn current(ui: &mut Ui) -> Option<View> {
    if ui.page == Page::Play {
        // The log's own count: lines arrive between two paints.
        return ui.show_log.then(|| ui.log.view());
    }
    let view = ui.bar?.view;
    let first = i64::from(*offset(ui)?);
    Some(View { first, ..view })
}

fn go(ui: &mut Ui, first: i64) {
    if ui.page == Page::Play {
        ui.log.set_first(first as usize);
    } else if let Some(o) = offset(ui) {
        *o = first as i32;
    }
}

/// A press at `y` (pixels): take hold of the thumb, or move a page towards the press.
pub(super) fn press(hwnd: HWND, y: i32) {
    let held = with_ui(|ui| {
        let track = ui.bar?.track;
        match current(ui)?.press(y - track.top, track.bottom - track.top, thumb_least(ui.scale))? {
            Press::Page(first) => go(ui, first),
            Press::Grab(by) => ui.bar_grab = Some(by),
        }
        ui.bar_grab
    });
    if held.flatten().is_some() {
        // SAFETY: our own window.
        unsafe { SetCapture(hwnd) };
    }
}

/// The mouse moved to `y` while the thumb is held. False when it is not.
pub(super) fn drag(ui: &mut Ui, y: i32) -> bool {
    let Some(grab) = ui.bar_grab else { return false };
    if let Some(track) = ui.bar.map(|b| b.track)
        && let Some(view) = current(ui)
        && let Some(first) = view.at(y - grab - track.top, track.bottom - track.top, thumb_least(ui.scale))
    {
        go(ui, first);
    }
    true
}

/// Up, Down, Page Up, Page Down, Home and End. True when the key scrolled (or would have).
pub(super) fn key(ui: &mut Ui, key: u16) -> bool {
    // Home and End belong to the search box while it is being typed in.
    if ui.page == Page::Advanced && ui.efocus && matches!(key, VK_HOME | VK_END) {
        return false;
    }
    let Some(view) = current(ui) else { return false };
    let to = match key {
        VK_UP => view.step(-1),
        VK_DOWN => view.step(1),
        VK_PRIOR => view.page(true),
        VK_NEXT => view.page(false),
        VK_HOME => 0,
        VK_END => view.max(),
        _ => return false,
    };
    go(ui, to);
    true
}
