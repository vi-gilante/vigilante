//! Every rounded shape of the launcher is drawn here, antialiased, through GDI+: panels,
//! buttons, borders, dots, bars, and the outline of a window. GDI's own RoundRect and rounded
//! regions have stair-stepped edges; they are used only when GDI+ is not there, and only in
//! this file (a test holds the rest of the launcher to that, see `docs/launcher-ui.md`).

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
pub(super) enum Fill<'a> {
    None,
    Solid(Rgb),
    /// Left to right.
    Across(Rgb, Rgb),
    /// A picture of `(pixels as 0x00RRGGBB top row first, width, height)`, its first pixel at the
    /// shape's top left.
    Picture(&'a [u32], i32, i32),
}

/// `PixelFormat32bppRGB`: 32 bits a pixel, the top byte unused.
const RGB32: i32 = 0x0002_2009;

/// A rounded rectangle covering the pixels of `r` (right and bottom included), corners of
/// `rad_px` pixels, filled and with a one-pixel border, edges smoothed. The path runs through
/// the middle of the outer pixels, so the border covers them whole. False if GDI+ is absent.
pub(super) fn round_rect(dc: HDC, r: RECT, rad_px: i32, fill: Fill, border: Option<Rgb>) -> bool {
    let (x, y) = (r.left as f32 + 0.5, r.top as f32 + 0.5);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    path(dc, (x, y, w, h), (rad_px as f32, rad_px as f32), fill, border)
}

/// A picture inside [`round_rect`]'s shape, its edge smoothed the same way, so that nothing of it
/// shows past the corners of the border drawn around it. `px` is `w` x `h` pixels and has to cover
/// the pixels of `r`, right and bottom included. False if GDI+ is absent.
pub(super) fn round_picture(dc: HDC, r: RECT, rad_px: i32, (px, w, h): (&[u32], i32, i32)) -> bool {
    if w <= r.right - r.left || h <= r.bottom - r.top || px.len() < (w * h) as usize {
        return false;
    }
    round_rect(dc, r, rad_px, Fill::Picture(px, w, h), None)
}

/// [`round_rect`] with square left corners, for the item of a list that carries a stripe there.
pub(super) fn right_round_rect(dc: HDC, r: RECT, rad_px: i32, fill: Fill, border: Option<Rgb>) -> bool {
    let (x, y) = (r.left as f32 + 0.5, r.top as f32 + 0.5);
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    path(dc, (x, y, w, h), (0.0, rad_px as f32), fill, border)
}

/// The rounded rectangle `(x, y, width, height)` in GDI+ coordinates.
fn path(dc: HDC, (x, y, w, h): (f32, f32, f32, f32), (left, right): (f32, f32), fill: Fill, border: Option<Rgb>) -> bool {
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
        let across = |rad: f32| (rad * 2.0).min(w).min(h).max(1.0);
        let (l, d) = (across(left), across(right));
        let mut path = std::ptr::null_mut();
        GdipCreatePath(0, &mut path);
        if left > 0.0 {
            GdipAddPathArc(path, x, y, l, l, 180.0, 90.0);
        } else {
            GdipAddPathLine(path, x, y + h, x, y);
        }
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        if left > 0.0 {
            GdipAddPathArc(path, x, y + h - l, l, l, 90.0, 90.0);
        }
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
                let (p1, p2) = (Point { X: x.floor() as i32, Y: y.floor() as i32 }, Point { X: (x + w).ceil() as i32 + 1, Y: y.floor() as i32 });
                let mut b = std::ptr::null_mut();
                GdipCreateLineBrushI(&p1, &p2, argb(a), argb(z), WrapModeTileFlipXY, &mut b);
                GdipFillPath(g, b.cast(), path);
                GdipDeleteBrush(b.cast());
            }
            Fill::Picture(px, pw, ph) => {
                let mut bitmap = std::ptr::null_mut();
                GdipCreateBitmapFromScan0(pw, ph, pw * 4, RGB32, px.as_ptr().cast(), &mut bitmap);
                let mut b = std::ptr::null_mut();
                GdipCreateTexture(bitmap.cast(), WrapModeTileFlipXY, &mut b);
                // One pixel of the picture to one of the window: the shape starts half a pixel in.
                GdipTranslateTextureTransform(b, x.floor(), y.floor(), MatrixOrderPrepend);
                GdipSetInterpolationMode(g, InterpolationModeNearestNeighbor);
                GdipFillPath(g, b.cast(), path);
                GdipDeleteBrush(b.cast());
                GdipDisposeImage(bitmap.cast());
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

/// [`round_rect`] without GDI+: stair-stepped, better than nothing.
pub(super) fn plain_round_rect(dc: HDC, r: RECT, rad_px: i32, fill: Option<Rgb>, border: Option<Rgb>) {
    // SAFETY: GDI calls on the caller's memory DC; objects made here are selected out and freed.
    unsafe {
        let pen = border.map_or(GetStockObject(NULL_PEN), |c| CreatePen(PS_SOLID, 1, rgb(c)));
        let brush = fill.map_or(GetStockObject(NULL_BRUSH), |c| CreateSolidBrush(rgb(c)));
        let (op, ob) = (SelectObject(dc, pen), SelectObject(dc, brush));
        RoundRect(dc, r.left, r.top, r.right + 1, r.bottom + 1, rad_px * 2, rad_px * 2);
        SelectObject(dc, op);
        SelectObject(dc, ob);
        if border.is_some() {
            DeleteObject(pen);
        }
        if fill.is_some() {
            DeleteObject(brush);
        }
    }
}

/// Without GDI+: `draw` clipped to a rounded region.
pub(super) fn plain_rounded_clip(dc: HDC, r: RECT, rad_px: i32, draw: impl FnOnce()) {
    // SAFETY: a region made, used and freed here.
    unsafe {
        let rgn = CreateRoundRectRgn(r.left, r.top, r.right + 1, r.bottom + 1, rad_px * 2, rad_px * 2);
        SelectClipRgn(dc, rgn);
        draw();
        SelectClipRgn(dc, null_mut());
        DeleteObject(rgn);
    }
}

#[cfg(test)]
thread_local! {
    /// The last face presented: width, height, pixels (top row first).
    pub(super) static LAST_FACE: RefCell<(i32, i32, Vec<u32>)> = const { RefCell::new((0, 0, Vec::new())) };
}

/// Mirrors the picture in `dc` (`w` x `h`) left for right: how a right-to-left language gets its window: the
/// whole face is laid out and drawn left to right, text already flipped ([`G::text`]), and turned over here.
pub(super) fn flip_dc(dc: HDC, w: i32, h: i32) {
    // SAFETY: a DC and a bitmap made, used and freed here.
    unsafe {
        let copy = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, w, h);
        if copy.is_null() || bmp.is_null() {
            DeleteObject(bmp);
            DeleteDC(copy);
            return;
        }
        let old = SelectObject(copy, bmp);
        BitBlt(copy, 0, 0, w, h, dc, 0, 0, SRCCOPY);
        StretchBlt(dc, w, 0, -w, h, copy, 0, 0, w, h, SRCCOPY);
        SelectObject(copy, old);
        DeleteObject(bmp);
        DeleteDC(copy);
    }
}

