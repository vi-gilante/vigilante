//! Reading an archive without ever changing it: the migration tool's source side, `verify` and `list`.
//!
//! [`Archive::open`] repairs what it finds (it cuts a torn tail, creates missing files, writes a
//! header, adds its version): right for the cache's owner, wrong for a file we only read. A
//! [`Reader`] opens the files read-only, never takes the writer lock, and reports what it sees
//! (including torn tails) instead of cutting it.

use super::*;

/// One entry as the index names it.
#[derive(Clone, Debug)]
pub struct Item {
    pub key: Key,
    /// Offset of its record in the data file.
    pub offset: u64,
    pub len: u32,
    pub check: u64,
    /// The versions that used it, as the archive's table names them.
    pub tags: Vec<String>,
}

/// What an archive holds, by the index alone (no payload is read).
#[derive(Clone, Debug, Default)]
pub struct Summary {
    pub entries: u64,
    /// Bytes of the payloads the live entries name.
    pub payload_bytes: u64,
    pub data_bytes: u64,
    pub index_bytes: u64,
    /// Bytes of records no entry names any more (replaced entries).
    pub garbage_bytes: u64,
    pub generation: u32,
    /// Index bytes after the last whole record (a torn write): the next writer cuts them.
    pub torn_index_bytes: u64,
    /// Data bytes after the last committed record.
    pub torn_data_bytes: u64,
    /// Version name, entries tagged with it, payload bytes of those.
    pub by_version: Vec<(String, u64, u64)>,
}

/// What a full check found.
#[derive(Clone, Debug, Default)]
pub struct VerifyReport {
    pub checked: u64,
    pub bytes: u64,
    /// Entries whose record is missing, short or fails its check.
    pub damaged: Vec<Key>,
}

/// A read-only view of one archive (`<name>.vad` + `<name>.vai`).
pub struct Reader {
    core: Inner,
    dat_len: u64,
    idx_len: u64,
    idx_end: u64,
    data_end: u64,
    generation: u32,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Reader({} entries, generation {})", self.len(), self.generation)
    }
}

fn readonly(p: &Path) -> Result<File> {
    File::open(p).with_context(|| format!("opening {}", p.display()))
}

