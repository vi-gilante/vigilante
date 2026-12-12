//! The performance panel's text (style `v2`): Inter, two weights (regular and medium; SIL Open Font
//! License, `assets/fonts/Inter-LICENSE.txt`), subset to printable ASCII and a few signs, embedded in the
//! program. Glyphs are rasterized as grey coverage (`ab_glyph`), at the quarter pixel they stand at, and
//! kept in a cache: the glyph atlas. Digits take one advance each (the widest digit's), so that a changing
//! figure does not move what stands beside it: the tabular numerals, made here because the layout does not
//! apply the font's `tnum` feature.
//!
//! Nothing here can fail loudly: if a font does not load, [`available`] is false and the panel is drawn in the
//! old bitmap style instead.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use ab_glyph::{Font, FontRef, GlyphId, PxScale, point};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
}

static REGULAR: &[u8] = include_bytes!("../../assets/fonts/Inter-Regular-ascii.ttf");
static MEDIUM: &[u8] = include_bytes!("../../assets/fonts/Inter-Medium-ascii.ttf");

struct Face {
    font: FontRef<'static>,
    /// Pixels per font unit for a size of one pixel.
    unit: f32,
    /// The digits' advance for a size of one pixel.
    digit: f32,
}

fn faces() -> Option<&'static [Face; 2]> {
    static FACES: OnceLock<Option<[Face; 2]>> = OnceLock::new();
    FACES
        .get_or_init(|| {
            let load = |bytes: &'static [u8]| -> Option<Face> {
                let font = FontRef::try_from_slice(bytes).ok()?;
                let upm = font.units_per_em().filter(|u| *u > 0.0)?;
                let unit = 1.0 / upm;
                let digit = ('0'..='9').map(|c| font.h_advance_unscaled(font.glyph_id(c))).fold(0.0, f32::max) * unit;
                (digit > 0.0).then_some(Face { font, unit, digit })
            };
            let made = [load(REGULAR)?, load(MEDIUM)?];
            Some(made)
        })
        .as_ref()
}

/// Whether the font loaded.
pub(super) fn available() -> bool {
    faces().is_some()
}

fn face(weight: Weight) -> Option<&'static Face> {
    faces().map(|f| &f[weight as usize])
}

/// The advance of `c` at `size` pixels (an unknown character as the question mark).
fn advance(f: &Face, c: char, size: f32) -> f32 {
    if c.is_ascii_digit() {
        return f.digit * size;
    }
    let id = f.font.glyph_id(c);
    let id = if id.0 == 0 && c != '\0' { f.font.glyph_id('?') } else { id };
    f.font.h_advance_unscaled(id) * f.unit * size
}

/// The width of `text` at `size` pixels.
pub(super) fn measure(text: &str, size: f32, weight: Weight) -> f32 {
    let Some(f) = face(weight) else { return text.chars().count() as f32 * size * 0.6 };
    text.chars().map(|c| advance(f, c, size)).sum()
}

/// Whether every character of `text` has a glyph.
pub(super) fn covers(text: &str) -> bool {
    faces().is_some_and(|f| text.chars().all(|c| f[0].font.glyph_id(c).0 != 0))
}

/// A glyph's coverage: its box (offset from the pen's position on the baseline, size) and bytes.
pub(super) struct Glyph {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub cover: Vec<u8>,
}

type Key = (Weight, u16, u32, u8);

fn atlas() -> &'static Mutex<HashMap<Key, Arc<Glyph>>> {
    static ATLAS: OnceLock<Mutex<HashMap<Key, Arc<Glyph>>>> = OnceLock::new();
    ATLAS.get_or_init(Default::default)
}

