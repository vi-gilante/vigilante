//! A packed cache: one append-only data file and one append-only index file
//! in place of a loose file per entry (design: `cache-archive-design-2026-12-12.md`).
//!
//! - `<name>.vad`: a 16-byte header, then records one after another
//!   (record magic, 16-byte key, payload length, 8-byte check, payload).
//!   Nothing written is ever rewritten.
//! - `<name>.vai`: a 16-byte header, then a log of CRC-protected records:
//!   `Put` (where an entry's record is, its check, the version tags), `Tags`
//!   (versions added to an entry) and `Version` (the table giving a version id its
//!   name). The last `Put` of a key wins, `Tags` union. An index record is
//!   written after the data it names, so only the index commits an entry.
//! - `<name>.val`: the writer lock. A writer holds it for one batch only
//!   (the game and the pre-warm process may both write); readers never lock.
//!
//! An entry is valid for a set of launcher versions (`2.2.6;2.2.7`). The key is
//! the proof that an entry fits a build (the caller puts what decides the
//! entry into it); the tags only record which versions used it, so a later
//! "clear" can drop what no wanted version used ([`Archive::compact`]).
//!
//! Crash safety: a torn index record fails its CRC and ends the parse; data
//! after the last committed record is not named by anything. A writer, under
//! the lock, cuts both back to their logical ends; a reader never cuts.

use std::collections::{HashMap, VecDeque};
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

/// An entry's key: the first 16 bytes of a 32-byte hash.
pub type Key = [u8; 16];

/// The first 16 bytes of a 32-byte hash.
pub fn key_of(hash: &[u8; 32]) -> Key {
    let mut key = [0u8; 16];
    key.copy_from_slice(&hash[..16]);
    key
}

const DATA_MAGIC: &[u8; 8] = b"VIGARCHD";
const INDEX_MAGIC: &[u8; 8] = b"VIGARCHI";
/// The layout of the files.
const FORMAT: u32 = 1;
const HEADER: u64 = 16;
const REC_MAGIC: u32 = u32::from_le_bytes(*b"VREC");
/// Magic, key, payload length, check.
const REC_HEAD: usize = 4 + 16 + 4 + 8;
/// A payload over this is not stored.
pub const MAX_PAYLOAD: usize = 1 << 30;
/// Entries waiting for the writer, in bytes; a put past it is written by the caller.
const QUEUE_BYTES: u64 = 256 << 20;
const BATCH_ENTRIES: usize = 64;
const BATCH_BYTES: usize = 8 << 20;
const LOCK_WAIT: Duration = Duration::from_secs(5);
const SYNC_EVERY: Duration = Duration::from_secs(10);
/// Version ids are bits of a u64.
pub const MAX_VERSIONS: usize = 64;
const SHARDS: usize = 16;

const T_PUT: u8 = 1;
const T_TAGS: u8 = 2;
const T_VERSION: u8 = 3;

// --- small helpers ---------------------------------------------------------

const CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn crc32(bytes: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in bytes {
        c = CRC_TABLE[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// The first 8 bytes of the payload's blake3.
fn check_of(payload: &[u8]) -> u64 {
    u64::from_le_bytes(blake3::hash(payload).as_bytes()[..8].try_into().unwrap_or_default())
}

#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_read(f, buf, off)
}
#[cfg(windows)]
fn write_at(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::windows::fs::FileExt::seek_write(f, buf, off)
}
#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::read_at(f, buf, off)
}
#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> io::Result<usize> {
    std::os::unix::fs::FileExt::write_at(f, buf, off)
}

fn read_exact_at(f: &File, mut buf: &mut [u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match read_at(f, buf, off) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => {
                buf = &mut buf[n..];
                off += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn write_all_at(f: &File, mut buf: &[u8], mut off: u64) -> io::Result<()> {
    while !buf.is_empty() {
        match write_at(f, buf, off) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                buf = &buf[n..];
                off += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// A key as a map key: its second half is already a uniform hash.
#[derive(Clone, Copy, PartialEq, Eq)]
struct K(Key);

impl Hash for K {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(u64::from_le_bytes(self.0[8..].try_into().unwrap_or_default()));
    }
}

#[derive(Default)]
struct IdHasher(u64);

impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v;
    }
}

type Map = HashMap<K, Entry, BuildHasherDefault<IdHasher>>;

#[derive(Clone, Copy)]
struct Entry {
    offset: u64,
    check: u64,
    len: u32,
    /// Bit i: version id i.
    tags: u64,
}

impl Entry {
    fn record_len(&self) -> u64 {
        REC_HEAD as u64 + u64::from(self.len)
    }
}

fn shard_of(key: &Key) -> usize {
    usize::from(key[0]) % SHARDS
}

// --- index records ---------------------------------------------------------

fn mask_ids(mask: u64) -> impl Iterator<Item = u16> {
    (0..MAX_VERSIONS as u16).filter(move |i| mask >> i & 1 == 1)
}

fn put_record(out: &mut Vec<u8>, key: &Key, offset: u64, len: u32, check: u64, tags: u64) {
    let start = out.len();
    out.push(T_PUT);
    out.extend_from_slice(key);
    out.extend_from_slice(&offset.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&check.to_le_bytes());
    out.push(tags.count_ones() as u8);
    for id in mask_ids(tags) {
        out.extend_from_slice(&id.to_le_bytes());
    }
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_le_bytes());
}

fn tags_record(out: &mut Vec<u8>, key: &Key, tags: u64) {
    let start = out.len();
    out.push(T_TAGS);
    out.extend_from_slice(key);
    out.push(tags.count_ones() as u8);
    for id in mask_ids(tags) {
        out.extend_from_slice(&id.to_le_bytes());
    }
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_le_bytes());
}

