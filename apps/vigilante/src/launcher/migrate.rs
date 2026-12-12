//! The SETUP page's cache-archive row, without any window code: what it knows (a scan of the cache), what it
//! proposes, and the background work it starts when the person clicks. Nothing here starts by itself except
//! the read-only scan: the move into the archive is a button, and it runs `vigilante shaders migrate ... --apply`
//! as a child process, so Cancel is a kill and the next run resumes from what the child left (see
//! `crate::archive_migrate`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use crate::archive_migrate::{self as mig, Proposal, Scan};

/// What the row shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Phase {
    /// Not looked at yet (the page has not been opened).
    #[default]
    Unchecked,
    Scanning,
    /// Something could be moved: the proposal. A button starts it.
    Ready(Proposal),
    /// Looked, and nothing is waiting: loose files all in an archive, or none.
    UpToDate { archives: usize, loose: u64 },
    Running,
    /// A run ended: how many entries it added, how many it left out.
    Done { added: u64, skipped: u64 },
    Stopped,
    Failed(String),
}

/// What the background threads tell the page.
#[derive(Default)]
pub struct Shared {
    pub done: AtomicU64,
    pub total: AtomicU64,
    scan: Mutex<Option<Scan>>,
    last: Mutex<String>,
    /// The result line of the child: (added, skipped).
    result: Mutex<Option<(u64, u64)>>,
    end: AtomicBool,
    ok: AtomicBool,
    cancelled: AtomicBool,
    child: Mutex<Option<std::process::Child>>,
    /// The page has the end to take.
    ready: AtomicBool,
}

#[derive(Default)]
pub struct Model {
    pub phase: Phase,
    pub shared: Arc<Shared>,
}

/// The jobs a proposal runs, as the arguments after `shaders migrate`.
pub fn jobs(p: &Proposal, cache: &Path) -> Vec<Vec<String>> {
    let cache = cache.display().to_string();
    let mut out = Vec::new();
    if p.files > 0 {
        out.push(vec!["create".into(), "--apply".into(), "--cache".into(), cache.clone()]);
    }
    let archive = Path::new(&cache).join(mig::ARCHIVE_DIR);
    for (name, _, versions) in &p.other {
        let mut args = vec!["import".into(), archive.display().to_string(), "--name".into(), name.clone(), "--apply".into(), "--cache".into(), cache.clone()];
        for v in versions {
            args.push("--from-version".into());
            args.push(v.clone());
        }
        out.push(args);
    }
    out
}

impl Model {
    /// Looks at the cache on a thread of its own (a listing of many files); `post` tells the window it is done.
    pub fn start_scan(&mut self, cache: PathBuf, post: fn()) {
        if matches!(self.phase, Phase::Scanning | Phase::Running) {
            return;
        }
        self.phase = Phase::Scanning;
        self.shared = Arc::new(Shared::default());
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let s = mig::scan(&cache, &cache.join(mig::ARCHIVE_DIR), mig::VERSION, &AtomicBool::new(false));
            *shared.scan.lock().unwrap_or_else(|e| e.into_inner()) = Some(s);
            shared.ready.store(true, Relaxed);
            post();
        });
    }

    /// Runs the proposal's jobs, one after the other, as child processes of this exe.
    pub fn start_run(&mut self, p: &Proposal, cache: &Path, post: fn()) -> Result<(), String> {
        if matches!(self.phase, Phase::Scanning | Phase::Running) {
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let jobs = jobs(p, cache);
        if jobs.is_empty() {
            return Ok(());
        }
        let shared = Arc::new(Shared::default());
        self.shared = shared.clone();
        self.phase = Phase::Running;
        std::thread::spawn(move || {
            let (mut added, mut skipped, mut ok) = (0u64, 0u64, true);
            for args in jobs {
                if shared.cancelled.load(Relaxed) {
                    ok = false;
                    break;
                }
                let mut cmd = std::process::Command::new(&exe);
                cmd.args(["shaders", "migrate"]).args(&args).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).stdin(std::process::Stdio::null());
                #[cfg(windows)]
                std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
                let mut child = match cmd.spawn() {
                    Ok(c) => c,
                    Err(e) => {
                        *shared.last.lock().unwrap_or_else(|e| e.into_inner()) = format!("could not start: {e}");
                        ok = false;
                        break;
                    }
                };
                let out = child.stdout.take();
                *shared.child.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
                if let Some(out) = out {
                    read_output(out, &shared, &mut added, &mut skipped);
                }
                let status = shared.child.lock().unwrap_or_else(|e| e.into_inner()).take().and_then(|mut c| c.wait().ok());
                if !status.is_some_and(|s| s.success()) {
                    ok = false;
                    break;
                }
            }
            *shared.result.lock().unwrap_or_else(|e| e.into_inner()) = Some((added, skipped));
            shared.ok.store(ok, Relaxed);
            shared.end.store(true, Relaxed);
            post();
        });
        Ok(())
    }

    /// Stops the running child. What it wrote stays; the next run resumes.
    pub fn cancel(&mut self) {
        self.shared.cancelled.store(true, Relaxed);
        if let Some(c) = self.shared.child.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            let _ = c.kill();
        }
    }

    /// The window got a message from a thread: take what it has.
    pub fn arrived(&mut self) {
        let s = self.shared.clone();
        if let Some(scan) = s.scan.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let p = mig::propose(&scan);
            self.phase = if p.is_empty() {
                Phase::UpToDate { archives: scan.archives.len(), loose: scan.loose.iter().map(|l| l.2).sum() }
            } else {
                Phase::Ready(p)
            };
        }
        if s.end.load(Relaxed) && self.phase == Phase::Running {
            let (added, skipped) = s.result.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_default();
            self.phase = if s.cancelled.load(Relaxed) {
                Phase::Stopped
            } else if s.ok.load(Relaxed) {
                Phase::Done { added, skipped }
            } else {
                Phase::Failed(s.last.lock().unwrap_or_else(|e| e.into_inner()).clone())
            };
        }
    }
}

