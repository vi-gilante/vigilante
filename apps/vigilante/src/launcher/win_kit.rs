//! The launcher kit: the components every page and box of the launcher is drawn with. Pages never draw a shape or
//! choose a colour themselves: they call these (all methods of [`G`]) and read colours, radii and fonts from
//! `theme.rs`. To change how an element looks, change it here (or in `theme.rs`), run `node tools/ui-kit.mjs`
//! and commit the regenerated `docs/ui-kit/` with it (`docs/ui-kit/launcher.md`).
//!
//! | Component | Method |
//! | --- | --- |
//! | Panel | [`G::panel`], [`G::panel_hot`] |
//! | PrimaryButton (pink gradient), SecondaryButton | [`G::primary_button`], [`G::secondary_button`], [`G::button`] |
//! | Toggle (OFF / ON) | [`G::switch`] |
//! | Checkbox | [`G::checkbox`] |
//! | Field (search box, drop-down) | [`G::field`] |
//! | Chip / Pill | [`G::chip`], [`G::accent_chip`] |
//! | ValueRow control: drop-down value | [`G::dropdown_value`] |
//! | IconButton (x) | [`G::icon_button`] |
//! | List item | [`G::list_row`], [`G::list_card`] |
//! | ProgressBar | [`G::progress_bar`], [`G::progress_percent`] |
//! | Badge (NEW) | [`G::new_badge`] |
//! | SectionTitle, caption label | [`G::page_title`], [`G::caption_label`] |
//! | StatusFooter | [`G::status_footer`] |
//! | Window edge, focus row, status dot | [`G::window_edge`], [`G::focus_row`], [`G::status_dot`] |

use super::*;

/// What an [`G::icon_button`] looks like.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum IconStyle {
    /// Round, no outline (inside a search box).
    Bare,
    /// A small outlined square (on a row).
    Boxed,
}

