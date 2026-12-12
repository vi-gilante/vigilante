//! The title's depth of field at a chosen strength (`VIGILANTE_DOF`, `VIGILANTE_DOF`, 0 to 100; the
//! `depth_of_field` option of the menu over the game). Off unless asked: a translation is then
//! the same as without this module.
//!
//! The programs that need a pixel's circle of confusion work it out inline and end with a clamp
//! to 23 pixels, `v_med3_f32 coc, x, low, 23.0`, `low` being -23.0 (`s_mov_b32 low, -23.0`
//! earlier) or, where one side only is wanted, 0. The clamp and the list of program names are
//! from Darner (`darner-shader` `emit/postfx.rs`, commit 4da8932c by theforgotten669,
//! GPL-3.0-or-later), which makes the result 0. Here the result is multiplied by a user-data
//! dword the host fills ([`super::shader::USER_DOF`]), so the strength changes while the title
//! runs: 100 leaves the circle of confusion as it is, 0 is all in focus.
//!
//! Whether programs are translated with the multiplication is decided once, at the first
//! program: later changes of the strength reach only programs made with it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::gfx10;
use crate::native::{HwStage, NativeProgram};

static ASKED: AtomicBool = AtomicBool::new(false);
static ARMED: OnceLock<bool> = OnceLock::new();
/// The strength as the f32 the shaders multiply by.
static SCALE: AtomicU32 = AtomicU32::new(0x3f80_0000);

fn percent(text: &str) -> Option<f64> {
    let t = text.trim();
    if t.eq_ignore_ascii_case("off") {
        return Some(0.0);
    }
    t.trim_end_matches('%').trim().parse::<f64>().ok().filter(|v| (0.0..=100.0).contains(v))
}

/// The strength asked, in percent (`None`: not set, the title's own picture).
pub fn ask(value: Option<f64>) {
    if value.is_some() {
        ASKED.store(true, Ordering::Release);
    }
    let scale = (value.unwrap_or(100.0).clamp(0.0, 100.0) / 100.0) as f32;
    SCALE.store(scale.to_bits(), Ordering::Release);
}

/// The dword the host gives a program translated with the multiplication.
pub fn scale_bits() -> u32 {
    SCALE.load(Ordering::Acquire)
}

/// Whether programs are translated with the multiplication: settled at the first call.
pub fn armed() -> bool {
    #[cfg(test)]
    if let Some(on) = TEST_ARMED.get() {
        return on;
    }
    *ARMED.get_or_init(|| {
        let env = std::env::var("VIGILANTE_DOF").ok().and_then(|v| percent(&v));
        if let Some(v) = env.filter(|_| !ASKED.load(Ordering::Acquire)) {
            ask(Some(v));
        }
        env.is_some() || ASKED.load(Ordering::Acquire)
    })
}

/// Whether a strength chosen now only takes effect at the next start: programs have been
/// translated without the multiplication.
pub fn waits_for_restart() -> bool {
    ARMED.get() == Some(&false)
}

#[cfg(test)]
thread_local! {
    pub(super) static TEST_ARMED: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

const MAX: u32 = 0x41b8_0000; // 23.0
const MIN: u32 = 0xc1b8_0000; // -23.0
const LITERAL: u32 = 0xff;
const ZERO: u32 = 0x80; // the inline constant 0

/// The byte offsets of the circle-of-confusion clamps in `code`.
fn clamps(code: &[u8]) -> Vec<usize> {
    let Ok(insns) = gfx10::decode(code) else {
        return Vec::new();
    };
    let mut lows: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for i in &insns {
        match *i.words.as_slice() {
            // s_mov_b32 s<d>, -23.0
            [w, MIN] if w & 0xff80_ffff == 0xbe80_03ff => lows.push((w >> 16) & 0x7f),
            // v_med3_f32, no abs, clamp or output modifiers
            [w0, w1, MAX] if w0 >> 8 == 0x00d5_5700 && w1 >> 27 == 0 => {
                let (low, high) = ((w1 >> 9) & 0x1ff, (w1 >> 18) & 0x1ff);
                if high == LITERAL && (low == ZERO || lows.contains(&low)) {
                    out.push(i.offset);
                }
            }
            _ => {}
        }
    }
    out
}

/// The clamps of `container`'s program `native` that take the strength: none for a program
/// not named like a depth of field one.
pub(super) fn sites(container: &[u8], native: &NativeProgram) -> Vec<usize> {
    const NAMES: [&[u8]; 5] = [b"CoC", b"DOF", b"Composite", b"TileDownsample", b"Downsample8x8"];
    if !matches!(native.stage, HwStage::Ps | HwStage::Cs)
        || container.len() > 16_384
        || !NAMES.iter().any(|n| container.windows(n.len()).any(|w| w == *n))
    {
        return Vec::new();
    }
    clamps(&native.code)
}

thread_local! {
    /// The sites of the program this thread is translating.
    static SITES: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Gives the lowering on this thread the sites of `container`'s program, until dropped.
pub(super) fn translating(container: &[u8], native: &NativeProgram) -> Translating {
    let found = if armed() { sites(container, native) } else { Vec::new() };
    Translating(SITES.with(|s| s.replace(found)))
}

/// The sites that held before [`translating`], put back when this goes.
pub(super) struct Translating(Vec<usize>);

impl Drop for Translating {
    fn drop(&mut self) {
        let before = std::mem::take(&mut self.0);
        SITES.with(|s| *s.borrow_mut() = before);
    }
}

/// Whether the instruction at `offset` of the program being translated is one of the clamps.
pub(super) fn here(offset: usize) -> bool {
    SITES.with(|s| s.borrow().contains(&offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words as a program: ended by `s_endpgm`.
    fn bytes(words: &[u32]) -> Vec<u8> {
        words.iter().chain(&[0xbf81_0000]).flat_map(|w| w.to_le_bytes()).collect()
    }

    /// `v_med3_f32 v0, v1, <low>, 23.0` as the title encodes it.
    fn med3(low: u32) -> [u32; 3] {
        [0xd557_0000, 0x101 | low << 9 | LITERAL << 18, MAX]
    }

    #[test]
    fn finds_the_clamp_to_zero_and_to_minus_23() {
        let one_side = bytes(&med3(ZERO));
        assert_eq!(clamps(&one_side), vec![0]);
        // s_mov_b32 s4, -23.0 and a clamp whose low bound is s4.
        let mut both = vec![0xbe84_03ff, MIN];
        both.extend(med3(4));
        assert_eq!(clamps(&bytes(&both)), vec![8]);
        // Another low bound is not the clamp looked for.
        assert!(clamps(&bytes(&med3(5))).is_empty());
    }

    #[test]
    fn percent_takes_numbers_and_off() {
        assert_eq!(percent("off"), Some(0.0));
        assert_eq!(percent(" 50% "), Some(50.0));
        assert_eq!(percent("101"), None);
        assert_eq!(percent(""), None);
    }
}
