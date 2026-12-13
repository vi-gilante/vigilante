//! The frame of every modal box, as the launcher's own window has it: the title
//! band with the pink-to-blue line along the top, the one-pixel edge, square
//! corners, a close button; the band drags the box. Drop-down lists are not
//! boxes and have none.

use super::*;

/// The title band's height, in window units.
pub(super) const BAR: i32 = 40;
/// The close button's width.
const CLOSE_W: i32 = 46;

/// Draws the face of a box `width` units wide filling `rc` (pixels). The content is the
/// caller's, below [`BAR`]; call this first.
pub(super) fn draw(g: &mut G, rc: RECT, width: i32, title: &str, closable: bool) {
    g.fill(rc, theme::BACKGROUND);
    g.fill(RECT { bottom: g.s(BAR), ..rc }, theme::TITLE_BAND);
    g.grad(RECT { bottom: g.s(3), ..rc }, theme::ACCENT_FROM, theme::ACCENT_TO, false);
    let room = width - 18 - if closable { CLOSE_W + 6 } else { 18 };
    g.line(g.r(18, 3, room, BAR - 3), g.f.tab, title, theme::MARK, DT_END_ELLIPSIS);
    if closable {
        let r = g.r(width - CLOSE_W, 3, CLOSE_W, BAR - 3);
        if g.hovered(Action::FrameClose) {
            g.fill(r, theme::CLOSE_HOT);
        }
        g.line(r, g.f.tab, "\u{d7}", theme::MARK, DT_CENTER);
        g.hit(r, Action::FrameClose);
    }
    g.window_edge(RECT { left: 0, top: 0, right: rc.right - 1, bottom: rc.bottom - 1 });
}

/// Where a window `w` x `h` may be while it is dragged: the band below the top of the
/// work area and above its bottom, and at least `least` of it left in sight sideways.
fn reachable(mut r: RECT, work: RECT, band: i32, least: i32) -> RECT {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    r.top = r.top.min(work.bottom - band).max(work.top);
    r.left = r.left.min(work.right - least).max(work.left + least - w);
    RECT { right: r.left + w, bottom: r.top + h, ..r }
}

/// Centred on `over`, wholly inside `work` as far as it fits.
fn centred(over: RECT, work: RECT, w: i32, h: i32) -> (i32, i32) {
    let x = over.left + (over.right - over.left - w) / 2;
    let y = over.top + (over.bottom - over.top - h) / 2;
    (x.min(work.right - w).max(work.left), y.min(work.bottom - h).max(work.top))
}

fn work_area(monitor: HMONITOR) -> Option<RECT> {
    // SAFETY: a sized struct that lives through the call.
    unsafe {
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        (GetMonitorInfoW(monitor, &mut mi) != 0).then_some(mi.rcWork)
    }
}

/// Where a box of `w` x `h` pixels opens: over its owner, on the owner's screen.
pub(super) fn place(owner: HWND, w: i32, h: i32) -> (i32, i32) {
    // SAFETY: asks about a window that is ours or none.
    unsafe {
        let screen = RECT { left: 0, top: 0, right: GetSystemMetrics(SM_CXSCREEN), bottom: GetSystemMetrics(SM_CYSCREEN) };
        let mut over = screen;
        if owner.is_null() || GetWindowRect(owner, &mut over) == 0 {
            over = screen;
        }
        let work = work_area(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST)).unwrap_or(screen);
        centred(over, work, w, h)
    }
}

/// The frame's own messages: the band drags, the box stays reachable. `None` for the rest.
pub(super) fn message(hwnd: HWND, msg: u32, l: LPARAM) -> Option<LRESULT> {
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let s = |v: i32| (v as f32 * k).round() as i32;
    match msg {
        WM_NCHITTEST => {
            let mut p = POINT { x: (l & 0xFFFF) as i16 as i32, y: ((l >> 16) & 0xFFFF) as i16 as i32 };
            let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            // SAFETY: our window; structs that live through the calls.
            unsafe {
                ScreenToClient(hwnd, &mut p);
                GetClientRect(hwnd, &mut rc);
            }
            if crate::launcher::i18n::rtl() {
                p.x = rc.right - 1 - p.x;
            }
            // The close button's corner is not the band. A box without one has nothing there to press.
            let band = p.y >= 0 && p.y < s(BAR) && p.x >= 0 && p.x < rc.right - s(CLOSE_W);
            Some(if band { HTCAPTION as LRESULT } else { HTCLIENT as LRESULT })
        }
        WM_MOVING => {
            // SAFETY: WM_MOVING carries the rectangle the window is about to take.
            unsafe {
                let r = l as *mut RECT;
                let mut p = POINT { x: 0, y: 0 };
                GetCursorPos(&mut p);
                if let Some(work) = work_area(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST)) {
                    *r = reachable(*r, work, s(BAR), s(120));
                }
            }
            Some(1)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };

    fn at(left: i32, top: i32) -> (i32, i32, i32, i32) {
        let r = reachable(RECT { left, top, right: left + 480, bottom: top + 200 }, WORK, 40, 120);
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    }

    #[test]
    fn the_band_stays_where_it_can_be_taken() {
        assert_eq!(at(100, 100), (100, 100, 480, 200));
        assert_eq!(at(100, -90), (100, 0, 480, 200));
        assert_eq!(at(100, 2000), (100, 1000, 480, 200));
        assert_eq!(at(-900, 100), (-360, 100, 480, 200));
        assert_eq!(at(5000, 100), (1800, 100, 480, 200));
    }

    #[test]
    fn a_box_opens_on_its_owners_screen() {
        let second = RECT { left: -1920, top: 0, right: 0, bottom: 1040 };
        assert_eq!(centred(RECT { left: -1800, top: 100, right: -600, bottom: 900 }, second, 480, 200), (-1440, 400));
        assert_eq!(centred(RECT { left: 1700, top: 900, right: 2600, bottom: 1500 }, WORK, 480, 200), (1440, 840));
    }
}