impl G<'_> {
    /// **Panel**: a card holding rows: the title band's fill and the border.
    pub(super) fn panel(&self, r: RECT, rad: i32) {
        self.round(r, rad, Some(theme::TITLE_BAND), Some(theme::BORDER));
    }

    /// **Panel**, with the accent outline while the pointer is on it.
    pub(super) fn panel_hot(&self, r: RECT, rad: i32, hot: bool) {
        self.round(r, rad, Some(theme::TITLE_BAND), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
    }

    /// **Field**: the box of a search field, a drop-down or a text input; `hot` (hovered or focused) outlines it in
    /// the accent.
    pub(super) fn field(&self, r: RECT, rad: i32, hot: bool) {
        self.round(r, rad, Some(theme::BACKGROUND), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
    }

    /// **Chip / Pill**: a small control; `lit_fill` (chosen, hovered) fills it with the selected band, `lit_edge`
    /// outlines it in the accent.
    pub(super) fn chip(&self, r: RECT, rad: i32, lit_fill: bool, lit_edge: bool) {
        self.round(r, rad, Some(if lit_fill { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(if lit_edge { theme::ACCENT_FROM } else { theme::BORDER }));
    }

    /// **Chip**, accent-outlined at rest: a pill that offers something (an update, an override); the outline turns
    /// `hot_edge` while hovered.
    pub(super) fn accent_chip(&self, r: RECT, rad: i32, fill: Rgb, hot: bool, hot_edge: Rgb) {
        self.round(r, rad, Some(fill), Some(if hot { hot_edge } else { theme::ACCENT_FROM }));
    }

    /// **Drop-down value**: the box of a value that opens a list, with its text (accent cyan when changed, dim when
    /// the default) and its arrow (or `end`'s word).
    pub(super) fn dropdown_value(&self, r: RECT, hot: bool, text: &str, changed: bool, end: &str) {
        self.field(r, theme::radius::CONTROL, hot);
        let inner = RECT { left: r.left + self.s(14), right: r.right - self.s(34), ..r };
        self.line(inner, self.f.body, text, if changed { theme::VALUE } else { theme::DIM }, 0);
        self.line(RECT { right: r.right - self.s(12), ..r }, self.f.small, end, theme::DIM, DT_RIGHT);
    }

    /// **IconButton**: a glyph (the cross) in a small round or outlined control.
    pub(super) fn icon_button(&self, r: RECT, glyph: &str, style: IconStyle, hot: bool) {
        match style {
            IconStyle::Bare => self.round(r, theme::radius::ROUND_ICON, Some(if hot { theme::SELECTED_BAND } else { theme::TITLE_BAND }), None),
            IconStyle::Boxed => self.round(r, theme::radius::CONTROL, Some(if hot { theme::SELECTED_BAND } else { theme::BACKGROUND }), Some(theme::BORDER)),
        }
        self.line(r, self.f.bold, glyph, theme::MARK, DT_CENTER);
    }

    /// **Toggle**: an OFF | ON switch in `sw`; the chosen half is lit in the accent gradient. Not `enabled`: nothing
    /// lit, both words dim. Returns the two halves (OFF, ON), where the page puts its click places.
    pub(super) fn switch(&self, sw: RECT, on: bool, enabled: bool) -> (RECT, RECT) {
        self.round(sw, theme::radius::CONTROL, Some(theme::BACKGROUND), Some(theme::BORDER));
        let half = (sw.right - sw.left) / 2;
        let (l, r) = (RECT { right: sw.left + half, ..sw }, RECT { left: sw.left + half, ..sw });
        let lit = if on { r } else { l };
        if enabled {
            self.grad_round(RECT { left: lit.left + 2, top: lit.top + 2, right: lit.right - 2, bottom: lit.bottom - 2 }, theme::radius::SWITCH_LIT, theme::ACCENT_FROM, theme::ACCENT_MID);
        }
        let ink = |this: bool| if enabled && this { theme::WHITE } else { theme::DIM };
        self.line(l, self.f.bold, "OFF", ink(!on), DT_CENTER);
        self.line(r, self.f.bold, "ON", ink(on), DT_CENTER);
        (l, r)
    }

    /// **Checkbox**: the box in `bx`, ticked with the accent gradient when `on`.
    pub(super) fn checkbox(&self, bx: RECT, on: bool, hot: bool) {
        self.round(bx, theme::radius::TINY, Some(theme::BACKGROUND), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
        if on {
            self.grad_round(RECT { left: bx.left + 3, top: bx.top + 3, right: bx.right - 3, bottom: bx.bottom - 3 }, theme::radius::CHECK_LIT, theme::ACCENT_FROM, theme::ACCENT_MID);
        }
    }

    /// **List item** of a sidebar: nothing at rest, a band when hovered, the chosen one with the accent stripe.
    pub(super) fn list_row(&self, r: RECT, on: bool, hot: bool) {
        if on || hot {
            let fill = if on { theme::SELECTED_BAND } else { theme::TITLE_BAND };
            self.item(r, theme::radius::CONTROL, fill, fill);
        }
        if on {
            self.stripe(r);
        }
    }

    /// **List item** as a card: always a band and an outline (the accent when hovered); the chosen one has the stripe.
    pub(super) fn list_card(&self, r: RECT, on: bool, hot: bool) {
        self.item(r, theme::radius::CONTROL, if on { theme::SELECTED_BAND } else { theme::TITLE_BAND }, if hot { theme::ACCENT_FROM } else { theme::BORDER });
        if on {
            self.stripe(r);
        }
    }

    /// **Window edge**: the one-pixel outline of a window (`r` is its last pixels, right and bottom included).
    pub(super) fn window_edge(&self, r: RECT) {
        self.round(r, 0, None, Some(theme::BORDER));
    }

    /// **Focus row**: the wash behind the row that has the keyboard focus.
    pub(super) fn focus_row(&self, row: RECT) {
        self.round(row, theme::radius::CONTROL, Some(theme::FOCUS_ROW), None);
    }

    /// **Status dot**: a small filled dot (`rad` is half its size).
    pub(super) fn status_dot(&self, r: RECT, rad: i32, c: Rgb) {
        self.round(r, rad, Some(c), None);
    }

    /// **Row card**: a row of a long list: the chosen / set ones on the selected band, the accent outline when hovered.
    pub(super) fn row_card(&self, r: RECT, lit: bool, hot: bool) {
        self.round(r, theme::radius::CONTROL, Some(if lit { theme::SELECTED_BAND } else { theme::TITLE_BAND }), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
    }

    /// **ProgressBar**: a dark track and the pink-to-cyan fill of `frac` (0 to 1; nothing drawn while the fill would be
    /// narrower than its rounded end).
    pub(super) fn progress_bar(&self, track: RECT, frac: f32) {
        self.round(track, theme::radius::BAR, Some(theme::TITLE_BAND), Some(theme::BORDER));
        let width = ((track.right - track.left) as f32 * frac) as i32;
        if width > self.s(10) {
            self.grad_round(RECT { right: track.left + width, ..track }, theme::radius::BAR, theme::ACCENT_FROM, theme::ACCENT_TO);
        }
    }

    /// **ProgressBar**, not knowing how far: a piece of the fill from `left`, `piece` wide, over the track.
    pub(super) fn progress_piece(&self, track: RECT, left: i32, piece: i32) {
        self.grad_round(RECT { left, right: left + piece, ..track }, theme::radius::BAR, theme::ACCENT_FROM, theme::ACCENT_TO);
    }

    /// **ProgressBar**'s percent at its right.
    pub(super) fn progress_percent(&self, r: RECT, frac: f32) {
        self.line(r, self.f.bold, &format!("{}%", (frac * 100.0).round() as i32), theme::VALUE, DT_RIGHT);
    }

    /// **Badge**: the small pink pill "NEW".
    pub(super) fn new_badge(&self, pill: RECT) {
        self.grad_round(pill, theme::radius::BAR, theme::ACCENT_FROM, theme::ACCENT_MID);
        self.line(pill, self.f.small, "NEW", theme::WHITE, DT_CENTER);
    }

    /// **SectionTitle**: a page's title in the accent pink.
    pub(super) fn page_title(&self, r: RECT, text: &str) {
        self.line(r, self.f.title, text, theme::ACCENT_FROM, 0);
    }

    /// A small accent caption (`HELP`, a panel's heading): the text is translated and upper-cased.
    pub(super) fn caption_label(&self, r: RECT, text: &str) {
        self.line(r, self.f.small, &super::super::i18n::tr(text).to_uppercase(), theme::ACCENT_FROM, 0);
    }

    /// **PrimaryButton**: the pink gradient pill with white bold words; lighter under the pointer.
    pub(super) fn primary_button(&self, r: RECT, label: &str, hot: bool) {
        let (c1, c2) = if hot {
            (theme::mix(theme::ACCENT_FROM, theme::WHITE, 0.15), theme::mix(theme::ACCENT_MID, theme::WHITE, 0.1))
        } else {
            (theme::ACCENT_FROM, theme::ACCENT_MID)
        };
        self.grad_round(r, theme::radius::CONTROL, c1, c2);
        self.line(r, self.f.bold, label, theme::WHITE, DT_CENTER);
    }

    /// **SecondaryButton**: the outlined pill; the outline turns pink under the pointer; dim words when disabled.
    pub(super) fn secondary_button(&self, r: RECT, label: &str, hot: bool, enabled: bool) {
        self.round(r, theme::radius::CONTROL, Some(if hot { theme::SELECTED_BAND } else { theme::TITLE_BAND }), Some(if hot { theme::ACCENT_FROM } else { theme::BORDER }));
        self.line(r, self.f.body, label, if enabled { theme::MARK } else { theme::DIM }, DT_CENTER);
    }

    /// A pill button; the accent one is the primary (pink), the other secondary. A disabled accent button is drawn
    /// secondary. Enabled ones register their click place.
    pub(super) fn button(&mut self, r: RECT, label: &str, a: Action, accent: bool, enabled: bool) {
        let hot = enabled && self.hovered(a);
        if accent && enabled {
            self.primary_button(r, label, hot);
        } else {
            self.secondary_button(r, label, hot, enabled);
        }
        if enabled {
            self.hit(r, a);
        }
    }

    /// **StatusFooter**: the strip at the window's foot: a status dot and line (mint when fine, amber otherwise), the
    /// title's path (clicking it browses), and the LAUNCH button.
    pub(super) fn status_footer(&mut self, status: &str, ok: bool, title: &str, ready: bool) {
        self.status_footer_at(H - FOOT, status, ok, title, ready);
    }

    /// [`G::status_footer`] with its top at `y` (the window's foot, or the top of a picture of it).
    pub(super) fn status_footer_at(&mut self, y: i32, status: &str, ok: bool, title: &str, ready: bool) {
        self.status_footer_with(y, status, ok, title, ("LAUNCH", Action::Launch, ready));
    }

    /// [`G::status_footer_at`] with its big button given: its label, its action, and whether it can be pressed
    /// (a running Server/Online server swaps LAUNCH for STOP SERVER).
    pub(super) fn status_footer_with(&mut self, y: i32, status: &str, ok: bool, title: &str, big: (&str, Action, bool)) {
        self.fill(self.r(1, y, W - 2, FOOT - 1), theme::TITLE_BAND);
        self.fill(self.r(1, y, W - 2, 1), theme::RULE);
        let c = if ok { theme::NOW } else { theme::FIXED };
        self.status_dot(self.r(28, y + 20, 10, 10), theme::radius::DOT, c);
        self.line(self.r(48, y + 12, 600, 26), self.f.bold, status, c, 0);
        let shown = if title.is_empty() { "No title chosen. Click to browse.".to_owned() } else { format!("Title: {title}") };
        let r = self.r(28, y + 42, 700, 24);
        self.line(r, self.f.small, &shown, if self.hovered(Action::Browse) { theme::MARK } else { theme::DIM }, 0);
        self.hit(r, Action::Browse);
        self.button(self.r(W - 28 - 270, y + 16, 270, 54), big.0, big.1, true, big.2);
    }
}
