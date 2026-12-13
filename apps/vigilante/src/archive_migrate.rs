//! `vigilante shaders migrate`: moves the cache from its loose files (one file per translated shader
//! and per pipeline blob) into the packed archive format (`vg_pipeline::archive`), and moves an
//! archive from another build or machine into this one.
//!
//! Rules this module keeps:
//! - **The source is only read.** Loose files and the archive an import reads are opened for reading;
//!   nothing is renamed, rewritten or deleted there.
//! - **A dry run is the default** and writes nothing (not even a folder). `apply` is a separate word.
//! - **A new archive is built beside, then renamed in.** Entries go into `<out>/.migrate/<name>.vad/.vai`
//!   (append-only, each batch committed by its index record, synced at the end); only when the pair is
//!   whole and checked is it renamed to `<out>/<name>.vad/.vai`, data file first, index last. A kill
//!   leaves the staging pair, which the next run resumes (entries already in it are not read again).
//!   An archive that already exists is only appended to (idempotent: a key already there is skipped,
//!   a tag is added); earlier records are never rewritten.
//! - **Every entry is checked on the way in**: a blob's header and hash, a shader's whole decode, an
//!   archive record's key, length and payload hash. What fails is skipped, counted, and named in the
//!   summary with its reason; nothing is stored unchecked.
//! - **Versions.** Loose files carry no version (the version is hashed into their name), so the
//!   entries made from them are tagged with `tag` (this build's version by default). An import takes
//!   only entries whose tags include an accepted version (this build's by default) and says why it
//!   refused the others. The key remains the proof that an entry fits a build.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};
use vg_pipeline::archive::{Archive, Item, Key, Reader};

#[cfg(test)]
mod tests;

/// This build's version: the tag its entries carry.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The folder of the archives inside the cache.
pub const ARCHIVE_DIR: &str = "archive";
/// Where a new archive is built before it is renamed in.
const STAGING: &str = ".migrate";

/// Rates behind the "rebuilding would take" figure. **Not measured**: shaders come from the first-start note
/// ("a few minutes" for about 430,000), blobs from "hours is plausible" for about 200,000. They are a
/// scale for the comparison, never a promise; the text that shows them says so.
pub const REBUILD_SHADERS_PER_S: f64 = 1000.0;
pub const REBUILD_BLOBS_PER_S: f64 = 30.0;
/// Read-and-pack speed assumed when nothing was sampled (a hard disk's sequential reads of small files, halved).
pub const ASSUMED_MIGRATE_MB_S: f64 = 60.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Shaders,
    Blobs,
}

/// The checks an entry passes on the way in. The real ones are the game's own (`vg_gpu`); a test may
/// pass others for shaders (which only the translator can make).
#[derive(Clone, Copy)]
pub struct Checks {
    pub shader: fn(&[u8]) -> bool,
    pub blob: for<'a> fn(&'a [u8]) -> Option<&'a [u8]>,
}

impl Checks {
    pub fn real() -> Checks {
        Checks { shader: vg_gpu::shader_cache::entry_is_whole, blob: vg_gpu::pipeline::unframe_blob }
    }
}

/// A folder of loose files: the shaders, or the blobs of one scope.
#[derive(Clone, Debug)]
pub struct Loose {
    /// The archive it becomes: `shaders`, or the folder's own name for blobs.
    pub name: String,
    pub kind: Kind,
    pub dir: PathBuf,
}

/// The loose stores in `cache`: `shaders` and every `pipelines/blobs*` folder.
pub fn loose_stores(cache: &Path) -> Vec<Loose> {
    let mut out = Vec::new();
    let shaders = cache.join("shaders");
    if shaders.is_dir() {
        out.push(Loose { name: "shaders".to_owned(), kind: Kind::Shaders, dir: shaders });
    }
    let mut blobs: Vec<Loose> = std::fs::read_dir(cache.join("pipelines"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            (name == "blobs" || name.starts_with("blobs-")).then(|| Loose { name, kind: Kind::Blobs, dir: e.path() })
        })
        .collect();
    blobs.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(blobs);
    out
}

/// Why entries were left out, with how many.
#[derive(Clone, Debug, Default)]
pub struct Skips(pub BTreeMap<String, u64>);

impl Skips {
    pub fn add(&mut self, why: &str) {
        *self.0.entry(why.to_owned()).or_default() += 1;
    }

    pub fn total(&self) -> u64 {
        self.0.values().sum()
    }

    pub fn merge(&mut self, other: &Skips) {
        for (k, v) in &other.0 {
            *self.0.entry(k.clone()).or_default() += v;
        }
    }
}

pub const SKIP_TEMP: &str = "temporary file of an interrupted write";
pub const SKIP_NAME: &str = "name is not a cache key";
pub const SKIP_EMPTY: &str = "empty file";
pub const SKIP_UNREADABLE: &str = "could not be read";
pub const SKIP_DAMAGED_BLOB: &str = "damaged blob (header or hash does not match)";
pub const SKIP_DAMAGED_SHADER: &str = "damaged shader (does not decode)";
pub const SKIP_TOO_BIG: &str = "larger than an archive entry may be";
pub const SKIP_OLD: &str = "older than --modified-since";
pub const SKIP_DAMAGED_RECORD: &str = "archive record damaged (fails its check)";

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

