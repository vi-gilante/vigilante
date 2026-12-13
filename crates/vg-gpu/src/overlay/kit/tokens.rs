//! The overlay kit's design tokens: the one place the in-game overlays take a colour, a size, a gap or a font
//! role from. Nothing outside `overlay/kit/` may hold a colour literal, a font size or a face name (the lint
//! `kit::lint_tests` fails the build if one appears; `docs/ui-kit/overlay.md` says how to change a look).
//!
//! Every token is declared once with its description, by the macros below, so the generated token page
//! (`docs/ui-kit/tokens-overlay.md`, from [`table`]) can never drift from the code.

use crate::overlay::text::Weight;

/// One row of the token page.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub group: &'static str,
    pub name: &'static str,
    /// `#rrggbb` for a colour, else the number or the face.
    pub value: String,
    pub unit: &'static str,
    pub about: &'static str,
}

macro_rules! colors {
    ($( $group:literal => { $( $name:ident = [$r:literal, $g:literal, $b:literal] $about:literal; )* } )*) => {
        $( $( pub const $name: [u8; 3] = [$r, $g, $b]; )* )*
        fn color_rows(out: &mut Vec<Token>) {
            $( $( out.push(Token { group: $group, name: stringify!($name), value: format!("#{:02x}{:02x}{:02x}", $r, $g, $b), unit: "rgb", about: $about }); )* )*
        }
    };
}

macro_rules! sizes {
    ($( $group:literal => { $( $name:ident: $ty:ty = $v:expr, $unit:literal, $about:literal; )* } )*) => {
        $( $( pub const $name: $ty = $v; )* )*
        fn size_rows(out: &mut Vec<Token>) {
            $( $( out.push(Token { group: $group, name: stringify!($name), value: format!("{}", $v), unit: $unit, about: $about }); )* )*
        }
    };
}