fn version_record(out: &mut Vec<u8>, id: u16, name: &str) {
    let start = out.len();
    out.push(T_VERSION);
    out.extend_from_slice(&id.to_le_bytes());
    out.push(name.len() as u8);
    out.extend_from_slice(name.as_bytes());
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_le_bytes());
}

enum Rec<'a> {
    Put { key: Key, offset: u64, len: u32, check: u64, tags: u64 },
    Tags { key: Key, tags: u64 },
    Version { id: u16, name: &'a str },
}

enum Parsed<'a> {
    Ok(Rec<'a>, usize),
    /// The buffer ends inside a record.
    Incomplete,
    /// Not a record (bad type, CRC or content).
    Bad,
}

fn parse_record(buf: &[u8]) -> Parsed<'_> {
    let Some(&kind) = buf.first() else { return Parsed::Incomplete };
    let u64_at = |at: usize| u64::from_le_bytes(buf[at..at + 8].try_into().unwrap_or_default());
    // The record's length once its variable part is known.
    let (size, ids_at, n) = match kind {
        T_PUT => {
            if buf.len() < 38 {
                return Parsed::Incomplete;
            }
            let n = usize::from(buf[37]);
            (38 + 2 * n + 4, 38, n)
        }
        T_TAGS => {
            if buf.len() < 18 {
                return Parsed::Incomplete;
            }
            let n = usize::from(buf[17]);
            (18 + 2 * n + 4, 18, n)
        }
        T_VERSION => {
            if buf.len() < 4 {
                return Parsed::Incomplete;
            }
            let n = usize::from(buf[3]);
            (4 + n + 4, 4, n)
        }
        _ => return Parsed::Bad,
    };
    if buf.len() < size {
        return Parsed::Incomplete;
    }
    let stored = u32::from_le_bytes(buf[size - 4..size].try_into().unwrap_or_default());
    if crc32(&buf[..size - 4]) != stored {
        return Parsed::Bad;
    }
    let ids = |at: usize| -> Option<u64> {
        let mut mask = 0u64;
        for i in 0..n {
            let id = u16::from_le_bytes(buf[at + 2 * i..at + 2 * i + 2].try_into().unwrap_or_default());
            if usize::from(id) >= MAX_VERSIONS {
                return None;
            }
            mask |= 1 << id;
        }
        Some(mask)
    };
    let key: Key = buf.get(1..17).and_then(|k| k.try_into().ok()).unwrap_or_default();
    let rec = match kind {
        T_PUT => {
            let Some(tags) = ids(ids_at) else { return Parsed::Bad };
            let len = u32::from_le_bytes(buf[25..29].try_into().unwrap_or_default());
            Rec::Put { key, offset: u64_at(17), len, check: u64_at(29), tags }
        }
        T_TAGS => {
            let Some(tags) = ids(ids_at) else { return Parsed::Bad };
            Rec::Tags { key, tags }
        }
        _ => {
            let Ok(name) = std::str::from_utf8(&buf[ids_at..ids_at + n]) else { return Parsed::Bad };
            Rec::Version { id: u16::from_le_bytes([buf[1], buf[2]]), name }
        }
    };
    Parsed::Ok(rec, size)
}

// --- counters --------------------------------------------------------------

macro_rules! stats {
    ($($field:ident),* $(,)?) => {
        /// Counts since the archive was opened (take [`Stats::since`] of two for an interval).
        #[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
        pub struct Stats { $(pub $field: u64,)* }
        impl Stats {
            /// What was counted since `earlier`.
            pub fn since(self, earlier: Stats) -> Stats {
                Stats { $($field: self.$field.saturating_sub(earlier.$field),)* }
            }
        }
        #[derive(Default)]
        struct Counters { $($field: AtomicU64,)* }
        impl Counters {
            fn snapshot(&self) -> Stats { Stats { $($field: self.$field.load(Relaxed),)* } }
        }
    };
}

stats!(
    hits, misses, damaged, untagged, adopted, bytes_read, read_us, written, written_bytes, write_us, lock_wait_us,
    lock_timeouts, torn_cut, write_failed, inline_writes,
);

/// What the archive holds now.
#[derive(Clone, Copy, Default, Debug)]
pub struct Gauges {
    pub entries: u64,
    pub data_bytes: u64,
    pub index_bytes: u64,
    /// Bytes of records no index entry names any more (replaced entries).
    pub garbage_bytes: u64,
    pub startup_ms: u64,
    pub queue_now: u64,
    pub versions: u64,
}

// --- the archive -----------------------------------------------------------

/// What a lookup found.
#[derive(Debug, PartialEq, Eq)]
pub enum Lookup {
    Hit(Vec<u8>),
    Absent,
    /// There, but not tagged with this version and `adopt` was off.
    Untagged,
    /// There, but the record on disk fails its check.
    Damaged,
}

enum Job {
    /// `extra`: version bits besides this build's that the entry is tagged with (an import keeps the
    /// tags the source gave it).
    Put { key: Key, payload: Arc<[u8]>, replace: bool, extra: u64 },
    /// Add these version bits (this build's, when it adopts an entry) to an entry.
    Tag { key: Key, mask: u64 },
}