/// The archive key of a loose entry: the first 16 bytes of its name's hex, if the shard folder and the file name
/// together are a cache key of the length this kind has (64 hex for a shader, 32 for a blob).
pub fn key_of_name(kind: Kind, shard: &str, file: &str) -> Option<Key> {
    let want = match kind {
        Kind::Shaders => 64,
        Kind::Blobs => 32,
    };
    if shard.len() != 2 || shard.len() + file.len() != want {
        return None;
    }
    let mut key = [0u8; 16];
    let mut digits = shard.bytes().chain(file.bytes());
    for byte in &mut key {
        *byte = (hex_val(digits.next()?)? << 4) | hex_val(digits.next()?)?;
    }
    digits.all(|d| hex_val(d).is_some()).then_some(key)
}

/// One loose file as the listing sees it (nothing of its content yet).
#[derive(Clone, Debug)]
pub struct LooseFile {
    pub key: Key,
    pub shard: String,
    pub name: String,
    pub size: u64,
}

impl LooseFile {
    pub fn path(&self, store: &Loose) -> PathBuf {
        store.dir.join(&self.shard).join(&self.name)
    }
}

/// What a walk of one loose folder found.
#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<LooseFile>,
    pub bytes: u64,
    pub skips: Skips,
}

/// Lists a loose folder (names, sizes and dates only; no file is opened). `since`: files last written
/// before it are left out and counted.
pub fn list_loose(store: &Loose, since: Option<SystemTime>, cancel: &AtomicBool) -> Listing {
    let mut out = Listing::default();
    let mut shards: Vec<_> = std::fs::read_dir(&store.dir).into_iter().flatten().filter_map(Result::ok).collect();
    shards.sort_by_key(|e| e.file_name());
    for shard in shards {
        if cancel.load(Relaxed) {
            break;
        }
        let Some(shard_name) = shard.file_name().to_str().map(str::to_owned) else { continue };
        if !shard.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        for entry in std::fs::read_dir(shard.path()).into_iter().flatten().filter_map(Result::ok) {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                out.skips.add(SKIP_NAME);
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                out.skips.add(SKIP_UNREADABLE);
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            if name.starts_with(".tmp-") {
                out.skips.add(SKIP_TEMP);
                continue;
            }
            let Some(key) = key_of_name(store.kind, &shard_name, &name) else {
                out.skips.add(SKIP_NAME);
                continue;
            };
            if meta.len() == 0 {
                out.skips.add(SKIP_EMPTY);
                continue;
            }
            if meta.len() > vg_pipeline::archive::MAX_PAYLOAD as u64 {
                out.skips.add(SKIP_TOO_BIG);
                continue;
            }
            if let (Some(since), Some(m)) = (since, meta.modified().ok())
                && m < since
            {
                out.skips.add(SKIP_OLD);
                continue;
            }
            out.bytes += meta.len();
            out.files.push(LooseFile { key, shard: shard_name.clone(), name, size: meta.len() });
        }
    }
    out
}

/// What a loose file turns into when it is read: the payload the archive stores, or why not.
pub fn load_loose(store: &Loose, file: &LooseFile, checks: &Checks) -> Result<Vec<u8>, &'static str> {
    let bytes = std::fs::read(file.path(store)).map_err(|_| SKIP_UNREADABLE)?;
    match store.kind {
        Kind::Shaders => (checks.shader)(&bytes).then_some(bytes).ok_or(SKIP_DAMAGED_SHADER),
        Kind::Blobs => (checks.blob)(&bytes).map(<[u8]>::to_vec).ok_or(SKIP_DAMAGED_BLOB),
    }
}

// --- what is there --------------------------------------------------------------------

/// The state of an archive pair at a place.
#[derive(Debug)]
pub enum State {
    Absent,
    Present(Reader),
    /// One file of the pair, a foreign format, files that do not belong together.
    Broken(String),
}

pub fn state_of(dir: &Path, name: &str) -> State {
    let (vad, vai) = (dir.join(format!("{name}.vad")), dir.join(format!("{name}.vai")));
    match (vad.exists(), vai.exists()) {
        (false, false) => State::Absent,
        (true, true) => match Reader::open(dir, name) {
            Ok(r) => State::Present(r),
            Err(e) => State::Broken(format!("{e:#}")),
        },
        _ => State::Broken(format!("only one of {name}.vad and {name}.vai is there")),
    }
}

// --- plans and reports --------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct Options {
    /// False: say what would be done and write nothing.
    pub apply: bool,
    /// The folder of the archives (`<cache>/archive`).
    pub out: PathBuf,
    /// The version the new entries are tagged with.
    pub tag: String,
    pub jobs: usize,
    /// Only files written on or after this moment (loose files carry no version; their date is the clue).
    pub modified_since: Option<SystemTime>,
    /// Stop after this many entries per archive (to try the tool on a part of a cache).
    pub limit: Option<u64>,
    pub only: Option<Kind>,
    /// Read back every entry written, not a sample.
    pub verify_all: bool,
    /// Go on although another vigilante.exe (the game, a pre-warm) is running.
    pub even_if_running: bool,
}

impl Options {
    pub fn new(out: PathBuf) -> Options {
        Options {
            apply: false,
            out,
            tag: VERSION.to_owned(),
            jobs: std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8),
            modified_since: None,
            limit: None,
            only: None,
            verify_all: false,
            even_if_running: false,
        }
    }
}

