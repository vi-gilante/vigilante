//! (`VIGILANTE_PATCH_ZERO=1`, off by default; VIGILANTE_PATCH_ZERO) The title's zeroing loop made code
//! of the host's own.
//!
//! On a processor without `clzero` the loop (`clzero; add rax, 40h; cmp rax, reg; jb`) faults at
//! every run, and `crate::console_insn` does it in the exception handler, asking Windows whether the
//! memory may be written. With this on, the first fault puts a jump over the loop's start to a copy
//! of it that stores the zeros itself:
//!
//! ```text
//! loop:  jmp stub                 ; E9 rel32 over the clzero and the first bytes of the add
//! stub:  push s
//!   1:   mov s, rax
//!        and s, -64
//!        mov qword [s+0..56], 0   ; the line
//!        add rax, 40h
//!        cmp rax, reg
//!        jb 1b
//!        pop s
//!        jmp <after the jb>
//! ```
//!
//! Registers and flags are left as the loop leaves them, but for a word below the stack pointer
//! (Windows' x64 convention keeps nothing there). Memory that may not be written faults at the
//! store, as `clzero` does on a processor that has it.
//!
//! The five bytes change in one atomic store, so they must lie in one aligned 8-byte word; a loop
//! elsewhere stays emulated. The bytes after them are never run again: the emulation always went
//! past the whole loop, so no thread stands inside it.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// Loops patched at most.
const SITES: usize = 32;
/// The room a stub gets.
const SLOT: usize = 128;
const PAGE: usize = 0x1000;

static ON: AtomicBool = AtomicBool::new(false);
/// The loops patched (0: none).
static PATCHED: [AtomicU64; SITES] = [const { AtomicU64::new(0) }; SITES];
/// The page the stubs lie in, and how many it holds.
static STUBS: AtomicUsize = AtomicUsize::new(0);
static USED: AtomicUsize = AtomicUsize::new(0);
/// One thread patches at a time.
static BUSY: AtomicBool = AtomicBool::new(false);

/// Reads the switch; before the title runs.
pub(crate) fn init() {
    let on = std::env::var("VIGILANTE_PATCH_ZERO").is_ok_and(|v| v.trim() == "1");
    ON.store(on, Ordering::Relaxed);
    if on {
        tracing::info!("zeroing loops: made native code at their first trap (VIGILANTE_PATCH_ZERO)");
    }
}

pub(crate) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether the loop at `at` was patched: a thread that faulted there before the jump was in place
/// resumes at the same address. Asked after the instruction's bytes were read.
pub(crate) fn patched(at: u64) -> bool {
    PATCHED.iter().any(|p| p.load(Ordering::Acquire) == at)
}

/// The stub for a loop whose limit is general register `limit`, going on at `back`, to lie at
/// `stub`. None where it cannot be written.
fn code(limit: usize, stub: u64, back: u64) -> Option<Vec<u8>> {
    // RAX is the address and RSP the stack: neither is a limit here.
    if limit == 0 || limit == 4 || limit > 15 {
        return None;
    }
    // A register to hold the line's start: RCX, or RDX where the limit is RCX.
    let s: u8 = if limit == 1 { 2 } else { 1 };
    let mut out = vec![0x50 + s]; // push s
    let again = out.len();
    out.extend([0x48, 0x89, 0xC0 | s]); // mov s, rax
    out.extend([0x48, 0x83, 0xE0 | s, 0xC0]); // and s, -64
    for at in (0u8..64).step_by(8) {
        out.extend([0x48, 0xC7, 0x40 | s, at, 0, 0, 0, 0]); // mov qword [s+at], 0
    }
    out.extend([0x48, 0x83, 0xC0, 0x40]); // add rax, 40h
    let high = if limit >= 8 { 4 } else { 0 };
    out.extend([0x48 | high, 0x39, 0xC0 | ((limit as u8 & 7) << 3)]); // cmp rax, limit
    let jump = i8::try_from(again as i64 - (out.len() + 2) as i64).ok()?;
    out.extend([0x72, jump as u8]); // jb again
    out.push(0x58 + s); // pop s
    let from = stub + out.len() as u64 + 5;
    let jump = i32::try_from(back.wrapping_sub(from) as i64).ok()?;
    out.push(0xE9);
    out.extend(jump.to_le_bytes());
    Some(out)
}

