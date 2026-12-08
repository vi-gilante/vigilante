//! The Microsoft Visual C++ x64 runtime the game's process will load: which
//! file of each, how new, what to say about it, and what became of an install.
//! No window code, so it is tested.
//!
//! The process is this program. Windows takes a runtime file from the
//! program's own folder first and from System32 otherwise, and the title's
//! and the upscalers' imports then get the same loaded module.

use std::path::{Path, PathBuf};

/// The files of the redistributable the program, the title and the upscalers import.
pub const FILES: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// The oldest runtime that is not warned about: 14.40 changed `std::mutex`, and code built
/// since then can crash with an older `msvcp140.dll`.
pub const LEAST: (u16, u16) = (14, 40);

/// Microsoft's own address for the newest x64 redistributable.
pub const URL: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
/// About its size, for the question.
pub const MB: u32 = 25;
/// How it is run: its progress shown, no questions, no restart of its own.
pub const ARGS: &str = "/install /passive /norestart";

pub type Version = [u16; 4];

/// One file as the process would get it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: &'static str,
    /// True when it is the copy in the program's folder.
    pub beside: bool,
    /// Where it is; `None` when it is nowhere.
    pub path: Option<PathBuf>,
    /// `None` when there is no file, or its version cannot be read.
    pub version: Option<Version>,
    /// System32's copy, which a copy beside the program hides: `None` when there is none.
    pub system: Option<Version>,
}

fn old(v: Version) -> bool {
    (v[0], v[1]) < LEAST
}

impl Found {
    pub fn missing(&self) -> bool {
        self.path.is_none()
    }

    /// Missing, or older than [`LEAST`]. A version that cannot be read is not warned about.
    pub fn bad(&self) -> bool {
        self.missing() || self.version.is_some_and(old)
    }

    /// Would installing the redistributable help this file?
    fn installable(&self) -> bool {
        // A copy beside the program stays in the way, unless System32 is no better without it.
        self.bad() && (!self.beside || self.system.is_none_or(old))
    }
}

/// What the process would load, from the program's folder and System32.
pub fn find(app: &Path, system: &Path, version: impl Fn(&Path) -> Option<Version>) -> Vec<Found> {
    FILES
        .iter()
        .map(|&name| {
            let (own, sys) = (app.join(name), system.join(name));
            let in_system = sys.is_file().then(|| version(&sys)).flatten();
            let beside = own.is_file();
            let path = if beside { Some(own) } else { sys.is_file().then_some(sys) };
            let version = path.as_deref().and_then(&version);
            Found { name, beside, path, version, system: in_system }
        })
        .collect()
}

/// `14.29.30133`
pub fn shown(v: Version) -> String {
    format!("{}.{}.{}", v[0], v[1], v[2])
}

/// What is wrong with a file that is [`Found::bad`].
fn state(f: &Found) -> String {
    match f.version {
        Some(v) if !f.missing() => format!("{} {}", shown(v), if f.beside { "beside the program" } else { "in System32" }),
        _ => "missing".to_owned(),
    }
}