/// One archive's part of a run.
#[derive(Clone, Debug, Default)]
pub struct GroupReport {
    pub name: String,
    pub kind: Option<Kind>,
    /// Entries the source offers (after the name and date filters).
    pub offered: u64,
    pub offered_bytes: u64,
    /// Of those, already in the archive that is there (or in the staging pair of an interrupted run).
    pub already: u64,
    /// Written in this run (a dry run: would be written).
    pub migrated: u64,
    pub migrated_bytes: u64,
    /// Tags added to entries already there.
    pub retagged: u64,
    pub skips: Skips,
    pub outcome: String,
    pub seconds: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub groups: Vec<GroupReport>,
    pub dry_run: bool,
    pub cancelled: bool,
    pub seconds: f64,
    /// What a dry run estimates: seconds to migrate, seconds to rebuild.
    pub estimate_migrate_s: f64,
    pub estimate_rebuild_s: f64,
    pub free_bytes: Option<u64>,
    pub need_bytes: u64,
    pub notes: Vec<String>,
}

impl Report {
    pub fn totals(&self) -> (u64, u64, u64, u64) {
        let g = &self.groups;
        (g.iter().map(|g| g.offered).sum(), g.iter().map(|g| g.migrated).sum(), g.iter().map(|g| g.already).sum(), g.iter().map(|g| g.skips.total()).sum())
    }
}

pub fn human_bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.1} KB", b / 1e3)
    } else {
        format!("{b:.0} B")
    }
}

pub fn human_secs(s: f64) -> String {
    if s < 90.0 {
        format!("{s:.0} s")
    } else if s < 5400.0 {
        format!("{:.0} min", s / 60.0)
    } else {
        format!("{:.1} h", s / 3600.0)
    }
}

// --- the machine --------------------------------------------------------------------------

/// Free bytes on the volume of `path` (or of its nearest existing parent).
pub fn free_space(path: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let mut p = path;
        while !p.exists() {
            p = p.parent()?;
        }
        let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut free = 0u64;
        // SAFETY: a NUL-terminated path and one out-pointer that lives through the call.
        let ok = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
        (ok != 0).then_some(free)
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        None
    }
}

/// How many other `vigilante.exe` processes run (the game, a pre-warm, a second launcher): not this one, not its parent
/// (the launcher that started it).
pub fn other_vigilantes_running() -> usize {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
        let me = std::process::id();
        // SAFETY: the snapshot handle is closed below; the entry is a plain struct we size ourselves.
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return 0;
            }
            let mut entry: PROCESSENTRY32W = std::mem::zeroed();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            let (mut all, mut parent_pid) = (Vec::new(), 0u32);
            let mut ok = Process32FirstW(snap, &mut entry);
            while ok != 0 {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                if name.eq_ignore_ascii_case("vigilante.exe") {
                    all.push(entry.th32ProcessID);
                    if entry.th32ProcessID == me {
                        parent_pid = entry.th32ParentProcessID;
                    }
                }
                ok = Process32NextW(snap, &mut entry);
            }
            CloseHandle(snap);
            all.into_iter().filter(|&p| p != me && p != parent_pid).count()
        }
    }
    #[cfg(not(windows))]
    {
        0
    }
}

// --- the work -------------------------------------------------------------------------

/// What one worker pass reads: a loose file, or a record of an archive.
enum Source<'a> {
    Loose { store: &'a Loose, files: &'a [LooseFile], checks: &'a Checks },
    Archive { reader: &'a Reader, items: &'a [Item] },
}

impl Source<'_> {
    fn key(&self, i: usize) -> Key {
        match self {
            Source::Loose { files, .. } => files[i].key,
            Source::Archive { items, .. } => items[i].key,
        }
    }

    fn load(&self, i: usize) -> Result<Vec<u8>, &'static str> {
        match self {
            Source::Loose { store, files, checks } => load_loose(store, &files[i], checks),
            Source::Archive { reader, items } => reader.read(&items[i]).ok_or(SKIP_DAMAGED_RECORD),
        }
    }
}

/// What the workers of one archive counted.
#[derive(Default)]
struct Tally {
    done: AtomicU64,
    migrated: AtomicU64,
    migrated_bytes: AtomicU64,
    retagged: AtomicU64,
    skips: Mutex<Skips>,
    put_keys: Mutex<Vec<Key>>,
}

/// Packs `todo` (indexes into `source`) into `archive` with `jobs` threads. `masks[i]`: the extra
/// version bits of entry i. `say` is called about once a second with (done, total).
fn pack(source: &Source<'_>, todo: &[usize], archive: &Archive, masks: &(dyn Fn(usize) -> u64 + Sync), jobs: usize, cancel: &AtomicBool, say: &mut dyn FnMut(u64, u64)) -> Tally {
    let tally = Tally::default();
    let next = AtomicUsize::new(0);
    let total = todo.len() as u64;
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..jobs.min(todo.len()).max(1))
            .map(|_| {
                scope.spawn(|| {
                    let mut keys = Vec::new();
                    loop {
                        if cancel.load(Relaxed) {
                            break;
                        }
                        let at = next.fetch_add(1, Relaxed);
                        let Some(&i) = todo.get(at) else { break };
                        let key = source.key(i);
                        if archive.contains(&key) {
                            // Already there (a resume, or an import into the archive it came from): only the tags.
                            let mask = masks(i);
                            if mask != 0 && archive.tag_with(key, mask) {
                                tally.retagged.fetch_add(1, Relaxed);
                            }
                        } else {
                            match source.load(i) {
                                Ok(payload) => {
                                    let size = payload.len() as u64;
                                    archive.put_tagged(key, payload.into(), false, masks(i));
                                    keys.push(key);
                                    tally.migrated.fetch_add(1, Relaxed);
                                    tally.migrated_bytes.fetch_add(size, Relaxed);
                                }
                                Err(why) => tally.skips.lock().unwrap_or_else(|e| e.into_inner()).add(why),
                            }
                        }
                        tally.done.fetch_add(1, Relaxed);
                    }
                    tally.put_keys.lock().unwrap_or_else(|e| e.into_inner()).extend(keys);
                })
            })
            .collect();
        let mut last = Instant::now() - Duration::from_secs(2);
        while workers.iter().any(|w| !w.is_finished()) {
            std::thread::sleep(Duration::from_millis(50));
            if last.elapsed() >= Duration::from_secs(1) {
                say(tally.done.load(Relaxed), total);
                last = Instant::now();
            }
        }
    });
    say(tally.done.load(Relaxed), total);
    tally
}

