//! MFG Unlocker, the third-party DLL behind the profile option `mfg_unlocker`
//! (`VIGILANTE_MFG_UNLOCKER=1`): where it is, whether it is the release this launcher knows, and the
//! download that puts it in place. No window code, so it is tested.
//!
//! The release is pinned: one exact asset address and the SHA-256 of the zip and of the DLL in it.
//! Nothing is put in place that does not match both, a file the person already has is never
//! overwritten without being asked, and nothing is downloaded until the Setup page's button is pressed.
//! The DLL is never run here; the game's loader (`mods.rs`) loads it, and only when the option is on.
//!
//! Upstream: <https://github.com/dashdogy/MFG-Unlocker>, release v1.7.3. Project code under the MIT
//! licence (Copyright (c) 2026 Michael Robles); the DLL also embeds XeSS frame generation program data
//! derived from Intel's XeSS SDK, which is Intel's work under Intel's licence terms, not MIT.
//! Nothing of it is shipped with VIgilante: the person fetches it from its own release page.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};

pub const NAME: &str = "MFG Unlocker";
pub const VERSION: &str = "1.7.3";
pub const PAGE: &str = "https://github.com/dashdogy/MFG-Unlocker";

/// What is known of the release asset, from the file downloaded once into an empty folder and never run.
pub struct Pin {
    pub url: &'static str,
    pub zip_size: u64,
    pub zip_sha256: &'static str,
    /// The one file in the zip.
    pub member: &'static str,
    pub dll_size: u64,
    pub dll_sha256: &'static str,
}

pub const PIN: Pin = Pin {
    url: "https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip",
    zip_size: 5_365_303,
    zip_sha256: "004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222",
    member: "MFGUnlocker.dll",
    dll_size: 15_880_704,
    dll_sha256: "ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c",
};

/// About the download, for the question.
pub const MB: u32 = 6;

/// The file name the game's loader looks for (the release names it `MFGUnlocker.dll`; upstream says to
/// rename it to a name the host loads early, `winmm.dll` being one).
pub const INSTALLED_AS: &str = "winmm.dll";

/// Why a file was refused. Nothing was put in place.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The size is not the release's: cut short, or another file.
    Size { what: &'static str, got: u64, expected: u64 },
    /// The SHA-256 is not the release's.
    Hash { what: &'static str, got: String, expected: String },
    /// A different file is in place and was not to be replaced.
    Exists(PathBuf),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // These sentences are in the language tables whole (the launcher shows them through `tr`): keep both in step.
            Refused::Size { got, expected, .. } => write!(f, "The downloaded file is {got} bytes, not the {expected} of the v{VERSION} release (cut short, or another file). It was refused; nothing was installed."),
            Refused::Hash { got, expected, .. } => write!(f, "The downloaded file does not match the pinned SHA-256 (got {}, expected {}). It was refused; nothing was installed.", &got[..got.len().min(16)], &expected[..expected.len().min(16)]),
            Refused::Exists(p) => write!(f, "A different {INSTALLED_AS} is already in {}; it was not replaced.", p.display()),
        }
    }
}

impl std::error::Error for Refused {}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The SHA-256 of a file, in lower case hex.
pub fn hash_file(path: &Path) -> Result<String> {
    let file = std::fs::File::open(path).with_context(|| format!("{} not opened", path.display()))?;
    Ok(hex(&super::signature::sha256(file)?))
}

/// The file at `path` is the one pinned: its length first (a cut-short download is named as that), then its SHA-256.
pub fn check_file(path: &Path, what: &'static str, size: u64, sha256: &str) -> Result<()> {
    let got = std::fs::metadata(path).with_context(|| format!("{} not read", path.display()))?.len();
    if got != size {
        return Err(Refused::Size { what, got, expected: size }.into());
    }
    let actual = hash_file(path)?;
    if !actual.eq_ignore_ascii_case(sha256) {
        return Err(Refused::Hash { what, got: actual, expected: sha256.to_owned() }.into());
    }
    Ok(())
}

/// Where the download goes: `%LOCALAPPDATA%\VIgilante\mfg\winmm.dll`, a folder that needs no administrator rights.
pub fn target(local: &Path) -> PathBuf {
    local.join("VIgilante").join("mfg").join(INSTALLED_AS)
}