/// A slot for a stub that a five-byte jump at `at` reaches.
fn slot(at: u64) -> Option<u64> {
    let reaches = |page: usize| page.abs_diff(at as usize) < 1 << 30;
    let mut page = STUBS.load(Ordering::Relaxed);
    if page == 0 {
        page = crate::tls::near(at as usize, 0).ok()? as usize;
        STUBS.store(page, Ordering::Relaxed);
    }
    let used = USED.load(Ordering::Relaxed);
    (reaches(page) && (used + 1) * SLOT <= PAGE).then(|| (page + used * SLOT) as u64)
}

/// Puts the jump over the loop at `at`, whose `jb` ends at `back`. True when the thread may run on
/// from `at`; false leaves the loop as it was, to be emulated.
///
/// # Safety
/// `at` is the start of such a loop in the process's code, which no thread is inside past its
/// first instruction.
pub(crate) unsafe fn patch(at: u64, back: u64, limit: usize) -> bool {
    let word = at & !7;
    let shift = 8 * (at - word);
    if shift > 24 || BUSY.swap(true, Ordering::Acquire) {
        return false;
    }
    // SAFETY: this function's contract.
    let done = patched(at) || unsafe { place(at, back, limit, word, shift) };
    BUSY.store(false, Ordering::Release);
    done
}

