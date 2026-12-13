//! Darner's colours as the in-game menu uses them: the constants of
//! `vg-gpu` `overlay.rs` (the box theme, the pink-to-cyan accent bar and
//! the tones) and of `vg-hle` `settings/look.rs` (the plum gradient and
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

/// The pink's partner in the main accent: the button, the switch, the tab line and the "NEW" pill go from
/// [`ACCENT_FROM`] to this.
pub const ACCENT_MID: Rgb = (214, 70, 210);
/// Ink on an accent fill, and a hovered chip's outline.
pub const WHITE: Rgb = (255, 255, 255);
/// The wash behind the settings row that has the keyboard focus.
pub const FOCUS_ROW: Rgb = (24, 18, 40);

/// The corner radii of the launcher's shapes, in window units (before scaling).
pub mod radius {
    /// A checkbox's box, and the dot of a status.
    pub const TINY: i32 = 4;
    /// A text field in a box, a list of files.
    pub const FIELD: i32 = 6;
    /// A control: button, drop-down, search box, switch, list item, chip, row.
    pub const CONTROL: i32 = 8;
    /// A panel (a card holding rows).
    pub const PANEL: i32 = 10;
    /// A large panel, a warning strip, the banner.
    pub const BOX: i32 = 12;
    /// A pill (the graphics card chip).
    pub const PILL: i32 = 18;
    /// The ends of a progress bar 14 high.
    pub const BAR: i32 = 7;
    /// The lit half of a switch.
    pub const SWITCH_LIT: i32 = 6;
    /// The inside of a ticked checkbox.
    pub const CHECK_LIT: i32 = 2;
    /// A 26 px round icon button.
    pub const ROUND_ICON: i32 = 13;
    /// The status dot of the footer.
    pub const DOT: i32 = 5;
}

/// A font role of the launcher: its face, its pixel height at 100 % and its weight.
pub struct FontRole {
    pub name: &'static str,
    pub face: &'static str,
    pub px: i32,
    pub weight: i32,
    pub about: &'static str,
}

/// Every font the launcher draws in (`win_start.rs` makes them from this table).
pub const FONTS: [FontRole; 7] = [
    FontRole { name: "title", face: TITLE_FACE, px: 30, weight: 400, about: "A page's title, in the accent pink" },
    FontRole { name: "brand", face: TITLE_FACE, px: 34, weight: 400, about: "The VIgilante wordmark in the top bar" },
    FontRole { name: "tab", face: TITLE_FACE, px: 22, weight: 400, about: "The top bar's tabs and window buttons" },
    FontRole { name: "body", face: BODY_FACE, px: 15, weight: 400, about: "Values, field text, list names" },
    FontRole { name: "bold", face: BODY_FACE, px: 16, weight: 600, about: "Row titles, buttons, percent" },
    FontRole { name: "small", face: BODY_FACE, px: 13, weight: 400, about: "Hints, counts, captions, pills" },
    FontRole { name: "big", face: TITLE_FACE, px: 150, weight: 400, about: "The big ASCII-art style figure of the PLAY banner" },
];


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

