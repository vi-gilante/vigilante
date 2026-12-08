//! Darner's colours as the in-game menu uses them: the constants of
//! `larp-gpu` `overlay.rs` (the box theme, the pink-to-cyan accent bar and
//! the tones) and of `larp-hle` `settings/look.rs` (the plum gradient and
//! the faces). Those are private to their crates, so they are repeated here
//! with the same values; change them together.

pub type Rgb = (u8, u8, u8);

pub const BACKGROUND: Rgb = (17, 13, 28);
pub const BORDER: Rgb = (58, 43, 82);
pub const TITLE_BAND: Rgb = (28, 21, 46);
/// A close button under the mouse.
pub const CLOSE_HOT: Rgb = (196, 43, 88);
pub const SELECTED_BAND: Rgb = (48, 34, 78);
pub const RULE: Rgb = (42, 32, 61);
pub const MARK: Rgb = (232, 226, 244);
/// The accent bar's two ends: pink (the main accent) and cyan.
pub const ACCENT_FROM: Rgb = (255, 79, 163);
pub const ACCENT_TO: Rgb = (92, 235, 255);

pub const TEXT: Rgb = (198, 190, 218);
pub const DIM: Rgb = (146, 136, 172);
pub const VALUE: Rgb = (92, 235, 255);
pub const FIXED: Rgb = (255, 184, 92);
pub const NOW: Rgb = (92, 255, 184);
pub const LATER: Rgb = (255, 110, 140);

/// The plum gradient of the menu's picture, by corner.
pub const PLUM_TL: Rgb = (0x5A, 0x2E, 0x63);
pub const PLUM_BL: Rgb = (0x45, 0x24, 0x56);
pub const PLUM_TR: Rgb = (0x92, 0x4D, 0x8A);
pub const PLUM_BR: Rgb = (0x5B, 0x25, 0x65);

pub const TITLE_FACE: &str = "Bahnschrift SemiBold Condensed";
pub const BODY_FACE: &str = "Segoe UI";

pub fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let f = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round().clamp(0.0, 255.0) as u8;
    (f(a.0, b.0), f(a.1, b.1), f(a.2, b.2))
}

/// The plum picture as top-down 0x00RRGGBB pixels, the four corners blended.
pub fn plum(w: usize, h: usize) -> Vec<u32> {
    let (fw, fh) = ((w.max(2) - 1) as f32, (h.max(2) - 1) as f32);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let t = y as f32 / fh;
        let (l, r) = (mix(PLUM_TL, PLUM_BL, t), mix(PLUM_TR, PLUM_BR, t));
        for x in 0..w {
            let c = mix(l, r, x as f32 / fw);
            out.push(u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2));
        }
    }
    out
}

/// The VIgilante banner: 1280 x 400 pixels as 0x00RRGGBB little-endian, top-down.
const BANNER: &[u8] = include_bytes!("vigilante-banner.bin");
pub const BANNER_W: usize = 1280;
pub const BANNER_H: usize = 400;

/// The banner as pixels.
pub fn banner() -> Vec<u32> {
    BANNER.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

/// `src` (sw x sh) filling dw x dh the way CSS "cover" does: scaled until it
/// covers, the extra at the sides shared and the extra at the bottom cut.
pub fn cover(src: &[u32], sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u32> {
    if sw == 0 || sh == 0 || dw == 0 || dh == 0 || src.len() < sw * sh {
        return vec![0; dw * dh];
    }
    let k = (dw as f32 / sw as f32).max(dh as f32 / sh as f32);
    let x0 = (sw as f32 - dw as f32 / k) / 2.0;
    let at = |x: usize, y: usize| src[y.min(sh - 1) * sw + x.min(sw - 1)];
    let px = |p: u32| ((p >> 16 & 255) as u8, (p >> 8 & 255) as u8, (p & 255) as u8);
    let mut out = Vec::with_capacity(dw * dh);
    for y in 0..dh {
        let fy = (y as f32 + 0.5) / k - 0.5;
        let (iy, ty) = (fy.floor().max(0.0), (fy - fy.floor()).clamp(0.0, 1.0));
        for x in 0..dw {
            let fx = (x as f32 + 0.5) / k + x0 - 0.5;
            let (ix, tx) = (fx.floor().max(0.0), (fx - fx.floor()).clamp(0.0, 1.0));
            let (ix, iy) = (ix as usize, iy as usize);
            let top = mix(px(at(ix, iy)), px(at(ix + 1, iy)), tx);
            let bot = mix(px(at(ix, iy + 1)), px(at(ix + 1, iy + 1)), tx);
            let c = mix(top, bot, ty);
            out.push(u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_banner_is_the_size_it_says() {
        assert_eq!(BANNER.len(), BANNER_W * BANNER_H * 4);
        assert_eq!(banner().len(), BANNER_W * BANNER_H);
    }

    #[test]
    fn cover_fits_the_target_and_keeps_a_same_shape_picture() {
        let src: Vec<u32> = (0..2).flat_map(|_| [0x0A0A0Au32, 0x141414, 0x1E1E1E, 0x282828]).collect();
        assert_eq!(cover(&src, 4, 2, 2, 2).len(), 4);
        assert_eq!(cover(&src, 4, 2, 4, 2), src);
        assert_eq!(cover(&[], 0, 0, 3, 2), vec![0; 6]);
    }


    use super::*;

    #[test]
    fn mix_ends_and_middle() {
        assert_eq!(mix(ACCENT_FROM, ACCENT_TO, 0.0), ACCENT_FROM);
        assert_eq!(mix(ACCENT_FROM, ACCENT_TO, 1.0), ACCENT_TO);
        assert_eq!(mix((0, 0, 0), (200, 100, 50), 0.5), (100, 50, 25));
    }

    #[test]
    fn plum_corners_match_the_constants() {
        let p = plum(5, 4);
        let px = |c: Rgb| u32::from(c.0) << 16 | u32::from(c.1) << 8 | u32::from(c.2);
        assert_eq!(p[0], px(PLUM_TL));
        assert_eq!(p[4], px(PLUM_TR));
        assert_eq!(p[15], px(PLUM_BL));
        assert_eq!(p[19], px(PLUM_BR));
    }
}