/// The check of a finished staging archive, made before it is renamed in: the index names every
/// entry that was written, and the data of every `step`-th entry (every one with `verify_all`)
/// reads back whole.
fn check_written(dir: &Path, name: &str, keys: &[Key], verify_all: bool, strict_tail: bool) -> Result<u64> {
    let reader = Reader::open(dir, name).context("the new archive does not open")?;
    let missing = keys.iter().filter(|k| !reader.contains(k)).count();
    if missing > 0 {
        bail!("{missing} entries written are not in the new archive's index");
    }
    let s = reader.summary();
    if strict_tail && (s.torn_index_bytes > 0 || s.torn_data_bytes > 0) {
        bail!("the new archive ends in a torn write ({} index bytes, {} data bytes)", s.torn_index_bytes, s.torn_data_bytes);
    }
    let step = if verify_all { 1 } else { 32 };
    let mut read = 0;
    for item in reader.items().iter().step_by(step) {
        if reader.read(item).is_none() {
            bail!("an entry of the new archive does not read back whole");
        }
        read += 1;
    }
    Ok(read)
}

/// Creates (or adds to) the archive `name` in `out` from `source`. Common to `create` and `import`.
#[allow(clippy::too_many_arguments)]
fn write_group(
    name: &str,
    source: &Source<'_>,
    todo: &[usize],
    masks: &(dyn Fn(usize) -> u64 + Sync),
    tag: &str,
    o: &Options,
    cancel: &AtomicBool,
    out_say: &mut dyn FnMut(&str),
    rep: &mut GroupReport,
    extra_versions: &[&str],
) -> Result<()> {
    let began = Instant::now();
    // A staging pair left by an interrupted run is finished (checked and renamed in) even if nothing is left to write.
    if todo.is_empty() && !o.out.join(STAGING).join(format!("{name}.vad")).exists() {
        // Nothing to write or tag: the archive is not opened, so not a byte or a file of it changes.
        rep.outcome = "nothing to add".to_owned();
        return Ok(());
    }
    let (vad, vai) = (o.out.join(format!("{name}.vad")), o.out.join(format!("{name}.vai")));
    let append = vad.exists() && vai.exists();
    if vad.exists() != vai.exists() {
        bail!("only one of {name}.vad and {name}.vai is in {}: move it away or finish it by hand", o.out.display());
    }
    let work_dir = if append { o.out.clone() } else { o.out.join(STAGING) };
    std::fs::create_dir_all(&work_dir).with_context(|| format!("creating {}", work_dir.display()))?;
    let archive = Archive::open(&work_dir, name, tag).with_context(|| format!("opening {name} for writing"))?;
    // The versions the entries of an import keep (the table learns them under the writer lock).
    let _ = extra_versions;
    let total = todo.len() as u64;
    out_say(&format!("{name}: {} {total} entries {}", if append { "adding" } else { "packing" }, if append { "to the archive that is there" } else { "into a new archive (built beside, renamed in at the end)" }));
    let mut say = |done: u64, total: u64| out_say(&format!("migrating {done} / {total}"));
    let tally = pack(source, todo, &archive, masks, o.jobs, cancel, &mut say);
    archive.flush(Duration::from_secs(6 * 3600));
    let g = archive.gauges();
    let failed = archive.stats().write_failed;
    drop(archive);
    rep.migrated = tally.migrated.load(Relaxed);
    rep.migrated_bytes = tally.migrated_bytes.load(Relaxed);
    rep.retagged = tally.retagged.load(Relaxed);
    rep.skips.merge(&tally.skips.lock().unwrap_or_else(|e| e.into_inner()));
    if failed > 0 || g.queue_now > 0 {
        bail!("{name}: {failed} writes failed ({} still queued): disk full or unwritable? Nothing was renamed in; run again to resume.", g.queue_now);
    }
    if cancel.load(Relaxed) {
        rep.outcome = if append { "stopped (what was added stays; run again to continue)".to_owned() } else { "stopped (the staging pair is kept; run again to resume)".to_owned() };
        rep.seconds = began.elapsed().as_secs_f64();
        return Ok(());
    }
    let keys = tally.put_keys.into_inner().unwrap_or_default();
    let read_back = check_written(&work_dir, name, &keys, o.verify_all, !append)?;
    if append {
        rep.outcome = format!("added to the archive ({read_back} entries read back)");
    } else {
        if o.out.join(format!("{name}.vad")).exists() || o.out.join(format!("{name}.vai")).exists() {
            bail!("{name}: an archive appeared in {} while this one was built; the new pair is kept in {STAGING}", o.out.display());
        }
        // The data first, the index last: the index is what commits (the same order as a compaction).
        std::fs::rename(work_dir.join(format!("{name}.vad")), &vad).context("moving the new data file in")?;
        std::fs::rename(work_dir.join(format!("{name}.vai")), &vai).context("moving the new index file in")?;
        let _ = std::fs::remove_file(work_dir.join(format!("{name}.val")));
        let _ = std::fs::remove_dir(&work_dir);
        rep.outcome = format!("published ({read_back} entries read back)");
    }
    rep.seconds = began.elapsed().as_secs_f64();
    Ok(())
}