/// The bad files, those in the same state named together.
fn files_text(bad: &[&Found]) -> String {
    let mut groups: Vec<(String, Vec<&str>)> = Vec::new();
    for f in bad {
        let s = state(f);
        match groups.iter_mut().find(|g| g.0 == s) {
            Some(g) => g.1.push(f.name),
            None => groups.push((s, vec![f.name])),
        }
    }
    groups.iter().map(|(s, names)| format!("{}: {s}", names.join(", "))).collect::<Vec<_>>().join("; ")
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
    let bad: Vec<&Found> = found.iter().filter(|f| f.bad()).collect();
    if bad.is_empty() {
        return None;
    }
    let title = if bad.iter().any(|f| f.missing()) { "Microsoft Visual C++ runtime is missing" } else { "Microsoft Visual C++ runtime is too old" };
    let files = files_text(&bad);
    let install = bad.iter().any(|f| f.installable());
    let stale = bad.iter().any(|f| f.beside);
    let detail = if stale {
        // Named, never deleted: it is the person's file.
        format!("{files}. Move that copy elsewhere: Windows uses it before its own.")
    } else {
        format!("{files}. Needs {}.{} or newer; the game can crash at start.", LEAST.0, LEAST.1)
    };
    Some(Warning { title, detail, install })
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

/// What to tell, given what the files are now; true when all is well.
pub fn result(outcome: &Outcome, after: &[Found]) -> (String, bool) {
    let fine = warning(after).is_none();
    let newest = after.iter().find(|f| f.name == FILES[0]).and_then(|f| f.version).map_or_else(String::new, |v| format!(" {}", shown(v)));
    match outcome {
        Outcome::NoDownload(why) => (format!("The runtime was not downloaded: {why}. Nothing was changed."), false),
        Outcome::NotTrusted => ("The downloaded file is not signed by Microsoft, so it was not run. Nothing was changed.".to_owned(), false),
        Outcome::Declined => ("Windows' admin question was answered No. Nothing was changed.".to_owned(), false),
        Outcome::NotStarted(e) => (format!("Windows did not start the installer (error {e}). Nothing was changed."), false),
        // 3010 and 1641: done, a restart finishes it.
        Outcome::Ended(3010 | 1641) => ("The runtime is installed. Restart Windows to finish, then play.".to_owned(), false),
        Outcome::Ended(1602) => ("The installer was cancelled. Nothing was changed.".to_owned(), false),
        Outcome::Ended(0 | 1638) if fine => (format!("The Visual C++ runtime{newest} is in place."), true),
        Outcome::Ended(0) => ("The installer finished, but the files are still not right. Restart Windows and look again.".to_owned(), false),
        Outcome::Ended(1638) => ("A newer runtime is already installed; the file named in the warning is not part of it.".to_owned(), false),
        Outcome::Ended(code) => (format!("The installer failed (code {code})."), false),
        Outcome::StillRunning => ("The installer is still running. Start the launcher again once it has finished.".to_owned(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: Version = [14, 44, 35211, 0];
    const OLD: Version = [14, 29, 30133, 0];

    fn one(name: &'static str, beside: bool, version: Option<Version>, system: Option<Version>) -> Found {
        let path = (beside || system.is_some()).then(|| PathBuf::from(name));
        Found { name, beside, path, version, system }
    }

    fn all(version: Version) -> Vec<Found> {
        FILES.iter().map(|n| one(n, false, Some(version), Some(version))).collect()
    }

    #[test]
    fn a_new_runtime_says_nothing() {
        assert_eq!(warning(&all(NEW)), None);
        assert_eq!(warning(&all([14, 40, 0, 0])), None);
        assert_eq!(warning(&all([15, 0, 0, 0])), None);
        // A version that cannot be read is no reason to warn.
        assert_eq!(warning(&[one("msvcp140.dll", true, None, None)]), None);
    }

    #[test]
    fn an_old_or_missing_one_names_file_and_version() {
        let w = warning(&all([14, 38, 33135, 0])).unwrap();
        assert_eq!(w.title, "Microsoft Visual C++ runtime is too old");
        assert!(w.detail.starts_with("msvcp140.dll, vcruntime140.dll, vcruntime140_1.dll: 14.38.33135 in System32. Needs 14.40"), "{}", w.detail);
        assert!(w.install);
        let mut files = all(NEW);
        files[2] = one("vcruntime140_1.dll", false, None, None);
        let w = warning(&files).unwrap();
        assert_eq!(w.title, "Microsoft Visual C++ runtime is missing");
        assert!(w.detail.starts_with("vcruntime140_1.dll: missing."), "{}", w.detail);
        assert!(w.install);
    }

    #[test]
    fn a_stale_copy_beside_the_program_is_named() {
        let mut files = all(NEW);
        files[0] = one("msvcp140.dll", true, Some(OLD), Some(NEW));
        let w = warning(&files).unwrap();
        assert!(w.detail.starts_with("msvcp140.dll: 14.29.30133 beside the program. Move"), "{}", w.detail);
        assert!(!w.install, "installing would not help while the copy is there");
        files[0].system = Some(OLD);
        assert!(warning(&files).unwrap().install, "System32 is old too");
        // A new copy beside the program hides an old System32: that is what loads.
        let mut files = all(NEW);
        files[0] = one("msvcp140.dll", true, Some(NEW), Some(OLD));
        assert_eq!(warning(&files), None);
    }

    #[test]
    fn the_programs_folder_comes_before_system32() {
        let root = std::env::temp_dir().join(format!("vig-runtime-{}", std::process::id()));
        let (app, sys) = (root.join("app"), root.join("sys"));
        std::fs::create_dir_all(&app).unwrap();
        std::fs::create_dir_all(&sys).unwrap();
        for f in [app.join("msvcp140.dll"), sys.join("msvcp140.dll"), sys.join("vcruntime140.dll")] {
            std::fs::write(f, b"x").unwrap();
        }
        let found = find(&app, &sys, |p| Some(if p.starts_with(&app) { OLD } else { NEW }));
        assert_eq!((found[0].beside, found[0].version, found[0].system), (true, Some(OLD), Some(NEW)));
        assert_eq!((found[1].beside, found[1].version), (false, Some(NEW)));
        assert!(found[2].missing());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn every_outcome_is_told_as_it_is() {
        let (good, bad) = (all(NEW), all(OLD));
        assert_eq!(result(&Outcome::Ended(0), &good), ("The Visual C++ runtime 14.44.35211 is in place.".to_owned(), true));
        assert!(result(&Outcome::Ended(1638), &good).1);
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