/// A mouse message's position (client coordinates) turned over for a mirrored window: the code that reacts to the
/// mouse works in the left-to-right layout it drew.
pub(super) fn mirror_mouse(hwnd: HWND, l: LPARAM) -> LPARAM {
    if !crate::launcher::i18n::rtl() {
        return l;
    }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a rectangle of ours.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let (x, y) = ((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32);
    mirror_point(rc.right, x, y)
}

/// A client x coordinate turned over for a mirrored window (unchanged in a left-to-right language).
pub(super) fn mirror_x(hwnd: HWND, x: i32) -> i32 {
    if !crate::launcher::i18n::rtl() {
        return x;
    }
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: a rectangle of ours.
    unsafe { GetClientRect(hwnd, &mut rc) };
    rc.right - 1 - x
}

/// The packed position of a point in a window `width` wide, turned over.
pub(super) fn mirror_point(width: i32, x: i32, y: i32) -> LPARAM {
    (((y as u32) << 16) | ((width - 1 - x) as u32 & 0xFFFF)) as LPARAM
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
        if crate::launcher::i18n::rtl() {
            flip_dc(face_dc, w, h);
        }
        // The shape: white, smooth-edged, on black; its blue is the coverage.
        std::ptr::write_bytes(mask_bits.cast::<u8>(), 0, (w * h * 4) as usize);
        // Square corners (or no GDI+): every pixel is the window's.
        if rad_px <= 0 || !path(mask_dc, (0.0, 0.0, w as f32, h as f32), (rad_px as f32 + 0.5, rad_px as f32 + 0.5), Fill::Solid((255, 255, 255)), None) {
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
        #[cfg(test)]
        LAST_FACE.with(|f| *f.borrow_mut() = (w, h, px.to_vec()));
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

#[cfg(test)]
mod tests {
    /// Rounded shapes go through this file, so that they are antialiased without asking.
    #[test]
    fn no_other_file_draws_stair_stepped_shapes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("launcher");
        let banned = ["RoundRect(", "CreateRoundRectRgn", "CreateEllipticRgn", "CreatePolygonRgn", "SetWindowRgn", "Ellipse("];
        let mut seen = 0;
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "rs") || path.file_name().is_some_and(|n| n == "win_aa.rs") {
                continue;
            }
            seen += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//")) {
                let found = banned.iter().find(|b| line.contains(**b));
                assert!(found.is_none(), "{}:{}: {} draws hard edges; use G::round or win_aa", path.display(), n + 1, found.unwrap_or(&""));
            }
        }
        assert!(seen > 20, "only {seen} files looked at");
    }
}
