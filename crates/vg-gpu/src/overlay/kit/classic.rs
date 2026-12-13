//! The classic monospace panel's components: the panel the net graph, the server-link boxes, the menus and the
//! mod notices are made of (`overlay.rs` `Panel`: rows of spans on a character grid, in the bitmap font).
//!
//! Callers build panels only through these functions, so a colour, a column rule or a row shape is changed once.
//! Colours are the `TONE_*` tokens ([`super::tokens`]) reached through [`Tone`]; nothing here (or in a caller) holds
//! an RGB literal.

use super::tokens::TONE_CAUTION;
use crate::overlay::{Band, Panel, Row, Span, Tone};

/// A span of text at a column.
pub fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

/// A span ending at the right edge of a `columns`-wide panel.
pub fn right(columns: u16, text: impl Into<String>, tone: Tone) -> Span {
    let text = text.into();
    span(columns.saturating_sub(vg_core::i18n::display_width(&text) as u16), text, tone)
}

/// **Mono row**: a dim label at the left, the value at the right.
pub fn line(columns: u16, label: &str, value: impl Into<String>, tone: Tone) -> Row {
    Row { band: Band::Plain, spans: vec![span(0, label, Tone::Dim), right(columns, value, tone)] }
}

/// **Mono headline**: a big figure (two rows high), its unit words beside it, and a value at the right.
pub fn headline(columns: u16, big: &str, unit: &str, side: Option<(String, Tone)>) -> Row {
    let after = (big.chars().count() * 2 + 1) as u16;
    let mut spans = vec![span(0, big, Tone::Heading), span(after, unit, Tone::Dim)];
    if let Some((text, tone)) = side {
        spans.push(right(columns, text, tone));
    }
    Row { band: Band::Head, spans }
}

/// A mono bar graph row: each bar's height (255 the row's) and tone.
pub fn bars(bars: Vec<(u8, Tone)>) -> Row {
    Row { band: Band::Bars(bars), spans: Vec::new() }
}

/// **Mono panel**: rows on a `columns`-wide grid.
pub fn mono_panel(columns: u16, rows: Vec<Row>) -> Panel {
    Panel { columns, rows }
}

/// The tone of a ping (ms): cyan to 60, caution to 120, amber above.
pub fn ping_tone(ms: f32) -> Tone {
    if ms <= 60.0 {
        Tone::Value
    } else if ms <= 120.0 {
        Tone::Rgb(TONE_CAUTION)
    } else {
        Tone::Fixed
    }
}

/// **Banner / toast**: one boxed line, a title in the body tone and an animated tail (dots) in the value tone,
/// e.g. "Waiting to connect to server ..." (`step` moves the dots) or a plain notice (`tail` empty).
pub fn banner(title: &str, tail: &str) -> Panel {
    let width = vg_core::i18n::display_width(title) as u16;
    let mut spans = vec![span(0, title, Tone::Text)];
    if !tail.is_empty() {
        spans.push(span(width + 1, tail, Tone::Value));
    }
    let columns = width + 1 + vg_core::i18n::display_width(tail) as u16;
    Panel { columns: columns.max(width), rows: vec![Row { band: Band::Plain, spans }] }
}

/// The dots of a waiting banner at `step`: one to three, then back.
pub fn dots(step: u64) -> &'static str {
    ["", ".", "..", "..."][(step % 4) as usize]
}