/// [`patch`], by the one thread that patches.
///
/// # Safety
/// As [`patch`].
unsafe fn place(at: u64, back: u64, limit: usize, word: u64, shift: u64) -> bool {
    let Some(free) = PATCHED.iter().find(|p| p.load(Ordering::Relaxed) == 0) else {
        return false;
    };
    let Some(stub) = slot(at) else { return false };
    let Some(code) = code(limit, stub, back).filter(|c| c.len() <= SLOT) else {
        return false;
    };
    let Ok(to) = i32::try_from(stub as i64 - (at as i64 + 5)) else {
        return false;
    };
    let page = stub & !(PAGE as u64 - 1);
    let mut old = 0;
    // SAFETY: a page of ours, executable again before any jump leads into the new slot.
    unsafe {
        if VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), stub as *mut u8, code.len());
        VirtualProtect(page as *const _, PAGE, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), stub as *const _, code.len());
    }
    USED.fetch_add(1, Ordering::Relaxed);
    let mut jump = [0u8; 8];
    jump[0] = 0xE9;
    jump[1..5].copy_from_slice(&to.to_le_bytes());
    let jump = u64::from_le_bytes(jump) << shift;
    let mask = 0xff_ffff_ffff_u64 << shift;
    // SAFETY: an aligned word of the title's code, made writable while it changes and given its
    // protection back; the store is atomic, so a thread running it sees the loop or the jump.
    unsafe {
        if VirtualProtect(word as *const _, 8, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return false;
        }
        // Before the store: whoever reads the new bytes finds the loop in the list.
        free.store(at, Ordering::Release);
        let cell = AtomicU64::from_ptr(word as *mut u64);
        let _ = cell.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |v| Some((v & !mask) | jump));
        VirtualProtect(word as *const _, 8, old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 5);
    }
    tracing::info!("zeroing loops: one made native at {at:#x} (limit register {limit})");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RESERVE, VirtualAlloc};

    /// `fn(address, limit) -> rax after`, around the title's loop with the limit in RDX or R8.
    fn function(limit: usize) -> (u64, u64, u64) {
        let mut code = vec![0x48, 0x89, 0xC8]; // mov rax, rcx
        if limit == 8 {
            code.extend([0x49, 0x89, 0xD0]); // mov r8, rdx
        }
        while code.len() % 8 != 0 {
            code.push(0x90);
        }
        let start = code.len();
        code.extend([0x0F, 0x01, 0xFC, 0x48, 0x83, 0xC0, 0x40]); // clzero; add rax, 40h
        code.extend(if limit == 8 { [0x4C, 0x39, 0xC0] } else { [0x48, 0x39, 0xD0] }); // cmp rax, limit
        code.extend([0x72, 0xF4]); // jb loop
        let end = code.len();
        code.push(0xC3);
        // SAFETY: a new page of ours.
        let page = unsafe { VirtualAlloc(std::ptr::null(), PAGE, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
        assert!(!page.is_null());
        // SAFETY: the code fits in the page.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), page.cast::<u8>(), code.len()) };
        (page as u64, page as u64 + start as u64, page as u64 + end as u64)
    }

    /// The patched loop runs, zeroes the lines the loop would and no others, and leaves RAX so.
    #[test]
    fn a_patched_loop_zeroes_what_the_loop_zeroes() {
        for limit in [2usize, 8] {
            let (entry, at, back) = function(limit);
            // SAFETY: the loop just written; nothing runs it yet.
            assert!(unsafe { patch(at, back, limit) });
            assert!(patched(at));
            // SAFETY: a function of the two arguments, by `function`.
            let run: extern "system" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(entry as usize) };
            #[repr(C, align(64))]
            struct Lines([u8; 64 * 6]);
            // (From inside a line, to inside a later one; and a limit already passed: one line.)
            for (from, to, zeroed) in [(64 + 8, 64 + 8 + 130, 64..64 * 4), (128, 0, 128..192)] {
                let mut lines = Lines([0xAB; 64 * 6]);
                let base = lines.0.as_mut_ptr() as u64;
                let after = run(base + from, if to == 0 { base } else { base + to });
                let steps = (to.saturating_sub(from)).div_ceil(64).max(1);
                assert_eq!(after, base + from + 64 * steps);
                for (i, b) in lines.0.iter().enumerate() {
                    assert_eq!(*b, if zeroed.contains(&i) { 0 } else { 0xAB }, "byte {i}, limit register {limit}");
                }
            }
        }
    }

    /// The whole path, on a processor without `clzero`: the loop faults, the emulation patches it,
    /// and it runs to its end without faulting again.
    #[test]
    fn the_first_trap_patches_the_loop() {
        use std::sync::atomic::AtomicU32;
        use windows_sys::Win32::System::Diagnostics::Debug::{
            AddVectoredExceptionHandler, EXCEPTION_POINTERS, RemoveVectoredExceptionHandler,
        };
        // CPUID Fn8000_0008, EBX bit 0: `clzero`.
        if std::arch::x86_64::__cpuid(0x8000_0008).ebx & 1 != 0 {
            return;
        }
        static TRAPS: AtomicU32 = AtomicU32::new(0);
        static AT: AtomicU64 = AtomicU64::new(0);
        unsafe extern "system" fn handler(info: *mut EXCEPTION_POINTERS) -> i32 {
            // SAFETY: the exception being dispatched.
            let context = unsafe { &mut *(*info).ContextRecord };
            if context.Rip != AT.load(Ordering::SeqCst) {
                return 0;
            }
            TRAPS.fetch_add(1, Ordering::SeqCst);
            // SAFETY: the faulting thread's context.
            unsafe { crate::console_insn::emulate(context) }
        }
        let (entry, at, _) = function(2);
        AT.store(at, Ordering::SeqCst);
        ON.store(true, Ordering::SeqCst);
        // SAFETY: a handler that answers only this test's loop, removed below.
        let added = unsafe { AddVectoredExceptionHandler(1, Some(handler)) };
        // SAFETY: a function of the two arguments, by `function`.
        let run: extern "system" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(entry as usize) };
        let mut lines = vec![0xABu8; 1 << 16];
        let base = (lines.as_mut_ptr() as u64).next_multiple_of(64);
        for _ in 0..3 {
            assert_eq!(run(base, base + 4096), base + 4096);
        }
        // SAFETY: the handle just given.
        unsafe { RemoveVectoredExceptionHandler(added) };
        ON.store(false, Ordering::SeqCst);
        assert_eq!(TRAPS.load(Ordering::SeqCst), 1);
        assert!(patched(at));
        let from = (base - lines.as_ptr() as u64) as usize;
        assert!(lines[from..from + 4096].iter().all(|&b| b == 0));
        assert_eq!(lines[from + 4096], 0xAB);
    }

    #[test]
    fn a_limit_in_rax_or_rsp_is_left() {
        assert!(code(0, 0x1000, 0x2000).is_none());
        assert!(code(4, 0x1000, 0x2000).is_none());
        for limit in [1, 2, 3, 5, 9, 15] {
            assert!(code(limit, 0x1000, 0x2000).is_some_and(|c| c.len() <= SLOT));
        }
    }
}
