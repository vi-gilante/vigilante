//! The VIgilante name in the output's top left corner, on top of the performance panel
//! ([`super::perf`]) or alone while that is hidden. Off from the start (the performance card, which is on, carries
//! the name); shown at the start only with `VIGILANTE_WORDMARK=1` (or the F1 menu's file says so, which
//! `vigilante run` turns into it). F2 and the F1 menu switch it (`vg_hle`).
//!
//! Drawn once per output into a buffer of its own, so a present copies a small picture and does
//! nothing else. It does not count as a panel for the card's clock
//! ([`super::shown_besides_label`]).

use std::sync::atomic::{AtomicBool, Ordering};

use super::{Look, Panel, Picture, Place};

/// The launcher's wordmark: its text, face and colour (`apps/vigilante` `launcher/theme.rs`).
use super::kit::tokens::{MARK_FACE as FACE, MARK_NAME as NAME};
/// The face's height, and the room around the text, before scaling: as tall as the performance
/// panel's large frame rate, and starting at its text's left edge.
const SIZE: u32 = 36;
const SIDE: u32 = 12;
const PAD: u32 = 2;

static ON: AtomicBool = AtomicBool::new(false);

/// Whether the label is shown.
pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Shows or hides the label from the next present on.
pub fn set(on: bool) {
    ON.store(on, Ordering::Relaxed);
    if on {
        super::put(Place::Label, Panel { columns: 0, rows: Vec::new() });
    } else {
        super::take_away(Place::Label);
    }
}

/// The label as the run starts: hidden unless the variable asks for it.
pub fn start() {
    set(wanted(std::env::var("VIGILANTE_WORDMARK").ok().as_deref()));
}

fn wanted(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

/// The label drawn at `look`'s scale: the panels' ground and accent bar, the name antialiased on
/// it. With no such font to draw with, the panels' own letters.
pub(super) fn picture(look: Look) -> Picture {
    let Some((text_w, text_h, mask)) = super::font::rasterize_line(NAME, FACE, look.px(SIZE).max(8)) else {
        let row = super::Row {
            band: super::Band::Plain,
            spans: vec![super::Span { column: 0, text: NAME.into(), tone: super::Tone::Heading }],
        };
        return super::raster(&Panel { columns: NAME.len() as u16, rows: vec![row] }, look);
    };
    let (side, above, below) = (look.px(SIDE), look.px(super::ACCENT_H + PAD), look.px(PAD));
    let (width, height) = (text_w + 2 * side, text_h + above + below);
    let mut pixels = vec![super::BACKGROUND; (width * height) as usize];
    for y in 0..text_h {
        for x in 0..text_w {
            let cover = f32::from(mask[(y * text_w + x) as usize]) / 255.0;
            let at = ((y + above) * width + x + side) as usize;
            pixels[at] = std::array::from_fn(|n| {
                let under = f32::from(super::BACKGROUND[n]);
                (under + (f32::from(super::MARK[n]) - under) * cover).round() as u8
            });
        }
    }
    super::accent_bar(&mut pixels, width, height, look.px(super::ACCENT_H));
    Picture { width, height, pixels, rgba: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_is_off_unless_asked_for() {
        assert!(!wanted(None));
        assert!(!wanted(Some("")));
        for no in ["0", "off", " False ", "NO"] {
            assert!(!wanted(Some(no)), "{no}");
        }
        for yes in ["1", "on", " True ", "YES"] {
            assert!(wanted(Some(yes)), "{yes}");
        }
    }

    #[test]
    fn the_name_is_drawn_smoothly_and_grows_with_the_scale() {
        let small = picture(Look::corner(0.75));
        let large = picture(Look::corner(1.5));
        assert!(large.width > small.width * 3 / 2 && large.height > small.height * 3 / 2);
        // Between the ground and the text's colour: antialiased edges.
        let smoothed = large.pixels.iter().skip((large.width * large.height / 3) as usize).any(|p| {
            p[0] > super::super::BACKGROUND[0] + 20 && p[0] < super::super::MARK[0] - 20
        });
        assert!(smoothed);
    }

    /// The label over the performance panel's first row, as a picture to look at:
    /// `VIGILANTE_PREVIEW_PPM=<file> cargo test -p vg-gpu wordmark_preview -- --ignored`.
    #[test]
    #[ignore = "writes a preview file"]
    fn wordmark_preview() {
        use super::super::{Band, Row, Span, Tone};
        let Ok(path) = std::env::var("VIGILANTE_PREVIEW_PPM") else { return };
        let look = Look::corner(1.5);
        let span = |column, text: &str, tone| Span { column, text: text.into(), tone };
        let head = Row { band: Band::Head, spans: vec![span(0, "32", Tone::Heading), span(5, "fps", Tone::Dim), span(23, "31.3 ms", Tone::Value)] };
        let low = Row { band: Band::Plain, spans: vec![span(0, "1% low", Tone::Dim), span(14, " 17 fps   59.9 ms", Tone::Value)] };
        let counter = super::super::raster(&Panel { columns: 31, rows: vec![head, low] }, look);
        let label = picture(look);
        let inset = look.px(16);
        let (w, h) = (counter.width + 2 * inset, label.height + counter.height + 2 * inset);
        let mut out = vec![[150u8, 168, 190]; (w * h) as usize];
        for (from, top) in [(&label, inset), (&counter, inset + label.height)] {
            for y in 0..from.height {
                let (a, b) = ((y * from.width) as usize, ((y + 1) * from.width) as usize);
                let at = ((y + top) * w + inset) as usize;
                out[at..at + from.width as usize].copy_from_slice(&from.pixels[a..b]);
            }
        }
        let mut file = format!("P6\n{w} {h}\n255\n").into_bytes();
        file.extend(out.iter().flatten());
        std::fs::write(path, file).unwrap();
    }
}
