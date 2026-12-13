//! The migration tool on synthetic caches and archives in a temporary folder: no game, no real cache.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};

use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new(what: &str) -> Dir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::var_os("CARGO_TARGET_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let dir = base.join("migrate-tests").join(format!("{what}-{}-{}", std::process::id(), N.fetch_add(1, Relaxed)));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const TEST_TAG: &str = "3.1.1-test";

fn no_cancel() -> &'static AtomicBool {
    Box::leak(Box::new(AtomicBool::new(false)))
}

/// Shaders can only be made by the translator; the tests' shaders are `VSH1` and some bytes.
fn lenient_shader(bytes: &[u8]) -> bool {
    bytes.starts_with(b"VSH1")
}

fn checks() -> Checks {
    Checks { shader: lenient_shader, blob: vg_gpu::pipeline::unframe_blob }
}

/// The loose blob file's bytes: the header the game writes, then the blob.
fn framed(blob: &[u8]) -> Vec<u8> {
    let mut out = b"VICBLOB1".to_vec();
    out.extend_from_slice(&(blob.len() as u64).to_le_bytes());
    out.extend_from_slice(&blake3::hash(blob).as_bytes()[..16]);
    out.extend_from_slice(blob);
    out
}

fn name_of(n: u32, hex_len: usize) -> String {
    let mut h = blake3::hash(&n.to_le_bytes()).to_hex().to_string();
    while h.len() < hex_len {
        h.push_str(&blake3::hash(h.as_bytes()).to_hex());
    }
    h.truncate(hex_len);
    h
}

fn shader_payload(n: u32) -> Vec<u8> {
    let mut v = b"VSH1".to_vec();
    v.extend((0..200 + n as usize % 50).map(|i| (i as u32 + n) as u8));
    v
}

fn blob_payload(n: u32) -> Vec<u8> {
    (0..300 + n as usize % 70).map(|i| (i as u32 * 7 + n) as u8).collect()
}

fn put_file(dir: &Path, hex: &str, bytes: &[u8]) {
    let (shard, rest) = hex.split_at(2);
    std::fs::create_dir_all(dir.join(shard)).unwrap();
    std::fs::write(dir.join(shard).join(rest), bytes).unwrap();
}

/// A cache with `shaders` shaders, `blobs` blobs in one scope, and the clutter a real one has.
fn make_cache(root: &Dir, shaders: u32, blobs: u32) -> PathBuf {
    let cache = root.join("cache");
    for n in 0..shaders {
        put_file(&cache.join("shaders"), &name_of(n, 64), &shader_payload(n));
    }
    for n in 0..blobs {
        put_file(&cache.join("pipelines/blobs-windows-v1-test-plain"), &name_of(1000 + n, 32), &framed(&blob_payload(n)));
    }
    cache
}

/// Every file under `root` with the hash of its bytes: to show that nothing changed.
fn snapshot(root: &Path) -> BTreeMap<String, blake3::Hash> {
    let mut map = BTreeMap::new();
    fn walk(dir: &Path, root: &Path, map: &mut BTreeMap<String, blake3::Hash>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, map);
            } else if p.extension().is_none_or(|e| e != "val") {
                // (the `.val` file is the writer lock: empty, and made whenever an archive is opened for writing)
                map.insert(p.strip_prefix(root).unwrap().to_string_lossy().into_owned(), blake3::hash(&std::fs::read(&p).unwrap()));
            }
        }
    }
    walk(root, root, &mut map);
    map
}

fn opts(out: &Path, apply: bool) -> Options {
    let mut o = Options::new(out.to_path_buf());
    o.apply = apply;
    o.tag = TEST_TAG.to_owned();
    o.jobs = 3;
    o.even_if_running = true;
    o.verify_all = true;
    o
}

fn quiet(_: &str) {}

fn contents(archive_dir: &Path, name: &str) -> BTreeMap<Key, Vec<u8>> {
    let r = Reader::open(archive_dir, name).unwrap();
    r.items().into_iter().map(|i| (i.key, r.read(&i).expect("whole"))).collect()
}