/// What is in place, as the game's loader would find it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    /// The pinned release, here.
    Pinned(PathBuf),
    /// Some other file of that name (another version, or the person's own), here.
    Other(PathBuf),
}

/// The first file the loader would take, and whether it is the pinned one.
pub fn status(exe_dir: Option<&Path>, local: Option<&Path>) -> Status {
    match crate::mods::mfg_found_in(exe_dir, local) {
        None => Status::NotInstalled,
        Some(p) => match check_file(&p, "The file", PIN.dll_size, PIN.dll_sha256) {
            Ok(()) => Status::Pinned(p),
            Err(_) => Status::Other(p),
        },
    }
}

/// [`status`] for this program and this person.
pub fn status_now(exe_dir: &Path) -> Status {
    status(Some(exe_dir), local_dir().as_deref())
}

pub fn local_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// What pressing Download would do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// Nothing is there: download and put it in the target.
    Fresh,
    /// The pinned release is there already (here).
    AlreadyThere(PathBuf),
    /// A different file is in the target: ask before it is replaced (it is kept, renamed).
    AskReplace(PathBuf),
    /// A different file earlier in the loader's search would be loaded instead of ours: nothing is done.
    Blocked(PathBuf),
}

pub fn plan(exe_dir: Option<&Path>, local: Option<&Path>) -> Plan {
    match status(exe_dir, local) {
        Status::NotInstalled => Plan::Fresh,
        Status::Pinned(p) => Plan::AlreadyThere(p),
        Status::Other(p) => {
            let ours = local.map(target);
            if ours.as_deref() == Some(p.as_path()) {
                Plan::AskReplace(p)
            } else {
                let order = crate::mods::mfg_candidates(exe_dir, local);
                let at = |q: &Path| order.iter().position(|c| c == q);
                // A file found later than the target does not get in its way: the target comes first.
                match (at(&p), ours.as_deref().and_then(at)) {
                    (Some(found), Some(mine)) if found > mine => Plan::Fresh,
                    _ => Plan::Blocked(p),
                }
            }
        }
    }
}

/// What the install did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    Fresh,
    AlreadyThere,
    /// A different file was there; it was kept under this name.
    Replaced(PathBuf),
}

/// Whether the person said to replace a different file in the target (set by the question, read by the install).
static REPLACE: AtomicBool = AtomicBool::new(false);

pub fn allow_replace(yes: bool) {
    REPLACE.store(yes, Ordering::SeqCst);
}

/// A name for the file that was there, one that is not taken.
fn kept_name(target: &Path, stamp: u64) -> PathBuf {
    let mut n = 0;
    loop {
        let name = format!("{INSTALLED_AS}.old-{stamp}{}", if n == 0 { String::new() } else { format!("-{n}") });
        let p = target.with_file_name(name);
        if !p.exists() {
            return p;
        }
        n += 1;
    }
}

/// Puts the checked `part` in `target`. A different file already there is kept (renamed) when `replace`,
/// else it stays and this is refused. Copied beside the target first, so a full or slow disk leaves what was there.
pub fn place(part: &Path, target: &Path, replace: bool, dll_sha256: &str, stamp: u64) -> Result<Placed> {
    let dir = target.parent().context("no folder for the file")?;
    std::fs::create_dir_all(dir).with_context(|| format!("{} not made", dir.display()))?;
    let mut kept = None;
    if target.exists() {
        if hash_file(target).is_ok_and(|h| h.eq_ignore_ascii_case(dll_sha256)) {
            return Ok(Placed::AlreadyThere);
        }
        if !replace {
            return Err(Refused::Exists(target.to_path_buf()).into());
        }
        kept = Some(kept_name(target, stamp));
    }
    let staged = target.with_file_name(format!("{INSTALLED_AS}.part"));
    std::fs::copy(part, &staged).with_context(|| format!("{} not written", staged.display()))?;
    let back_out = |e: anyhow::Error| {
        let _ = std::fs::remove_file(&staged);
        e
    };
    if !hash_file(&staged).is_ok_and(|h| h.eq_ignore_ascii_case(dll_sha256)) {
        return Err(back_out(anyhow::anyhow!("the copy in {} did not come out whole; nothing was changed", dir.display())));
    }
    if let Some(old) = &kept {
        std::fs::rename(target, old).map_err(|e| back_out(anyhow::Error::from(e).context(format!("{} is in use and was not replaced", target.display()))))?;
    }
    if let Err(e) = std::fs::rename(&staged, target) {
        if let Some(old) = &kept {
            let _ = std::fs::rename(old, target);
        }
        return Err(back_out(anyhow::Error::from(e).context(format!("{} not put in place", target.display()))));
    }
    Ok(kept.map_or(Placed::Fresh, Placed::Replaced))
}

