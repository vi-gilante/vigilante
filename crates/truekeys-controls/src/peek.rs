//! Reads of game memory that can't fault: each is a copy through `ReadProcessMemory`
//! ([`host::os::read_memory`]), so a pointer into a page that isn't there gives 0 / None instead of
//! a crash. For walking structures the game may be building or tearing down while we look (the
//! menus' focus trees, the inventory).

#![cfg_attr(test, allow(dead_code))]

use alloc::vec::Vec;

#[cfg(not(test))]
fn raw(at: usize, out: &mut [u8]) -> bool {
    host::os::read_memory(at, out)
}
/// Tests have no game to read.
#[cfg(test)]
fn raw(_at: usize, _out: &mut [u8]) -> bool {
    false
}

pub fn copy(at: usize, len: usize) -> Option<Vec<u8>> {
    if len == 0 || len > (64 << 20) {
        return None;
    }
    let mut b = alloc::vec![0u8; len];
    raw(at, &mut b).then_some(b)
}

fn read<const N: usize>(at: usize) -> [u8; N] {
    let mut b = [0u8; N];
    if !raw(at, &mut b) {
        b = [0; N];
    }
    b
}

pub fn r64(at: usize) -> usize {
    u64::from_le_bytes(read::<8>(at)) as usize
}
pub fn r32(at: usize) -> u32 {
    u32::from_le_bytes(read::<4>(at))
}
pub fn r16(at: usize) -> u16 {
    u16::from_le_bytes(read::<2>(at))
}
pub fn r8(at: usize) -> u8 {
    read::<1>(at)[0]
}
pub fn rf32(at: usize) -> f32 {
    f32::from_bits(r32(at))
}

/// A plausible user-space pointer (4-byte aligned).
pub fn ptr(at: usize) -> bool {
    at >= 0x1_0000 && (at as u64 >> 47) == 0 && at % 4 == 0
}

/// An object the game's own functions may be called on: readable, its vtable inside the game image.
pub fn obj(base: usize, at: usize) -> bool {
    ptr(at) && {
        let vt = r64(at);
        vt >= base && vt < base + 0x0C00_0000
    }
}

/// `v` as `game+0x...` when it points into the image, else plain hex.
pub fn rel(base: usize, v: usize) -> alloc::string::String {
    if v >= base && v < base + 0x0C00_0000 { alloc::format!("game+{:#x}", v - base) } else { alloc::format!("{v:#x}") }
}

/// Hex rows of `len` bytes at `at`, 16 a row, with the four f32 each row holds (dumps).
pub fn rows(out: &mut Vec<alloc::string::String>, at: usize, len: usize, pad: &str) {
    use core::fmt::Write as _;
    let Some(b) = copy(at, len) else {
        out.push(alloc::format!("{pad}(not readable)"));
        return;
    };
    for (row, c) in b.chunks(16).enumerate() {
        let mut l = alloc::format!("{pad}+{:03x}:", row * 16);
        for x in c {
            let _ = write!(l, " {x:02x}");
        }
        l.push_str("  ");
        for f in c.chunks(4).filter(|f| f.len() == 4) {
            let v = f32::from_le_bytes([f[0], f[1], f[2], f[3]]);
            if v.is_finite() && (v == 0.0 || (v.abs() > 1e-6 && v.abs() < 1e7)) {
                let _ = write!(l, " {v:>11.4}");
            } else {
                l.push_str("           -");
            }
        }
        out.push(l);
    }
}

/// A mapping object of the game as `slow_tick` reads it: binding at +0x18, source list at +0x10
/// ({count at +4, entries at +8}; each entry 12 bytes, its source first).
pub struct Mapping {
    pub binding: u32,
    pub cur: usize,
    pub count: usize,
    pub entries: usize,
    pub srcs: Vec<u32>,
}

/// What could not be read: the mapping, its source list (the address), or the entries.
#[derive(Debug, PartialEq, Eq)]
pub enum Unreadable {
    Mapping,
    List(usize),
    Entries(usize),
}

/// The pointer test the mapping walk always used (not null, 8-aligned, user space). It passes
/// small junk such as 0x17470, so every read below goes through a copy that cannot fault.
fn plausible(p: usize) -> bool {
    p > 0x10000 && p < 0x7FFF_FFFF_0000 && p & 7 == 0
}

/// [`mapping_with`] over the game's memory.
pub fn mapping(m: usize) -> Result<Mapping, Unreadable> {
    mapping_with(m, &raw)
}