struct Queue {
    jobs: VecDeque<Job>,
    bytes: u64,
    closing: bool,
}

/// The writer's view of the files: what has been applied to memory.
struct WriterState {
    /// Index bytes applied to memory (the index's logical end).
    idx_pos: u64,
    /// End of the last committed data record (the data's logical end).
    data_end: u64,
    generation: u32,
    last_sync: Instant,
    dirty: bool,
}

struct Inner {
    dat_path: PathBuf,
    val_path: PathBuf,
    dat: File,
    idx: File,
    shards: Vec<RwLock<Map>>,
    versions: RwLock<Vec<String>>,
    /// This build's version bit (set once, before the archive is shared).
    mine: AtomicU64,
    pending: Mutex<HashMap<K, Arc<[u8]>, BuildHasherDefault<IdHasher>>>,
    queue: Mutex<Queue>,
    wake: Condvar,
    /// Jobs queued or being written.
    outstanding: AtomicU64,
    state: Mutex<WriterState>,
    garbage: AtomicU64,
    failed: AtomicBool,
    counters: Counters,
    startup_ms: AtomicU64,
}

/// A packed cache, shared between threads (and processes, see the module text).
pub struct Archive {
    inner: Arc<Inner>,
    writer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

fn version_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 255 && !name.contains(';') && !name.contains('\0')
}

fn paths(dir: &Path, name: &str) -> (PathBuf, PathBuf, PathBuf) {
    (dir.join(format!("{name}.vad")), dir.join(format!("{name}.vai")), dir.join(format!("{name}.val")))
}

fn header_bytes(magic: &[u8; 8], generation: u32) -> [u8; HEADER as usize] {
    let mut h = [0u8; HEADER as usize];
    h[..8].copy_from_slice(magic);
    h[8..12].copy_from_slice(&FORMAT.to_le_bytes());
    h[12..].copy_from_slice(&generation.to_le_bytes());
    h
}

/// The generation in a file's header, or an error if it is not ours.
fn read_header(f: &File, magic: &[u8; 8]) -> Result<Option<u32>> {
    let len = f.metadata()?.len();
    if len < HEADER {
        return Ok(None);
    }
    let mut h = [0u8; HEADER as usize];
    read_exact_at(f, &mut h, 0)?;
    if &h[..8] != magic {
        bail!("not an archive file (magic differs)");
    }
    let format = u32::from_le_bytes(h[8..12].try_into().unwrap_or_default());
    if format != FORMAT {
        bail!("archive format {format} is not known to this build ({FORMAT})");
    }
    Ok(Some(u32::from_le_bytes(h[12..].try_into().unwrap_or_default())))
}

/// A held writer lock.
struct Held {
    file: File,
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

fn lock(path: &Path, counters: Option<&Counters>) -> Result<Held> {
    let file = OpenOptions::new().create(true).read(true).write(true).open(path).with_context(|| format!("opening {}", path.display()))?;
    let began = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(std::fs::TryLockError::WouldBlock) => {
                if began.elapsed() > LOCK_WAIT {
                    if let Some(c) = counters {
                        c.lock_timeouts.fetch_add(1, Relaxed);
                        c.lock_wait_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
                    }
                    bail!("the archive's writer lock was not free for {} s", LOCK_WAIT.as_secs());
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e).context("locking the archive"),
        }
    }
    if let Some(c) = counters {
        c.lock_wait_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
    Ok(Held { file })
}

impl Inner {
    fn mine(&self) -> u64 {
        self.mine.load(Relaxed)
    }

    fn map(&self, key: &Key) -> &RwLock<Map> {
        &self.shards[shard_of(key)]
    }

    /// The id of version `name`: found in the table, or added to it under the writer lock.
    fn version_id(&self, name: &str) -> Result<usize> {
        let find = |inner: &Inner| inner.versions.read().unwrap_or_else(|e| e.into_inner()).iter().position(|v| v == name);
        if let Some(id) = find(self) {
            return Ok(id);
        }
        let _held = lock(&self.val_path, None)?;
        let mut w = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.refresh(&mut w)?;
        if let Some(id) = find(self) {
            return Ok(id);
        }
        let id = self.versions.read().unwrap_or_else(|e| e.into_inner()).iter().position(String::is_empty).unwrap_or_else(|| self.versions.read().unwrap_or_else(|e| e.into_inner()).len());
        if id >= MAX_VERSIONS {
            bail!("the archive already knows {MAX_VERSIONS} launcher versions: clear old ones first");
        }
        let mut record = Vec::new();
        version_record(&mut record, id as u16, name);
        write_all_at(&self.idx, &record, w.idx_pos)?;
        w.idx_pos += record.len() as u64;
        let mut v = self.versions.write().unwrap_or_else(|e| e.into_inner());
        if v.len() <= id {
            v.resize(id + 1, String::new());
        }
        v[id] = name.to_owned();
        Ok(id)
    }