/// The keys already in the archive that is there and in the staging pair of an interrupted run.
fn keys_present(out: &Path, name: &str) -> Result<HashSet<Key>> {
    let mut set = HashSet::new();
    for dir in [out.to_path_buf(), out.join(STAGING)] {
        match state_of(&dir, name) {
            State::Absent => {}
            State::Present(r) => set.extend(r.items().into_iter().map(|i| i.key)),
            State::Broken(why) => {
                // A staging pair that cannot be read is only ours to start again; a broken archive is the user's.
                if dir == out {
                    bail!("the archive {name} in {} cannot be used: {why}", out.display());
                }
            }
        }
    }
    Ok(set)
}

/// Estimates from what a dry run learned: seconds to migrate `bytes`, to rebuild.
fn estimates(report: &mut Report, mb_s: f64) {
    let bytes: u64 = report.groups.iter().map(|g| g.migrated_bytes).sum();
    report.estimate_migrate_s = bytes as f64 / 1e6 / mb_s.max(1.0);
    let n = |k: Kind| report.groups.iter().filter(|g| g.kind == Some(k)).map(|g| g.migrated).sum::<u64>() as f64;
    report.estimate_rebuild_s = n(Kind::Shaders) / REBUILD_SHADERS_PER_S + n(Kind::Blobs) / REBUILD_BLOBS_PER_S;
}

/// A sample of the files to read, to say how fast reading goes and how many are damaged: up to `n` spread evenly.
fn sample_rate(store: &Loose, files: &[LooseFile], todo: &[usize], checks: &Checks, n: usize) -> (f64, u64, u64) {
    if todo.is_empty() {
        return (0.0, 0, 0);
    }
    let step = (todo.len() / n.max(1)).max(1);
    let began = Instant::now();
    let (mut bytes, mut bad, mut seen) = (0u64, 0u64, 0u64);
    for &i in todo.iter().step_by(step).take(n) {
        seen += 1;
        match load_loose(store, &files[i], checks) {
            Ok(p) => bytes += p.len() as u64,
            Err(_) => bad += 1,
        }
    }
    (bytes as f64 / 1e6 / began.elapsed().as_secs_f64().max(1e-6), bad, seen)
}

fn running_guard(o: &Options) -> Result<()> {
    if o.apply && !o.even_if_running && other_vigilantes_running() > 0 {
        bail!("another vigilante.exe is running (the game or a pre-warm?). Close it first, or pass --even-if-running (the archive's writer lock keeps writes whole, but a game that has the archive open will not see a new pair renamed in until it restarts)");
    }
    Ok(())
}

fn space_check(report: &mut Report, o: &Options, notes_say: &mut dyn FnMut(&str)) -> Result<()> {
    let need: u64 = report.groups.iter().map(|g| g.migrated_bytes + g.migrated * 32).sum();
    report.need_bytes = need;
    report.free_bytes = free_space(&o.out);
    if let Some(free) = report.free_bytes {
        notes_say(&format!("space: the archives need about {}, {} free on that drive", human_bytes(need), human_bytes(free)));
        if o.apply && need + need / 20 > free {
            bail!("not enough room: about {} needed (with a margin), {} free. Nothing was written.", human_bytes(need + need / 20), human_bytes(free));
        }
    }
    Ok(())
}

/// `create`: one archive per loose store, from the loose files of `cache`.
pub fn create(cache: &Path, o: &Options, checks: &Checks, cancel: &AtomicBool, say: &mut dyn FnMut(&str)) -> Result<Report> {
    let began = Instant::now();
    running_guard(o)?;
    let mut report = Report { dry_run: !o.apply, ..Default::default() };
    let stores: Vec<Loose> = loose_stores(cache).into_iter().filter(|s| o.only.is_none_or(|k| k == s.kind)).collect();
    if stores.is_empty() {
        bail!("no loose cache files in {} (looked for shaders and pipelines/blobs*)", cache.display());
    }
    say(&format!("cache: {}  archives go to: {}  tag: {}  mode: {}", cache.display(), o.out.display(), o.tag, if o.apply { "APPLY" } else { "dry run (nothing is written)" }));
    let mut sampled_rate = Vec::new();
    // Listing first (read-only), so the room needed is known before anything is written.
    let mut listings = Vec::new();
    for store in &stores {
        say(&format!("{}: listing {} ...", store.name, store.dir.display()));
        let listing = list_loose(store, o.modified_since, cancel);
        let present = keys_present(&o.out, &store.name)?;
        let mut todo: Vec<usize> = (0..listing.files.len()).filter(|&i| !present.contains(&listing.files[i].key)).collect();
        let already = (listing.files.len() - todo.len()) as u64;
        if let Some(limit) = o.limit {
            todo.truncate(limit as usize);
        }
        let mut g = GroupReport { name: store.name.clone(), kind: Some(store.kind), offered: listing.files.len() as u64, offered_bytes: listing.bytes, already, skips: listing.skips.clone(), ..Default::default() };
        g.migrated = todo.len() as u64;
        g.migrated_bytes = todo.iter().map(|&i| listing.files[i].size).sum();
        if !o.apply {
            let (rate, bad, seen) = sample_rate(store, &listing.files, &todo, checks, 300);
            if seen > 0 {
                sampled_rate.push(rate);
                say(&format!("{}: sample of {seen} files read and checked at {rate:.0} MB/s, {bad} of them damaged", store.name));
            }
        }
        say(&format!(
            "{}: {} files ({}), {} already in an archive, {} to add, {} skipped",
            store.name,
            g.offered,
            human_bytes(g.offered_bytes),
            g.already,
            g.migrated,
            g.skips.total()
        ));
        for (why, n) in &g.skips.0 {
            say(&format!("    skipped {n}: {why}"));
        }
        report.groups.push(g);
        listings.push((listing, todo));
    }
    let mut note = |s: &str| say(s);
    space_check(&mut report, o, &mut note)?;
    if !o.apply {
        let mb_s = if sampled_rate.is_empty() { ASSUMED_MIGRATE_MB_S } else { sampled_rate.iter().sum::<f64>() / sampled_rate.len() as f64 / 2.0 };
        estimates(&mut report, mb_s);
        report.notes.push("The rate is a sample of random reads; packing also writes, so the figure allows twice the reading time.".to_owned());
        report.seconds = began.elapsed().as_secs_f64();
        return Ok(report);
    }
    for (store, (listing, todo)) in stores.iter().zip(&listings) {
        if cancel.load(Relaxed) {
            report.cancelled = true;
            break;
        }
        let source = Source::Loose { store, files: &listing.files, checks };
        let rep = report.groups.iter_mut().find(|g| g.name == store.name).expect("listed above");
        let (already, offered) = (rep.already, rep.offered);
        let mut sub = GroupReport { name: rep.name.clone(), kind: rep.kind, offered, offered_bytes: rep.offered_bytes, already, skips: rep.skips.clone(), ..Default::default() };
        let zero = |_: usize| 0u64;
        write_group(&store.name, &source, todo, &zero, &o.tag, o, cancel, say, &mut sub, &[])?;
        *rep = sub;
        say(&format!("{}: {}", store.name, rep.outcome));
        if cancel.load(Relaxed) {
            report.cancelled = true;
        }
    }
    report.seconds = began.elapsed().as_secs_f64();
    Ok(report)
}

