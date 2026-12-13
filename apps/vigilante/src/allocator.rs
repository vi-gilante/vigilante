//! The process allocator, and the option to run on mimalloc instead of the Windows heap.
//!
//! Without the `mimalloc` cargo feature (the default) nothing here is compiled but [`name`], and the
//! process allocates from the system as always. A build with `--features mimalloc` carries mimalloc
//! (MIT licence, from crates.io through cargo) beside the system allocator and picks one **once, at
//! the process's first allocation**, from `VIGILANTE_MIMALLOC`: `1`, `on`, `true` or `yes` is mimalloc,
//! anything else the system's. One decision for the whole run is what makes it safe: a block must be
//! freed by the allocator that made it, so the choice can never change after the first block. The
//! variable is read with a plain Windows call into a stack buffer, because reading it through `std`
//! would allocate.
//!
//! The choice is in the log: `allocator: mimalloc` or `allocator: system ...` (at the start of a run).

/// Whether a value of `VIGILANTE_MIMALLOC` (UTF-16, as the system gives it) asks for mimalloc: `1`, `on`,
/// `true` or `yes` in any case, spaces around ignored. It must not allocate: it runs inside the allocator.
#[cfg_attr(not(feature = "mimalloc"), allow(dead_code))]
fn asks_for_mimalloc(value: &[u16]) -> bool {
    let is_space = |c: &u16| *c == u16::from(b' ') || *c == u16::from(b'\t');
    let start = value.iter().position(|c| !is_space(c)).unwrap_or(value.len());
    let end = value.iter().rposition(|c| !is_space(c)).map_or(start, |i| i + 1);
    let word = &value[start..end];
    let same = |text: &str| {
        word.len() == text.len() && word.iter().zip(text.bytes()).all(|(&w, t)| w < 128 && (w as u8).eq_ignore_ascii_case(&t))
    };
    ["1", "on", "true", "yes"].iter().any(|w| same(w))
}

#[cfg(all(feature = "mimalloc", feature = "diagnostics"))]
compile_error!("the mimalloc feature cannot be combined with diagnostics: that build counts allocations with an allocator of its own");

#[cfg(feature = "mimalloc")]
mod chosen {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

    /// 0: not decided yet, 1: the system's allocator, 2: mimalloc.
    static MODE: AtomicU8 = AtomicU8::new(0);

    /// `VIGILANTE_MIMALLOC\0` as UTF-16.
    const NAME: [u16; 19] = {
        let ascii = b"VIGILANTE_MIMALLOC\0";
        let mut wide = [0u16; 19];
        let mut i = 0;
        while i < 19 {
            wide[i] = ascii[i] as u16;
            i += 1;
        }
        wide
    };

    #[cold]
    fn decide() -> u8 {
        let mut value = [0u16; 16];
        // SAFETY: a name ending in NUL and a buffer of the length given; the call does not allocate.
        let n = unsafe {
            windows_sys::Win32::System::Environment::GetEnvironmentVariableW(NAME.as_ptr(), value.as_mut_ptr(), value.len() as u32)
        } as usize;
        let mode = if n > 0 && n < value.len() && super::asks_for_mimalloc(&value[..n]) { 2 } else { 1 };
        // (Every thread that gets here reads the same environment, so every one stores the same value.)
        MODE.store(mode, Relaxed);
        mode
    }

    #[inline]
    fn mode() -> u8 {
        match MODE.load(Relaxed) {
            0 => decide(),
            mode => mode,
        }
    }

    pub(super) fn name() -> &'static str {
        if mode() == 2 { "mimalloc" } else { "system (the Windows heap; this build has mimalloc, VIGILANTE_MIMALLOC is not 1)" }
    }

    static MIMALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

    struct Chosen;

    // SAFETY: every call goes to one of two allocators, the same one for the whole run (the mode
    // never changes after the first allocation), so a block is freed by the allocator that made it.
    unsafe impl GlobalAlloc for Chosen {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            // SAFETY: the caller's contract, passed on.
            unsafe { if mode() == 2 { MIMALLOC.alloc(layout) } else { System.alloc(layout) } }
        }
        unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
            // SAFETY: as above.
            unsafe { if mode() == 2 { MIMALLOC.alloc_zeroed(layout) } else { System.alloc_zeroed(layout) } }
        }
        unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
            // SAFETY: as above.
            unsafe { if mode() == 2 { MIMALLOC.dealloc(at, layout) } else { System.dealloc(at, layout) } }
        }
        unsafe fn realloc(&self, at: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            // SAFETY: as above.
            unsafe { if mode() == 2 { MIMALLOC.realloc(at, layout, size) } else { System.realloc(at, layout, size) } }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Chosen = Chosen;
}

/// Which allocator this process runs on, for the log.
pub fn name() -> &'static str {
    #[cfg(feature = "mimalloc")]
    {
        chosen::name()
    }
    #[cfg(not(feature = "mimalloc"))]
    {
        "system (the Windows heap; this build has no mimalloc)"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    #[test]
    fn only_the_on_words_ask_for_mimalloc() {
        for on in ["1", "on", "TRUE", " yes "] {
            assert!(asks_for_mimalloc(&wide(on)), "{on:?}");
        }
        for off in ["", "0", "off", "false", "no", "2", "mimalloc"] {
            assert!(!asks_for_mimalloc(&wide(off)), "{off:?}");
        }
    }

    #[test]
    fn a_build_without_the_feature_says_it_runs_on_the_system_heap() {
        if !cfg!(feature = "mimalloc") {
            assert!(name().starts_with("system"));
        }
    }
}
