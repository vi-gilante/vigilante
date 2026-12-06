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

/// Draws a window of its own shape: `draw` paints the window's whole face into a memory DC of
/// `w` x `h`; the corners (`rad_px`) are then cut with smooth edges and the result is shown
/// through a per-pixel-alpha layered window, so the corners blend into what is behind it. The
/// window must have `WS_EX_LAYERED`. Call it again for every change; a layered window is not sent
/// WM_PAINT.
pub(super) fn present(win: HWND, w: i32, h: i32, rad_px: i32, draw: impl FnOnce(HDC)) {
    use windows_sys::Win32::Foundation::SIZE;
    if w <= 0 || h <= 0 {
        return;
    }
    // SAFETY: GDI objects made and freed here; the bit pointers are valid for w * h pixels while
    // their bitmaps are alive.
    unsafe {
        let screen = GetDC(null_mut());
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: 0, ..std::mem::zeroed() },
            bmiColors: [std::mem::zeroed()],
        };
        let make = |bits: &mut *mut std::ffi::c_void| CreateDIBSection(screen, &info, 0, bits, null_mut(), 0);
        let (mut face_bits, mut mask_bits) = (null_mut(), null_mut());
        let (face, mask) = (make(&mut face_bits), make(&mut mask_bits));
        if face.is_null() || mask.is_null() || face_bits.is_null() || mask_bits.is_null() {
            DeleteObject(face);
            DeleteObject(mask);
            ReleaseDC(null_mut(), screen);
            return;
        }
        let (face_dc, mask_dc) = (CreateCompatibleDC(screen), CreateCompatibleDC(screen));
        let (old_face, old_mask) = (SelectObject(face_dc, face), SelectObject(mask_dc, mask));
        draw(face_dc);
        // The shape: white, smooth-edged, on black; its blue is the coverage.
        std::ptr::write_bytes(mask_bits.cast::<u8>(), 0, (w * h * 4) as usize);
        if !round_rect(mask_dc, RECT { left: 0, top: 0, right: w - 1, bottom: h - 1 }, rad_px, Fill::Solid((255, 255, 255)), None) {
            std::ptr::write_bytes(mask_bits.cast::<u8>(), 0xFF, (w * h * 4) as usize);
        }
        GdiFlush();
        let n = (w * h) as usize;
        let (px, cover) = (std::slice::from_raw_parts_mut(face_bits.cast::<u32>(), n), std::slice::from_raw_parts(mask_bits.cast::<u32>(), n));
        for (p, m) in px.iter_mut().zip(cover) {
            let a = m & 0xFF;
            let ch = |shift: u32| (((*p >> shift) & 0xFF) * a / 255) << shift;
            *p = (a << 24) | ch(16) | ch(8) | ch(0);
        }
        let (size, from) = (SIZE { cx: w, cy: h }, POINT { x: 0, y: 0 });
        let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
        UpdateLayeredWindow(win, screen, std::ptr::null(), &size, face_dc, &from, 0, &blend, 2);
        SelectObject(face_dc, old_face);
        SelectObject(mask_dc, old_mask);
        DeleteDC(face_dc);
        DeleteDC(mask_dc);
        DeleteObject(face);
        DeleteObject(mask);
        ReleaseDC(null_mut(), screen);
    }
}