    /// Applies the index bytes `buf` (which starts at a record boundary) to memory; returns
    /// how many bytes were whole records and the end of the data they name.
    fn apply(&self, buf: &[u8], data_end: &mut u64) -> (usize, bool) {
        let mut at = 0;
        loop {
            match parse_record(&buf[at..]) {
                Parsed::Ok(rec, size) => {
                    match rec {
                        Rec::Put { key, offset, len, check, tags } => {
                            let mut map = self.map(&key).write().unwrap_or_else(|e| e.into_inner());
                            let entry = Entry { offset, check, len, tags };
                            *data_end = (*data_end).max(offset + entry.record_len());
                            if let Some(old) = map.insert(K(key), entry) {
                                self.garbage.fetch_add(old.record_len(), Relaxed);
                                // A replacement keeps the versions that used the entry before.
                                if let Some(now) = map.get_mut(&K(key)) {
                                    now.tags |= old.tags;
                                }
                            }
                        }
                        Rec::Tags { key, tags } => {
                            if let Some(e) = self.map(&key).write().unwrap_or_else(|e| e.into_inner()).get_mut(&K(key)) {
                                e.tags |= tags;
                            }
                        }
                        Rec::Version { id, name } => {
                            let mut v = self.versions.write().unwrap_or_else(|e| e.into_inner());
                            let id = usize::from(id);
                            if v.len() <= id {
                                v.resize(id + 1, String::new());
                            }
                            v[id] = name.to_owned();
                        }
                    }
                    at += size;
                }
                Parsed::Incomplete => return (at, true),
                Parsed::Bad => return (at, false),
            }
        }
    }

    /// Reads the index from `from` to its end and applies it; returns the new logical end
    /// (the end of the last whole record).
    fn read_index(&self, from: u64, data_end: &mut u64) -> Result<u64> {
        let total = self.idx.metadata()?.len();
        let (mut pos, mut read_to) = (from, from);
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 4 << 20];
        loop {
            if read_to < total {
                let want = chunk.len().min((total - read_to) as usize);
                let got = read_at(&self.idx, &mut chunk[..want], read_to)?;
                if got == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..got]);
                read_to += got as u64;
            }
            let (used, whole) = self.apply(&buf, data_end);
            buf.drain(..used);
            pos += used as u64;
            if !whole || read_to >= total {
                break;
            }
        }
        Ok(pos)
    }

    /// Under the lock: learns what another writer appended and cuts any torn tails.
    fn refresh(&self, w: &mut WriterState) -> Result<()> {
        let generation = read_header(&self.dat, DATA_MAGIC)?;
        if generation.is_some_and(|g| g != w.generation) {
            bail!("the archive was compacted under this process");
        }
        let idx_len = self.idx.metadata()?.len();
        if idx_len > w.idx_pos {
            w.idx_pos = self.read_index(w.idx_pos, &mut w.data_end)?;
        }
        if self.idx.metadata()?.len() > w.idx_pos {
            self.idx.set_len(w.idx_pos)?;
            self.counters.torn_cut.fetch_add(1, Relaxed);
        }
        if self.dat.metadata()?.len() > w.data_end {
            self.dat.set_len(w.data_end)?;
            self.counters.torn_cut.fetch_add(1, Relaxed);
        }
        Ok(())
    }

    /// Writes a batch under the writer lock. Entries already present are not written again.
    fn write_batch(&self, jobs: &[Job]) -> Result<()> {
        let _held = lock(&self.val_path, Some(&self.counters))?;
        let began = Instant::now();
        let mut w = self.state.lock().unwrap_or_else(|e| e.into_inner());
        self.refresh(&mut w)?;
        let mut data = Vec::new();
        let mut index = Vec::new();
        // What this batch adds to memory once on disk.
        let mut adds: Vec<(Key, Entry)> = Vec::new();
        let mut tag_only: Vec<(Key, u64)> = Vec::new();
        let mut at = w.data_end;
        let mut seen: HashMap<K, (), BuildHasherDefault<IdHasher>> = HashMap::default();
        let mut written = 0u64;
        let mine = self.mine();
        for job in jobs {
            match job {
                Job::Put { key, payload, replace, extra } => {
                    let want = mine | extra;
                    let existing = self.map(key).read().unwrap_or_else(|e| e.into_inner()).get(&K(*key)).copied();
                    if let Some(e) = existing
                        && !replace
                        && seen.insert(K(*key), ()).is_none()
                    {
                        if e.tags & want != want {
                            tags_record(&mut index, key, want);
                            tag_only.push((*key, want));
                        }
                        continue;
                    }
                    let len = u32::try_from(payload.len()).map_err(|_| anyhow!("payload too large"))?;
                    let check = check_of(payload);
                    data.extend_from_slice(&REC_MAGIC.to_le_bytes());
                    data.extend_from_slice(key);
                    data.extend_from_slice(&len.to_le_bytes());
                    data.extend_from_slice(&check.to_le_bytes());
                    data.extend_from_slice(payload);
                    let tags = want | existing.map_or(0, |e| e.tags);
                    put_record(&mut index, key, at, len, check, tags);
                    adds.push((*key, Entry { offset: at, check, len, tags }));
                    at += (REC_HEAD + payload.len()) as u64;
                    written += 1;
                }
                Job::Tag { key, mask } => {
                    tags_record(&mut index, key, *mask);
                    tag_only.push((*key, *mask));
                }
            }
        }
        if !data.is_empty() {
            write_all_at(&self.dat, &data, w.data_end)?;
        }
        if !index.is_empty() {
            write_all_at(&self.idx, &index, w.idx_pos)?;
        }
        for (key, entry) in adds {
            let mut map = self.map(&key).write().unwrap_or_else(|e| e.into_inner());
            if let Some(old) = map.insert(K(key), entry) {
                self.garbage.fetch_add(old.record_len(), Relaxed);
            }
        }
        for (key, tags) in tag_only {
            if let Some(e) = self.map(&key).write().unwrap_or_else(|e| e.into_inner()).get_mut(&K(key)) {
                e.tags |= tags;
            }
        }
        w.data_end = at;
        w.idx_pos += index.len() as u64;
        w.dirty |= !data.is_empty() || !index.is_empty();
        if w.dirty && w.last_sync.elapsed() > SYNC_EVERY {
            let _ = self.dat.sync_data();
            let _ = self.idx.sync_data();
            (w.last_sync, w.dirty) = (Instant::now(), false);
        }
        self.counters.written.fetch_add(written, Relaxed);
        self.counters.written_bytes.fetch_add(data.len() as u64, Relaxed);
        self.counters.write_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        Ok(())
    }

    fn finish(&self, jobs: &[Job], result: Result<()>) {
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            for job in jobs {
                if let Job::Put { key, payload, .. } = job
                    && pending.get(&K(*key)).is_some_and(|p| Arc::ptr_eq(p, payload))
                {
                    pending.remove(&K(*key));
                }
            }
        }
        if let Err(e) = result {
            if !self.failed.swap(true, Relaxed) {
                tracing::warn!(error = %e, file = %self.dat_path.display(), "cache archive: a write failed, nothing more is written to it this run");
            }
            self.counters.write_failed.fetch_add(jobs.len() as u64, Relaxed);
        }
        self.outstanding.fetch_sub(jobs.len() as u64, Relaxed);
    }

    fn run_writer(self: &Arc<Self>) {
        loop {
            let jobs: Vec<Job> = {
                let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if !q.jobs.is_empty() {
                        break;
                    }
                    if q.closing {
                        return;
                    }
                    q = self.wake.wait(q).unwrap_or_else(|e| e.into_inner());
                }
                let mut jobs = Vec::new();
                let mut bytes = 0usize;
                while let Some(job) = q.jobs.pop_front() {
                    let size = match &job {
                        Job::Put { payload, .. } => payload.len(),
                        Job::Tag { .. } => 0,
                    };
                    q.bytes = q.bytes.saturating_sub(size as u64);
                    bytes += size;
                    jobs.push(job);
                    if jobs.len() >= BATCH_ENTRIES || bytes >= BATCH_BYTES {
                        break;
                    }
                }
                jobs
            };
            let result = if self.failed.load(Relaxed) { Err(anyhow!("writing stopped")) } else { self.write_batch(&jobs) };
            self.finish(&jobs, result);
        }
    }
}

