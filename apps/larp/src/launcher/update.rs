//! Updating the launcher (vigilante.exe) from the project's releases. Asked for with a button, and
//! the download is only made after a yes. Nothing runs by itself.
//!
//! The newest release is read from the Gitea API; its zip is downloaded with `http.rs` (WinHTTP, built in),
//! checked against the signature published beside it (`signature.rs`), and `vigilante.exe` is taken out
//! with `tar.exe`. Without a good signature nothing is unpacked or replaced. The
//! running exe cannot be overwritten but can be renamed: it becomes `<name>.old` (removed at the next start) and the
//! new one takes its place. When it is done the launcher starts the new one with the same arguments
//! and ends ([`relaunch`]).

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// What an install is at, for the update box: the step, and the bytes of the download so far.
#[derive(Default)]
pub struct Progress {
    pub stage: std::sync::atomic::AtomicU8,
    pub done: std::sync::atomic::AtomicU64,
    pub total: std::sync::atomic::AtomicU64,
}

pub const STAGE_DOWNLOAD: u8 = 0;
pub const STAGE_UNPACK: u8 = 1;
pub const STAGE_PLACE: u8 = 2;

const API: &str = "https://git.gtahub.st/api/v1/repos/johnders/VIgilante/releases/latest";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub url: String,
    pub size: u64,
    /// The zip's signature file (`<zip>.sig`), when the release has one.
    pub signature: Option<String>,
}

/// An update refused because it is not signed as it should be: the launcher says so in a box.
#[derive(Debug)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// Where a release can be had by hand, said when an update is refused.
pub const RELEASES_PAGE: &str = "git.gtahub.st/johnders/VIgilante/releases";

fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

/// The AMD test build: it never updates itself and does not fetch the released replacement
/// shaders, both being made for NVIDIA and without what this build tries.
pub const AMD_TEST: bool = true;

/// Is release `tag` newer than `current` (numeric, part by part: 1.0.10 > 1.0.9)?
pub fn newer(current: &str, tag: &str) -> bool {
    // (the test build's version names it: nothing published is "newer" for it)
    if current.contains("-amd") {
        return false;
    }
    let (a, b) = (parts(current), parts(tag));
    !b.is_empty() && b > a
}

/// The text after `"key":` up to the closing quote, first match at or after `from`.
fn string_after(json: &str, key: &str, from: usize) -> Option<(String, usize)> {
    let pat = format!("\"{key}\":\"");
    let at = json[from..].find(&pat)? + from + pat.len();
    let end = json[at..].find('"')? + at;
    Some((json[at..end].replace("\\u0026", "&").replace("\\/", "/"), end))
}

/// The tag and the first zip asset from the API's answer.
pub fn parse_release(json: &str) -> Result<Release> {
    let (tag, _) = string_after(json, "tag_name", 0).context("no release found")?;
    let assets = json.find("\"assets\"").context("the release has no files")?;
    let mut from = assets;
    while let Some((url, end)) = string_after(json, "browser_download_url", from) {
        if url.to_ascii_lowercase().ends_with(".zip") {
            // `size` comes before the url in each asset.
            let size = json[assets..end].rfind("\"size\":").and_then(|i| json[assets + i + 7..].split([',', '}']).next()?.trim().parse().ok()).unwrap_or(0);
            let wanted = format!("{url}.sig");
            let mut at = assets;
            let mut signature = None;
            while let Some((other, next)) = string_after(json, "browser_download_url", at) {
                if other == wanted {
                    signature = Some(other);
                    break;
                }
                at = next;
            }
            return Ok(Release { tag, url, size, signature });
        }
        from = end;
    }
    bail!("the release {tag} has no zip")
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The newest release.
pub fn latest() -> Result<Release> {
    let body = super::http::get(API, 30).context("could not reach the releases")?;
    parse_release(&String::from_utf8_lossy(&body))
}

/// Downloads the release and puts its `vigilante.exe` in place of `exe`, keeping the old one beside it
/// as `<exe>.old`.
pub fn install(r: &Release, exe: &Path, progress: &Progress) -> Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    let fetch = |url: &str, to: &Path| super::http::download(url, to, 60, &mut |n| progress.done.store(n, Relaxed));
    install_with(r, exe, progress, &fetch, super::signature::PUBLIC_KEYS)
}

