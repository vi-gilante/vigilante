//! Updating the launcher (vigilante.exe) from the project's releases. Asked for with a button, and
//! the download is only made after a yes. Nothing runs by itself.
//!
//! The newest release is read from the Gitea API; its zip is downloaded with the `curl.exe`
//! Windows ships and `vigilante.exe` is taken out with `tar.exe` (a release before 2.0.0 has `larp.exe`). The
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
}

fn parts(v: &str) -> Vec<u64> {
    v.trim().trim_start_matches(['v', 'V']).split(['.', '-']).map_while(|p| p.parse().ok()).collect()
}

/// Is release `tag` newer than `current` (numeric, part by part: 1.0.10 > 1.0.9)?
pub fn newer(current: &str, tag: &str) -> bool {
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
            return Ok(Release { tag, url, size });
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

/// The curl to run: on Windows the one in System32 by its full path, so the search of PATH (where a
/// mapped or offline entry can fail the spawn with "The request is not supported") is not needed.
pub(crate) fn curl() -> std::path::PathBuf {
    if cfg!(windows) {
        if let Some(root) = std::env::var_os("SystemRoot") {
            let p = std::path::Path::new(&root).join("System32").join("curl.exe");
            if p.is_file() {
                return p;
            }
        }
        "curl.exe".into()
    } else {
        "curl".into()
    }
}

/// The newest release.
pub fn latest() -> Result<Release> {
    let out = quiet(Command::new(curl()).args(["--silent", "--show-error", "--fail", "--location", "--connect-timeout", "15", "--max-time", "30", "--retry", "2", "--retry-delay", "2", "--retry-all-errors", API])).output().context("curl.exe is not available")?;
    if !out.status.success() {
        bail!("could not reach the releases: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    parse_release(&String::from_utf8_lossy(&out.stdout))
}

/// Downloads the release and puts its `larp.exe` in place of `exe`, keeping the old one beside it
/// as `<exe>.old`.
pub fn install(r: &Release, exe: &Path, progress: &Progress) -> Result<()> {
    use std::sync::atomic::Ordering::Relaxed;
    progress.total.store(r.size, Relaxed);
    progress.stage.store(STAGE_DOWNLOAD, Relaxed);
    let work = std::env::temp_dir().join(format!("vigilante-update-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let result = (|| {
        let zip = work.join("release.zip");
        // curl runs on its own while the size of the file it writes is watched: the update box shows it.
        let mut child = quiet(Command::new(curl()).args(["--silent", "--show-error", "--fail", "--location", "--retry", "2", "--connect-timeout", "20", "--output"]).arg(&zip).arg(&r.url))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .context("curl.exe is not available")?;
        let status = loop {
            progress.done.store(std::fs::metadata(&zip).map_or(0, |m| m.len()), Relaxed);
            if let Some(s) = child.try_wait()? {
                break s;
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        };
        if !status.success() {
            let mut why = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = std::io::Read::read_to_string(&mut e, &mut why);
            }
            bail!("download failed: {}", why.trim());
        }
        progress.done.store(std::fs::metadata(&zip).map_or(0, |m| m.len()), Relaxed);
        progress.stage.store(STAGE_UNPACK, Relaxed);
        if r.size > 0 && std::fs::metadata(&zip).map_or(0, |m| m.len()) != r.size {
            bail!("the download is not the size the release says ({} bytes)", r.size);
        }
        // The program of 2.0.0 and later is vigilante.exe; an older release has larp.exe: whichever is there.
        let mut last = String::new();
        let mut found = None;
        for name in [NEW_EXE, OLD_EXE] {
            let out = quiet(Command::new("tar").arg("-xf").arg(&zip).arg("-C").arg(&work).arg(name)).output().context("tar.exe is not available (Windows 10 and later ship it)")?;
            if out.status.success() && work.join(name).is_file() {
                found = Some(work.join(name));
                break;
            }
            last = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        }
        let Some(fresh) = found else { bail!("{NEW_EXE} is not in the download {last}") };
        if std::fs::metadata(&fresh)?.len() < 1_000_000 {
            bail!("the program in the download is too small to be right");
        }
        // It takes the place of the running exe, and of the other name when that is there (or this one is
        // the old name): vigilante.exe and larp.exe stay the same program, so a script or a shortcut that
        // still says larp.exe goes on working.
        progress.stage.store(STAGE_PLACE, Relaxed);
        swap(&fresh, exe)?;
        if let Some(dir) = exe.parent() {
            for name in [NEW_EXE, OLD_EXE] {
                let other = dir.join(name);
                let is_self = other.file_name() == exe.file_name();
                if !is_self && (other.is_file() || name == NEW_EXE) {
                    let _ = swap(&fresh, &other);
                }
            }
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// `fresh` takes the place of `exe`; the one that was there stays as `exe.old`. Put back if the
/// new one cannot be moved in.
fn swap(fresh: &Path, exe: &Path) -> Result<()> {
    let old = old_path(exe);
    let _ = std::fs::remove_file(&old);
    if exe.exists() {
        std::fs::rename(exe, &old).with_context(|| format!("{} could not be set aside (is another copy running?)", exe.display()))?;
    }
    // A rename does not work across drives: copy beside, then rename.
    let beside = exe.with_extension("exe.new");
    let put = std::fs::copy(fresh, &beside).and_then(|_| std::fs::rename(&beside, exe));
    if let Err(e) = put {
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

/// The program's name from 2.0.0, and the one before it (kept beside it as a copy).
const NEW_EXE: &str = "vigilante.exe";
const OLD_EXE: &str = "larp.exe";

/// Keeps the two names the same program: whichever this is running as, the other one beside it
/// (`larp.exe` from before 2.0.0, `vigilante.exe` from it) is made a copy of it when it differs or is not
/// there (only for `larp.exe`: a `vigilante.exe` is made when the old name is what runs). Quiet: a copy
/// that cannot be written (in use) is tried again at the next start.
pub fn keep_names_together() {
    let Ok(me) = std::env::current_exe() else { return };
    let (Some(dir), Some(name)) = (me.parent(), me.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())) else { return };
    let other = match name.as_str() {
        OLD_EXE => dir.join(NEW_EXE),
        NEW_EXE => dir.join(OLD_EXE),
        _ => return,
    };
    let same = |a: &Path, b: &Path| matches!((std::fs::metadata(a), std::fs::metadata(b)), (Ok(x), Ok(y)) if x.len() == y.len());
    if name == NEW_EXE && !other.is_file() || same(&me, &other) {
        return;
    }
    let beside = other.with_extension("exe.new");
    if std::fs::copy(&me, &beside).is_ok() && std::fs::rename(&beside, &other).is_err() {
        let _ = std::fs::remove_file(&beside);
    }
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_extension("exe.old")
}

/// Removes the copy a past update set aside, if nothing holds it.
pub fn cleanup() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
        for name in [NEW_EXE, OLD_EXE] {
            if let Some(dir) = exe.parent() {
                let _ = std::fs::remove_file(dir.join(name).with_extension("exe.old"));
            }
        }
    }
    keep_names_together();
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
        assert_eq!(r, Release { tag: "v1.0.11".into(), url: "https://h/x/a&b/V.zip".to_owned(), size: 6473456 });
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
        let (exe, fresh) = (d.join("larp.exe"), d.join("new.bin"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&fresh, "new").unwrap();
        swap(&fresh, &exe).unwrap();
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(old_path(&exe)).unwrap(), "old");
        let _ = std::fs::remove_dir_all(&d);
    }
}