impl Archive {
    /// Opens (creating) the archive `name` in `dir` for a build of `version`, loads its index
    /// and starts its writer. An error means the archive cannot be used (unknown format,
    /// unwritable folder, no room for another version): the caller goes without it.
    pub fn open(dir: &Path, name: &str, version: &str) -> Result<Archive> {
        let began = Instant::now();
        if !version_ok(version) {
            bail!("a launcher version must be 1-255 characters without ';'");
        }
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let (dat_path, idx_path, val_path) = paths(dir, name);
        let open = |p: &Path| OpenOptions::new().create(true).read(true).write(true).open(p).with_context(|| format!("opening {}", p.display()));
        let (dat, idx) = (open(&dat_path)?, open(&idx_path)?);
        let generation = {
            let _held = lock(&val_path, None)?;
            let _ = std::fs::remove_file(dir.join(format!("{name}.vad.new")));
            let _ = std::fs::remove_file(dir.join(format!("{name}.vai.new")));
            let d = read_header(&dat, DATA_MAGIC).with_context(|| dat_path.display().to_string())?;
            let i = read_header(&idx, INDEX_MAGIC).with_context(|| idx_path.display().to_string())?;
            let (generation, reset_index) = match (d, i) {
                (Some(d), Some(i)) if d == i => (d, false),
                (Some(d), _) => (d, true),
                (None, _) => (1, true),
            };
            if d.is_none() {
                dat.set_len(0)?;
                write_all_at(&dat, &header_bytes(DATA_MAGIC, generation), 0)?;
            }
            if reset_index {
                idx.set_len(0)?;
                write_all_at(&idx, &header_bytes(INDEX_MAGIC, generation), 0)?;
            }
            generation
        };
        let idx_len = idx.metadata()?.len();
        let per_shard = (idx_len / 44 / SHARDS as u64) as usize + 16;
        let inner = Inner {
            dat_path,
            val_path,
            dat,
            idx,
            shards: (0..SHARDS).map(|_| RwLock::new(Map::with_capacity_and_hasher(per_shard, Default::default()))).collect(),
            versions: RwLock::new(Vec::new()),
            mine: AtomicU64::new(0),
            pending: Mutex::default(),
            queue: Mutex::new(Queue { jobs: VecDeque::new(), bytes: 0, closing: false }),
            wake: Condvar::new(),
            outstanding: AtomicU64::new(0),
            state: Mutex::new(WriterState { idx_pos: HEADER, data_end: HEADER, generation, last_sync: Instant::now(), dirty: false }),
            garbage: AtomicU64::new(0),
            failed: AtomicBool::new(false),
            counters: Counters::default(),
            startup_ms: AtomicU64::new(0),
        };
        {
            let mut w = inner.state.lock().unwrap_or_else(|e| e.into_inner());
            let mut end = HEADER;
            w.idx_pos = inner.read_index(HEADER, &mut end)?;
            w.data_end = end;
        }
        // This build's version id: found in the table, or added under the lock.
        let mine = inner.version_id(version)?;
        inner.mine.store(1u64 << mine, Relaxed);
        let inner = Arc::new(inner);
        inner.startup_ms.store(began.elapsed().as_millis() as u64, Relaxed);
        let thread = Arc::clone(&inner);
        let handle = std::thread::Builder::new()
            .name(format!("archive-{name}"))
            .spawn(move || {
                lower_priority();
                thread.run_writer();
            })
            .context("starting the archive's writer")?;
        Ok(Archive { inner, writer: Mutex::new(Some(handle)) })
    }

