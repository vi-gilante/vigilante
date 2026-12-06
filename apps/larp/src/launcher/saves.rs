//! Game saves for the launcher: where they are, a backup before anything changes them, loading a
//! save archive (a zip with a `saves` folder at its root, as the AmericasLauncher save list has),
//! and bringing a backup back. Nothing here runs unasked: the SAVES page calls it on a click.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The AmericasLauncher save list (GitHub contents API of its `saves` folder).
pub const LIST_URL: &str = "https://api.github.com/repos/isaac-btw/AmericasLauncher/contents/saves";
/// The same archives kept as the assets of the `saves-library` release of VIgilante's own repository: tried first.
pub const OWN_LIST_URL: &str = "https://git.gtahub.st/api/v1/repos/johnders/VIgilante/releases/tags/saves-library";

/// The saves folder under `data`: `<title id>/saves` of the current title when it is known, else
/// the newest `<id>/saves` there is. With a title id and no folder yet, where it will be.
pub fn saves_folder(data: &Path, prefer: Option<&str>) -> Option<PathBuf> {
    if let Some(id) = prefer {
        let own = data.join(id).join("saves");
        if own.is_dir() {
            return Some(own);
        }
    }
    let newest = std::fs::read_dir(data)
        .ok()?
        .flatten()
        .map(|e| e.path().join("saves"))
        .filter(|p| p.is_dir())
        .max_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    newest.or_else(|| prefer.map(|id| data.join(id).join("saves")))
}

/// Files and bytes under `dir`.
pub fn count(dir: &Path) -> (usize, u64) {
    let mut n = (0, 0);
    for e in walkdir::WalkDir::new(dir).into_iter().flatten() {
        if e.file_type().is_file() {
            n.0 += 1;
            n.1 += e.metadata().map_or(0, |m| m.len());
        }
    }
    n
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    for e in walkdir::WalkDir::new(from) {
        let e = e?;
        let rel = e.path().strip_prefix(from)?;
        let target = to.join(rel);
        if e.file_type().is_dir() {
            std::fs::create_dir_all(&target)?;
        } else {
            if let Some(p) = target.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::copy(e.path(), &target).with_context(|| format!("copying {}", e.path().display()))?;
        }
    }
    Ok(())
}

