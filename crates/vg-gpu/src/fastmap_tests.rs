//! Tests and a timing comparison for the maps moved to the layer's own key
//! hasher (`crate::host::FastMap`, `FastSet`). GPL-3.0-or-later, like the
//! rest of the crate.
//!
//! The behaviour tests run the same operations on a std `HashMap` (SipHash)
//! and on a `FastMap` and compare every answer, and the contents at the end
//! sorted (no code that reads these maps depends on the order of their
//! iteration: see the report of this change). The timing test is
//! `#[ignore]`d: `cargo test --release -p vg-gpu fastmap_timing -- --ignored --nocapture`.

use crate::host::{FastHash, FastMap, FastSet};
use std::collections::{HashMap, HashSet};
use std::hint::black_box;
use std::time::Instant;

/// A small deterministic generator (xorshift), so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Pointer-like keys (16-byte aligned, a few thousand distinct) and small
/// numbers: what the maps hold in the layer.
fn pointer_keys(rng: &mut Rng, n: usize) -> Vec<usize> {
    (0..n).map(|_| 0x1_8000_0000usize + (rng.next() % 6400) as usize * 0x1000 + 0x10 * (rng.next() % 4) as usize).collect()
}

#[test]
fn fast_map_answers_as_std_map_for_pointer_keys() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let keys = pointer_keys(&mut rng, 20_000);
    let mut std_map: HashMap<usize, u64> = HashMap::new();
    let mut fast: FastMap<usize, u64> = FastMap::default();
    for (i, &k) in keys.iter().enumerate() {
        match i % 5 {
            0 => assert_eq!(std_map.remove(&k), fast.remove(&k)),
            1 | 2 => assert_eq!(std_map.insert(k, i as u64), fast.insert(k, i as u64)),
            3 => assert_eq!(std_map.get(&k), fast.get(&k)),
            _ => assert_eq!(*std_map.entry(k).or_insert(7), *fast.entry(k).or_insert(7)),
        }
        assert_eq!(std_map.len(), fast.len());
    }
    let mut a: Vec<_> = std_map.into_iter().collect();
    let mut b: Vec<_> = fast.into_iter().collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
}

#[test]
fn fast_map_answers_as_std_map_for_struct_keys() {
    // (copy pointer, piece) and (heap, address, address): tuples of words.
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let mut std_map: HashMap<(usize, u32), u32> = HashMap::new();
    let mut fast: FastMap<(usize, u32), u32> = FastMap::default();
    for i in 0..30_000u32 {
        let k = (0x2_0000_0000usize + (rng.next() % 300) as usize * 0x10_0000, (rng.next() % 64) as u32);
        assert_eq!(std_map.insert(k, i), fast.insert(k, i));
        assert_eq!(std_map.contains_key(&k), fast.contains_key(&k));
    }
    let mut a: Vec<_> = std_map.into_iter().collect();
    let mut b: Vec<_> = fast.into_iter().collect();
    a.sort_unstable();
    b.sort_unstable();
    assert_eq!(a, b);
    let mut std_set: HashSet<(usize, usize, usize)> = HashSet::new();
    let mut fast_set: FastSet<(usize, usize, usize)> = FastSet::default();
    for _ in 0..30_000 {
        let k = ((rng.next() % 40) as usize, (rng.next() % 5000) as usize * 4096, (rng.next() % 9) as usize);
        assert_eq!(std_set.insert(k), fast_set.insert(k));
    }
    assert_eq!(std_set.len(), fast_set.len());
}

/// A set of slots that is sorted and deduplicated by its reader
/// (`HostHeap::buffer_changes`'s user) gives the same list from either
/// hasher: the order of the set's own iteration does not reach the output.
#[test]
fn sorted_view_of_a_slot_set_does_not_depend_on_the_hasher() {
    let mut rng = Rng(42);
    let mut std_set: HashSet<u32> = HashSet::new();
    let mut fast: FastSet<u32> = FastSet::default();
    for _ in 0..50_000 {
        let slot = (rng.next() % 83_000) as u32;
        std_set.insert(slot);
        fast.insert(slot);
    }
    let sorted = |it: Vec<u32>| {
        let mut v = it;
        v.sort_unstable();
        v.dedup();
        v
    };
    assert_eq!(sorted(std_set.into_iter().collect()), sorted(fast.into_iter().collect()));
}

