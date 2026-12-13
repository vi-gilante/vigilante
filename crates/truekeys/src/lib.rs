//! truekeys: native keyboard and mouse for the game, built into VIgilante.
//!
//! Ported from TrueKeys 0.1.6 by the truekeys contributors
//! (https://github.com/FiveNine/truekeys), MIT licence (`LICENSE` beside this crate). Upstream
//! installs as a stand-in DLL in the game's folder; here the layer calls [`install`] itself,
//! before any game code runs:
//!
//! - keycaps in prompts and the icon library, from start-up ([`glyphs`]);
//! - the controls (truekeys-controls, built on truekeys-host), started on the game's first UI
//!   file lookup: a game thread, after the game's own start-up code has filled its tables.
//!
//! Settings are `truekeys.ini` in the folder given to [`install`]. Nothing else is written there,
//! and nothing about keys or the mouse is logged.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

#[path = "../../truekeys-controls/src/config.rs"]
#[allow(dead_code)]
mod config;
mod glyphs;
mod icons;
pub mod layouts;

use truekeys_host::{fs, hook, hooks, lock, log, sys, win};

pub use truekeys_controls::{active, cursor_wanted, set_suspended, Overrides};

/// Installs the hooks into the mapped game image at `image_base`. `dir` is where `truekeys.ini`
/// is kept. False when the image is not one the hooks fit, so nothing will start.
///
/// # Safety
/// `image_base` is the supported game build, mapped, with none of its code running yet.
pub unsafe fn install(image_base: usize, dir: &[u16], keycaps: bool, overrides: Overrides) -> bool {
    if !hooks::set_game_base(image_base) {
        return false;
    }
    sys::set_dir(dir);
    truekeys_host::unbound::set_enabled(overrides.log_unbound);
    truekeys_controls::set_overrides(overrides);
    // SAFETY: the mapped supported image; every site's bytes are checked first.
    unsafe { glyphs::install(image_base, keycaps) }
}

/// The exit summary of the actions the game asked for that no key drives (empty unless
/// `Overrides::log_unbound` was set).
pub fn unbound_summary() -> alloc::vec::Vec<alloc::string::String> {
    truekeys_host::unbound::summary()
}

/// Starts the controls (once; from the glyph hooks, on a game thread).
pub(crate) fn start_controls() {
    if truekeys_controls::runtime::start() {
        log::info(format_args!("controls: started"));
    }
}

#[cfg(test)]
mod tests {
    /// The built icon library is a whole movie: its length field and every tag add up.
    #[test]
    fn icon_library_is_a_whole_movie() {
        let b: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/input_icons_truekeys.gfx"));
        assert_eq!(&b[..3], b"GFX");
        assert_eq!(u32::from_le_bytes([b[4], b[5], b[6], b[7]]) as usize, b.len());
        // The stage rectangle (5 bits of field width, four fields), frame rate and count.
        let mut at = 8 + (5 + 4 * (b[8] >> 3) as usize).div_ceil(8) + 4;
        let (mut bitmaps, mut last) = (0, u16::MAX);
        while at < b.len() {
            let head = u16::from_le_bytes([b[at], b[at + 1]]);
            at += 2;
            let mut len = (head & 0x3F) as usize;
            if len == 0x3F {
                len = u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]) as usize;
                at += 4;
            }
            last = head >> 6;
            bitmaps += usize::from(last == 36);
            at += len;
        }
        assert_eq!((at, last), (b.len(), 0));
        // 20 pad icons, 18 stick icons, 3 combined ones and the keycaps.
        assert_eq!(bitmaps, 20 + 18 + 3 + crate::glyphs::keycap_count());
    }
}