/// Every token, for the generated token page (`docs/ui-kit/tokens-launcher.md`): (group, name, value, what it is).
#[cfg(test)]
pub fn token_table() -> Vec<(&'static str, &'static str, String, &'static str)> {
    let hex = |c: Rgb| format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
    let colours: [(&str, &str, Rgb, &str); 22] = [
        ("Surfaces", "BACKGROUND", BACKGROUND, "The window's ground; the inside of a field, a drop-down, a switch"),
        ("Surfaces", "TITLE_BAND", TITLE_BAND, "A panel's fill, the top bar and the footer, a list item at rest"),
        ("Surfaces", "SELECTED_BAND", SELECTED_BAND, "The chosen or hovered item, a set row, a hovered control"),
        ("Surfaces", "BORDER", BORDER, "The outline of a panel, a field, a button; the window's edge"),
        ("Surfaces", "RULE", RULE, "A thin line between rows"),
        ("Surfaces", "FOCUS_ROW", FOCUS_ROW, "The wash behind the settings row that has the keyboard focus"),
        ("Text", "MARK", MARK, "Titles of rows, button words, the wordmark: the brightest text"),
        ("Text", "TEXT", TEXT, "Body text"),
        ("Text", "DIM", DIM, "Hints, counts, a default value, a disabled word"),
        ("Text", "VALUE", VALUE, "A value that was changed (cyan)"),
        ("Accent", "ACCENT_FROM", ACCENT_FROM, "Pink: the main accent, a title, a focus outline, the gradient's start"),
        ("Accent", "ACCENT_MID", ACCENT_MID, "The pink gradient's other end (buttons, switch, tab line, NEW pill)"),
        ("Accent", "ACCENT_TO", ACCENT_TO, "Cyan: the accent bar's far end, a progress fill's end"),
        ("Accent", "WHITE", WHITE, "Ink on an accent fill; a hovered chip's outline"),
        ("Status", "NOW", NOW, "Mint: fine, live, takes effect at once"),
        ("Status", "FIXED", FIXED, "Amber: needs attention, fixed by the environment"),
        ("Status", "LATER", LATER, "Rose: a warning, takes effect at the next start"),
        ("Status", "CLOSE_HOT", CLOSE_HOT, "The close button under the pointer"),
        ("Plum picture", "PLUM_TL", PLUM_TL, "The banner picture's top left corner"),
        ("Plum picture", "PLUM_BL", PLUM_BL, "bottom left"),
        ("Plum picture", "PLUM_TR", PLUM_TR, "top right"),
        ("Plum picture", "PLUM_BR", PLUM_BR, "bottom right"),
    ];
    let mut out: Vec<(&'static str, &'static str, String, &'static str)> = Vec::new();
    for (group, name, c, about) in colours.iter() {
        out.push((group, name, hex(*c), about));
    }
    out.push(("Fonts", "TITLE_FACE", TITLE_FACE.to_owned(), "The condensed face of titles, the wordmark and the tabs"));
    out.push(("Fonts", "BODY_FACE", BODY_FACE.to_owned(), "The face of every other text"));
    for r in FONTS.iter() {
        out.push(("Font roles", r.name, format!("{} {} px, weight {}", r.face, r.px, r.weight), r.about));
    }
    for (name, v, about) in [
        ("TINY", radius::TINY, "A checkbox's box, a dot"),
        ("FIELD", radius::FIELD, "A text field in a box, a file list"),
        ("CONTROL", radius::CONTROL, "A button, drop-down, search box, switch, list item, chip, row"),
        ("PANEL", radius::PANEL, "A panel"),
        ("BOX", radius::BOX, "A large panel, a warning strip, a link chip"),
        ("PILL", radius::PILL, "The graphics card pill, the profile chip"),
        ("BAR", radius::BAR, "A progress bar's ends, the NEW pill"),
        ("SWITCH_LIT", radius::SWITCH_LIT, "The lit half of a switch"),
        ("CHECK_LIT", radius::CHECK_LIT, "The tick inside a checkbox"),
        ("ROUND_ICON", radius::ROUND_ICON, "A 26 px round icon button"),
        ("DOT", radius::DOT, "The footer's status dot"),
    ] {
        out.push(("Radii (window units)", name, format!("{v} px"), about));
    }
    out
}

#[cfg(test)]
mod token_tests {
    use super::*;

    /// Every colour constant of this file is on the token page: a new one cannot be left out of the docs.
    #[test]
    fn every_colour_constant_is_in_the_token_table() {
        let table = token_table();
        for line in include_str!("theme.rs").lines() {
            if let Some(rest) = line.strip_prefix("pub const ")
                && let Some((name, ty)) = rest.split_once(':')
                && ty.trim_start().starts_with("Rgb")
            {
                assert!(table.iter().any(|t| t.1 == name), "theme.rs: {name} is not in token_table()");
            }
        }
    }
}