colors! {
    "Surfaces" => {
        PLUM = [23, 18, 42] "The card body: the launcher's deep plum, see-through by the overlay's setting";
        CELL = [44, 33, 70] "A stat tile's ground";
        TRACK = [54, 42, 82] "An empty meter, bar or graph baseline";
    }
    "Border" => {
        EDGE_FROM = [255, 61, 139] "Gradient border and progress bar, top left end: pink";
        EDGE_TO = [77, 232, 255] "Gradient border and progress bar, bottom right end: cyan";
    }
    "Text" => {
        HEADING = [244, 240, 252] "The big figures";
        TEXT = [226, 220, 242] "Values and body text";
        MUTED = [146, 136, 172] "Labels, unit labels (fps, ms, %) and the version: small grey";
        MARK = [232, 226, 244] "The VIgilante wordmark";
    }
    "Accents and status" => {
        CYAN = [92, 235, 255] "Accent, fine readings, the frame-time bars";
        PINK = [255, 79, 163] "Accent, a spike, a warning";
        AMBER = [255, 184, 92] "Caution";
        RED = [255, 84, 104] "Critical";
        GREEN = [92, 255, 184] "Good, what is live, the generated frame rate";
        VIOLET = [168, 124, 255] "Secondary accent";
    }
    "Pools (classic panel rows; POOL_OTHER and POOL_FREE and POOL_UNNAMED are shared by the card)" => {
        POOL_OTHER = [136, 140, 150] "The 'smaller pools' row of the memory legend";
        POOL_STREAMED = [86, 156, 255] "Pool: streamed textures";
        POOL_TEXTURES = [255, 146, 72] "Pool: texture objects";
        POOL_COPIES = [96, 206, 124] "Pool: title memory copies";
        POOL_FED_HEAP = [236, 206, 76] "Pool: fed graphics heap";
        POOL_GEOMETRY = [184, 124, 255] "Pool: geometry pieces";
        POOL_RAY_TRACING = [255, 98, 124] "Pool: ray tracing";
        POOL_BIND = [80, 214, 214] "Pool: bind scratch, tables";
        POOL_FRAME_GEN = [244, 124, 206] "Pool: frame generation";
        POOL_SHARPEN = [140, 232, 176] "Pool: sharpening";
        POOL_UPLOAD = [168, 196, 92] "Pool: upload";
        POOL_READ_BACK = [204, 164, 126] "Pool: read back";
        POOL_DIAGNOSTICS = [164, 164, 196] "Pool: diagnostics";
        POOL_ALIAS = [226, 232, 120] "Pool: aliased memory";
        POOL_FREE = [112, 132, 162] "The layer's heaps' free space";
        POOL_UNNAMED = [84, 92, 110] "Card memory no pool names";
    }
    "Pools (v2 card legend)" => {
        CARD_POOL_STREAMED = [92, 235, 255] "Card pool swatch: streamed textures";
        CARD_POOL_TEXTURES = [168, 124, 255] "Card pool swatch: texture objects";
        CARD_POOL_COPIES = [92, 255, 184] "Card pool swatch: title memory copies";
        CARD_POOL_GEOMETRY = [236, 100, 214] "Card pool swatch: geometry pieces";
        CARD_POOL_FED_HEAP = [255, 184, 92] "Card pool swatch: fed graphics heap";
        CARD_POOL_RAY_TRACING = [255, 79, 163] "Card pool swatch: ray tracing";
        CARD_POOL_BIND = [110, 160, 255] "Card pool swatch: bind scratch, tables";
        CARD_POOL_FRAME_GEN = [244, 124, 206] "Card pool swatch: frame generation";
        CARD_POOL_SHARPEN = [140, 232, 176] "Card pool swatch: sharpening";
        CARD_POOL_UPLOAD = [168, 196, 92] "Card pool swatch: upload";
        CARD_POOL_READ_BACK = [204, 164, 126] "Card pool swatch: read back";
        CARD_POOL_DIAGNOSTICS = [164, 164, 196] "Card pool swatch: diagnostics";
        CARD_POOL_ALIAS = [226, 232, 120] "Card pool swatch: aliased memory";
    }
    "Classic panel (monospace boxes)" => {
        CLASSIC_BACKGROUND = [17, 13, 28] "A classic panel's ground";
        CLASSIC_BORDER = [58, 43, 82] "A classic panel's one-pixel line";
        CLASSIC_TITLE_BAND = [28, 21, 46] "A classic panel's title row";
        CLASSIC_SELECTED_BAND = [48, 34, 78] "A classic panel's selected row";
        CLASSIC_RULE = [42, 32, 61] "A classic panel's rule row";
        CLASSIC_MARK = [232, 226, 244] "The classic badge's ink";
        CLASSIC_ACCENT_FROM = [255, 79, 163] "The classic accent bar, left end";
        CLASSIC_ACCENT_TO = [92, 235, 255] "The classic accent bar, right end";
        CLASSIC_PROGRESS = [120, 170, 255] "The classic loader's bar";
        TONE_HEADING = [232, 226, 244] "Tone::Heading";
        TONE_TEXT = [198, 190, 218] "Tone::Text";
        TONE_DIM = [146, 136, 172] "Tone::Dim";
        TONE_VALUE = [92, 235, 255] "Tone::Value (cyan)";
        TONE_FIXED = [255, 184, 92] "Tone::Fixed (amber)";
        TONE_NOW = [92, 255, 184] "Tone::Now (mint)";
        TONE_LATER = [255, 110, 140] "Tone::Later (rose)";
        TONE_CAUTION = [236, 206, 76] "A mid-range reading in a classic panel (a ping of 60 to 120 ms): Tone::Rgb(TONE_CAUTION)";
    }
}