/// Reads the child's lines: progress, the last thing said, the result.
fn read_output(out: impl std::io::Read, shared: &Shared, added: &mut u64, skipped: &mut u64) {
    use std::io::BufRead;
    for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
        if let Some((d, t)) = mig::parse_progress(&line) {
            shared.done.store(d, Relaxed);
            shared.total.store(t, Relaxed);
        } else if let Some((a, s)) = mig::parse_result(&line) {
            *added += a;
            *skipped += s;
        } else if !line.trim().is_empty() {
            *shared.last.lock().unwrap_or_else(|e| e.into_inner()) = line.trim().to_owned();
        }
    }
}

// --- the words (English; each sentence is a whole text in the language tables) -------------------------------

pub const TITLE: &str = "Cache archive";
pub const SECTION: &str = "CACHE ARCHIVE (many small cache files kept as a few large ones; nothing moves until you click)";
pub const CHECKING: &str = "Looking at the cache for files that could move into the archive...";
pub const NOTHING: &str = "Nothing to move: the cache files are all in the archive, or there are none.";
pub const REASSURE: &str = "Your cache files are only read: none is changed or deleted. The archive is built beside and put in place at the end.";
pub const STOPPED: &str = "Stopped. What was written is kept; Migrate continues from there.";

/// "12,345" with thousands separators.
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The row's first sentence for a proposal: what would be moved. The text is built from the English sentence
/// (a template in the tables), its values put in.
pub fn counts_text(p: &Proposal) -> String {
    format!("{} files ({}) are not in an archive yet: {} shaders, {} pipelines.", grouped(p.files), mig::human_bytes(p.bytes), grouped(p.shaders), grouped(p.blobs))
}

/// The second: the estimate against building them again.
pub fn estimate_text(p: &Proposal) -> String {
    format!(
        "Moving them takes about {}; translating and compiling them again takes the order of {} (an estimate, not measured on this PC).",
        mig::human_secs(p.migrate_s),
        mig::human_secs(p.rebuild_s)
    )
}

pub fn other_text(p: &Proposal) -> String {
    let entries: u64 = p.other.iter().map(|o| o.1).sum();
    let mut versions: Vec<&str> = p.other.iter().flat_map(|o| o.2.iter().map(String::as_str)).collect();
    versions.sort_unstable();
    versions.dedup();
    format!("Archives of earlier versions ({}) hold {} entries: they can be added to this version without copying data.", versions.join(", "), grouped(entries))
}

pub fn running_text(done: u64, total: u64) -> String {
    if total == 0 { "Starting...".to_owned() } else { format!("Moving into the archive  {} / {}", grouped(done), grouped(total)) }
}

pub fn done_text(added: u64, skipped: u64) -> String {
    format!("Done: {} entries added to the archive, {} left out. Your cache files were not changed.", grouped(added), grouped(skipped))
}

pub fn failed_text(why: &str) -> String {
    format!("The migration stopped: {why}")
}

