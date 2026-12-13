//! The overlay kit: the one source of truth for how the in-game overlays look (the F3 performance card, the
//! start-up loading card, and the classic monospace panels: net panel, server-link boxes, menus).
//!
//! * [`tokens`]: every colour, size, gap, font role and size ladder, declared once with its description.
//! * [`Pen`] (`pen.rs`): the components, one method each (card, header with wordmark, version and big numbers,
//!   label-value rows, bar chart, stat tiles, meter row, stacked bar with legend, progress bar, caption, badge).
//! * [`raster`] (`raster.rs`): the primitives a component emits and the code that draws them into pixels.
//! * [`classic`]: the same for the classic monospace panel (mono rows, banner / toast boxes).
//!
//! Rules (`AGENTS.md`, "UI kit"): overlay UI uses only these components and tokens; nothing outside this folder
//! holds a colour literal, a font size or a face name (the test `lint_tests` fails on one); to change a look change
//! the kit, run `node tools/ui-kit.mjs`, and commit the regenerated `docs/ui-kit/` in the same commit.

#[allow(dead_code)] // builders for the panels of other branches' callers; the stories draw them
pub mod classic;
pub mod pen;
pub mod raster;
pub mod tokens;

#[allow(unused_imports)]
pub use pen::{FIGURE_GAP, PERCENT_GAP, PING_SPIKE_MS, Pair, Pen, Seg, format_bytes, ms_text, ping_tint, version_text};
#[allow(unused_imports)]
pub(crate) use pen::{fps_text, pct_text, run_width, version_size};
#[cfg(test)]
pub(crate) use raster::mark_width;
#[allow(unused_imports)]
pub use raster::{Prim, Sheet, raster};
pub use tokens::{Tint, role};

#[cfg(test)]
mod lint;
#[cfg(test)]
mod stories;