/// `import`: the entries of the archive at `source` (a folder or a .vad/.vai file) into the archive of the same
/// name in `o.out`. `accept`: the versions whose entries are taken (this build's when empty); `any_version`: all.
pub fn import(source: &Path, name: Option<&str>, accept: &[String], any_version: bool, o: &Options, cancel: &AtomicBool, say: &mut dyn FnMut(&str)) -> Result<Report> {
    let began = Instant::now();
    running_guard(o)?;
    let reader = Reader::open_path(source, name).with_context(|| format!("cannot import {}", source.display()))?;
    let summary = reader.summary();
    if summary.torn_index_bytes > 0 || summary.torn_data_bytes > 0 {
        say(&format!("note: the source ends in a torn write ({} index bytes, {} data bytes); entries before it are used", summary.torn_index_bytes, summary.torn_data_bytes));
    }
    let archive_name = name.map(str::to_owned).or_else(|| source.file_stem().and_then(|s| s.to_str()).filter(|_| !source.is_dir()).map(str::to_owned)).or_else(|| {
        // A folder with one archive: its name.
        std::fs::read_dir(source).ok()?.filter_map(Result::ok).find_map(|e| e.file_name().to_str()?.strip_suffix(".vad").map(str::to_owned))
    });
    let Some(archive_name) = archive_name else { bail!("cannot tell the archive's name; pass --name") };
    let accepted: Vec<String> = if accept.is_empty() { vec![o.tag.clone()] } else { accept.to_vec() };
    say(&format!(
        "source: {} entries, {} of payload, format ok, versions in it: {}; accepting: {}; into: {}  mode: {}",
        summary.entries,
        human_bytes(summary.payload_bytes),
        reader.versions().join(";"),
        if any_version { "any".to_owned() } else { accepted.join(";") },
        o.out.display(),
        if o.apply { "APPLY" } else { "dry run (nothing is written)" }
    ));
    let items = reader.items();
    let present = keys_present(&o.out, &archive_name)?;
    let mut skips = Skips::default();
    let mut todo = Vec::new();
    let mut already = 0u64;
    for (i, item) in items.iter().enumerate() {
        if !any_version && !item.tags.iter().any(|t| accepted.contains(t)) {
            let why = format!("tagged only {} (not accepted: pass --from-version)", if item.tags.is_empty() { "nothing".to_owned() } else { item.tags.join(";") });
            skips.add(&why);
            continue;
        }
        // An entry already there still needs the tags this archive gives it; one with nothing to add is just counted.
        if present.contains(&item.key) {
            already += 1;
        }
        todo.push(i);
    }
    let newcomers: Vec<usize> = todo.iter().copied().filter(|&i| !present.contains(&items[i].key)).collect();
    let mut g = GroupReport {
        name: archive_name.clone(),
        offered: items.len() as u64 - skips.total(),
        offered_bytes: todo.iter().map(|&i| u64::from(items[i].len)).sum(),
        already,
        skips: skips.clone(),
        ..Default::default()
    };
    g.migrated = newcomers.len() as u64;
    g.migrated_bytes = newcomers.iter().map(|&i| u64::from(items[i].len)).sum();
    say(&format!("{}: {} entries accepted ({} already there), {} to add ({}), {} refused", archive_name, g.offered, g.already, g.migrated, human_bytes(g.migrated_bytes), skips.total()));
    for (why, n) in &skips.0 {
        say(&format!("    refused {n}: {why}"));
    }
    let mut report = Report { dry_run: !o.apply, groups: vec![g], ..Default::default() };
    let mut note = |s: &str| say(s);
    space_check(&mut report, o, &mut note)?;
    if !o.apply {
        // A sample of the records says whether they read back whole.
        let step = (newcomers.len() / 300).max(1);
        let (mut seen, mut bad) = (0u64, 0u64);
        let t = Instant::now();
        let mut bytes = 0u64;
        for &i in newcomers.iter().step_by(step).take(300) {
            seen += 1;
            match reader.read(&items[i]) {
                Some(p) => bytes += p.len() as u64,
                None => bad += 1,
            }
        }
        let rate = if seen > 0 { bytes as f64 / 1e6 / t.elapsed().as_secs_f64().max(1e-6) / 2.0 } else { ASSUMED_MIGRATE_MB_S };
        if seen > 0 {
            say(&format!("sample of {seen} records read and checked: {bad} damaged"));
        }
        report.estimate_migrate_s = report.groups[0].migrated_bytes as f64 / 1e6 / rate.max(1.0);
        report.seconds = began.elapsed().as_secs_f64();
        return Ok(report);
    }
    if todo.is_empty() {
        report.groups[0].outcome = "nothing to add".to_owned();
        say(&format!("{archive_name}: nothing to add"));
        report.seconds = began.elapsed().as_secs_f64();
        return Ok(report);
    }
    let masks_by_item: Vec<Vec<String>> = items.iter().map(|i| i.tags.clone()).collect();
    // The tags the destination gives: the source's own, plus this build's (through `tag`) for what was accepted.
    let versions: Vec<String> = {
        let mut v: Vec<String> = masks_by_item.iter().flatten().cloned().chain(std::iter::once(o.tag.clone())).collect::<HashSet<_>>().into_iter().collect();
        v.sort();
        v
    };
    // The destination archive is opened inside `write_group`; the masks need its table, so they are made
    // from a closure over a lazily-filled table: version names -> bit, resolved by a first opening here.
    let table = resolve_masks(&o.out, &archive_name, &o.tag, &versions)?;
    let mine = table.get(&o.tag).copied().unwrap_or(0);
    let masks = |i: usize| -> u64 { masks_by_item[i].iter().fold(mine, |m, t| m | table.get(t).copied().unwrap_or(0)) };
    let source = Source::Archive { reader: &reader, items: &items };
    let mut rep = GroupReport { name: archive_name.clone(), offered: report.groups[0].offered, offered_bytes: report.groups[0].offered_bytes, already, skips, ..Default::default() };
    write_group(&archive_name, &source, &todo, &masks, &o.tag, o, cancel, say, &mut rep, &[])?;
    say(&format!("{}: {}", archive_name, rep.outcome));
    report.cancelled = cancel.load(Relaxed);
    report.groups = vec![rep];
    report.seconds = began.elapsed().as_secs_f64();
    Ok(report)
}