fn install_with(r: &Release, exe: &Path, progress: &Progress, fetch: &dyn Fn(&str, &Path) -> Result<()>, keys: &[&str]) -> Result<()> {
    // (the tests of the updater itself run on)
    if AMD_TEST && !cfg!(test) {
        return Err(Refused("This is the AMD test build: it does not update itself.".to_owned()).into());
    }
    use std::sync::atomic::Ordering::Relaxed;
    let Some(signature_url) = &r.signature else {
        return Err(Refused(format!("{} has no signature, so it was not installed.", r.tag)).into());
    };
    progress.total.store(r.size, Relaxed);
    progress.stage.store(STAGE_DOWNLOAD, Relaxed);
    let work = std::env::temp_dir().join(format!("vigilante-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let result = (|| {
        let signature = work.join("release.sig");
        fetch(signature_url, &signature).context("the signature could not be downloaded")?;
        let signature = std::fs::read_to_string(&signature).unwrap_or_default();
        let zip = work.join("release.zip");
        fetch(&r.url, &zip).context("download failed")?;
        progress.stage.store(STAGE_UNPACK, Relaxed);
        if r.size > 0 && std::fs::metadata(&zip).map_or(0, |m| m.len()) != r.size {
            bail!("the download is not the size the release says ({} bytes)", r.size);
        }
        // Before anything reads what is in it.
        if let Err(e) = super::signature::verify(&zip, &r.tag, &signature, keys) {
            return Err(Refused(format!("{} was not installed: {e:#}.", r.tag)).into());
        }
        // The program in a release is vigilante.exe.
        let out = quiet(Command::new("tar").arg("-xf").arg(&zip).arg("-C").arg(&work).arg(NEW_EXE)).output().context("tar.exe is not available (Windows 10 and later ship it)")?;
        let fresh = work.join(NEW_EXE);
        if !out.status.success() || !fresh.is_file() {
            bail!("{NEW_EXE} is not in the download {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        if std::fs::metadata(&fresh)?.len() < 1_000_000 {
            bail!("the program in the download is too small to be right");
        }
        // It takes the place of the running exe, whatever that is called, and of nothing else: no second
        // copy under another name is made or kept up to date.
        progress.stage.store(STAGE_PLACE, Relaxed);
        swap(&fresh, exe)?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// `fresh` takes the place of `exe`; the one that was there stays as `exe.old`. Put back if the
/// new one cannot be moved in.
fn swap(fresh: &Path, exe: &Path) -> Result<()> {
    let old = old_path(exe);
    // A rename does not work across drives: the new one is copied beside first, while the old one is
    // still in its place, so that only two renames are left to do.
    let beside = exe.with_extension("exe.new");
    if let Err(e) = std::fs::copy(fresh, &beside) {
        let _ = std::fs::remove_file(&beside);
        bail!("the new file could not be written: {e}");
    }
    let _ = std::fs::remove_file(&old);
    if exe.exists()
        && let Err(e) = std::fs::rename(exe, &old)
    {
        let _ = std::fs::remove_file(&beside);
        bail!("{} could not be set aside (is another copy running?): {e}", exe.display());
    }
    if let Err(e) = std::fs::rename(&beside, exe) {
        let _ = std::fs::remove_file(&beside);
        let _ = std::fs::rename(&old, exe);
        bail!("the new file could not be put in place: {e}");
    }
    Ok(())
}

/// Starts the exe on disk (the new one, after [`install`]) with the arguments this launcher was
/// started with. The caller ends this process once it returns `Ok`.
pub fn relaunch() -> Result<()> {
    let exe = std::env::current_exe().context("own path")?;
    // The launcher has no console, so its own standard handles are invalid: a child that inherits them
    // fails with "The handle is invalid" (os error 6). Give it null handles instead.
    Command::new(&exe)
        .args(std::env::args_os().skip(1))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .with_context(|| format!("{} could not be started", exe.display()))?;
    Ok(())
}

/// The program's name in a release.
const NEW_EXE: &str = "vigilante.exe";

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

/// Removes the copy a past update set aside, if nothing holds it.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        if let Some(dir) = exe.parent() {
            let _ = std::fs::remove_file(dir.join(NEW_EXE).with_extension("exe.old"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_not_text() {
        assert!(newer("1.0.9", "v1.0.10"));
        assert!(newer("1.0.10", "v1.1.0"));
        assert!(!newer("1.0.10", "v1.0.10"));
        assert!(!newer("1.0.10", "v1.0.9"));
        assert!(!newer("1.0.10", "nightly"));
    }

    #[test]
    fn the_release_text_gives_tag_zip_and_size() {
        let j = r#"{"id":1,"tag_name":"v1.0.11","assets":[{"id":5,"name":"notes.txt","size":10,"browser_download_url":"https://h/x/notes.txt"},{"id":6,"name":"V.zip","size":6473456,"browser_download_url":"https://h/x/a&b/V.zip"}]}"#;
        let r = parse_release(j).unwrap();
        assert_eq!(r, Release { tag: "v1.0.11".into(), url: "https://h/x/a&b/V.zip".to_owned(), size: 6473456, signature: None });
        assert!(parse_release(r#"{"tag_name":"v1","assets":[]}"#).is_err());
        assert!(parse_release("{}").is_err());
    }

    /// Asks the real releases (network): `cargo test -p larp --bin larp live_latest -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn live_latest() {
        let r = latest().unwrap();
        println!("{r:?}");
    }

    /// `parse_release` as 2.0.0 to 2.1.0 have it (the same text in each), to show what they make of a
    /// release that has a signature file: tag, the zip and its size.
    fn parse_release_2_1_0(json: &str) -> (String, String, u64) {
        let (tag, _) = string_after(json, "tag_name", 0).unwrap();
        let assets = json.find("\"assets\"").unwrap();
        let mut from = assets;
        while let Some((url, end)) = string_after(json, "browser_download_url", from) {
            if url.to_ascii_lowercase().ends_with(".zip") {
                let size = json[assets..end].rfind("\"size\":").and_then(|i| json[assets + i + 7..].split([',', '}']).next()?.trim().parse().ok()).unwrap_or(0);
                return (tag, url, size);
            }
            from = end;
        }
        panic!("no zip");
    }

    #[test]
    fn a_signature_file_in_the_release_changes_nothing_for_older_launchers() {
        let zip = r#"{"id":6,"name":"V-2.1.1.zip","size":8346471,"download_count":0,"browser_download_url":"https://h/d/V-2.1.1.zip"}"#;
        let sig = r#"{"id":7,"name":"V-2.1.1.zip.sig","size":129,"download_count":0,"browser_download_url":"https://h/d/V-2.1.1.zip.sig"}"#;
        for assets in [format!("{zip},{sig}"), format!("{sig},{zip}")] {
            let json = format!(r#"{{"id":1,"tag_name":"v2.1.1","assets":[{assets}]}}"#);
            assert_eq!(parse_release_2_1_0(&json), ("v2.1.1".into(), "https://h/d/V-2.1.1.zip".into(), 8346471));
            let r = parse_release(&json).unwrap();
            assert_eq!((r.size, r.signature.as_deref()), (8346471, Some("https://h/d/V-2.1.1.zip.sig")));
        }
    }

    /// The whole of an update, with the downloads served from memory. Returns what is at the program's
    /// path afterwards, the error, and how many downloads were made.
    fn update_with(case: &str, release_zip: &[u8], served_zip: &[u8], signature: Option<String>, keys: &[&str]) -> (Vec<u8>, Option<anyhow::Error>, usize) {
        let d = std::env::temp_dir().join(format!("vig-update-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("vigilante.exe");
        std::fs::write(&exe, "the installed program").unwrap();
        let r = Release {
            tag: "v9.0.0".into(),
            url: "zip".into(),
            size: release_zip.len() as u64,
            signature: signature.as_ref().map(|_| "sig".to_owned()),
        };
        let asked = std::cell::Cell::new(0);
        let fetch = |url: &str, to: &Path| {
            asked.set(asked.get() + 1);
            let bytes = if url == "sig" { signature.as_deref().unwrap_or("").as_bytes() } else { served_zip };
            Ok(std::fs::write(to, bytes)?)
        };
        let result = install_with(&r, &exe, &Progress::default(), &fetch, keys);
        let now = std::fs::read(&exe).unwrap();
        assert!(!exe.with_extension("exe.new").exists());
        let _ = std::fs::remove_dir_all(&d);
        (now, result.err(), asked.get())
    }

    /// One test for the cases: they share the update's work folder.
    #[test]
    fn only_a_signed_release_replaces_the_program() {
        let program = vec![7u8; 1_100_000];
        let zip_path = std::env::temp_dir().join(format!("vig-update-fixture-{}.zip", std::process::id()));
        crate::ziplogs::write_zip(&zip_path, &[("vigilante.exe".to_owned(), program.clone())]).unwrap();
        let zip = std::fs::read(&zip_path).unwrap();
        let _ = std::fs::remove_file(&zip_path);
        let key = super::super::signature::test_key::Pair::new();
        let other = super::super::signature::test_key::Pair::new();
        let keys = [key.public.as_str()];
        let good = key.sign("v9.0.0", &zip);

        let (now, error, _) = update_with("good", &zip, &zip, Some(good.clone()), &keys);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(now, program);

        let mut changed = zip.clone();
        changed[100] ^= 1;
        let refused = [
            ("none", &zip, None),
            ("changed-file", &changed, Some(good.clone())),
            ("older-version", &zip, Some(key.sign("v8.0.0", &zip))),
            ("another-key", &zip, Some(other.sign("v9.0.0", &zip))),
            ("garbage", &zip, Some("not a signature".to_owned())),
        ];
        for (case, served, signature) in refused {
            let unsigned = signature.is_none();
            let (now, error, asked) = update_with(case, &zip, served, signature, &keys);
            assert_eq!(now, b"the installed program", "{case}");
            assert!(error.expect(case).downcast_ref::<Refused>().is_some(), "{case}");
            assert_eq!(asked, if unsigned { 0 } else { 2 }, "{case}");
        }
    }

    #[test]
    fn a_new_file_that_cannot_be_read_leaves_the_program_alone() {
        let d = std::env::temp_dir().join(format!("larp-swap-fail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let exe = d.join("vigilante.exe");
        std::fs::write(&exe, "old").unwrap();
        assert!(swap(&d.join("not-there"), &exe).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "old");
        assert!(!exe.with_extension("exe.new").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_swap_makes_a_file_that_is_not_there_yet() {
        let d = std::env::temp_dir().join(format!("larp-swap-new-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (exe, fresh) = (d.join("vigilante.exe"), d.join("new.bin"));
        std::fs::write(&fresh, "new").unwrap();
        swap(&fresh, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert!(!old_path(&exe).exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_swap_keeps_the_old_file_and_puts_the_new_one_in_place() {
        let d = std::env::temp_dir().join(format!("larp-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        // The running exe is replaced whatever it is called (an old shortcut may still start it as larp.exe)
        // and nothing else is created beside it.
        let (exe, fresh) = (d.join("larp.exe"), d.join("new.bin"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&fresh, "new").unwrap();
        swap(&fresh, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old_path(&exe)).unwrap(), "old");
        let mut names: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names, ["larp.exe", "larp.exe.old", "new.bin"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