    /// The entry under `key`. With `adopt`, an entry the key proves valid but that this
    /// build's version is not tagged on gets the tag (written by the writer) and is served.
    pub fn get(&self, key: &Key, adopt: bool) -> Lookup {
        let inner = &*self.inner;
        if let Some(payload) = inner.pending.lock().unwrap_or_else(|e| e.into_inner()).get(&K(*key)) {
            inner.counters.hits.fetch_add(1, Relaxed);
            return Lookup::Hit(payload.to_vec());
        }
        let Some(entry) = inner.map(key).read().unwrap_or_else(|e| e.into_inner()).get(&K(*key)).copied() else {
            inner.counters.misses.fetch_add(1, Relaxed);
            return Lookup::Absent;
        };
        if entry.tags & inner.mine() == 0 {
            if !adopt {
                inner.counters.untagged.fetch_add(1, Relaxed);
                inner.counters.misses.fetch_add(1, Relaxed);
                return Lookup::Untagged;
            }
            self.adopt(key);
        }
        let began = Instant::now();
        let read = read_record(&inner.dat, key, &entry);
        inner.counters.read_us.fetch_add(began.elapsed().as_micros() as u64, Relaxed);
        match read {
            Some(payload) => {
                inner.counters.hits.fetch_add(1, Relaxed);
                inner.counters.bytes_read.fetch_add(payload.len() as u64, Relaxed);
                Lookup::Hit(payload)
            }
            None => {
                inner.counters.damaged.fetch_add(1, Relaxed);
                Lookup::Damaged
            }
        }
    }