sizes! {
    "Card" => {
        WIDTH: f32 = 340.0, "px", "The card's width at 96 DPI";
        PAD: f32 = 14.0, "px", "Space between the card's edge and its content";
        TOP: f32 = 12.0, "px", "Space above the header";
        RADIUS: f32 = 12.0, "px", "The card's corner radius";
        EDGE_W: f32 = 1.5, "px", "The gradient border's width";
        HEADER_BASE: f32 = 25.0, "px", "The header's baseline below TOP";
        HEADER_RULE: f32 = 36.0, "px", "The cyan rule's top, below TOP";
        COMPACT_GAP: f32 = 16.0, "px", "Gap between the name and the figures of the fps-only card";
    }
    "Wordmark and version" => {
        MARK_SIZE: f32 = 31.0, "px", "The VIgilante wordmark's height (face: MARK_FACE)";
        VERSION_GAP: f32 = 5.0, "px", "Between the wordmark and the version";
        VERSION_CLEAR: f32 = 10.0, "px", "The least room kept between the version and the figures";
    }
    "Frame-time bars" => {
        GRAPH_SAMPLES: usize = 48, "bars", "Samples drawn: a bar five pixels wide and a gap of one and a half";
        GRAPH_H: f32 = 50.0, "px", "The chart's height";
    }
    "Stat tiles" => {
        CELL_H: f32 = 28.0, "px", "A tile's height";
        CELL_GAP: f32 = 6.0, "px", "Between tiles";
        CELL_RADIUS: f32 = 7.0, "px", "A tile's corner radius";
    }
    "Rows" => {
        LINE_H: f32 = 15.0, "px", "A label-value line's height";
        PAIR_GAP: f32 = 11.0, "px", "Between two pairs on a line";
        METER_LABEL_W: f32 = 46.0, "px", "The meter label column: the bar starts this far in, and ends as far from the right";
    }
    "Classic panel grid" => {
        CLASSIC_CELL_W: u32 = 12, "px", "A character cell's width (before scaling)";
        CLASSIC_GLYPH_H: u32 = 18, "px", "A glyph's height";
        CLASSIC_ROW_H: u32 = 26, "px", "A plain row's height (menu)";
        CLASSIC_TITLE_H: u32 = 34, "px", "A title row's height";
        CLASSIC_RULE_H: u32 = 12, "px", "A rule row's height";
        CLASSIC_MARGIN: u32 = 20, "px", "Around the rows (menu)";
        CLASSIC_CORNER_MARGIN: u32 = 12, "px", "Around the rows (corner panel)";
        CLASSIC_CORNER_ROW_H: u32 = 22, "px", "A plain row's height (corner panel)";
        CLASSIC_ACCENT_H: u32 = 3, "px", "The accent bar's height";
    }
}

/// The face of the wordmark (the launcher badge's).
pub const MARK_FACE: &str = "Bahnschrift SemiBold Condensed";
/// The wordmark's text.
pub const MARK_NAME: &str = "VIgilante";
/// The sizes a line of pairs is tried in, largest first.
pub const PAIR_SIZES: [f32; 3] = [10.5, 9.75, 9.0];
/// The sizes the version is tried in, largest first.
pub const VERSION_SIZES: [f32; 3] = [10.5, 9.75, 9.0];
/// A stat tile's (value size, unit size) ladder, largest first.
pub const TILE_SIZES: [(f32, f32); 3] = [(12.5, 9.5), (11.5, 9.0), (10.5, 8.5)];
/// The progress card's title sizes, largest first.
pub const TITLE_SIZES: [f32; 4] = [11.5, 10.5, 9.75, 9.0];

/// A font role: the size, weight and colour a kind of text is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Role {
    pub name: &'static str,
    pub size: f32,
    pub weight: Weight,
    pub rgb: [u8; 3],
    pub about: &'static str,
}

pub mod role {
    use super::*;