#[test]
fn a_dry_run_writes_nothing_not_even_a_folder() {
    let root = Dir::new("dry");
    let cache = make_cache(&root, 20, 30);
    let out = cache.join("archive");
    let before = snapshot(&root.0);
    let report = create(&cache, &opts(&out, false), &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(snapshot(&root.0), before, "no file changed or appeared");
    assert!(!out.exists(), "not even the archive folder");
    assert!(report.dry_run);
    let (offered, to_add, already, skipped) = report.totals();
    assert_eq!((offered, to_add, already, skipped), (50, 50, 0, 0));
    assert!(report.estimate_migrate_s >= 0.0 && report.estimate_rebuild_s > 0.0);
}

#[test]
fn create_makes_one_archive_per_store_with_every_entry_and_leaves_the_source_alone() {
    let root = Dir::new("create");
    let cache = make_cache(&root, 40, 25);
    let out = cache.join("archive");
    let before = snapshot(&cache.join("shaders"));
    let before_blobs = snapshot(&cache.join("pipelines"));
    let report = create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(snapshot(&cache.join("shaders")), before, "the loose shaders are byte for byte as they were");
    assert_eq!(snapshot(&cache.join("pipelines")), before_blobs, "the loose blobs too");
    assert_eq!(report.totals().1, 65);
    // Two archives, no staging left behind.
    let mut names: Vec<String> = std::fs::read_dir(&out).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["blobs-windows-v1-test-plain.vad", "blobs-windows-v1-test-plain.vai", "shaders.vad", "shaders.vai"]);
    // The payloads are what the files held: shaders whole, blobs without their header.
    let shaders = contents(&out, "shaders");
    assert_eq!(shaders.len(), 40);
    for n in 0..40 {
        let key = key_of_name(Kind::Shaders, &name_of(n, 64)[..2], &name_of(n, 64)[2..]).unwrap();
        assert_eq!(shaders[&key], shader_payload(n));
    }
    let blobs = contents(&out, "blobs-windows-v1-test-plain");
    for n in 0..25 {
        let name = name_of(1000 + n, 32);
        let key = key_of_name(Kind::Blobs, &name[..2], &name[2..]).unwrap();
        assert_eq!(blobs[&key], blob_payload(n));
    }
    // Tagged with the version given, and verifiable.
    let r = Reader::open(&out, "shaders").unwrap();
    assert!(r.items().iter().all(|i| i.tags == [TEST_TAG]));
    let v = verify(&out.join("shaders.vad"), None, no_cancel(), &mut quiet).unwrap();
    assert!(v.ok() && v.checked == 40);
}

#[test]
fn running_create_again_adds_nothing_and_a_new_loose_file_adds_just_itself() {
    let root = Dir::new("idem");
    let cache = make_cache(&root, 10, 10);
    let out = cache.join("archive");
    create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let first = snapshot(&out);
    let again = create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(again.totals().1, 0, "nothing to add");
    assert_eq!(again.totals().2, 20, "all of it was already there");
    assert_eq!(snapshot(&out), first, "the archives did not change by a byte");
    put_file(&cache.join("shaders"), &name_of(500, 64), &shader_payload(500));
    let third = create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(third.totals().1, 1);
    assert_eq!(contents(&out, "shaders").len(), 11);
}