    /// Whether the entry is there (or about to be), adopting it for this version like [`get`](Self::get).
    pub fn touch(&self, key: &Key) -> bool {
        let inner = &*self.inner;
        if inner.pending.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&K(*key)) {
            return true;
        }
        let entry = inner.map(key).read().unwrap_or_else(|e| e.into_inner()).get(&K(*key)).copied();
        match entry {
            Some(e) => {
                if e.tags & inner.mine() == 0 {
                    self.adopt(key);
                }
                true
            }
            None => false,
        }
    }

    fn adopt(&self, key: &Key) {
        let inner = &*self.inner;
        let added = inner.map(key).write().unwrap_or_else(|e| e.into_inner()).get_mut(&K(*key)).is_some_and(|e| {
            let added = e.tags & inner.mine() == 0;
            e.tags |= inner.mine();
            added
        });
        if added {
            inner.counters.adopted.fetch_add(1, Relaxed);
            self.enqueue(Job::Tag { key: *key, mask: inner.mine() }, 0);
        }
    }

    /// Stores `payload` under `key`: readable at once, on disk soon. `replace` writes it even if
    /// the key is there (the entry on disk was damaged).
    pub fn put(&self, key: Key, payload: Arc<[u8]>, replace: bool) {
        let inner = &*self.inner;
        if payload.len() > MAX_PAYLOAD || inner.failed.load(Relaxed) {
            return;
        }
        inner.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(K(key), payload.clone());
        let size = payload.len() as u64;
        self.enqueue(Job::Put { key, payload, replace, extra: 0 }, size);
    }

    /// [`put`](Self::put) with more version tags than this build's (`mask` from [`version_mask`](Self::version_mask)).
    pub fn put_tagged(&self, key: Key, payload: Arc<[u8]>, replace: bool, mask: u64) {
        let inner = &*self.inner;
        if payload.len() > MAX_PAYLOAD || inner.failed.load(Relaxed) {
            return;
        }
        inner.pending.lock().unwrap_or_else(|e| e.into_inner()).insert(K(key), payload.clone());
        let size = payload.len() as u64;
        self.enqueue(Job::Put { key, payload, replace, extra: mask }, size);
    }

    /// Adds the version bits `mask` to an entry that is there (no payload is written). False, and nothing
    /// written, when the entry is not there or already has them all.
    pub fn tag_with(&self, key: Key, mask: u64) -> bool {
        let inner = &*self.inner;
        let lacks = inner.map(&key).read().unwrap_or_else(|e| e.into_inner()).get(&K(key)).is_some_and(|e| e.tags & mask != mask);
        if lacks {
            self.enqueue(Job::Tag { key, mask }, 0);
        }
        lacks
    }

    /// The tag bits of these version names, adding the names to the archive's table (under the writer lock).
    pub fn version_mask(&self, names: &[&str]) -> Result<u64> {
        let mut mask = 0u64;
        for name in names {
            if !version_ok(name) {
                bail!("a launcher version must be 1-255 characters without ';'");
            }
            mask |= 1u64 << self.inner.version_id(name)?;
        }
        Ok(mask)
    }

    /// Whether the entry is there, without tagging it (a read of memory).
    pub fn contains(&self, key: &Key) -> bool {
        let inner = &*self.inner;
        inner.pending.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&K(*key)) || inner.map(key).read().unwrap_or_else(|e| e.into_inner()).contains_key(&K(*key))
    }

    fn enqueue(&self, job: Job, size: u64) {
        let inner = &*self.inner;
        inner.outstanding.fetch_add(1, Relaxed);
        let mut q = inner.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.closing || (q.bytes + size > QUEUE_BYTES && size > 0) {
            drop(q);
            // The queue is full (or closed): the caller writes it, which is the back-pressure.
            inner.counters.inline_writes.fetch_add(1, Relaxed);
            let jobs = [job];
            let result = inner.write_batch(&jobs);
            inner.finish(&jobs, result);
            return;
        }
        q.bytes += size;
        q.jobs.push_back(job);
        drop(q);
        inner.wake.notify_one();
    }

    /// Waits until everything queued is written, or `max_wait` passes; then syncs the files.
    pub fn flush(&self, max_wait: Duration) {
        let began = Instant::now();
        while self.inner.outstanding.load(Relaxed) > 0 && began.elapsed() < max_wait {
            std::thread::sleep(Duration::from_millis(2));
        }
        if self.inner.outstanding.load(Relaxed) == 0 {
            let mut w = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            if w.dirty {
                let _ = self.inner.dat.sync_data();
                let _ = self.inner.idx.sync_data();
                (w.last_sync, w.dirty) = (Instant::now(), false);
            }
        }
    }

    pub fn stats(&self) -> Stats {
        self.inner.counters.snapshot()
    }

    pub fn gauges(&self) -> Gauges {
        let inner = &*self.inner;
        let entries = inner.shards.iter().map(|s| s.read().unwrap_or_else(|e| e.into_inner()).len() as u64).sum();
        Gauges {
            entries,
            data_bytes: inner.dat.metadata().map_or(0, |m| m.len()),
            index_bytes: inner.idx.metadata().map_or(0, |m| m.len()),
            garbage_bytes: inner.garbage.load(Relaxed),
            startup_ms: inner.startup_ms.load(Relaxed),
            queue_now: inner.outstanding.load(Relaxed),
            versions: inner.versions.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|v| !v.is_empty()).count() as u64,
        }
    }

    /// The tag text of an entry (`2.2.6;2.2.7`), if it is there.
    pub fn tags_of(&self, key: &Key) -> Option<String> {
        let entry = self.inner.map(key).read().unwrap_or_else(|e| e.into_inner()).get(&K(*key)).copied()?;
        Some(tag_text(&self.inner.versions.read().unwrap_or_else(|e| e.into_inner()), entry.tags))
    }

    /// Entries and record bytes by tag text: what a clear by versions would keep or drop.
    pub fn tag_report(&self) -> Vec<(String, u64, u64)> {
        let versions = self.inner.versions.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut by_mask: HashMap<u64, (u64, u64)> = HashMap::new();
        for shard in &self.inner.shards {
            for e in shard.read().unwrap_or_else(|e| e.into_inner()).values() {
                let slot = by_mask.entry(e.tags).or_default();
                slot.0 += 1;
                slot.1 += e.record_len();
            }
        }
        let mut out: Vec<_> = by_mask.into_iter().map(|(mask, (n, bytes))| (tag_text(&versions, mask), n, bytes)).collect();
        out.sort();
        out
    }

    /// Rewrites the archive with only the entries `keep` accepts (given the entry's tag
    /// names and record size), dropping replaced records and dead bytes. Offline: it needs the
    /// writer lock and the files not open in any other process or `Archive`; the old files
    /// are replaced only once the new ones are complete.
    pub fn compact(dir: &Path, name: &str, keep: impl Fn(&[&str], u64) -> bool) -> Result<CompactReport> {
        let (dat_path, idx_path, val_path) = paths(dir, name);
        let _held = lock(&val_path, None)?;
        let old_dat = File::open(&dat_path).with_context(|| dat_path.display().to_string())?;
        let old_idx = File::open(&idx_path).with_context(|| idx_path.display().to_string())?;
        let generation = read_header(&old_dat, DATA_MAGIC)?.ok_or_else(|| anyhow!("no data header"))?;
        if read_header(&old_idx, INDEX_MAGIC)? != Some(generation) {
            bail!("data and index are of different generations");
        }
        // Read the index into a throw-away archive core.
        let core = Inner {
            dat_path: dat_path.clone(),
            val_path: val_path.clone(),
            dat: old_dat,
            idx: old_idx,
            shards: (0..SHARDS).map(|_| RwLock::new(Map::default())).collect(),
            versions: RwLock::new(Vec::new()),
            mine: AtomicU64::new(0),
            pending: Mutex::default(),
            queue: Mutex::new(Queue { jobs: VecDeque::new(), bytes: 0, closing: true }),
            wake: Condvar::new(),
            outstanding: AtomicU64::new(0),
            state: Mutex::new(WriterState { idx_pos: HEADER, data_end: HEADER, generation, last_sync: Instant::now(), dirty: false }),
            garbage: AtomicU64::new(0),
            failed: AtomicBool::new(false),
            counters: Counters::default(),
            startup_ms: AtomicU64::new(0),
        };
        let mut end = HEADER;
        core.read_index(HEADER, &mut end)?;
        let versions = core.versions.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut entries: Vec<(Key, Entry)> = core.shards.iter().flat_map(|s| s.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, e)| (k.0, *e)).collect::<Vec<_>>()).collect();
        entries.sort_by_key(|(_, e)| e.offset);
        let new_dat_path = dir.join(format!("{name}.vad.new"));
        let new_idx_path = dir.join(format!("{name}.vai.new"));
        let mut report = CompactReport { before_entries: entries.len() as u64, before_bytes: end, ..Default::default() };
        let next = generation.wrapping_add(1).max(1);
        {
            let mut new_dat = std::io::BufWriter::new(File::create(&new_dat_path)?);
            let mut new_idx = std::io::BufWriter::new(File::create(&new_idx_path)?);
            new_dat.write_all(&header_bytes(DATA_MAGIC, next))?;
            new_idx.write_all(&header_bytes(INDEX_MAGIC, next))?;
            // The versions still used by a kept entry, renumbered.
            let mut kept: Vec<(Key, Entry, Vec<u8>)> = Vec::new();
            for (key, e) in entries {
                let names: Vec<&str> = mask_ids(e.tags).filter_map(|i| versions.get(usize::from(i)).map(String::as_str)).collect();
                if !keep(&names, e.record_len()) {
                    report.dropped_entries += 1;
                    report.dropped_bytes += e.record_len();
                    continue;
                }
                match read_record(&core.dat, &key, &e) {
                    Some(payload) => kept.push((key, e, payload)),
                    None => report.dropped_damaged += 1,
                }
            }
            let mut used: Vec<String> = Vec::new();
            for (_, e, _) in &kept {
                for i in mask_ids(e.tags) {
                    if let Some(name) = versions.get(usize::from(i))
                        && !name.is_empty()
                        && !used.contains(name)
                    {
                        used.push(name.clone());
                    }
                }
            }
            let mut table = Vec::new();
            for (i, name) in used.iter().enumerate() {
                version_record(&mut table, i as u16, name);
            }
            new_idx.write_all(&table)?;
            let mut at = HEADER;
            let mut batch = Vec::new();
            for (key, e, payload) in &kept {
                let tags = mask_ids(e.tags)
                    .filter_map(|i| versions.get(usize::from(i)))
                    .filter_map(|n| used.iter().position(|u| u == n))
                    .fold(0u64, |m, i| m | 1 << i);
                new_dat.write_all(&REC_MAGIC.to_le_bytes())?;
                new_dat.write_all(key)?;
                new_dat.write_all(&e.len.to_le_bytes())?;
                new_dat.write_all(&e.check.to_le_bytes())?;
                new_dat.write_all(payload)?;
                put_record(&mut batch, key, at, e.len, e.check, tags);
                at += e.record_len();
                if batch.len() > 1 << 20 {
                    new_idx.write_all(&batch)?;
                    batch.clear();
                }
            }
            new_idx.write_all(&batch)?;
            report.after_entries = kept.len() as u64;
            report.after_bytes = at;
            new_dat.flush()?;
            new_idx.flush()?;
            new_dat.get_ref().sync_all()?;
            new_idx.get_ref().sync_all()?;
        }
        drop(core);
        // Data first, the index last; a crash between leaves generations that differ, and the
        // next open starts the index empty (every entry is then rebuilt, none served wrongly).
        std::fs::rename(&new_dat_path, &dat_path).with_context(|| "replacing the data file (is the game or the launcher using it?)")?;
        std::fs::rename(&new_idx_path, &idx_path).with_context(|| "replacing the index file")?;
        Ok(report)
    }
}