impl Reader {
    /// Opens `<dir>/<name>.vad` and `.vai` for reading. An error says why the pair is not an archive
    /// of this format (missing file, wrong magic, an unknown format number, generations that differ).
    pub fn open(dir: &Path, name: &str) -> Result<Reader> {
        let (dat_path, idx_path, val_path) = paths(dir, name);
        let dat = readonly(&dat_path)?;
        let idx = readonly(&idx_path)?;
        let generation = read_header(&dat, DATA_MAGIC).with_context(|| dat_path.display().to_string())?.ok_or_else(|| anyhow!("{}: shorter than its header", dat_path.display()))?;
        let i = read_header(&idx, INDEX_MAGIC).with_context(|| idx_path.display().to_string())?.ok_or_else(|| anyhow!("{}: shorter than its header", idx_path.display()))?;
        if i != generation {
            bail!("the data file (generation {generation}) and the index (generation {i}) do not belong together");
        }
        let (dat_len, idx_len) = (dat.metadata()?.len(), idx.metadata()?.len());
        let core = Inner {
            dat_path,
            val_path,
            dat,
            idx,
            shards: (0..SHARDS).map(|_| RwLock::new(Map::with_capacity_and_hasher((idx_len / 44 / SHARDS as u64) as usize + 16, Default::default()))).collect(),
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
        let mut data_end = HEADER;
        let idx_end = core.read_index(HEADER, &mut data_end)?;
        Ok(Reader { core, dat_len, idx_len, idx_end, data_end, generation })
    }

    /// Opens the archive a path names: its `.vad` or `.vai` file, or a folder holding exactly one pair
    /// (`name` picks one when there are several).
    pub fn open_path(path: &Path, name: Option<&str>) -> Result<Reader> {
        if path.is_dir() {
            let mut names: Vec<String> = std::fs::read_dir(path)?
                .filter_map(Result::ok)
                .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".vad")).map(str::to_owned))
                .collect();
            names.sort();
            return match (name, names.as_slice()) {
                (Some(n), _) => Reader::open(path, n),
                (None, [one]) => Reader::open(path, one),
                (None, []) => bail!("{}: no archive (*.vad) in this folder", path.display()),
                (None, many) => bail!("{}: more than one archive ({}); name one", path.display(), many.join(", ")),
            };
        }
        let (Some(dir), Some(stem)) = (path.parent(), path.file_stem().and_then(|s| s.to_str())) else { bail!("{}: not an archive path", path.display()) };
        match path.extension().and_then(|e| e.to_str()) {
            Some("vad" | "vai") => Reader::open(if dir.as_os_str().is_empty() { Path::new(".") } else { dir }, stem),
            _ => bail!("{}: expected a folder or a .vad / .vai file", path.display()),
        }
    }

    /// Whether the index names this key.
    pub fn contains(&self, key: &Key) -> bool {
        self.core.map(key).read().unwrap_or_else(|e| e.into_inner()).contains_key(&K(*key))
    }

    pub fn len(&self) -> u64 {
        self.core.shards.iter().map(|s| s.read().unwrap_or_else(|e| e.into_inner()).len() as u64).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The version names in the archive's table.
    pub fn versions(&self) -> Vec<String> {
        self.core.versions.read().unwrap_or_else(|e| e.into_inner()).iter().filter(|v| !v.is_empty()).cloned().collect()
    }

    /// Every live entry, in the order of their records in the data file.
    pub fn items(&self) -> Vec<Item> {
        let versions = self.core.versions.read().unwrap_or_else(|e| e.into_inner()).clone();
        let mut out: Vec<Item> = self
            .core
            .shards
            .iter()
            .flat_map(|s| s.read().unwrap_or_else(|e| e.into_inner()).iter().map(|(k, e)| (k.0, *e)).collect::<Vec<_>>())
            .map(|(key, e)| Item {
                key,
                offset: e.offset,
                len: e.len,
                check: e.check,
                tags: mask_ids(e.tags).filter_map(|i| versions.get(usize::from(i)).filter(|n| !n.is_empty()).cloned()).collect(),
            })
            .collect();
        out.sort_by_key(|i| i.offset);
        out
    }

    /// The payload of an entry, only if its record is whole and matches the index (never unchecked bytes).
    pub fn read(&self, item: &Item) -> Option<Vec<u8>> {
        // A damaged index must not make us allocate what the file cannot hold.
        if item.offset.checked_add(REC_HEAD as u64 + u64::from(item.len)).is_none_or(|end| end > self.dat_len) {
            return None;
        }
        let entry = Entry { offset: item.offset, check: item.check, len: item.len, tags: 0 };
        read_record(&self.core.dat, &item.key, &entry)
    }

    pub fn summary(&self) -> Summary {
        let items = self.items();
        let mut by: HashMap<&str, (u64, u64)> = HashMap::new();
        let mut payload = 0u64;
        for i in &items {
            payload += u64::from(i.len);
            for t in &i.tags {
                let slot = by.entry(t.as_str()).or_default();
                slot.0 += 1;
                slot.1 += u64::from(i.len);
            }
        }
        let mut by_version: Vec<(String, u64, u64)> = by.into_iter().map(|(k, (n, b))| (k.to_owned(), n, b)).collect();
        by_version.sort();
        Summary {
            entries: items.len() as u64,
            payload_bytes: payload,
            data_bytes: self.dat_len,
            index_bytes: self.idx_len,
            garbage_bytes: self.core.garbage.load(Relaxed),
            generation: self.generation,
            torn_index_bytes: self.idx_len.saturating_sub(self.idx_end),
            torn_data_bytes: self.dat_len.saturating_sub(self.data_end),
            by_version,
        }
    }

    /// Reads every entry's record and checks it (magic, key, length, check, payload hash). `tick` is
    /// called with (entries done, entries in all) now and then; it returns false to stop early.
    pub fn verify(&self, mut tick: impl FnMut(u64, u64) -> bool) -> VerifyReport {
        let items = self.items();
        let total = items.len() as u64;
        let mut report = VerifyReport::default();
        for (n, item) in items.iter().enumerate() {
            match self.read(item) {
                Some(p) => report.bytes += p.len() as u64,
                None => report.damaged.push(item.key),
            }
            report.checked += 1;
            if n % 256 == 0 && !tick(n as u64, total) {
                break;
            }
        }
        report
    }
}