/// The question before it starts (a themed box): what, how much room, how long.
pub fn ask_text(p: &Proposal, free: Option<u64>) -> String {
    let room = match free {
        Some(f) => format!("{} of free space is needed (this drive has {}).", mig::human_bytes(p.bytes + p.bytes / 20), mig::human_bytes(f)),
        None => format!("About {} of free space is needed.", mig::human_bytes(p.bytes + p.bytes / 20)),
    };
    format!(
        "Move {} files ({}) into the cache archive?\n\n{REASSURE}\n\n{room}\nIt takes about {} (an estimate). Close the game first. You can stop it at any time and run it again later.",
        grouped(p.files),
        mig::human_bytes(p.bytes),
        mig::human_secs(p.migrate_s)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan_with(not_archived: Vec<(String, bool, u64, u64)>, other: Vec<(String, u64, Vec<String>)>) -> Scan {
        Scan { loose: not_archived.iter().map(|n| (n.0.clone(), n.1, n.2, n.3)).collect(), not_archived, archives: Vec::new(), other_versions: other, unreadable: Vec::new() }
    }

    #[test]
    fn loose_files_not_in_an_archive_become_a_proposal_with_counts_and_an_estimate() {
        let s = scan_with(vec![("shaders".into(), true, 430_000, 21_000_000_000), ("blobs-x".into(), false, 200_000, 12_000_000_000)], vec![]);
        let p = mig::propose(&s);
        assert_eq!((p.files, p.shaders, p.blobs), (630_000, 430_000, 200_000));
        assert!(p.rebuild_s > p.migrate_s * 5.0, "moving is quicker than building again: {} vs {}", p.rebuild_s, p.migrate_s);
        assert_eq!(p.saved_s() > 0.0, true);
        let (a, b) = (counts_text(&p), estimate_text(&p));
        assert!(a.starts_with("630,000 files (33.0 GB)") && a.contains("430,000 shaders") && a.contains("200,000 pipelines"), "{a}");
        assert!(b.contains("an estimate, not measured"), "{b}");
        let q = ask_text(&p, Some(50_000_000_000));
        assert!(q.contains("only read") && q.contains("none is changed or deleted") && q.contains("free space"), "{q}");
    }

    #[test]
    fn a_proposal_runs_create_for_loose_files_and_import_for_an_archive_of_another_version() {
        let s = scan_with(vec![("shaders".into(), true, 5, 50)], vec![("shaders".into(), 100, vec!["3.1.0".into()])]);
        let p = mig::propose(&s);
        let jobs = jobs(&p, Path::new("C:/c"));
        assert_eq!(jobs.len(), 2);
        assert_eq!(&jobs[0][..2], ["create", "--apply"]);
        assert_eq!(jobs[1][0], "import");
        assert!(jobs[1].windows(2).any(|w| w == ["--from-version", "3.1.0"]) && jobs[1].contains(&"--apply".to_owned()));
        assert!(other_text(&p).contains("3.1.0") && other_text(&p).contains("without copying data"));
        // Nothing to move: no proposal, no jobs.
        let none = mig::propose(&scan_with(vec![], vec![]));
        assert!(none.is_empty() && jobs_for_empty(&none));
    }

    fn jobs_for_empty(p: &Proposal) -> bool {
        jobs(p, Path::new("C:/c")).is_empty()
    }

    #[test]
    fn the_row_follows_the_scan_and_the_run_and_a_cancel_is_not_a_failure() {
        let mut m = Model::default();
        assert_eq!(m.phase, Phase::Unchecked);
        // A scan result arrives: a proposal.
        *m.shared.scan.lock().unwrap() = Some(scan_with(vec![("shaders".into(), true, 3, 30)], vec![]));
        m.arrived();
        assert!(matches!(m.phase, Phase::Ready(ref p) if p.files == 3));
        // An empty scan: up to date.
        *m.shared.scan.lock().unwrap() = Some(scan_with(vec![], vec![]));
        m.arrived();
        assert!(matches!(m.phase, Phase::UpToDate { .. }));
        // A run ends well, then another is cancelled, another fails.
        m.phase = Phase::Running;
        *m.shared.result.lock().unwrap() = Some((7, 1));
        m.shared.ok.store(true, Relaxed);
        m.shared.end.store(true, Relaxed);
        m.arrived();
        assert_eq!(m.phase, Phase::Done { added: 7, skipped: 1 });
        m.phase = Phase::Running;
        m.shared.cancelled.store(true, Relaxed);
        m.arrived();
        assert_eq!(m.phase, Phase::Stopped);
        m.shared.cancelled.store(false, Relaxed);
        m.shared.ok.store(false, Relaxed);
        *m.shared.last.lock().unwrap() = "not enough room".to_owned();
        m.phase = Phase::Running;
        m.arrived();
        assert_eq!(m.phase, Phase::Failed("not enough room".to_owned()));
        assert_eq!(done_text(7, 1), "Done: 7 entries added to the archive, 1 left out. Your cache files were not changed.");
    }

    #[test]
    fn what_the_child_prints_is_read_for_progress_and_result() {
        let shared = Shared::default();
        let (mut a, mut s) = (0, 0);
        let text = "shaders: listing\nmigrating 120 / 400\nmigrating 400 / 400\nresult offered=400 added=398 already=0 skipped=2\n";
        read_output(text.as_bytes(), &shared, &mut a, &mut s);
        assert_eq!((shared.done.load(Relaxed), shared.total.load(Relaxed), a, s), (400, 400, 398, 2));
        assert_eq!(*shared.last.lock().unwrap(), "shaders: listing");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(grouped(12), "12");
        assert_eq!(running_text(0, 0), "Starting...");
    }
}
