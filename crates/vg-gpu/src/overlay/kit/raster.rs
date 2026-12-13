//! The kit's drawing primitives ([`Prim`], [`Sheet`]) and the processor raster that draws a sheet into RGBA the
//! overlay blends over the frame. Components ([`super::Pen`]) only ever emit primitives; this file is the one place
//! that turns them into pixels, so the docs' pictures and the game's overlay are drawn by the same code.

use super::tokens::{MARK_FACE, MARK_NAME};
use crate::overlay::text::{self, Weight};

/// A thing to draw, in pixels of a 96 DPI screen.
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// A rounded rectangle; `ring` draws only its outline of that width; `clip` is a rounded rectangle it is cut to.
    /// With `grad` the colour runs from the first to the second along the rectangle's 45 degree diagonal.
    Round { x: f32, y: f32, w: f32, h: f32, r: f32, rgb: [u8; 3], alpha: f32, ring: f32, clip: Option<[f32; 5]>, panel: bool, grad: Option<[[u8; 3]; 2]> },
    /// The VIgilante name in the badge's face, its left at `x`, its baseline at `y`, `size` pixels high.
    Mark { x: f32, y: f32, size: f32, rgb: [u8; 3] },
    /// Text with its baseline at `y`; the texts of one pair share `group`.
    Text { x: f32, y: f32, size: f32, weight: Weight, rgb: [u8; 3], s: String, group: u32 },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Sheet {
    pub width: f32,
    pub height: f32,
    pub prims: Vec<Prim>,
    /// Texts that did not fit their line even at the smallest size (a test fails on any).
    pub overflow: Vec<String>,
}

/// The name's ink in the badge's face at `px` pixels: its width, its height, its mask, and the row of its baseline
/// (the foot of the capitals, which the g's tail does not reach), and the columns and rows the ink spans. `None`
/// where the face cannot be drawn.
struct Ink {
    w: u32,
    mask: Vec<u8>,
    x0: u32,
    x1: u32,
    y0: u32,
    y1: u32,
    base: u32,
}

fn mark_ink(px: u32) -> Option<Ink> {
    let (w, h, mask) = crate::overlay::font::rasterize_line(MARK_NAME, MARK_FACE, px)?;
    let (wc, hc, caps) = crate::overlay::font::rasterize_line("VI", MARK_FACE, px)?;
    let bounds = |m: &[u8], w: u32, h: u32| {
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        for y in 0..h {
            for x in 0..w {
                if m[(y * w + x) as usize] > 24 {
                    (x0, x1, y0, y1) = (x0.min(x), x1.max(x + 1), y0.min(y), y1.max(y + 1));
                }
            }
        }
        (x1 > x0).then_some((x0, x1, y0, y1))
    };
    let (x0, x1, y0, y1) = bounds(&mask, w, h)?;
    let (_, _, _, base) = bounds(&caps, wc, hc)?;
    Some(Ink { w, mask, x0, x1, y0, y1, base })
}

/// The name's width at `size`: measured once in the face (it is a straight scale), else Inter's.
pub(crate) fn mark_width(size: f32) -> f32 {
    static RATIO: std::sync::OnceLock<Option<f32>> = std::sync::OnceLock::new();
    match RATIO.get_or_init(|| mark_ink(96).map(|i| (i.x1 - i.x0) as f32 / 96.0)) {
        Some(r) => r * size,
        None => text::measure(MARK_NAME, size * 0.8, Weight::Medium),
    }
}

/// Premultiplied pixels.
struct Canvas {
    w: usize,
    h: usize,
    px: Vec<[f32; 4]>,
}

impl Canvas {
    fn blend(&mut self, x: i32, y: i32, rgb: [u8; 3], a: f32) {
        if x < 0 || y < 0 || x as usize >= self.w || y as usize >= self.h || a <= 0.0 {
            return;
        }
        let p = &mut self.px[y as usize * self.w + x as usize];
        let keep = 1.0 - a;
        for n in 0..3 {
            p[n] = f32::from(rgb[n]) / 255.0 * a + p[n] * keep;
        }
        p[3] = a + p[3] * keep;
    }
}