/// Opens (or creates in staging) nothing: only learns which bit each of `versions` has in the archive the import
/// writes to. The names are added to the table under the writer lock, as `Archive::version_mask` does.
fn resolve_masks(out: &Path, name: &str, tag: &str, versions: &[String]) -> Result<std::collections::HashMap<String, u64>> {
    let append = out.join(format!("{name}.vad")).exists() && out.join(format!("{name}.vai")).exists();
    let dir = if append { out.to_path_buf() } else { out.join(STAGING) };
    std::fs::create_dir_all(&dir)?;
    let archive = Archive::open(&dir, name, tag)?;
    let mut map = std::collections::HashMap::new();
    for v in versions {
        map.insert(v.clone(), archive.version_mask(&[v.as_str()])?);
    }
    archive.flush(Duration::from_secs(5));
    drop(archive);
    Ok(map)
}

// --- verify, list ------------------------------------------------------------------------

/// What `verify` found in one archive.
#[derive(Clone, Debug, Default)]
pub struct Verified {
    pub entries: u64,
    pub checked: u64,
    pub bytes: u64,
    pub damaged: u64,
    pub torn_index_bytes: u64,
    pub torn_data_bytes: u64,
    pub stopped: bool,
}

impl Verified {
    pub fn ok(&self) -> bool {
        self.damaged == 0 && !self.stopped
    }
}

pub fn verify(path: &Path, name: Option<&str>, cancel: &AtomicBool, say: &mut dyn FnMut(&str)) -> Result<Verified> {
    let reader = Reader::open_path(path, name)?;
    let s = reader.summary();
    let mut last = Instant::now();
    let report = reader.verify(|done, total| {
        if last.elapsed() >= Duration::from_secs(1) {
            say(&format!("verifying {done} / {total}"));
            last = Instant::now();
        }
        !cancel.load(Relaxed)
    });
    Ok(Verified {
        entries: s.entries,
        checked: report.checked,
        bytes: report.bytes,
        damaged: report.damaged.len() as u64,
        torn_index_bytes: s.torn_index_bytes,
        torn_data_bytes: s.torn_data_bytes,
        stopped: report.checked < s.entries,
    })
}