/// `20261206-153045` (UTC) from seconds since 1970.
pub fn stamp(secs: u64) -> String {
    let (days, rem) = (secs / 86_400, secs % 86_400);
    // Days since 1970 to a civil date (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Copies `saves` to `<backups>/<label>-<stamp>` and checks the copy holds as many files and bytes.
/// `None` when there is nothing to keep. An error means nothing may be changed.
pub fn backup(saves: &Path, backups: &Path, label: &str) -> Result<Option<PathBuf>> {
    if !saves.is_dir() || count(saves).0 == 0 {
        return Ok(None);
    }
    let mut dest = backups.join(format!("{label}-{}", stamp(now())));
    let mut n = 1;
    while dest.exists() {
        n += 1;
        dest = backups.join(format!("{label}-{}-{n}", stamp(now())));
    }
    copy_dir(saves, &dest).with_context(|| format!("backing up to {}", dest.display()))?;
    if count(saves) != count(&dest) {
        bail!("the backup in {} does not match the saves; nothing was changed", dest.display());
    }
    Ok(Some(dest))
}

/// The backups, newest first: name and path.
pub fn backups(root: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .map(|r| r.flatten().filter(|e| e.path().is_dir()).map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v
}

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Puts `new_tree` where `saves` is: the old folder is removed only after the new one is complete.
fn swap_in(new_tree: &Path, saves: &Path) -> Result<()> {
    if let Some(p) = saves.parent() {
        std::fs::create_dir_all(p)?;
    }
    let old = saves.with_extension("replaced");
    let _ = std::fs::remove_dir_all(&old);
    if saves.exists() {
        std::fs::rename(saves, &old).with_context(|| format!("moving {} aside", saves.display()))?;
    }
    if let Err(e) = std::fs::rename(new_tree, saves) {
        // Put the old one back.
        if old.exists() {
            let _ = std::fs::rename(&old, saves);
        }
        return Err(e).with_context(|| format!("placing the new saves in {}", saves.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

/// What a load did.
#[derive(Debug)]
pub struct Loaded {
    pub backup: Option<PathBuf>,
    pub files: usize,
}

/// Loads the save archive `zip` into `saves`, after a backup of what is there. The archive holds a
/// `saves` folder at its root (else its whole content is taken). `tar.exe` (Windows 10 and later) unpacks it.
pub fn load_zip(zip: &Path, saves: &Path, backups_root: &Path, label: &str) -> Result<Loaded> {
    anyhow::ensure!(zip.is_file(), "{} is not there", zip.display());
    let staging = saves.with_extension("new");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)?;
    let unpack = || -> Result<PathBuf> {
        let out = quiet(Command::new("tar").arg("-xf").arg(zip).arg("-C").arg(&staging)).output().context("tar.exe is not available (Windows 10 and later ship it)")?;
        if !out.status.success() {
            bail!("the archive could not be unpacked: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        let inner = staging.join("saves");
        let tree = if inner.is_dir() { inner } else { staging.clone() };
        if count(&tree).0 == 0 {
            bail!("the archive holds no save files");
        }
        Ok(tree)
    };
    // Unpack first: a bad archive must not cost the backup or the current saves anything.
    let tree = match unpack() {
        Ok(t) => t,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    let backup = match backup(saves, backups_root, label) {
        Ok(b) => b,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    let files = count(&tree).0;
    let result = swap_in(&tree, saves);
    let _ = std::fs::remove_dir_all(&staging);
    result?;
    Ok(Loaded { backup, files })
}

/// Brings `backup` back as the saves, after a backup of what is there now.
pub fn restore(backup_dir: &Path, saves: &Path, backups_root: &Path, label: &str) -> Result<Loaded> {
    anyhow::ensure!(backup_dir.is_dir(), "{} is not there", backup_dir.display());
    let staging = saves.with_extension("new");
    let _ = std::fs::remove_dir_all(&staging);
    copy_dir(backup_dir, &staging)?;
    let before = match backup(saves, backups_root, label) {
        Ok(b) => b,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(e);
        }
    };
    let files = count(&staging).0;
    let result = swap_in(&staging, saves);
    let _ = std::fs::remove_dir_all(&staging);
    result?;
    Ok(Loaded { backup: before, files })
}

/// The `.zip` archives in the library folder: name (without extension) and path, by name.
pub fn library(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")))
                .map(|e| (e.path().file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), e.path()))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|a| a.0.to_lowercase());
    v
}

/// The `.zip` entries of the contents listing JSON: file name and download URL.
pub fn parse_list(json: &str) -> Vec<(String, String)> {
    fn field(obj: &str, key: &str) -> Option<String> {
        let k = format!("\"{key}\"");
        let at = obj.find(&k)? + k.len();
        let rest = obj[at..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
        let mut out = String::new();
        let mut chars = rest.chars();
        while let Some(c) = chars.next() {
            match c {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'u' => {
                        let hex: String = chars.by_ref().take(4).collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    'n' => out.push('\n'),
                    other => out.push(other),
                },
                c => out.push(c),
            }
        }
        None
    }
    // Entries are flat objects; split on the object boundary.
    // GitHub gives `download_url` with the file name as it is, not encoded ("%100 Story.zip"), which curl rejects:
    // the folder part is kept and the name is encoded here.
    // A release lists its files under "assets"; the release's own fields before them are not entries.
    let json = json.split_once("\"assets\":[").map_or(json, |(_, assets)| assets);
    json.split("},")
        .filter_map(|o| {
            let name = field(o, "name")?;
            // A release asset (Gitea) has a link that needs no change; a GitHub file's has to be encoded.
            let url = match field(o, "browser_download_url") {
                Some(u) => u,
                None => {
                    let u = field(o, "download_url")?;
                    let folder = u.rfind('/').map_or(u.as_str(), |i| &u[..=i]);
                    format!("{folder}{}", encode_name(&name))
                }
            };
            Some((name, url))
        })
        .filter(|(n, u)| n.to_lowercase().ends_with(".zip") && u.starts_with("https://"))
        .collect()
}

/// A file name as one URL path segment: letters, digits and `-_.~` as they are, every other byte as %XX.
fn encode_name(name: &str) -> String {
    let mut out = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Downloads `url` to `to` with curl.exe.
pub fn download(url: &str, to: &Path) -> Result<()> {
    let tmp = to.with_extension("part");
    let out = quiet(Command::new(if cfg!(windows) { "curl.exe" } else { "curl" }).args(["--silent", "--show-error", "--fail", "--location", "--connect-timeout", "20", "--max-time", "120", "--retry", "2", "--output"]).arg(&tmp).arg(url))
        .output()
        .context("curl.exe is not available")?;
    if !out.status.success() {
        let _ = std::fs::remove_file(&tmp);
        bail!("download failed: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    std::fs::rename(&tmp, to)?;
    Ok(())
}

/// The save list as `(name, url)`.
pub fn fetch_list() -> Result<Vec<(String, String)>> {
    let get = |url: &str| -> Result<Vec<(String, String)>> {
        let out = quiet(Command::new(if cfg!(windows) { "curl.exe" } else { "curl" }).args(["--silent", "--show-error", "--fail", "--location", "--connect-timeout", "15", "--max-time", "30", "--header", "User-Agent: VIgilante", url]))
            .output()
            .context("curl.exe is not available")?;
        if !out.status.success() {
            bail!("the list could not be fetched: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(parse_list(&String::from_utf8_lossy(&out.stdout)))
    };
    match get(OWN_LIST_URL) {
        Ok(list) if !list.is_empty() => Ok(list),
        _ => get(LIST_URL),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vig-saves-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn put(p: &Path, text: &str) {
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn stamps_are_dates() {
        assert_eq!(stamp(0), "19700101-000000");
        assert_eq!(stamp(1_796_515_200 + 3_661), "20261206-010101");
    }

    #[test]
    fn the_saves_folder_prefers_the_title() {
        let data = tmp("find");
        assert_eq!(saves_folder(&data, None), None);
        assert_eq!(saves_folder(&data, Some("7952987A")), Some(data.join("7952987A").join("saves")));
        std::fs::create_dir_all(data.join("AAAA0000").join("saves")).unwrap();
        std::fs::create_dir_all(data.join("7952987A").join("saves")).unwrap();
        assert_eq!(saves_folder(&data, Some("7952987A")), Some(data.join("7952987A").join("saves")));
        assert!(saves_folder(&data, None).is_some());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_backup_is_a_checked_copy_and_empty_saves_need_none() {
        let d = tmp("backup");
        let saves = d.join("saves");
        assert_eq!(backup(&saves, &d.join("b"), "x").unwrap(), None);
        std::fs::create_dir_all(&saves).unwrap();
        assert_eq!(backup(&saves, &d.join("b"), "x").unwrap(), None);
        put(&saves.join("a").join("one"), "1");
        put(&saves.join("two"), "22");
        let b = backup(&saves, &d.join("b"), "x").unwrap().unwrap();
        assert_eq!(count(&b), (2, 3));
        assert_eq!(std::fs::read_to_string(b.join("a").join("one")).unwrap(), "1");
        // A second one in the same second does not overwrite the first.
        let b2 = backup(&saves, &d.join("b"), "x").unwrap().unwrap();
        assert_ne!(b, b2);
        assert_eq!(backups(&d.join("b")).len(), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn restore_keeps_what_was_there_and_brings_the_backup_back() {
        let d = tmp("restore");
        let saves = d.join("t").join("saves");
        put(&saves.join("now"), "new");
        let old = d.join("old");
        put(&old.join("then"), "old");
        let r = restore(&old, &saves, &d.join("b"), "before").unwrap();
        assert_eq!(r.files, 1);
        assert!(saves.join("then").is_file() && !saves.join("now").exists());
        let kept = r.backup.unwrap();
        assert_eq!(std::fs::read_to_string(kept.join("now")).unwrap(), "new");
        assert!(!saves.with_extension("new").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_bad_archive_changes_nothing() {
        let d = tmp("bad");
        let saves = d.join("t").join("saves");
        put(&saves.join("keep"), "mine");
        let zip = d.join("x.zip");
        std::fs::write(&zip, "not a zip").unwrap();
        assert!(load_zip(&zip, &saves, &d.join("b"), "x").is_err());
        assert_eq!(std::fs::read_to_string(saves.join("keep")).unwrap(), "mine");
        assert!(backups(&d.join("b")).is_empty());
        assert!(!saves.with_extension("new").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_list_reads_zip_entries() {
        let j = r#"[{"name":"%100 Story.zip","type":"file","download_url":"https://raw.example/saves/%100 Story.zip"},{"name":"README.md","type":"file","download_url":"https://raw.example/README.md"},{"name":"A é.zip","download_url":"https://raw.example/a.zip"}]"#;
        let l = parse_list(j);
        assert_eq!(l, vec![("%100 Story.zip".to_owned(), "https://raw.example/saves/%25100%20Story.zip".to_owned()), ("A \u{e9}.zip".to_owned(), "https://raw.example/A%20%C3%A9.zip".to_owned())]);
    }

    #[test]
    fn a_release_assets_link_is_used_as_it_is() {
        let j = r#"{"id":9,"tag_name":"saves-library","name":"Save library","assets":[{"id":1,"name":"%100 Story.zip","size":3,"browser_download_url":"https://git.example/attachments/abc"},{"id":2,"name":"notes.txt","browser_download_url":"https://git.example/attachments/def"}]}"#;
        let l = parse_list(j);
        assert_eq!(l, vec![("%100 Story.zip".to_owned(), "https://git.example/attachments/abc".to_owned())]);
    }

    #[test]
    fn the_library_lists_zips_by_name() {
        let d = tmp("lib");
        put(&d.join("b.zip"), "");
        put(&d.join("A.zip"), "");
        put(&d.join("c.txt"), "");
        let l = library(&d);
        assert_eq!(l.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), vec!["A", "b"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[cfg(windows)]
    #[test]
    fn a_zip_is_loaded_after_a_backup() {
        let d = tmp("load");
        let src = d.join("src");
        put(&src.join("saves").join("p").join("v1").join("0"), "payload");
        let zip = d.join("s.zip");
        let ok = Command::new("tar").args(["-a", "-cf"]).arg(&zip).arg("-C").arg(&src).arg("saves").status().is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        let saves = d.join("data").join("ID").join("saves");
        put(&saves.join("mine"), "keep me");
        let r = load_zip(&zip, &saves, &d.join("b"), "before-load").unwrap();
        assert_eq!(r.files, 1);
        assert_eq!(std::fs::read_to_string(saves.join("p").join("v1").join("0")).unwrap(), "payload");
        assert!(!saves.join("mine").exists());
        assert_eq!(std::fs::read_to_string(r.backup.unwrap().join("mine")).unwrap(), "keep me");
        let _ = std::fs::remove_dir_all(&d);
    }
}
