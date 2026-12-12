use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new(what: &str) -> Dir {
        static N: AtomicU32 = AtomicU32::new(0);
        let base = std::env::var_os("CARGO_TARGET_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = base.join("archive-tests").join(format!("{what}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn key(n: u32) -> Key {
    key_of(blake3::hash(&n.to_le_bytes()).as_bytes())
}

fn payload(n: u32, len: usize) -> Arc<[u8]> {
    (0..len).map(|i| (i as u32).wrapping_mul(31).wrapping_add(n) as u8).collect::<Vec<u8>>().into()
}

fn open(dir: &Dir, version: &str) -> Archive {
    Archive::open(&dir.0, "t", version).unwrap()
}

fn hit(a: &Archive, n: u32) -> Option<Vec<u8>> {
    match a.get(&key(n), true) {
        Lookup::Hit(b) => Some(b),
        _ => None,
    }
}

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn entries_round_trip_and_survive_a_reopen() {
    let dir = Dir::new("round");
    let a = open(&dir, "2.2.8");
    for n in 0..200 {
        a.put(key(n), payload(n, 1 + (n as usize * 37) % 5000), false);
    }
    // Readable before it is on disk.
    assert_eq!(hit(&a, 3).as_deref(), Some(&payload(3, 1 + 3 * 37)[..]));
    a.flush(WAIT);
    assert_eq!(a.gauges().entries, 200);
    assert_eq!(a.get(&key(1000), true), Lookup::Absent);
    drop(a);

    let a = open(&dir, "2.2.8");
    assert_eq!(a.gauges().entries, 200);
    for n in 0..200 {
        assert_eq!(hit(&a, n).as_deref(), Some(&payload(n, 1 + (n as usize * 37) % 5000)[..]), "entry {n}");
    }
    let s = a.stats();
    assert_eq!((s.hits, s.misses, s.damaged), (200, 0, 0));
}

#[test]
fn a_torn_index_record_is_cut_and_earlier_entries_stay() {
    let dir = Dir::new("tornidx");
    let a = open(&dir, "2.2.8");
    for n in 0..10 {
        a.put(key(n), payload(n, 300), false);
    }
    a.flush(WAIT);
    drop(a);
    let idx = dir.0.join("t.vai");
    let len = std::fs::metadata(&idx).unwrap().len();
    // The last record loses its last 5 bytes.
    OpenOptions::new().write(true).open(&idx).unwrap().set_len(len - 5).unwrap();

    let a = open(&dir, "2.2.8");
    assert_eq!(a.gauges().entries, 9);
    for n in 0..9 {
        assert!(hit(&a, n).is_some(), "entry {n}");
    }
    assert_eq!(a.get(&key(9), true), Lookup::Absent);
    // The next write cuts the torn bytes (and the data record that lost its index record) first.
    a.put(key(50), payload(50, 100), false);
    a.put(key(9), payload(9, 300), false);
    a.flush(WAIT);
    drop(a);
    let a = open(&dir, "2.2.8");
    assert_eq!(a.gauges().entries, 11);
    for n in (0..10).chain([50]) {
        assert_eq!(hit(&a, n).as_deref(), Some(&payload(n, if n == 50 { 100 } else { 300 })[..]), "entry {n}");
    }
    // Nothing is left past the logical ends.
    let data = std::fs::metadata(dir.0.join("t.vad")).unwrap().len();
    assert_eq!(data, HEADER + 10 * (REC_HEAD as u64 + 300) + REC_HEAD as u64 + 100 + (REC_HEAD as u64 + 300) - (REC_HEAD as u64 + 300));
}

#[test]
fn bytes_after_the_last_committed_data_record_are_cut_by_the_next_writer() {
    let dir = Dir::new("torndat");
    let a = open(&dir, "2.2.8");
    for n in 0..5 {
        a.put(key(n), payload(n, 1000), false);
    }
    a.flush(WAIT);
    drop(a);
    let dat = dir.0.join("t.vad");
    let committed = std::fs::metadata(&dat).unwrap().len();
    // A record cut short: its header and half its payload, never indexed.
    let mut torn = Vec::new();
    torn.extend_from_slice(&REC_MAGIC.to_le_bytes());
    torn.extend_from_slice(&key(77));
    torn.extend_from_slice(&1000u32.to_le_bytes());
    torn.extend_from_slice(&0u64.to_le_bytes());
    torn.extend_from_slice(&[7u8; 500]);
    let mut f = OpenOptions::new().append(true).open(&dat).unwrap();
    f.write_all(&torn).unwrap();
    drop(f);

    let a = open(&dir, "2.2.8");
    assert_eq!(a.gauges().entries, 5);
    assert_eq!(a.get(&key(77), true), Lookup::Absent);
    a.put(key(6), payload(6, 10), false);
    a.flush(WAIT);
    assert_eq!(std::fs::metadata(&dat).unwrap().len(), committed + REC_HEAD as u64 + 10);
    assert_eq!(a.stats().torn_cut, 1);
    for n in 0..5 {
        assert_eq!(hit(&a, n).as_deref(), Some(&payload(n, 1000)[..]));
    }
    assert!(hit(&a, 6).is_some());
}

#[test]
fn a_version_is_added_to_an_entry_instead_of_rebuilding_it() {
    let dir = Dir::new("tags");
    let a = open(&dir, "2.2.6");
    a.put(key(1), payload(1, 64), false);
    a.flush(WAIT);
    assert_eq!(a.tags_of(&key(1)).as_deref(), Some("2.2.6"));
    drop(a);

    let b = open(&dir, "2.2.7");
    // Strict: not served, nothing changed.
    assert_eq!(b.get(&key(1), false), Lookup::Untagged);
    assert_eq!(b.tags_of(&key(1)).as_deref(), Some("2.2.6"));
    // The key proves it: served, and the tag is added.
    assert!(matches!(b.get(&key(1), true), Lookup::Hit(_)));
    assert_eq!(b.tags_of(&key(1)).as_deref(), Some("2.2.6;2.2.7"));
    assert_eq!(b.stats().adopted, 1);
    // Strict now serves it.
    assert!(matches!(b.get(&key(1), false), Lookup::Hit(_)));
    b.flush(WAIT);
    drop(b);

    // The tag is on disk: a new open sees both versions, and 2.2.6 still works.
    let c = open(&dir, "2.2.7");
    assert_eq!(c.tags_of(&key(1)).as_deref(), Some("2.2.6;2.2.7"));
    assert!(matches!(c.get(&key(1), false), Lookup::Hit(_)));
    assert_eq!(c.gauges().versions, 2);
    drop(c);
    let d = open(&dir, "2.2.6");
    assert!(matches!(d.get(&key(1), false), Lookup::Hit(_)));
}

#[test]
fn a_build_uses_only_entries_tagged_with_its_version() {
    let dir = Dir::new("filter");
    let a = open(&dir, "2.2.6");
    a.put(key(1), payload(1, 64), false); // 2.2.6 only
    a.put(key(2), payload(2, 64), false);
    a.flush(WAIT);
    drop(a);
    let b = open(&dir, "2.2.7");
    assert!(b.touch(&key(2))); // now 2.2.6;2.2.7
    b.put(key(3), payload(3, 64), false); // 2.2.7 only
    b.flush(WAIT);
    assert_eq!(b.get(&key(1), false), Lookup::Untagged);
    assert!(matches!(b.get(&key(2), false), Lookup::Hit(_)));
    assert!(matches!(b.get(&key(3), false), Lookup::Hit(_)));
    drop(b);
    let a = open(&dir, "2.2.6");
    assert!(matches!(a.get(&key(1), false), Lookup::Hit(_)));
    assert!(matches!(a.get(&key(2), false), Lookup::Hit(_)));
    assert_eq!(a.get(&key(3), false), Lookup::Untagged);
    let report = a.tag_report();
    assert_eq!(report.iter().map(|(t, n, _)| (t.as_str(), *n)).collect::<Vec<_>>(), [("2.2.6", 1), ("2.2.6;2.2.7", 1), ("2.2.7", 1)]);
}

#[test]
fn two_writers_keep_every_entry() {
    let dir = Dir::new("two");
    // The second opens while the first holds entries, as the pre-warm process and the game do.
    let first = Arc::new(open(&dir, "2.2.8"));
    for n in 0..50 {
        first.put(key(n), payload(n, 200), false);
    }
    first.flush(WAIT);
    let second = Arc::new(open(&dir, "2.2.8"));
    let threads: Vec<_> = [(first.clone(), 0u32), (second.clone(), 1)]
        .into_iter()
        .map(|(archive, who)| {
            std::thread::spawn(move || {
                // Own entries 1000+who*1000.., and a shared range 5000..5100 both write.
                for n in 0..300 {
                    archive.put(key(1000 + who * 1000 + n), payload(n, 100 + n as usize), false);
                    if n < 100 {
                        archive.put(key(5000 + n), payload(5000 + n, 90), false);
                    }
                }
                archive.flush(WAIT);
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    drop(first);
    drop(second);
    let a = open(&dir, "2.2.8");
    assert_eq!(a.gauges().entries, 50 + 300 + 300 + 100);
    for n in 0..50 {
        assert_eq!(hit(&a, n).as_deref(), Some(&payload(n, 200)[..]));
    }
    for who in 0..2 {
        for n in 0..300 {
            assert_eq!(hit(&a, 1000 + who * 1000 + n).as_deref(), Some(&payload(n, 100 + n as usize)[..]), "{who} {n}");
        }
    }
    for n in 0..100 {
        assert_eq!(hit(&a, 5000 + n).as_deref(), Some(&payload(5000 + n, 90)[..]));
    }
    assert_eq!(a.stats().damaged, 0);
}

#[test]
fn a_large_entry_round_trips() {
    let dir = Dir::new("large");
    let a = open(&dir, "2.2.8");
    let big = payload(9, 40 << 20);
    a.put(key(9), big.clone(), false);
    a.put(key(10), payload(10, 5), false);
    a.flush(WAIT);
    drop(a);
    let a = open(&dir, "2.2.8");
    assert_eq!(hit(&a, 9).map(|b| b.len()), Some(40 << 20));
    assert!(hit(&a, 9).is_some_and(|b| b[..] == big[..]));
    assert!(hit(&a, 10).is_some());
    assert_eq!(a.stats().bytes_read, (40 << 20) * 2 + 5);
}

#[test]
fn a_damaged_record_is_a_miss_until_it_is_replaced() {
    let dir = Dir::new("damaged");
    let a = open(&dir, "2.2.8");
    a.put(key(1), payload(1, 500), false);
    a.put(key(2), payload(2, 500), false);
    a.flush(WAIT);
    drop(a);
    // Flip a payload byte of the first record.
    let dat = dir.0.join("t.vad");
    let mut bytes = std::fs::read(&dat).unwrap();
    bytes[HEADER as usize + REC_HEAD + 10] ^= 0xff;
    std::fs::write(&dat, bytes).unwrap();
    let a = open(&dir, "2.2.8");
    assert_eq!(a.get(&key(1), true), Lookup::Damaged);
    assert!(hit(&a, 2).is_some());
    a.put(key(1), payload(1, 500), true);
    a.flush(WAIT);
    assert_eq!(hit(&a, 1).as_deref(), Some(&payload(1, 500)[..]));
    assert!(a.gauges().garbage_bytes >= 500);
    drop(a);
    let a = open(&dir, "2.2.8");
    assert_eq!(hit(&a, 1).as_deref(), Some(&payload(1, 500)[..]));
    assert_eq!(a.gauges().entries, 2);
}

#[test]
fn a_file_of_another_format_is_left_alone() {
    let dir = Dir::new("format");
    std::fs::write(dir.0.join("t.vad"), b"not an archive at all, but long enough").unwrap();
    assert!(Archive::open(&dir.0, "t", "2.2.8").is_err());
    assert_eq!(std::fs::read(dir.0.join("t.vad")).unwrap(), b"not an archive at all, but long enough");
    assert!(Archive::open(&dir.0, "u", "bad;version").is_err());
}

#[test]
fn the_64th_version_is_the_last() {
    let dir = Dir::new("versions");
    for i in 0..MAX_VERSIONS {
        Archive::open(&dir.0, "t", &format!("1.0.{i}")).unwrap();
    }
    assert!(Archive::open(&dir.0, "t", "1.0.99").is_err());
    // A known one still opens.
    Archive::open(&dir.0, "t", "1.0.3").unwrap();
}

#[test]
fn compaction_keeps_what_the_filter_keeps() {
    let dir = Dir::new("compact");
    let a = open(&dir, "2.2.6");
    for n in 0..20 {
        a.put(key(n), payload(n, 400), false);
    }
    a.flush(WAIT);
    drop(a);
    let b = open(&dir, "2.2.7");
    for n in 10..20 {
        assert!(b.touch(&key(n)));
    }
    for n in 20..25 {
        b.put(key(n), payload(n, 400), false);
    }
    // A replaced entry leaves dead bytes behind.
    b.put(key(11), payload(11, 400), true);
    b.flush(WAIT);
    drop(b);
    let before = std::fs::metadata(dir.0.join("t.vad")).unwrap().len();
    let report = Archive::compact(&dir.0, "t", |tags, _| tags.contains(&"2.2.7")).unwrap();
    assert_eq!((report.before_entries, report.after_entries, report.dropped_entries), (25, 15, 10));
    assert!(std::fs::metadata(dir.0.join("t.vad")).unwrap().len() < before);
    let c = open(&dir, "2.2.7");
    assert_eq!(c.gauges().entries, 15);
    assert_eq!(c.gauges().garbage_bytes, 0);
    for n in 0..25 {
        assert_eq!(hit(&c, n).is_some(), n >= 10, "entry {n}");
    }
    assert_eq!(c.tags_of(&key(12)).as_deref(), Some("2.2.6;2.2.7"));
    assert_eq!(c.tags_of(&key(22)).as_deref(), Some("2.2.7"));
    // Kept entries keep all their tags.
    assert_eq!(c.gauges().versions, 2);
}

#[test]
fn index_records_are_told_from_torn_ones() {
    let mut out = Vec::new();
    put_record(&mut out, &key(1), 16, 7, 99, 0b101);
    tags_record(&mut out, &key(1), 0b10);
    version_record(&mut out, 2, "2.2.8");
    let mut at = 0;
    let mut n = 0;
    while at < out.len() {
        match parse_record(&out[at..]) {
            Parsed::Ok(_, size) => at += size,
            _ => panic!("record {n} at {at}"),
        }
        n += 1;
    }
    assert_eq!(n, 3);
    for cut in 1..out.len() {
        // A cut at any byte of the last record is incomplete, never a wrong record.
        if let Parsed::Ok(_, size) = parse_record(&out[..cut]) {
            assert!(size <= cut);
        }
    }
    let mut bad = out.clone();
    bad[10] ^= 1;
    assert!(matches!(parse_record(&bad), Parsed::Bad));
}