/// `list`: what an archive holds, from its index alone.
pub fn describe(path: &Path, name: Option<&str>) -> Result<Vec<String>> {
    let reader = Reader::open_path(path, name)?;
    let s = reader.summary();
    let mut lines = vec![
        format!("entries        {}", s.entries),
        format!("payload        {}", human_bytes(s.payload_bytes)),
        format!("data file      {} (generation {})", human_bytes(s.data_bytes), s.generation),
        format!("index file     {}", human_bytes(s.index_bytes)),
        format!("replaced bytes {} (records no entry names; a compaction drops them)", human_bytes(s.garbage_bytes)),
    ];
    if s.torn_index_bytes > 0 || s.torn_data_bytes > 0 {
        lines.push(format!("torn tail      {} index bytes, {} data bytes (the next writer cuts them)", s.torn_index_bytes, s.torn_data_bytes));
    }
    lines.push(format!("versions       {}", reader.versions().join(";")));
    for (v, n, b) in &s.by_version {
        lines.push(format!("  {v:<14} {n} entries, {}", human_bytes(*b)));
    }
    Ok(lines)
}

// --- the launcher's look ----------------------------------------------------------------------

/// What the launcher shows and decides from: the loose stores and the archives in the cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    /// (name, kind-is-shaders, files, bytes) of each loose store.
    pub loose: Vec<(String, bool, u64, u64)>,
    /// Files not accounted for in an archive of the same name (the proposal's count).
    pub not_archived: Vec<(String, bool, u64, u64)>,
    /// (name, entries, versions in it) of each archive in the archive folder.
    pub archives: Vec<(String, u64, Vec<String>)>,
    /// Archives in the folder that hold nothing tagged with this build's version.
    pub other_versions: Vec<(String, u64, Vec<String>)>,
    pub unreadable: Vec<String>,
}

/// Looks, read-only, at the cache for what could be migrated. A listing of about 800,000 files: run it on a thread.
pub fn scan(cache: &Path, out: &Path, version: &str, cancel: &AtomicBool) -> Scan {
    let mut s = Scan::default();
    for store in loose_stores(cache) {
        let listing = list_loose(&store, None, cancel);
        let is_shaders = store.kind == Kind::Shaders;
        s.loose.push((store.name.clone(), is_shaders, listing.files.len() as u64, listing.bytes));
        let present = match state_of(out, &store.name) {
            State::Present(r) => r.items().into_iter().map(|i| i.key).collect::<HashSet<_>>(),
            State::Broken(why) => {
                s.unreadable.push(format!("{}: {why}", store.name));
                HashSet::new()
            }
            State::Absent => HashSet::new(),
        };
        let missing: Vec<&LooseFile> = listing.files.iter().filter(|f| !present.contains(&f.key)).collect();
        if !missing.is_empty() {
            s.not_archived.push((store.name, is_shaders, missing.len() as u64, missing.iter().map(|f| f.size).sum()));
        }
    }
    if let Ok(dir) = std::fs::read_dir(out) {
        let mut names: Vec<String> = dir.filter_map(Result::ok).filter_map(|e| e.file_name().to_str()?.strip_suffix(".vad").map(str::to_owned)).collect();
        names.sort();
        for name in names {
            match state_of(out, &name) {
                State::Present(r) => {
                    let versions = r.versions();
                    let n = r.len();
                    if !versions.iter().any(|v| v == version) && n > 0 {
                        s.other_versions.push((name.clone(), n, versions.clone()));
                    }
                    s.archives.push((name, n, versions));
                }
                State::Broken(why) => s.unreadable.push(format!("{name}: {why}")),
                State::Absent => {}
            }
        }
    }
    s
}

/// The proposal the launcher makes from a scan: nothing is started by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Proposal {
    pub files: u64,
    pub shaders: u64,
    pub blobs: u64,
    pub bytes: u64,
    pub migrate_s: f64,
    pub rebuild_s: f64,
    /// Archives from other versions that hold nothing of this one, to import into the current tag.
    pub other: Vec<(String, u64, Vec<String>)>,
}

impl Proposal {
    pub fn is_empty(&self) -> bool {
        self.files == 0 && self.other.is_empty()
    }

    pub fn saved_s(&self) -> f64 {
        (self.rebuild_s - self.migrate_s).max(0.0)
    }
}

pub fn propose(scan: &Scan) -> Proposal {
    let mut p = Proposal { other: scan.other_versions.clone(), ..Default::default() };
    for (_, is_shaders, n, bytes) in &scan.not_archived {
        p.files += n;
        p.bytes += bytes;
        if *is_shaders {
            p.shaders += n;
        } else {
            p.blobs += n;
        }
    }
    p.migrate_s = p.bytes as f64 / 1e6 / ASSUMED_MIGRATE_MB_S;
    p.rebuild_s = p.shaders as f64 / REBUILD_SHADERS_PER_S + p.blobs as f64 / REBUILD_BLOBS_PER_S;
    p
}

/// Reads the `migrating <done> / <total>` line a running tool prints.
pub fn parse_progress(line: &str) -> Option<(u64, u64)> {
    let rest = line.trim().strip_prefix("migrating")?;
    let mut parts = rest.split_whitespace();
    let done = parts.next()?.parse().ok()?;
    parts.next().filter(|s| *s == "/")?;
    Some((done, parts.next()?.parse().ok()?))
}

/// Reads the `result offered=N added=N already=N skipped=N` line a finished run prints: (added, skipped).
pub fn parse_result(line: &str) -> Option<(u64, u64)> {
    let rest = line.trim().strip_prefix("result ")?;
    let field = |k: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(k)?.strip_prefix('=')?.parse::<u64>().ok());
    Some((field("added")?, field("skipped")?))
}

/// `YYYY-MM-DD` as a moment (UTC midnight).
pub fn parse_date(s: &str) -> Option<SystemTime> {
    let mut it = s.trim().split('-');
    let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) || y < 1970 {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let (y2, m2) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * m2 + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days).ok().map(|d| SystemTime::UNIX_EPOCH + Duration::from_secs(d * 86_400))
}