/// The downloaded zip to the file in `target`: size and SHA-256 of the zip, the DLL taken out of it, its size and
/// SHA-256, then [`place`]. `scratch` is a folder of ours, empty, for the unpacked file.
pub fn install_zip(zip: &Path, scratch: &Path, target: &Path, replace: bool, pin: &Pin, stamp: u64) -> Result<Placed> {
    check_file(zip, "The download", pin.zip_size, pin.zip_sha256)?;
    super::unzip::extract(zip, scratch, "", &[], &[pin.member]).map_err(|e| anyhow::anyhow!("unpacking failed: {e:#}"))?;
    let part = scratch.join(format!("{}.part", pin.member));
    check_file(&part, "The file in the download", pin.dll_size, pin.dll_sha256)?;
    place(&part, target, replace, pin.dll_sha256, stamp)
}

/// The whole job: download the pinned release into a new empty folder, check it, put it in place, clean up.
/// `say` is told what is happening. Nothing is run.
pub fn install(say: &dyn Fn(&str), exe_dir: &Path) -> Result<Placed> {
    let local = local_dir().context("%LOCALAPPDATA% is not set")?;
    let replace = REPLACE.swap(false, Ordering::SeqCst);
    match plan(Some(exe_dir), Some(&local)) {
        Plan::Blocked(p) => bail!("A different {INSTALLED_AS} in {} is loaded before the downloaded one would be. Nothing was changed; move that file away first.", p.display()),
        Plan::AskReplace(p) if !replace => return Err(Refused::Exists(p).into()),
        Plan::AlreadyThere(_) => return Ok(Placed::AlreadyThere),
        _ => {}
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let work = std::env::temp_dir().join(format!("vigilante-mfg-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos())));
    std::fs::create_dir_all(&work).with_context(|| format!("{} not made", work.display()))?;
    let zip = work.join("MFGUnlocker.zip");
    let result = (|| {
        say(&format!("{NAME}: downloading v{VERSION}"));
        super::http::download(PIN.url, &zip, 60, &mut |bytes| say(&format!("{NAME}: downloading v{VERSION}   {:.1} MB", bytes as f64 / f64::from(1 << 20)))).context("download failed")?;
        say(&format!("{NAME}: checking the SHA-256"));
        install_zip(&zip, &work, &target(&local), replace, &PIN, stamp)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vig-mfg-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&super::super::signature::sha256(bytes).unwrap())
    }

    const DLL: &[u8] = b"pretend this is the unlocker, never run";

    /// A pin for a small stand-in zip holding `DLL`.
    fn small(d: &Path) -> (PathBuf, Pin) {
        let zip = d.join("r.zip");
        crate::ziplogs::write_zip(&zip, &[("MFGUnlocker.dll".to_owned(), DLL.to_vec())]).unwrap();
        let bytes = std::fs::read(&zip).unwrap();
        let pin = Pin {
            url: "unused",
            zip_size: bytes.len() as u64,
            zip_sha256: Box::leak(sha(&bytes).into_boxed_str()),
            member: "MFGUnlocker.dll",
            dll_size: DLL.len() as u64,
            dll_sha256: Box::leak(sha(DLL).into_boxed_str()),
        };
        (zip, pin)
    }

    #[test]
    fn the_pin_is_the_release_that_was_downloaded_and_hashed() {
        assert_eq!(PIN.zip_sha256.len(), 64);
        assert_eq!(PIN.dll_sha256.len(), 64);
        assert!(PIN.zip_sha256.bytes().chain(PIN.dll_sha256.bytes()).all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert!(PIN.url.starts_with("https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/"));
        assert!(PIN.url.contains(VERSION));
    }

    #[test]
    fn a_good_download_is_put_in_place() {
        let d = folder("good");
        let (zip, pin) = small(&d);
        let (scratch, target) = (d.join("scratch"), d.join("local").join("VIgilante").join("mfg").join("winmm.dll"));
        std::fs::create_dir_all(&scratch).unwrap();
        assert_eq!(install_zip(&zip, &scratch, &target, false, &pin, 1).unwrap(), Placed::Fresh);
        assert_eq!(std::fs::read(&target).unwrap(), DLL);
        assert!(!target.with_file_name("winmm.dll.part").exists(), "no half file left");
        // The same again changes nothing.
        assert_eq!(install_zip(&zip, &scratch, &target, false, &pin, 2).unwrap(), Placed::AlreadyThere);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_wrong_hash_is_refused_and_nothing_is_written() {
        let d = folder("bad");
        let (zip, pin) = small(&d);
        let target = d.join("t").join("winmm.dll");
        // The right size, one byte changed: the hash catches it.
        let mut bytes = std::fs::read(&zip).unwrap();
        let at = bytes.windows(6).position(|w| w == b"unlock").unwrap();
        bytes[at] ^= 1;
        std::fs::write(&zip, &bytes).unwrap();
        let e = install_zip(&zip, &d, &target, false, &pin, 1).unwrap_err();
        assert!(matches!(e.downcast_ref::<Refused>(), Some(Refused::Hash { what: "The download", .. })), "{e:#}");
        assert!(e.to_string().contains("pinned SHA-256") && e.to_string().contains("nothing was installed"), "{e:#}");
        assert!(!target.exists() && !target.parent().unwrap().exists(), "no folder, no file");
        // The pin of the zip holds, but the file in it is not the pinned one.
        let (zip, mut pin) = small(&d);
        pin.dll_sha256 = Box::leak("0".repeat(64).into_boxed_str());
        let e = install_zip(&zip, &d, &target, false, &pin, 1).unwrap_err();
        assert!(matches!(e.downcast_ref::<Refused>(), Some(Refused::Hash { what: "The file in the download", .. })), "{e:#}");
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_truncated_download_is_named_as_that() {
        let d = folder("cut");
        let (zip, pin) = small(&d);
        let bytes = std::fs::read(&zip).unwrap();
        std::fs::write(&zip, &bytes[..bytes.len() / 2]).unwrap();
        let target = d.join("t").join("winmm.dll");
        let e = install_zip(&zip, &d, &target, false, &pin, 1).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Size { what: "The download", got: bytes.len() as u64 / 2, expected: bytes.len() as u64 }), "{e:#}");
        assert!(e.to_string().contains("cut short"));
        std::fs::write(&zip, b"").unwrap();
        assert!(matches!(install_zip(&zip, &d, &target, false, &pin, 1).unwrap_err().downcast_ref::<Refused>(), Some(Refused::Size { got: 0, .. })));
        assert!(!target.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_different_file_already_there_is_kept_unless_the_person_agrees() {
        let d = folder("exists");
        let (zip, pin) = small(&d);
        let (scratch, target) = (d.join("scratch"), d.join("mfg").join("winmm.dll"));
        std::fs::create_dir_all(&scratch).unwrap();
        std::fs::create_dir_all(target.parent().unwrap()).unwrap();
        std::fs::write(&target, b"the person's own file").unwrap();
        let e = install_zip(&zip, &scratch, &target, false, &pin, 7).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Exists(target.clone())));
        assert_eq!(std::fs::read(&target).unwrap(), b"the person's own file", "untouched");
        // Agreed: replaced, and the old file is kept beside it under a name that is not taken.
        let old = target.with_file_name("winmm.dll.old-7");
        assert_eq!(install_zip(&zip, &scratch, &target, true, &pin, 7).unwrap(), Placed::Replaced(old.clone()));
        assert_eq!(std::fs::read(&target).unwrap(), DLL);
        assert_eq!(std::fs::read(&old).unwrap(), b"the person's own file");
        std::fs::write(&target, b"another").unwrap();
        let again = target.with_file_name("winmm.dll.old-7-1");
        assert_eq!(install_zip(&zip, &scratch, &target, true, &pin, 7).unwrap(), Placed::Replaced(again.clone()));
        assert_eq!(std::fs::read(&old).unwrap(), b"the person's own file", "the first kept file is not overwritten");
        assert_eq!(std::fs::read(&again).unwrap(), b"another");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_file_goes_where_needs_no_admin_rights_and_the_loader_looks() {
        let local = Path::new("C:/Users/x/AppData/Local");
        let t = target(local);
        assert_eq!(t, local.join("VIgilante").join("mfg").join("winmm.dll"));
        let exe = Path::new("C:/Games/VIgilante/bin");
        let order = crate::mods::mfg_candidates(Some(exe), Some(local));
        // Beside vigilante.exe, one folder up (the package root), then the per-user folder.
        assert_eq!(order[0], exe.join("mfg").join("winmm.dll"));
        assert_eq!(order[1], Path::new("C:/Games/VIgilante").join("mfg").join("winmm.dll"));
        assert!(order.contains(&t));
        assert!(order.iter().position(|p| *p == t).unwrap() > 1, "the files beside the program win");
    }

    #[test]
    fn the_plan_follows_what_the_loader_would_take() {
        let d = folder("plan");
        let (exe, local) = (d.join("root").join("bin"), d.join("local"));
        std::fs::create_dir_all(&exe).unwrap();
        let (portable, mine) = (exe.join("mfg").join("winmm.dll"), target(&local));
        let (up, later) = (exe.parent().unwrap().join("mfg").join("winmm.dll"), local.join("darner").join("mfg").join("winmm.dll"));
        let put = |p: &Path, bytes: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, bytes).unwrap();
        };
        let plan = || super::plan(Some(&exe), Some(&local));
        assert_eq!(plan(), Plan::Fresh);
        // A different file in our own place: asked about. One earlier in the search: blocked, said so.
        put(&mine, b"someone's");
        assert_eq!(plan(), Plan::AskReplace(mine.clone()));
        put(&up, b"mine in the package root");
        assert_eq!(plan(), Plan::Blocked(up.clone()));
        put(&portable, b"beside the exe");
        assert_eq!(plan(), Plan::Blocked(portable.clone()));
        std::fs::remove_file(&portable).unwrap();
        std::fs::remove_file(&up).unwrap();
        std::fs::remove_file(&mine).unwrap();
        // An older folder's file is behind ours: ours may go in.
        put(&later, b"darner's");
        assert_eq!(plan(), Plan::Fresh);
        assert!(matches!(status(Some(&exe), Some(&local)), Status::Other(p) if p == later));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn status_knows_the_pinned_file_from_another() {
        let d = folder("status");
        let local = d.join("local");
        assert_eq!(status(None, Some(&local)), Status::NotInstalled);
        let t = target(&local);
        std::fs::create_dir_all(t.parent().unwrap()).unwrap();
        std::fs::write(&t, DLL).unwrap();
        // The stand-in is not the real pin.
        assert_eq!(status(None, Some(&local)), Status::Other(t.clone()));
        assert!(check_file(&t, "x", DLL.len() as u64, &sha(DLL)).is_ok());
        assert!(check_file(&t, "x", DLL.len() as u64, &sha(b"other")).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Needs the network: `cargo test -p vigilante --bin vigilante live_mfg_download -- --ignored`. Fetches the real
    /// release into a scratch folder and checks it against the pin; the DLL is never loaded.
    #[test]
    #[ignore]
    fn live_mfg_download() {
        let d = folder("live");
        let zip = d.join("r.zip");
        super::super::http::download(PIN.url, &zip, 60, &mut |_| {}).unwrap();
        check_file(&zip, "The download", PIN.zip_size, PIN.zip_sha256).unwrap();
        let target = d.join("out").join("winmm.dll");
        assert_eq!(install_zip(&zip, &d, &target, false, &PIN, 1).unwrap(), Placed::Fresh);
        assert_eq!(hash_file(&target).unwrap(), PIN.dll_sha256);
        let _ = std::fs::remove_dir_all(&d);
    }
}