/// What a compaction did.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompactReport {
    pub before_entries: u64,
    pub before_bytes: u64,
    pub after_entries: u64,
    pub after_bytes: u64,
    pub dropped_entries: u64,
    pub dropped_bytes: u64,
    pub dropped_damaged: u64,
}

fn tag_text(versions: &[String], mask: u64) -> String {
    mask_ids(mask).filter_map(|i| versions.get(usize::from(i)).map(String::as_str)).collect::<Vec<_>>().join(";")
}

/// The record `entry` names, if it is whole and matches.
fn read_record(dat: &File, key: &Key, entry: &Entry) -> Option<Vec<u8>> {
    let len = entry.len as usize;
    let mut head = [0u8; REC_HEAD];
    let payload = if len <= 64 << 10 {
        let mut buf = vec![0u8; REC_HEAD + len];
        read_exact_at(dat, &mut buf, entry.offset).ok()?;
        head.copy_from_slice(&buf[..REC_HEAD]);
        buf.drain(..REC_HEAD);
        buf
    } else {
        read_exact_at(dat, &mut head, entry.offset).ok()?;
        let mut buf = vec![0u8; len];
        read_exact_at(dat, &mut buf, entry.offset + REC_HEAD as u64).ok()?;
        buf
    };
    let whole = u32::from_le_bytes(head[..4].try_into().ok()?) == REC_MAGIC
        && head[4..20] == key[..]
        && u32::from_le_bytes(head[20..24].try_into().ok()?) == entry.len
        && u64::from_le_bytes(head[24..32].try_into().ok()?) == entry.check
        && check_of(&payload) == entry.check;
    whole.then_some(payload)
}

/// The writer's thread runs below the title's.
fn lower_priority() {
    #[cfg(windows)]
    // SAFETY: a plain call on our own thread.
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

impl Drop for Archive {
    fn drop(&mut self) {
        {
            let mut q = self.inner.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.closing = true;
        }
        self.inner.wake.notify_all();
        if let Some(handle) = self.writer.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = handle.join();
        }
        self.flush(Duration::from_secs(1));
    }
}

mod inspect;
pub use inspect::{Item, Reader, Summary, VerifyReport};

#[cfg(test)]
mod tests;
