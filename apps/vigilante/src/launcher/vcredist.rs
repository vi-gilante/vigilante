//! The Microsoft Visual C++ x64 runtime the game uses: which files, how new,
//! what to say about them, and what became of an install. No window code, so
//! it is tested.
//!
//! The program has its own C++ runtime linked in. The title's imports are
//! bound to System32's files, and the upscalers then get those same loaded
//! modules, so System32 is what counts. An old copy beside the program is
//! named too: anything loaded before the title would take it.

use std::path::Path;

/// The files of the redistributable the title and the upscalers import.
pub const FILES: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// The oldest runtime that is not warned about: 14.40 changed `std::mutex`, and code built
/// since then can crash with an older `msvcp140.dll`.
pub const LEAST: (u16, u16) = (14, 40);

/// Microsoft's own address for the current v14 x64 redistributable.
pub const URL: &str = "https://aka.ms/vc14/vc_redist.x64.exe";
/// About its size, for the question.
pub const MB: u32 = 25;
/// How it is run: its progress shown, no questions, no restart of its own.
pub const ARGS: &str = "/install /passive /norestart";

pub type Version = [u16; 4];

/// One of the files, where it may be. In each place: `None` there is no file, `Some(None)`
/// there is one whose version cannot be read.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: &'static str,
    pub system: Option<Option<Version>>,
    /// A copy in the program's folder.
    pub beside: Option<Option<Version>>,
}

fn old(v: Option<Version>) -> bool {
    v.is_some_and(|v| (v[0], v[1]) < LEAST)
}

impl Found {
    /// System32's file is missing or older than [`LEAST`]: installing helps. A version that
    /// cannot be read is not warned about.
    pub fn system_bad(&self) -> bool {
        self.system.is_none_or(old)
    }

    /// The copy beside the program is old.
    pub fn stale_copy(&self) -> bool {
        self.beside.is_some_and(old)
    }
}

/// The files as they are in the program's folder and in System32.
pub fn find(app: &Path, system: &Path, version: impl Fn(&Path) -> Option<Version>) -> Vec<Found> {
    let at = |p: std::path::PathBuf| p.is_file().then(|| version(&p));
    FILES.iter().map(|&name| Found { name, system: at(system.join(name)), beside: at(app.join(name)) }).collect()
}

/// `14.29.30133`
pub fn shown(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

/// Files in the same state named together: `a, b: 14.29.30133; c: missing`.
fn grouped(files: impl Iterator<Item = (&'static str, String)>) -> String {
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    for (name, state) in files {
        match groups.iter_mut().find(|g| g.0 == state) {
            Some(g) => g.1.push(name),
            None => groups.push((state, vec![name])),
        }
    }
    groups.iter().map(|(s, names)| format!("{}: {s}", names.join(", "))).collect::<Vec<_>>().join("; ")
}

/// The old copies beside the program, named; `None` when there are none.
fn stale(found: &[Found]) -> Option<String> {
    let copies = found.iter().filter(|f| f.stale_copy()).map(|f| (f.name, f.beside.flatten().map_or_else(String::new, shown)));
    Some(grouped(copies)).filter(|t| !t.is_empty())
}

/// What the PLAY page says; `None` when nothing is wrong.
#[derive(Debug, PartialEq)]
pub struct Warning {
    pub title: &'static str,
    pub detail: String,
    /// Installing the redistributable would help: offer it.
    pub install: bool,
}

pub fn warning(found: &[Found]) -> Option<Warning> {
    let system: Vec<&Found> = found.iter().filter(|f| f.system_bad()).collect();
    let copies = stale(found);
    if system.is_empty() && copies.is_none() {
        return None;
    }
    let title = if system.iter().any(|f| f.system.is_none()) { "Microsoft Visual C++ runtime is missing" } else { "Microsoft Visual C++ runtime is too old" };
    let mut detail = String::new();
    if !system.is_empty() {
        let files = grouped(system.iter().map(|f| (f.name, f.system.flatten().map_or_else(|| "missing".to_owned(), |v| format!("{} in System32", shown(v))))));
        detail = format!("{files}. {}.{} or newer is needed.", LEAST.0, LEAST.1);
    }
    if let Some(c) = copies {
        // Named, never deleted: it is the person's file.
        if !detail.is_empty() {
            detail.push(' ');
        }
        detail.push_str(&format!("Old copy beside the program ({c}): move it elsewhere."));
    }
    Some(Warning { title, detail, install: !system.is_empty() })
}

/// What became of the download and the run.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The download failed; the reason.
    NoDownload(String),
    /// The file is not signed by Microsoft; it was not run.
    NotTrusted,
    /// The admin question was answered No.
    Declined,
    /// Windows did not start it (its error code).
    NotStarted(u32),
    /// The installer ended with this code.
    Ended(i32),
    /// It was still running when the launcher stopped waiting.
    StillRunning,
}

/// The installer's code for "a newer version is already installed": the plain number, or the
/// same as Windows writes it (`0x80070666`).
pub fn newer_installed(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Ended(1638 | -2_147_023_258))
}