/// A map made with room for what it will hold answers as one grown from
/// empty.
#[test]
fn presized_map_equals_grown_map() {
    let mut rng = Rng(7);
    let keys = pointer_keys(&mut rng, 10_000);
    let mut grown: FastMap<usize, Vec<(usize, usize)>> = FastMap::default();
    let mut sized: FastMap<usize, Vec<(usize, usize)>> = FastMap::with_capacity_and_hasher(4096, FastHash::default());
    for (i, &k) in keys.iter().enumerate() {
        grown.entry(k).or_default().push((i, i + 1));
        sized.entry(k).or_default().push((i, i + 1));
    }
    assert_eq!(grown.len(), sized.len());
    for (k, v) in &grown {
        assert_eq!(Some(v), sized.get(k));
    }
}

/// Old and new on the key patterns of the layer, built fresh each round as
/// the submission code does. Prints microseconds per round (median of 15);
/// run in release.
#[test]
#[ignore = "timing"]
fn fastmap_timing() {
    fn median(mut v: Vec<f64>) -> f64 {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    }
    fn time(mut f: impl FnMut()) -> f64 {
        let mut runs = Vec::new();
        for _ in 0..15 {
            let t = Instant::now();
            f();
            runs.push(t.elapsed().as_secs_f64() * 1e6);
        }
        median(runs)
    }
    let mut rng = Rng(99);
    for &(n, distinct) in &[(500usize, 300usize), (6_000, 4_000), (80_000, 60_000)] {
        let keys: Vec<usize> = (0..n).map(|_| 0x1_8000_0000usize + (rng.next() % distinct as u64) as usize * 0x1000).collect();
        let small: Vec<u32> = (0..n).map(|_| (rng.next() % distinct as u64) as u32).collect();
        let pairs: Vec<(usize, u32)> = keys.iter().zip(&small).map(|(&a, &b)| (a, b % 64)).collect();
        println!("--- {n} inserts, up to {distinct} distinct keys (microseconds per round, median of 15)");
        let t = time(|| {
            let mut m: HashMap<usize, u64> = HashMap::new();
            for &k in &keys {
                m.insert(k, 1);
            }
            black_box(&m);
        });
        println!("usize key, std SipHash, grown     {t:10.1}");
        let t = time(|| {
            let mut m: FastMap<usize, u64> = FastMap::default();
            for &k in &keys {
                m.insert(k, 1);
            }
            black_box(&m);
        });
        println!("usize key, KeyHasher, grown       {t:10.1}");
        let t = time(|| {
            let mut m: FastMap<usize, u64> = FastMap::with_capacity_and_hasher(distinct, FastHash::default());
            for &k in &keys {
                m.insert(k, 1);
            }
            black_box(&m);
        });
        println!("usize key, KeyHasher, presized    {t:10.1}");
        let mut reused: FastMap<usize, u64> = FastMap::default();
        let t = time(|| {
            reused.clear();
            for &k in &keys {
                reused.insert(k, 1);
            }
            black_box(&reused);
        });
        println!("usize key, KeyHasher, reused      {t:10.1}");
        let t = time(|| {
            let mut m: HashMap<u32, u32> = HashMap::new();
            for &k in &small {
                m.insert(k, 1);
            }
            black_box(&m);
        });
        println!("u32 slot,  std SipHash, grown     {t:10.1}");
        let t = time(|| {
            let mut m: FastMap<u32, u32> = FastMap::default();
            for &k in &small {
                m.insert(k, 1);
            }
            black_box(&m);
        });
        println!("u32 slot,  KeyHasher, grown       {t:10.1}");
        let t = time(|| {
            let mut m: HashSet<(usize, u32)> = HashSet::new();
            for &k in &pairs {
                m.insert(k);
            }
            black_box(&m);
        });
        println!("(usize,u32), std SipHash, grown   {t:10.1}");
        let t = time(|| {
            let mut m: FastSet<(usize, u32)> = FastSet::default();
            for &k in &pairs {
                m.insert(k);
            }
            black_box(&m);
        });
        println!("(usize,u32), KeyHasher, grown     {t:10.1}");
        let t = time(|| {
            let mut m: FastSet<(usize, u32)> = FastSet::with_capacity_and_hasher(pairs.len(), FastHash::default());
            for &k in &pairs {
                m.insert(k);
            }
            black_box(&m);
        });
        println!("(usize,u32), KeyHasher, presized  {t:10.1}");
    }
}
