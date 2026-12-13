//! Drawing helpers over a GDI device context. Lengths are in the window's
//! own units (`W` x `H`) and scaled here; `hits` collects the places that
//! react to the mouse.

use super::*;

pub(super) struct G<'a> {
    pub(super) dc: HDC,
    pub(super) k: f32,
    pub(super) f: &'a Fonts,
    pub(super) hits: &'a mut Vec<(RECT, Action)>,
    pub(super) hover: Option<Action>,
}

impl G<'_> {
    pub(super) fn s(&self, v: i32) -> i32 {
        (v as f32 * self.k).round() as i32
    }

    pub(super) fn r(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT { left: self.s(x), top: self.s(y), right: self.s(x + w), bottom: self.s(y + h) }
    }

    pub(super) fn fill(&self, r: RECT, c: Rgb) {
        // SAFETY: GDI calls on our memory DC with a brush made and freed here.
        unsafe {
            let b = CreateSolidBrush(rgb(c));
            FillRect(self.dc, &r, b);
            DeleteObject(b);
        }
    }

    pub(super) fn round(&self, r: RECT, rad: i32, fill: Option<Rgb>, border: Option<Rgb>) {
        if super::aa::round_rect(self.dc, r, self.s(rad), fill.map_or(super::aa::Fill::None, super::aa::Fill::Solid), border) {
            return;
        }
        super::aa::plain_round_rect(self.dc, r, self.s(rad), fill, border);
    }

    /// The card of a list item: square on the left, rounded on the right.
    pub(super) fn item(&self, r: RECT, rad: i32, fill: Rgb, border: Rgb) {
        if super::aa::right_round_rect(self.dc, r, self.s(rad), super::aa::Fill::Solid(fill), Some(border)) {
            return;
        }
        super::aa::plain_round_rect(self.dc, r, 0, Some(fill), Some(border));
    }

    /// The pink-to-blue stripe of the chosen item: its left edge, from top to bottom.
    pub(super) fn stripe(&self, r: RECT) {
        let bar = RECT { left: r.left, top: r.top, right: r.left + self.s(4), bottom: r.bottom + 1 };
        self.grad(bar, theme::ACCENT_FROM, theme::ACCENT_TO, true);
    }

    pub(super) fn grad(&self, r: RECT, a: Rgb, b: Rgb, vertical: bool) {
        let v = |x: i32, y: i32, c: Rgb| TRIVERTEX { x, y, Red: u16::from(c.0) << 8, Green: u16::from(c.1) << 8, Blue: u16::from(c.2) << 8, Alpha: 0 };
        let verts = [v(r.left, r.top, a), v(r.right, r.bottom, b)];
        let rect = GRADIENT_RECT { UpperLeft: 0, LowerRight: 1 };
        let mode = if vertical { GRADIENT_FILL_RECT_V } else { GRADIENT_FILL_RECT_H };
        // SAFETY: structs that live through the call.
        unsafe { GradientFill(self.dc, verts.as_ptr(), 2, (&rect as *const GRADIENT_RECT).cast(), 1, mode) };
    }

    /// A gradient inside rounded corners.
    pub(super) fn grad_round(&self, r: RECT, rad: i32, a: Rgb, b: Rgb) {
        if super::aa::round_rect(self.dc, r, self.s(rad), super::aa::Fill::Across(a, b), None) {
            return;
        }
        super::aa::plain_rounded_clip(self.dc, r, self.s(rad), || self.grad(r, a, b, false));
    }

    /// Everything drawn until [`unclip`](Self::unclip) stays inside `r`.
    pub(super) fn clip(&self, r: RECT) -> HRGN {
        // SAFETY: a region made here, freed by `unclip`.
        unsafe {
            let rgn = CreateRectRgn(r.left, r.top, r.right, r.bottom);
            SelectClipRgn(self.dc, rgn);
            rgn
        }
    }

    pub(super) fn unclip(&self, rgn: HRGN) {
        // SAFETY: the region `clip` made.
        unsafe {
            SelectClipRgn(self.dc, null_mut());
            DeleteObject(rgn);
        }
    }

    pub(super) fn text(&self, r: RECT, s: &str, font: HFONT, c: Rgb, flags: u32) {
        let shown = crate::launcher::i18n::tr(s);
        if crate::launcher::i18n::rtl() {
            return self.text_for_mirror(r, &shown, font, c, flags);
        }
        let w = wide(&shown);
        let mut r = r;
        // SAFETY: a zero-ended string that lives through the call.
        unsafe {
            let old = SelectObject(self.dc, font);
            SetTextColor(self.dc, rgb(c));
            SetBkMode(self.dc, 1);
            DrawTextW(self.dc, w.as_ptr(), -1, &mut r, flags | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }

    /// Text of a window that is flipped as a whole when it is shown (right-to-left languages: everything is laid
    /// out and drawn left to right, then [`win_aa::flip_dc`] mirrors the face). So that the letters are not mirrored
    /// with it, the text is drawn here already flipped: white on black on a scratch bitmap by GDI (which shapes and
    /// orders Arabic and Hebrew itself, reading right to left for a text that has such letters), turned into
    /// coverage, flipped, and blended onto the face in the text's colour.
    fn text_for_mirror(&self, r: RECT, s: &str, font: HFONT, c: Rgb, flags: u32) {
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 || s.is_empty() {
            return;
        }
        let text = wide(s);
        // The layout's alignment is mirrored with the rest (left becomes right; the centre stays): the text sits in
        // its scratch box the other way round, because the box is flipped inside and then once more with the face.
        let aligned = if flags & DT_CENTER == 0 { flags ^ DT_RIGHT } else { flags };
        let flags = aligned | DT_NOPREFIX | if vg_core::bidi::has_rtl(s) { DT_RTLREADING } else { 0 };
        // SAFETY: a DC and a DIB section made, used and freed here; the pixels are read and written while the bitmap lives.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let dc = CreateCompatibleDC(self.dc);
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return;
            }
            let (old_bmp, old_font) = (SelectObject(dc, bmp), SelectObject(dc, font));
            std::ptr::write_bytes(bits.cast::<u8>(), 0, (w * h * 4) as usize);
            SetTextColor(dc, rgb(theme::WHITE));
            SetBkMode(dc, 1);
            let mut box_ = RECT { left: 0, top: 0, right: w, bottom: h };
            DrawTextW(dc, text.as_ptr(), -1, &mut box_, flags);
            GdiFlush();
            let pixels = std::slice::from_raw_parts_mut(bits.cast::<u32>(), (w * h) as usize);
            for row in pixels.chunks_exact_mut(w as usize) {
                row.reverse();
                for p in row.iter_mut() {
                    let [b, g, r_, _] = p.to_le_bytes();
                    let cover = (u32::from(b) + u32::from(g) + u32::from(r_)) / 3;
                    let ch = |v: u8| u32::from(v) * cover / 255;
                    *p = (cover << 24) | (ch(c.0) << 16) | (ch(c.1) << 8) | ch(c.2);
                }
            }
            let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
            AlphaBlend(self.dc, r.left, r.top, w, h, dc, 0, 0, w, h, blend);
            SelectObject(dc, old_font);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
        }
    }

    pub(super) fn line(&self, r: RECT, font: HFONT, s: &str, c: Rgb, align: u32) {
        self.text(r, s, font, c, DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | align);
    }

    /// The width of `s` in window units.
    pub(super) fn width(&self, font: HFONT, s: &str) -> i32 {
        (self.pixels(font, s) as f32 / self.k).ceil() as i32
    }

    /// The width of `s` in pixels.
    pub(super) fn pixels(&self, font: HFONT, s: &str) -> i32 {
        let w = wide(&crate::launcher::i18n::tr(s));
        let mut size = windows_sys::Win32::Foundation::SIZE { cx: 0, cy: 0 };
        // SAFETY: a zero-ended string that lives through the call.
        unsafe {
            let old = SelectObject(self.dc, font);
            GetTextExtentPoint32W(self.dc, w.as_ptr(), (w.len() - 1) as i32, &mut size);
            SelectObject(self.dc, old);
        }
        size.cx
    }

    /// Where the ink of `s` is when its text starts at 0: how far in it begins, and its
    /// width, both in pixels. Found by painting it, white on black, and looking: hinting puts
    /// pixels where the font's own widths do not say.
    pub(super) fn ink(&self, font: HFONT, s: &str) -> (i32, i32) {
        let (whole, pad) = (self.pixels(font, s), self.s(8));
        let (w, h) = (whole + 2 * pad, self.s(60).max(1));
        let text = wide(&crate::launcher::i18n::tr(s));
        // SAFETY: a DC and a bitmap made, used and freed here; the pixels are read while the bitmap lives.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..std::mem::zeroed() };
            let dc = CreateCompatibleDC(self.dc);
            let mut bits = null_mut();
            let bmp = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return (0, whole);
            }
            let (old_bmp, old_font) = (SelectObject(dc, bmp), SelectObject(dc, font));
            std::ptr::write_bytes(bits.cast::<u8>(), 0, (w * h * 4) as usize);
            SetTextColor(dc, rgb(theme::WHITE));
            SetBkMode(dc, 1);
            let mut r = RECT { left: pad, top: 0, right: w, bottom: h };
            DrawTextW(dc, text.as_ptr(), -1, &mut r, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
            GdiFlush();
            let pixels = std::slice::from_raw_parts(bits.cast::<u32>(), (w * h) as usize);
            let inked = |x: i32| (0..h).any(|y| pixels[(y * w + x) as usize].to_le_bytes()[..3].iter().any(|&c| c > 64));
            let (first, last) = ((0..w).find(|&x| inked(x)), (0..w).rev().find(|&x| inked(x)));
            SelectObject(dc, old_font);
            SelectObject(dc, old_bmp);
            DeleteObject(bmp);
            DeleteDC(dc);
            match (first, last) {
                (Some(a), Some(b)) => (a - pad, b + 1 - a),
                _ => (0, whole),
            }
        }
    }

    pub(super) fn hit(&mut self, r: RECT, a: Action) {
        self.hits.push((r, a));
    }

    pub(super) fn hovered(&self, a: Action) -> bool {
        self.hover == Some(a)
    }
}

pub(super) fn make_font(face: &str, px: i32, weight: i32, k: f32) -> HFONT {
    let f = wide(face);
    // SAFETY: a zero-ended name that lives through the call.
    unsafe { CreateFontW(-((px as f32 * k).round() as i32), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, f.as_ptr()) }
}
