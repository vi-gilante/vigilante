//! Smooth (anti-aliased) rounded rectangles through GDI+, for the launcher's panels, buttons,
//! bars and pop-ups. GDI's own RoundRect and clip regions have stair-stepped edges. `None` from
//! [`round_rect`] means GDI+ is not there; the caller then draws the plain way.

use std::sync::OnceLock;

use windows_sys::Win32::Graphics::GdiPlus::*;

use super::*;

fn started() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        let input = GdiplusStartupInput { GdiplusVersion: 1, DebugEventCallback: 0, SuppressBackgroundThread: 0, SuppressExternalCodecs: 0 };
        let mut token = 0usize;
        // SAFETY: a start-up struct that lives through the call; the token is kept for the process.
        unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == 0 }
    })
}

fn argb(c: Rgb) -> u32 {
    0xFF00_0000 | u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2)
}

/// What fills the shape.
#[derive(Clone, Copy)]
pub(super) enum Fill {
    None,
    Solid(Rgb),
    /// Left to right.
    Across(Rgb, Rgb),
}

/// A rounded rectangle covering the pixels of `r` (right and bottom included), corners of
/// `rad_px` pixels, filled and with a one-pixel border, edges smoothed. False if GDI+ is absent.
pub(super) fn round_rect(dc: HDC, r: RECT, rad_px: i32, fill: Fill, border: Option<Rgb>) -> bool {
    if !started() {
        return false;
    }
    // SAFETY: GDI+ objects made, used and freed here; the DC is the caller's live memory DC.
    unsafe {
        let mut g = std::ptr::null_mut();
        if GdipCreateFromHDC(dc, &mut g) != 0 || g.is_null() {
            return false;
        }
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
        let (x, y) = (r.left as f32 + 0.5, r.top as f32 + 0.5);
        let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let d = (rad_px as f32 * 2.0).min(w).min(h).max(1.0);
        let mut path = std::ptr::null_mut();
        GdipCreatePath(0, &mut path);
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
        match fill {
            Fill::None => {}
            Fill::Solid(c) => {
                let mut b = std::ptr::null_mut();
                GdipCreateSolidFill(argb(c), &mut b);
                GdipFillPath(g, b.cast(), path);
                GdipDeleteBrush(b.cast());
            }
            Fill::Across(a, z) => {
                let (p1, p2) = (Point { X: r.left, Y: r.top }, Point { X: r.right + 1, Y: r.top });
                let mut b = std::ptr::null_mut();
                GdipCreateLineBrushI(&p1, &p2, argb(a), argb(z), WrapModeTileFlipXY, &mut b);
                GdipFillPath(g, b.cast(), path);
                GdipDeleteBrush(b.cast());
            }
        }
        if let Some(c) = border {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(argb(c), 1.0, UnitPixel, &mut pen);
            GdipDrawPath(g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
        GdipDeleteGraphics(g);
    }
    true
}