#[test]
fn what_is_not_a_whole_entry_is_skipped_with_its_reason() {
    let root = Dir::new("skips");
    let cache = make_cache(&root, 5, 5);
    // A temp file, a name that is no key, an empty file, a torn blob, a shader that does not decode.
    put_file(&cache.join("shaders"), &name_of(900, 64), b"");
    std::fs::create_dir_all(cache.join("shaders/00")).unwrap();
    std::fs::write(cache.join("shaders/00/.tmp-1-2"), b"partial").unwrap();
    std::fs::write(cache.join("shaders/00/notes.txt"), b"hello").unwrap();
    put_file(&cache.join("shaders"), &name_of(901, 64), b"not a shader");
    let torn = framed(&blob_payload(1));
    put_file(&cache.join("pipelines/blobs-windows-v1-test-plain"), &name_of(902, 32), &torn[..torn.len() - 3]);
    let report = create(&cache, &opts(&cache.join("archive"), true), &checks(), no_cancel(), &mut quiet).unwrap();
    let shaders = report.groups.iter().find(|g| g.name == "shaders").unwrap();
    assert_eq!(shaders.migrated, 5);
    for why in [SKIP_EMPTY, SKIP_TEMP, SKIP_NAME, SKIP_DAMAGED_SHADER] {
        assert_eq!(shaders.skips.0.get(why), Some(&1), "{why}");
    }
    let blobs = report.groups.iter().find(|g| g.name.starts_with("blobs")).unwrap();
    assert_eq!((blobs.migrated, blobs.skips.0.get(SKIP_DAMAGED_BLOB)), (5, Some(&1)));
}

