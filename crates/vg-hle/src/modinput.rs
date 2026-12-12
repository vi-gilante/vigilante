//! What a built-in mod's menu keeps from the title while it is open: the keyboard, and the
//! buttons that move a menu (the d-pad, A / cross and B / circle). Asked for every frame; it
//! lapses on its own, so a mod that stops asking (loading, a fault) never leaves the player
//! without input.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::Instant;

/// The keyboard.
pub const KEYBOARD: u32 = 1;
/// The d-pad, A and B of the pads.
pub const PAD_NAV: u32 = 2;
/// How long one asking lasts.
const LASTS_MS: u64 = 500;

static WHAT: AtomicU32 = AtomicU32::new(0);
static AT: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Keep `what` from the title for a moment from now; 0 gives everything back.
pub fn block(what: u32) {
    AT.store(now(), Ordering::Relaxed);
    WHAT.store(what, Ordering::Relaxed);
}

/// What is kept from the title now.
pub fn blocked() -> u32 {
    let what = WHAT.load(Ordering::Relaxed);
    if what == 0 || now().saturating_sub(AT.load(Ordering::Relaxed)) >= LASTS_MS {
        return 0;
    }
    what
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_for_is_blocked_until_given_back_or_left() {
        block(KEYBOARD | PAD_NAV);
        assert_eq!(blocked(), KEYBOARD | PAD_NAV);
        block(0);
        assert_eq!(blocked(), 0);
        block(KEYBOARD);
        std::thread::sleep(std::time::Duration::from_millis(LASTS_MS + 50));
        assert_eq!(blocked(), 0);
    }
}