/// The signed distance from `(px, py)` to the rounded rectangle (negative inside).
fn sdf(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let r = r.min(w / 2.0).min(h / 2.0);
    let (qx, qy) = ((px - cx).abs() - (w / 2.0 - r), (py - cy).abs() - (h / 2.0 - r));
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn cover(d: f32) -> f32 {
    (0.5 - d).clamp(0.0, 1.0)
}

/// The sheet drawn at `ui` pixels for one of its own: its size, and its pixels as straight RGBA. The panel's
/// body has `bg_alpha` (the share of it that covers the frame); the texts and the bars are solid.
pub fn raster(sheet: &Sheet, ui: f32, bg_alpha: f32) -> (u32, u32, Vec<[u8; 4]>) {
    let (w, h) = ((sheet.width * ui).ceil().max(1.0) as usize, (sheet.height * ui).ceil().max(1.0) as usize);
    let mut c = Canvas { w, h, px: vec![[0.0; 4]; w * h] };
    for prim in &sheet.prims {
        match prim {
            Prim::Mark { x, y, size, rgb } => {
                let px = (size * ui).round().max(8.0) as u32;
                match mark_ink(px) {
                    Some(ink) => {
                        // The ink's left edge at `x`, the capitals' foot on the baseline `y`.
                        let (left, top) = ((x * ui).round() as i32 - ink.x0 as i32, (y * ui).round() as i32 - ink.base as i32);
                        let h = (ink.mask.len() as u32) / ink.w;
                        for gy in ink.y0.min(h)..ink.y1.min(h) {
                            for gx in ink.x0..ink.x1 {
                                let v = f32::from(ink.mask[(gy * ink.w + gx) as usize]) / 255.0;
                                c.blend(left + gx as i32, top + gy as i32, *rgb, v);
                            }
                        }
                    }
                    // Without the face: Inter, medium.
                    None => text::draw(MARK_NAME, x * ui, y * ui, size * 0.8 * ui, Weight::Medium, |gx, gy, v| c.blend(gx, gy, *rgb, v)),
                }
            }
            Prim::Round { x, y, w: pw, h: ph, r, rgb, alpha, ring, clip, panel, grad } => {
                let (x, y, pw, ph, r) = (x * ui, y * ui, pw * ui, ph * ui, r * ui);
                let ring = ring * ui;
                let a0 = if *panel { bg_alpha } else { *alpha };
                let (x0, x1) = ((x - 1.0).floor().max(0.0) as i32, ((x + pw + 1.0).ceil() as i32).min(w as i32));
                let (y0, y1) = ((y - 1.0).floor().max(0.0) as i32, ((y + ph + 1.0).ceil() as i32).min(h as i32));
                for py in y0..y1 {
                    for pxl in x0..x1 {
                        let (fx, fy) = (pxl as f32 + 0.5, py as f32 + 0.5);
                        let d = sdf(fx, fy, x, y, pw, ph, r);
                        let mut a = if ring > 0.0 { cover(d) * (d + ring + 0.5).clamp(0.0, 1.0) } else { cover(d) };
                        if let Some(k) = clip {
                            a *= cover(sdf(fx, fy, k[0] * ui, k[1] * ui, k[2] * ui, k[3] * ui, k[4] * ui));
                        }
                        if a > 0.0 {
                            let colour = match grad {
                                // 45 degrees: the colour is a function of x + y, from the top left corner to the bottom right.
                                Some([from, to]) => {
                                    let t = ((fx - x + fy - y) / (pw + ph)).clamp(0.0, 1.0);
                                    std::array::from_fn(|n| (f32::from(from[n]) + (f32::from(to[n]) - f32::from(from[n])) * t).round() as u8)
                                }
                                None => *rgb,
                            };
                            c.blend(pxl, py, colour, a * a0);
                        }
                    }
                }
            }
            Prim::Text { x, y, size, weight, rgb, s, .. } => {
                text::draw(s, x * ui, y * ui, size * ui, *weight, |gx, gy, v| c.blend(gx, gy, *rgb, v));
            }
        }
    }
    let out = c
        .px
        .iter()
        .map(|p| {
            let a = p[3];
            if a <= 0.0 {
                return [0, 0, 0, 0];
            }
            let to = |v: f32| ((v / a).clamp(0.0, 1.0) * 255.0).round() as u8;
            [to(p[0]), to(p[1]), to(p[2]), (a.clamp(0.0, 1.0) * 255.0).round() as u8]
        })
        .collect();
    (w as u32, h as u32, out)
}