/// Reads the mapping object at `m` through `rd` (copies `out.len()` bytes from the address, false
/// when they are not there). Same values as the plain reads gave for a live object; a null or
/// unreadable address is an `Err` instead of a fault. A source-list pointer that is null or not
/// plausible still gives an empty list, as before.
pub fn mapping_with(m: usize, rd: &dyn Fn(usize, &mut [u8]) -> bool) -> Result<Mapping, Unreadable> {
    let u32_at = |at: usize| {
        let mut b = [0u8; 4];
        rd(at, &mut b).then(|| u32::from_le_bytes(b))
    };
    let usize_at = |at: usize| {
        let mut b = [0u8; 8];
        rd(at, &mut b).then(|| u64::from_le_bytes(b) as usize)
    };
    if m == 0 {
        return Err(Unreadable::Mapping);
    }
    let (Some(cur), Some(binding)) = (usize_at(m.wrapping_add(0x10)), u32_at(m.wrapping_add(0x18))) else {
        return Err(Unreadable::Mapping);
    };
    let (mut count, mut entries, mut srcs) = (0usize, 0usize, Vec::new());
    if plausible(cur) {
        let (Some(c), Some(e)) = (u32_at(cur + 4), usize_at(cur + 8)) else {
            return Err(Unreadable::List(cur));
        };
        (count, entries) = (c as usize, e);
        if count <= 8 && plausible(entries) {
            for i in 0..count {
                match u32_at(entries + 12 * i) {
                    Some(v) => srcs.push(v),
                    None => return Err(Unreadable::Entries(entries)),
                }
            }
        }
    }
    Ok(Mapping { binding, cur, count, entries, srcs })
}

#[cfg(test)]
mod mapping_tests {
    use super::*;

    /// Memory made of (address, bytes) blocks.
    fn memory(blocks: Vec<(usize, Vec<u8>)>) -> impl Fn(usize, &mut [u8]) -> bool {
        move |at, out| {
            blocks.iter().any(|(base, bytes)| {
                let ok = at >= *base && at + out.len() <= base + bytes.len();
                if ok {
                    out.copy_from_slice(&bytes[at - base..at - base + out.len()]);
                }
                ok
            })
        }
    }

    fn live() -> Vec<(usize, Vec<u8>)> {
        let mut m = alloc::vec![0u8; 0x60];
        m[0x10..0x18].copy_from_slice(&0x30000u64.to_le_bytes());
        m[0x18..0x1C].copy_from_slice(&0x2013Au32.to_le_bytes());
        let mut list = alloc::vec![0u8; 0x10];
        list[4..8].copy_from_slice(&2u32.to_le_bytes());
        list[8..16].copy_from_slice(&0x40000u64.to_le_bytes());
        let mut entries = alloc::vec![0u8; 24];
        entries[0..4].copy_from_slice(&0x3008u32.to_le_bytes());
        entries[12..16].copy_from_slice(&0x300Au32.to_le_bytes());
        alloc::vec![(0x20000, m), (0x30000, list), (0x40000, entries)]
    }

    #[test]
    fn a_live_mapping_reads_as_before() {
        let got = mapping_with(0x20000, &memory(live())).unwrap();
        assert_eq!((got.binding, got.cur, got.count, got.entries), (0x2013A, 0x30000, 2, 0x40000));
        assert_eq!(got.srcs, [0x3008, 0x300A]);
    }

    #[test]
    fn a_null_mapping_is_skipped() {
        assert_eq!(mapping_with(0, &memory(live())).err(), Some(Unreadable::Mapping));
        assert_eq!(mapping_with(0x50000, &memory(live())).err(), Some(Unreadable::Mapping));
    }

    /// The crash of 2026-12-09: the list pointer was 0x17470, plausible but nothing mapped there.
    #[test]
    fn a_junk_list_pointer_is_skipped_not_read() {
        let mut blocks = live();
        blocks[0].1[0x10..0x18].copy_from_slice(&0x17470u64.to_le_bytes());
        assert_eq!(mapping_with(0x20000, &memory(blocks)).err(), Some(Unreadable::List(0x17470)));
    }

    #[test]
    fn junk_entries_are_skipped_and_an_empty_list_stays_empty() {
        let mut blocks = live();
        blocks[1].1[8..16].copy_from_slice(&0x17470u64.to_le_bytes());
        assert_eq!(mapping_with(0x20000, &memory(blocks)).err(), Some(Unreadable::Entries(0x17470)));
        // A null list pointer: no sources, as before.
        let mut blocks = live();
        blocks[0].1[0x10..0x18].copy_from_slice(&0u64.to_le_bytes());
        let got = mapping_with(0x20000, &memory(blocks)).unwrap();
        assert!(got.srcs.is_empty() && got.count == 0);
    }
}