/// What to tell, given what the files are now; true when all is well.
pub fn result(outcome: &Outcome, after: &[Found]) -> (String, bool) {
    let fine = warning(after).is_none();
    let newest = after.iter().find(|f| f.name == FILES[0]).and_then(|f| f.system.flatten()).map_or_else(String::new, |v| format!(" {}", shown(v)));
    if newer_installed(outcome) {
        if fine {
            return (format!("A newer Visual C++ runtime{newest} is already installed, and its files are in place."), true);
        }
        let mut text = "Windows says a newer Visual C++ runtime is already installed, yet the files are not right, so nothing was changed.\n\nOpen Windows Settings, Apps, Installed apps. On \"Microsoft Visual C++ Redistributable (x64)\" choose Modify, then Repair; or uninstall it, then press Download and install here again.".to_owned();
        if let Some(c) = stale(after) {
            text.push_str(&format!("\n\nOld copy beside the program ({c}): move it elsewhere."));
        }
        return (text, false);
    }
    match outcome {
        Outcome::NoDownload(why) => (format!("The runtime was not downloaded: {why}. Nothing was changed."), false),
        Outcome::NotTrusted => ("The downloaded file is not signed by Microsoft, so it was not run. Nothing was changed.".to_owned(), false),
        Outcome::Declined => ("Windows' admin question was answered No. Nothing was changed.".to_owned(), false),
        Outcome::NotStarted(e) => (format!("Windows did not start the installer (error {e}). Nothing was changed."), false),
        // 3010 and 1641: done, a restart finishes it.
        Outcome::Ended(3010 | 1641) => ("The runtime is installed. Restart Windows to finish, then play.".to_owned(), false),
        Outcome::Ended(1602) => ("The installer was cancelled. Nothing was changed.".to_owned(), false),
        Outcome::Ended(0) if fine => (format!("The Visual C++ runtime{newest} is in place."), true),
        Outcome::Ended(0) => ("The installer finished, but the files are still not right. Restart Windows and look again.".to_owned(), false),
        Outcome::Ended(code) => (format!("The installer failed (code {code})."), false),
        Outcome::StillRunning => ("The installer is still running. Start the launcher again once it has finished.".to_owned(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: Version = [14, 44, 35211, 0];
    const OLD: Version = [14, 29, 30133, 0];

    fn all(version: Version) -> Vec<Found> {
        FILES.iter().map(|&name| Found { name, system: Some(Some(version)), beside: None }).collect()
    }

    #[test]
    fn a_new_runtime_says_nothing() {
        assert_eq!(warning(&all(NEW)), None);
        assert_eq!(warning(&all([14, 40, 0, 0])), None);
        assert_eq!(warning(&all([15, 0, 0, 0])), None);
        // A version that cannot be read is no reason to warn.
        assert_eq!(warning(&[Found { name: "msvcp140.dll", system: Some(None), beside: Some(None) }]), None);
    }

    #[test]
    fn an_old_or_missing_one_names_file_and_version() {
        let w = warning(&all([14, 38, 33135, 0])).unwrap();
        assert_eq!(w.title, "Microsoft Visual C++ runtime is too old");
        assert_eq!(w.detail, "msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll: 14.38.33135 in System32. 14.40 or newer is needed.");
        assert!(w.install);
        let mut files = all(NEW);
        files[2].system = None;
        let w = warning(&files).unwrap();
        assert_eq!(w.title, "Microsoft Visual C++ runtime is missing");
        assert!(w.detail.starts_with("vcruntime140_1.dll: missing."), "{}", w.detail);
        assert!(w.install);
    }

    #[test]
    fn a_stale_copy_beside_the_program_is_named() {
        let mut files = all(NEW);
        files[0].beside = Some(Some(OLD));
        let w = warning(&files).unwrap();
        assert_eq!(w.detail, "Old copy beside the program (msvcp140.dll: 14.29.30133): move it elsewhere.");
        assert!(!w.install, "installing does not move a copy");
        files[0].system = Some(Some(OLD));
        let w = warning(&files).unwrap();
        assert!(w.install && w.detail.contains("in System32") && w.detail.contains("beside the program"), "{}", w.detail);
        // A new copy beside the program does not make up for an old System32.
        let mut files = all(NEW);
        files[0] = Found { name: "msvcp140.dll", system: Some(Some(OLD)), beside: Some(Some(NEW)) };
        assert!(warning(&files).unwrap().install);
    }

    #[test]
    fn both_places_are_looked_at() {
        let root = std::env::temp_dir().join(format!("vig-runtime-{}", std::process::id()));
        let (app, sys) = (root.join("app"), root.join("sys"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&sys).unwrap();
        for f in [app.join("msvcp140.dll"), sys.join("msvcp140.dll"), sys.join("vcruntime140.dll")] {
            std::fs::write(f, b"x").unwrap();
        }
        let found = find(&app, &sys, |p| Some(if p.starts_with(&app) { OLD } else { NEW }));
        assert_eq!((found[0].system, found[0].beside), (Some(Some(NEW)), Some(Some(OLD))));
        assert_eq!((found[1].system, found[1].beside), (Some(Some(NEW)), None));
        assert_eq!((found[2].system, found[2].beside), (None, None));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn a_newer_installed_one_is_not_a_failure() {
        for code in [1638, 0x8007_0666_u32 as i32] {
            assert!(newer_installed(&Outcome::Ended(code)), "{code}");
            assert!(result(&Outcome::Ended(code), &all(NEW)).1);
            let mut files = all(OLD);
            files[0].beside = Some(Some(OLD));
            let (text, ok) = result(&Outcome::Ended(code), &files);
            assert!(!ok && !text.contains("failed") && text.contains("Repair") && text.contains("uninstall") && text.contains("msvcp140.dll: 14.29.30133"), "{text}");
        }
    }

    #[test]
    fn every_outcome_is_told_as_it_is() {
        let (good, bad) = (all(NEW), all(OLD));
        assert_eq!(result(&Outcome::Ended(0), &good), ("The Visual C++ runtime 14.44.35211 is in place.".to_owned(), true));
        for (outcome, words) in [
            (Outcome::Declined, "answered No"),
            (Outcome::NotTrusted, "not signed by Microsoft"),
            (Outcome::NoDownload("no network".to_owned()), "no network"),
            (Outcome::Ended(3010), "Restart Windows"),
            (Outcome::Ended(1602), "cancelled"),
            (Outcome::Ended(1603), "code 1603"),
            (Outcome::Ended(0), "still not right"),
            (Outcome::NotStarted(5), "error 5"),
            (Outcome::StillRunning, "still running"),
        ] {
            let (text, ok) = result(&outcome, &bad);
            assert!(!ok && text.contains(words), "{outcome:?}: {text}");
        }
    }
}