#[test]
fn import_round_trips_deduplicates_and_keeps_the_source() {
    let root = Dir::new("import");
    let cache = make_cache(&root, 30, 12);
    let a = root.join("a");
    create(&cache, &opts(&a, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let source_before = snapshot(&a);
    // Into an empty place: all of it arrives, byte for byte.
    let b = root.join("b");
    let r = import(&a, Some("shaders"), &[], false, &opts(&b, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 30);
    assert_eq!(contents(&b, "shaders"), contents(&a, "shaders"));
    // Again: nothing new, nothing rewritten.
    let b_before = snapshot(&b);
    let again = import(&a, Some("shaders"), &[], false, &opts(&b, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(again.totals().1, 0);
    assert_eq!(snapshot(&b), b_before, "an import that adds nothing leaves the archive as it was");
    // A second source with 10 of the same and 5 new: only the 5 are added.
    let cache2 = root.join("cache2");
    for n in 20..35 {
        put_file(&cache2.join("shaders"), &name_of(n, 64), &shader_payload(n));
    }
    let c = root.join("c");
    create(&cache2, &opts(&c, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let r = import(&c, Some("shaders"), &[], false, &opts(&b, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!((r.totals().1, r.totals().2), (5, 10));
    assert_eq!(contents(&b, "shaders").len(), 35);
    assert_eq!(snapshot(&a), source_before, "the archive that was read is untouched");
    assert!(verify(&b.join("shaders.vad"), None, no_cancel(), &mut quiet).unwrap().ok());
}

#[test]
fn entries_of_another_version_are_refused_with_the_reason_unless_asked_for() {
    let root = Dir::new("version");
    let cache = make_cache(&root, 8, 0);
    let old = root.join("old");
    let mut o = opts(&old, true);
    o.tag = "3.0.3".to_owned();
    create(&cache, &o, &checks(), no_cancel(), &mut quiet).unwrap();
    let dest = root.join("dest");
    let r = import(&old, Some("shaders"), &[], false, &opts(&dest, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 0, "nothing of this build's version in it");
    assert_eq!(r.groups[0].skips.total(), 8);
    let why = r.groups[0].skips.0.keys().next().unwrap();
    assert!(why.contains("3.0.3") && why.contains("--from-version"), "{why}");
    assert!(!dest.join("shaders.vad").exists(), "a refusal creates nothing");
    // Asked for by version: they come in with their own tag and this build's.
    let r = import(&old, Some("shaders"), &["3.0.3".to_owned()], false, &opts(&dest, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 8);
    let items = Reader::open(&dest, "shaders").unwrap().items();
    assert!(items.iter().all(|i| i.tags == ["3.0.3", TEST_TAG] || i.tags == [TEST_TAG, "3.0.3"]), "{:?}", items[0].tags);
    // Any version: the same archive again into a third place.
    let third = root.join("third");
    let r = import(&old, Some("shaders"), &[], true, &opts(&third, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 8);
}

#[test]
fn a_foreign_or_cut_archive_is_refused_and_damaged_records_are_not_taken() {
    let root = Dir::new("torn");
    let cache = make_cache(&root, 12, 0);
    let a = root.join("a");
    create(&cache, &opts(&a, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let dest = root.join("dest");
    // A format number from the future.
    let future = root.join("future");
    std::fs::create_dir_all(&future).unwrap();
    for ext in ["vad", "vai"] {
        let mut bytes = std::fs::read(a.join(format!("shaders.{ext}"))).unwrap();
        bytes[8..12].copy_from_slice(&99u32.to_le_bytes());
        std::fs::write(future.join(format!("shaders.{ext}")), bytes).unwrap();
    }
    let e = import(&future, Some("shaders"), &[], false, &opts(&dest, true), no_cancel(), &mut quiet).unwrap_err();
    assert!(format!("{e:#}").contains("format 99"), "{e:#}");
    // Shorter than a header.
    let stub = root.join("stub");
    std::fs::create_dir_all(&stub).unwrap();
    std::fs::write(stub.join("shaders.vad"), b"VIGARC").unwrap();
    std::fs::write(stub.join("shaders.vai"), b"VIGARC").unwrap();
    assert!(import(&stub, Some("shaders"), &[], false, &opts(&dest, true), no_cancel(), &mut quiet).is_err());
    // Not an archive at all.
    std::fs::write(stub.join("shaders.vad"), vec![7u8; 64]).unwrap();
    std::fs::write(stub.join("shaders.vai"), vec![7u8; 64]).unwrap();
    assert!(import(&stub, Some("shaders"), &[], false, &opts(&dest, true), no_cancel(), &mut quiet).is_err());
    assert!(!dest.exists() || !dest.join("shaders.vad").exists(), "nothing was made from a refused source");
    // The last record of the data file is cut (the disk lost its end): that entry is not taken, the rest are.
    let cut = root.join("cut");
    std::fs::create_dir_all(&cut).unwrap();
    std::fs::copy(a.join("shaders.vai"), cut.join("shaders.vai")).unwrap();
    let mut data = std::fs::read(a.join("shaders.vad")).unwrap();
    data.truncate(data.len() - 7);
    std::fs::write(cut.join("shaders.vad"), data).unwrap();
    let v = verify(&cut, Some("shaders"), no_cancel(), &mut quiet).unwrap();
    assert_eq!((v.damaged, v.ok()), (1, false), "verify names the damage");
    let r = import(&cut, Some("shaders"), &[], false, &opts(&dest, true), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 11);
    assert_eq!(r.groups[0].skips.0.get(SKIP_DAMAGED_RECORD), Some(&1));
    // A torn write at the end of the index is reported and the whole entries before it are used.
    let torn = root.join("torn-index");
    std::fs::create_dir_all(&torn).unwrap();
    std::fs::copy(a.join("shaders.vad"), torn.join("shaders.vad")).unwrap();
    let mut idx = std::fs::read(a.join("shaders.vai")).unwrap();
    idx.extend_from_slice(&[1, 2, 3, 4, 5, 6, 7]);
    std::fs::write(torn.join("shaders.vai"), idx).unwrap();
    let before = snapshot(&torn);
    let v = verify(&torn, Some("shaders"), no_cancel(), &mut quiet).unwrap();
    assert!(v.ok() && v.torn_index_bytes == 7);
    assert_eq!(snapshot(&torn), before, "reading an archive never cuts its torn tail");
    assert_eq!(describe(&torn, Some("shaders")).unwrap().iter().filter(|l| l.contains("torn tail")).count(), 1);
}

static CALLS: AtomicUsize = AtomicUsize::new(0);
static TRIP: AtomicBool = AtomicBool::new(false);

fn tripping_shader(bytes: &[u8]) -> bool {
    if CALLS.fetch_add(1, Relaxed) == 25 {
        TRIP.store(true, Relaxed);
    }
    lenient_shader(bytes)
}

#[test]
fn a_run_that_is_stopped_resumes_from_its_staging_files_even_after_a_torn_write() {
    let root = Dir::new("resume");
    let cache = make_cache(&root, 80, 0);
    let out = root.join("out");
    let mut o = opts(&out, true);
    o.jobs = 1;
    let tripping = Checks { shader: tripping_shader, blob: vg_gpu::pipeline::unframe_blob };
    let first = create(&cache, &o, &tripping, &TRIP, &mut quiet).unwrap();
    assert!(first.cancelled && first.groups[0].outcome.starts_with("stopped"), "{:?}", first.groups[0].outcome);
    assert!(!out.join("shaders.vad").exists(), "nothing is published until it is whole");
    let staging = out.join(".migrate");
    assert!(staging.join("shaders.vad").exists(), "the staging pair is kept");
    // What a kill in the middle of a write leaves: bytes after the last committed record, in both files.
    for ext in ["vad", "vai"] {
        let mut f = std::fs::OpenOptions::new().append(true).open(staging.join(format!("shaders.{ext}"))).unwrap();
        std::io::Write::write_all(&mut f, &[0xAB; 37]).unwrap();
    }
    let loose_before = snapshot(&cache);
    let second = create(&cache, &o, &checks(), no_cancel(), &mut quiet).unwrap();
    assert!(!second.cancelled);
    let (_, added, already, _) = second.totals();
    assert!(already > 0 && added + already == 80, "the entries of the first run are not read again ({added} + {already})");
    assert!(!staging.exists(), "staging is removed once the archive is in place");
    assert_eq!(contents(&out, "shaders").len(), 80);
    assert!(verify(&out.join("shaders.vad"), None, no_cancel(), &mut quiet).unwrap().ok());
    assert_eq!(snapshot(&cache), loose_before, "the source was never touched");
}

#[test]
fn an_archive_that_is_there_is_appended_to_never_replaced() {
    let root = Dir::new("append");
    let cache = make_cache(&root, 10, 0);
    let out = root.join("out");
    create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let data_before = std::fs::read(out.join("shaders.vad")).unwrap();
    put_file(&cache.join("shaders"), &name_of(700, 64), &shader_payload(700));
    create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    let data_after = std::fs::read(out.join("shaders.vad")).unwrap();
    assert!(data_after.starts_with(&data_before), "earlier records are not rewritten");
    assert!(data_after.len() > data_before.len());
    // Half an archive in the place is not something to build over.
    std::fs::remove_file(out.join("shaders.vai")).unwrap();
    let e = create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap_err();
    assert!(format!("{e:#}").contains("shaders"), "{e:#}");
}

#[test]
fn only_files_written_since_a_date_are_taken() {
    let root = Dir::new("since");
    let cache = make_cache(&root, 6, 0);
    let mut o = opts(&root.join("out"), false);
    o.modified_since = parse_date("2999-01-01");
    let r = create(&cache, &o, &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.groups[0].offered, 0);
    assert_eq!(r.groups[0].skips.0.get(SKIP_OLD), Some(&6));
    o.modified_since = parse_date("2000-01-01");
    assert_eq!(create(&cache, &o, &checks(), no_cancel(), &mut quiet).unwrap().groups[0].offered, 6);
    assert!(parse_date("2026-12-12").is_some() && parse_date("12/12/2026").is_none() && parse_date("2026-13-01").is_none());
    assert_eq!(parse_date("1970-01-02"), Some(SystemTime::UNIX_EPOCH + Duration::from_secs(86_400)));
}

#[test]
fn names_become_keys_only_when_they_are_cache_keys() {
    let h = name_of(1, 64);
    assert!(key_of_name(Kind::Shaders, &h[..2], &h[2..]).is_some());
    assert!(key_of_name(Kind::Blobs, &h[..2], &h[2..]).is_none(), "a shader's name is no blob's");
    let b = name_of(1, 32);
    assert!(key_of_name(Kind::Blobs, &b[..2], &b[2..]).is_some());
    assert!(key_of_name(Kind::Blobs, &b[..2], &b[2..].to_uppercase()).is_none(), "the cache names are lower case");
    assert!(key_of_name(Kind::Blobs, "zz", &b[2..]).is_none());
    // The key is the name's first 16 bytes, which is how the archive's own key_of reads a 32-byte hash.
    let full: [u8; 32] = std::array::from_fn(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap());
    assert_eq!(key_of_name(Kind::Shaders, &h[..2], &h[2..]), Some(vg_pipeline::archive::key_of(&full)));
}

#[test]
fn the_progress_line_is_read_back_and_the_proposal_counts_what_is_not_archived() {
    assert_eq!(parse_progress("migrating 12 / 345"), Some((12, 345)));
    assert_eq!(parse_progress("shaders: packing"), None);
    let root = Dir::new("scan");
    let cache = make_cache(&root, 30, 10);
    let out = cache.join("archive");
    let cancel = no_cancel();
    let s = scan(&cache, &out, TEST_TAG, cancel);
    let p = propose(&s);
    assert_eq!((p.files, p.shaders, p.blobs), (40, 30, 10));
    assert!(p.bytes > 0 && p.rebuild_s > 0.0 && p.migrate_s > 0.0 && p.other.is_empty());
    // After a migration there is nothing to propose.
    create(&cache, &opts(&out, true), &checks(), cancel, &mut quiet).unwrap();
    let done = propose(&scan(&cache, &out, TEST_TAG, cancel));
    assert!(done.is_empty(), "{done:?}");
    // A loose file made later is proposed again, alone.
    put_file(&cache.join("shaders"), &name_of(600, 64), &shader_payload(600));
    let more = propose(&scan(&cache, &out, TEST_TAG, cancel));
    assert_eq!((more.files, more.shaders), (1, 1));
    // An archive that holds nothing of this version is offered for import.
    let other = propose(&scan(&cache, &out, "9.9.9", cancel));
    assert_eq!(other.other.len(), 2);
}

#[test]
fn a_blob_header_this_tool_reads_is_the_one_the_game_writes() {
    // `unframe_blob` is the game's own check; this pins the framing the tests build to it.
    let blob = blob_payload(3);
    assert_eq!(vg_gpu::pipeline::unframe_blob(&framed(&blob)), Some(&blob[..]));
    let mut bad = framed(&blob);
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(vg_gpu::pipeline::unframe_blob(&bad), None);
}

#[test]
fn a_staging_pair_that_was_complete_but_not_renamed_in_is_published_by_the_next_run() {
    let root = Dir::new("staged");
    let cache = make_cache(&root, 15, 0);
    let out = root.join("out");
    create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    // What a kill between the last write and the rename leaves: the whole pair, still in staging.
    let staging = out.join(".migrate");
    std::fs::create_dir_all(&staging).unwrap();
    for ext in ["vad", "vai"] {
        std::fs::rename(out.join(format!("shaders.{ext}")), staging.join(format!("shaders.{ext}"))).unwrap();
    }
    let before = contents(&staging, "shaders");
    let r = create(&cache, &opts(&out, true), &checks(), no_cancel(), &mut quiet).unwrap();
    assert_eq!(r.totals().1, 0, "nothing is read or written again");
    assert!(r.groups[0].outcome.starts_with("published"), "{}", r.groups[0].outcome);
    assert_eq!(contents(&out, "shaders"), before);
    assert!(!staging.exists());
}

/// The key of a shader in the loose cache, built as the layer builds it (`shader_cache::cached`).
fn loose_key(build: &[u8; 32], container: &[u8]) -> vg_pipeline::CacheKey {
    let rules = [9u8; 32];
    let input = [&build[..], &[0u8], &[0u8], &rules[..], container].concat();
    vg_pipeline::CacheKey::from_slices("shader.dxil", 2, &[&input])
}

/// Runs the layer's packed lookup for a container; true when it had to translate (a miss).
fn runtime_missed(archive: &Archive, build: &[u8; 32], container: &[u8]) -> bool {
    let missed = AtomicBool::new(false);
    let _ = vg_gpu::shader_cache::packed(archive, "shader.dxil", build, false, false, &[9u8; 32], container, |_| {
        missed.store(true, Relaxed);
        Err("translated".to_owned())
    });
    missed.load(Relaxed)
}

#[test]
fn a_shader_migrated_from_the_loose_cache_is_a_hit_for_the_runtime_and_another_version_is_a_miss() {
    let root = Dir::new("roundtrip");
    let cache = root.join("cache");
    let loose = vg_pipeline::Cache::open(cache.join("shaders")).unwrap();
    let (this, other) = ([7u8; 32], [8u8; 32]);
    for n in 0..6u8 {
        loose.put(&loose_key(&this, &[n, 1, 2]), &vg_gpu::shader_cache::synthetic_entry(n)).unwrap();
    }
    let out = cache.join("archive");
    let real_checks = Checks { shader: vg_gpu::shader_cache::entry_is_whole, blob: vg_gpu::pipeline::unframe_blob };
    let report = create(&cache, &opts(&out, true), &real_checks, no_cancel(), &mut quiet).unwrap();
    assert_eq!(report.totals().1, 6);
    // The runtime opens the archive as the layer does (its own version tag) and looks each one up.
    let archive = Archive::open(&out, "shaders", "3.1.0").unwrap();
    for n in 0..6u8 {
        assert!(!runtime_missed(&archive, &this, &[n, 1, 2]), "migrated shader {n} is found");
    }
    assert!(runtime_missed(&archive, &other, &[0, 1, 2]), "the key of another version (another build hash) is a miss");
    assert!(runtime_missed(&archive, &this, &[99, 1, 2]), "an entry that was never cached is a miss");
}

/// An archive written earlier (the experiment's, tagged with its crate version) is read as it is.
#[test]
fn an_existing_archive_with_other_version_tags_is_read_as_it_is() {
    let root = Dir::new("existing");
    let out = root.join("archive");
    let key = vg_pipeline::archive::key_of(loose_key(&[7u8; 32], &[1, 1]).as_bytes());
    {
        let old = Archive::open(&out, "shaders", "0.1.0").unwrap();
        old.put(key, vg_gpu::shader_cache::synthetic_entry(1).into(), false);
        old.flush(Duration::from_secs(10));
    }
    let before = snapshot(&out);
    let now = Archive::open(&out, "shaders", "3.1.0").unwrap();
    assert!(!runtime_missed(&now, &[7u8; 32], &[1, 1]), "an entry tagged by another version is served by its key");
    drop(now);
    let versions = Reader::open(&out, "shaders").unwrap().items().iter().flat_map(|i| i.tags.clone()).collect::<Vec<_>>();
    assert!(versions.contains(&"0.1.0".to_owned()), "its own tag is kept: {versions:?} (before: {} files)", before.len());
}

/// Reads a COPY of a real archive (set `VIGILANTE_TEST_ARCHIVE_COPY` to the folder, `..._NAME` to the archive name).
#[test]
#[ignore = "needs a copy of a real archive"]
fn a_real_archive_copy_is_opened_and_its_entries_read() {
    let dir = PathBuf::from(std::env::var_os("VIGILANTE_TEST_ARCHIVE_COPY").expect("folder of the copy"));
    let name = std::env::var("VIGILANTE_TEST_ARCHIVE_NAME").unwrap_or_else(|_| "shaders".to_owned());
    let items = Reader::open(&dir, &name).unwrap().items();
    assert!(!items.is_empty());
    let archive = Archive::open(&dir, &name, "3.1.0").unwrap();
    for item in items.iter().take(500) {
        assert!(matches!(archive.get(&item.key, true), vg_pipeline::archive::Lookup::Hit(_)));
    }
    println!("{} entries, 500 read through the runtime's open and get", items.len());
}