    pub const BIG_NUMBER: Role = Role { name: "BIG_NUMBER", size: 24.0, weight: Weight::Medium, rgb: HEADING, about: "The card's headline figure (fps, percent)" };
    pub const BIG_UNIT: Role = Role { name: "BIG_UNIT", size: 12.0, weight: Weight::Regular, rgb: MUTED, about: "The unit beside a big number (the percent sign)" };
    pub const BIG_EMPTY: Role = Role { name: "BIG_EMPTY", size: 24.0, weight: Weight::Medium, rgb: MUTED, about: "A big number that has no reading yet" };
    pub const GENERATED: Role = Role { name: "GENERATED", size: 12.0, weight: Weight::Medium, rgb: GREEN, about: "The generated frame rate in brackets" };
    pub const UNIT: Role = Role { name: "UNIT", size: 10.5, weight: Weight::Regular, rgb: MUTED, about: "Unit label: small grey (fps, ms)" };
    pub const SECOND_NUMBER: Role = Role { name: "SECOND_NUMBER", size: 15.0, weight: Weight::Medium, rgb: TEXT, about: "The headline's second figure (the frame time)" };
    pub const TILE_LABEL: Role = Role { name: "TILE_LABEL", size: 11.0, weight: Weight::Regular, rgb: MUTED, about: "A stat tile's name" };
    pub const METER_LABEL: Role = Role { name: "METER_LABEL", size: 11.5, weight: Weight::Medium, rgb: MUTED, about: "A meter row's label" };
    pub const METER_VALUE: Role = Role { name: "METER_VALUE", size: 12.5, weight: Weight::Medium, rgb: TEXT, about: "A meter row's percent (coloured by its fill)" };
    pub const CAPTION: Role = Role { name: "CAPTION", size: 10.0, weight: Weight::Regular, rgb: MUTED, about: "A hint line" };
    pub const SECTION: Role = Role { name: "SECTION", size: 10.0, weight: Weight::Medium, rgb: MUTED, about: "A section's small title" };
    pub const LEGEND: Role = Role { name: "LEGEND", size: 11.0, weight: Weight::Regular, rgb: TEXT, about: "A legend row's name (its value is Medium)" };
    pub const NOTE: Role = Role { name: "NOTE", size: 10.0, weight: Weight::Regular, rgb: MUTED, about: "Elapsed / remaining under the progress bar (value in TEXT)" };

    pub const ALL: [Role; 13] = [BIG_NUMBER, BIG_UNIT, BIG_EMPTY, GENERATED, UNIT, SECOND_NUMBER, TILE_LABEL, METER_LABEL, METER_VALUE, CAPTION, SECTION, LEGEND, NOTE];
}

/// Every token, for the generated page.
pub fn table() -> Vec<Token> {
    let mut out = Vec::new();
    color_rows(&mut out);
    size_rows(&mut out);
    let face = |name, value: &str, about| Token { group: "Fonts", name, value: value.to_owned(), unit: "face", about };
    out.push(face("MARK_FACE", MARK_FACE, "The wordmark's face (the launcher badge's)"));
    out.push(face("BODY", "Inter (embedded)", "Every other overlay text: Inter regular and medium"));
    for (name, list) in [("PAIR_SIZES", &PAIR_SIZES[..]), ("VERSION_SIZES", &VERSION_SIZES[..]), ("TITLE_SIZES", &TITLE_SIZES[..])] {
        out.push(Token { group: "Size ladders", name, value: format!("{list:?}"), unit: "px", about: "Tried largest first; the first that fits is used, never split" });
    }
    out.push(Token { group: "Size ladders", name: "TILE_SIZES", value: format!("{TILE_SIZES:?}"), unit: "px (value, unit)", about: "A stat tile's value and unit sizes, largest first" });
    for r in role::ALL {
        out.push(Token { group: "Font roles", name: r.name, value: format!("{} px {:?} #{:02x}{:02x}{:02x}", r.size, r.weight, r.rgb[0], r.rgb[1], r.rgb[2]), unit: "role", about: r.about });
    }
    out
}

/// The colour of a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tint {
    Text,
    Muted,
    Cyan,
    Pink,
    Amber,
    Red,
    Green,
    Violet,
}

pub fn rgb(t: Tint) -> [u8; 3] {
    match t {
        Tint::Text => TEXT,
        Tint::Muted => MUTED,
        Tint::Cyan => CYAN,
        Tint::Pink => PINK,
        Tint::Amber => AMBER,
        Tint::Red => RED,
        Tint::Green => GREEN,
        Tint::Violet => VIOLET,
    }
}