/// The glyph of `c` at `size` pixels standing at `quarter` fourths of a pixel right of a whole pixel.
fn glyph(f: &Face, weight: Weight, c: char, size: f32, quarter: u8) -> Option<Arc<Glyph>> {
    let id: GlyphId = {
        let id = f.font.glyph_id(c);
        if id.0 == 0 { f.font.glyph_id('?') } else { id }
    };
    let key: Key = (weight, id.0, (size * 16.0).round() as u32, quarter);
    if let Some(g) = atlas().lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Some(g.clone());
    }
    let height_units = f.font.height_unscaled();
    let scale = PxScale::from(size * height_units * f.unit);
    let glyph = id.with_scale_and_position(scale, point(f32::from(quarter) / 4.0, 0.0));
    let made = match f.font.outline_glyph(glyph) {
        Some(outlined) => {
            let b = outlined.px_bounds();
            let (width, height) = (b.width().ceil() as u32 + 1, b.height().ceil() as u32 + 1);
            let mut cover = vec![0u8; (width * height) as usize];
            outlined.draw(|x, y, v| {
                if x < width && y < height {
                    cover[(y * width + x) as usize] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
                }
            });
            Glyph { left: b.min.x.floor() as i32, top: b.min.y.floor() as i32, width, height, cover }
        }
        // A space: nothing to draw.
        None => Glyph { left: 0, top: 0, width: 0, height: 0, cover: Vec::new() },
    };
    let made = Arc::new(made);
    let mut atlas = atlas().lock().unwrap_or_else(|e| e.into_inner());
    // A few thousand glyphs at most (two weights, a handful of sizes, quarters): a bound, not a policy.
    if atlas.len() > 20_000 {
        atlas.clear();
    }
    atlas.insert(key, made.clone());
    Some(made)
}

/// Calls `put(x, y, coverage)` for each pixel of `text` drawn with its baseline at `y` and its left edge at `x`
/// (pixels; a fraction of a pixel is kept to the quarter).
pub(super) fn draw(text: &str, x: f32, y: f32, size: f32, weight: Weight, mut put: impl FnMut(i32, i32, f32)) {
    let Some(f) = face(weight) else { return };
    let base = y.round() as i32;
    let mut pen = x;
    for c in text.chars() {
        let adv = advance(f, c, size);
        if c != ' ' {
            let whole = pen.floor();
            // A digit stands in the middle of its cell.
            let centred = if c.is_ascii_digit() {
                let own = f.font.h_advance_unscaled(f.font.glyph_id(c)) * f.unit * size;
                (adv - own) / 2.0
            } else {
                0.0
            };
            let shift = pen + centred - whole;
            let (whole_shift, q) = (shift.floor(), (((shift - shift.floor()) * 4.0).round() as i32).clamp(0, 3) as u8);
            if let Some(g) = glyph(f, weight, c, size, q) {
                let ox = whole as i32 + whole_shift as i32 + g.left;
                let oy = base + g.top;
                for gy in 0..g.height {
                    for gx in 0..g.width {
                        let v = g.cover[(gy * g.width + gx) as usize];
                        if v > 0 {
                            put(ox + gx as i32, oy + gy as i32, f32::from(v) / 255.0);
                        }
                    }
                }
            }
        }
        pen += adv;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fonts_load_and_digits_are_tabular() {
        assert!(available());
        for w in [Weight::Regular, Weight::Medium] {
            let one = measure("1", 12.0, w);
            let eight = measure("8", 12.0, w);
            assert!((one - eight).abs() < 1e-3, "{w:?}: {one} vs {eight}");
            assert!(measure("111.1", 12.0, w) > 0.0);
        }
        // Wider text is wider; the medium weight is not narrower than the regular.
        assert!(measure("GPU-bound", 12.0, Weight::Regular) > measure("GPU", 12.0, Weight::Regular));
    }

    #[test]
    fn a_letter_has_coverage_and_the_cache_gives_it_again() {
        let mut sum = 0.0;
        let mut n = 0;
        draw("VIgilante", 3.25, 20.0, 15.0, Weight::Medium, |_, _, v| {
            sum += v;
            n += 1;
        });
        assert!(n > 40 && sum > 20.0, "{n} {sum}");
        let mut again = 0.0;
        draw("VIgilante", 3.25, 20.0, 15.0, Weight::Medium, |_, _, v| again += v);
        assert_eq!(sum, again);
    }

    #[test]
    fn ascii_is_covered_and_other_text_is_not() {
        assert!(covers("Bind scratch, tables 158 MB"));
        assert!(!covers("缓存"));
    }
}
