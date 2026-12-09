//! VISE (VI Script Extender), the third-party mod loader behind the profile option `VIGILANTE_VISE=1`:
//! where it is, whether it is the release this launcher knows, and the download that puts it in place.
//! No window code, so it is tested. The layer's half is `crate::vise`.
//!
//! The release is pinned: one exact asset address, its size and the SHA-256 of the zip. Nothing is put in
//! place that does not match; nothing is downloaded until the button on the MODS page is pressed (and
//! confirmed). Of the zip's 60-odd files only an allow-list is taken out (the core, three plugins, the
//! profiles, the script modules, licences), each checked against the checksum list the bundle carries.
//! The proxy `xinput1_4.dll`, `Install-VISE.cmd`, the Python and PowerShell tools and every script
//! stay in the zip. A file that is not VIgilante's own is never replaced, and an update keeps the old
//! files in `previous-<number>`. Nothing from the download is ever run here; the game's process loads
//! the core (`crate::vise`), and only when the option is on.
//!
//! Upstream: <https://github.com/letilav0/VISE>, release v0.3.2, MIT licence (Copyright (c) letilav0 and
//! contributors). Nothing of it is shipped with VIgilante.
//!
//! Not looked at: the bytes inside the release zip (it was not opened when it was pinned; see the audit
//! `vise-source-audit-2026-12-09.md`). The pin is the digest GitHub shows for the asset.

use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

pub const NAME: &str = "VISE";
pub const VERSION: &str = "0.3.2";
pub const PAGE: &str = "https://github.com/letilav0/VISE";
/// The file that says VIgilante put these files here, and what they were.
pub const MARKER: &str = "vigilante-vise.txt";

/// What is known of the release asset: its size from the server's header, its SHA-256 from the digest
/// GitHub shows next to it. The zip itself has not been opened.
pub struct Pin {
    pub url: &'static str,
    pub zip_size: u64,
    pub zip_sha256: &'static str,
    /// The one folder every file in the zip sits in (lower case).
    pub prefix: &'static str,
}

pub const PIN: Pin = Pin {
    url: "https://github.com/letilav0/VISE/releases/download/v0.3.2/VISE-Runner-Bundle-0.3.2-windows-x64.zip",
    zip_size: 3_768_827,
    zip_sha256: "0041315ed9634add93ee2ebeb27105f3e9d0e62cf5c114d355ac969be8e21c42",
    prefix: "vise-runner-bundle-0.3.2-windows-x64/",
};

/// About the download, for the question.
pub const MB: u32 = 4;

/// What the bundle must hold for this to be a VISE it can use (paths in the zip, below the prefix).
const REQUIRED: [&str; 8] = [
    "vise_core.dll",
    "vise-bundle.json",
    "profiles/1.0.2.1.json",
    "profiles/natives.1.0.2.1.json",
    "plugins/vise-menu.asi",
    "plugins/vise-luau.asi",
    "plugins/vise-vfs.asi",
    "sha256sums.txt",
];

/// Why a download was refused. Nothing was put in place.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Size { got: u64, expected: u64 },
    Hash { got: String, expected: String },
    /// A file in the zip is not in the bundle's own checksum list, or does not match it.
    Inside(String),
    /// The zip lacks a file a working VISE needs.
    Missing(String),
    /// A file VIgilante did not install (or one it did, since changed) is in the way.
    Foreign { dir: PathBuf, file: String },
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // These sentences are in the language tables whole (the launcher shows them through `tr`): keep both in step.
            Refused::Size { got, expected } => write!(f, "The VISE download is {got} bytes, not the {expected} of the v{VERSION} release (cut short, or another file). It was refused; nothing was installed."),
            Refused::Hash { got, expected } => write!(f, "The VISE download does not match the pinned SHA-256 (got {}, expected {}). It was refused; nothing was installed.", &got[..got.len().min(16)], &expected[..expected.len().min(16)]),
            Refused::Inside(file) => write!(f, "A file in the VISE download ({file}) does not match the checksum list inside it. It was refused; nothing was installed."),
            Refused::Missing(file) => write!(f, "The VISE download does not hold {file}. It was refused; nothing was installed."),
            Refused::Foreign { dir, file } => write!(f, "A VISE file that VIgilante did not install is already in {}: {file}. Nothing was replaced or changed. Move that folder away, then press the button again.", dir.display()),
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

/// The zip at `path` is the one pinned: its length first (a cut-short download is named as that), then its SHA-256.
pub fn check_zip(path: &Path, pin: &Pin) -> Result<()> {
    let got = std::fs::metadata(path).with_context(|| format!("{} not read", path.display()))?.len();
    if got != pin.zip_size {
        return Err(Refused::Size { got, expected: pin.zip_size }.into());
    }
    let actual = hash_file(path)?;
    if !actual.eq_ignore_ascii_case(pin.zip_sha256) {
        return Err(Refused::Hash { got: actual, expected: pin.zip_sha256.to_owned() }.into());
    }
    Ok(())
}

/// A path inside the zip is plain: lower-case letters, digits, `.`, `-`, `_` and `/` between folders, no
/// empty or `..` part.
fn plain(rel: &str) -> bool {
    !rel.is_empty() && rel.split('/').all(|p| !p.is_empty() && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '.' | '-' | '_')))
}

/// One file to take out of the zip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Its path in the zip, below the prefix.
    pub rel: String,
    /// Where it goes below the VISE folder (plugins are placed by [`dest_for`]).
    pub dest: String,
}

/// The allow-list applied to the zip's paths (as `unzip::list` gives them). Everything else is left in the
/// zip: the proxy DLL, the installer, the tools, the example scripts, `vise-mnk` and `hello.asi`.
pub fn select(names: &[String], prefix: &str) -> Result<Vec<Item>> {
    let mut out: Vec<Item> = Vec::new();
    for name in names {
        let Some(rel) = name.strip_prefix(prefix) else { continue };
        if !plain(rel) {
            continue;
        }
        let base = rel.rsplit('/').next().unwrap_or(rel);
        let dest = if REQUIRED.contains(&rel) {
            if rel == "sha256sums.txt" { "SHA256SUMS.txt".to_owned() } else { rel.to_owned() }
        } else if rel.starts_with("scripts/lib/") && rel.ends_with(".luau") {
            rel.to_owned()
        } else if base.starts_with("license") || base.starts_with("licence") || base.starts_with("copying") {
            format!("licenses/{}", rel.replace('/', "_"))
        } else {
            continue;
        };
        if !out.iter().any(|i| i.rel == rel) {
            out.push(Item { rel: rel.to_owned(), dest });
        }
    }
    for r in REQUIRED {
        if !out.iter().any(|i| i.rel == r) {
            return Err(Refused::Missing(r.to_owned()).into());
        }
    }
    Ok(out)
}

/// The bundle's checksum list: `<64 hex>  <path>` per line (a `*` before the path is allowed). Paths lower-cased.
pub fn parse_sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let (h, p) = l.trim().split_once(char::is_whitespace)?;
            (h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| (p.trim().trim_start_matches('*').replace('\\', "/").to_lowercase(), h.to_ascii_lowercase()))
        })
        .collect()
}

/// What VIgilante wrote when it installed, read back.
#[derive(Debug, PartialEq, Eq)]
pub struct Marker {
    pub version: String,
    pub zip_sha256: String,
    /// (path below the VISE folder, SHA-256)
    pub files: Vec<(String, String)>,
}

impl Marker {
    pub fn text(&self) -> String {
        let mut out = format!("# Written by VIgilante when it installed VISE. These files are checked against it; do not edit.\nversion={}\nzip_sha256={}\n", self.version, self.zip_sha256);
        for (p, h) in &self.files {
            out.push_str(&format!("{h}  {p}\n"));
        }
        out
    }

    pub fn parse(text: &str) -> Option<Marker> {
        let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key).map(|v| v.trim().to_owned()));
        let (version, zip_sha256) = (value("version=")?, value("zip_sha256=")?);
        let files = parse_sums(text).into_iter().map(|(p, h)| (p, h)).collect();
        Some(Marker { version, zip_sha256, files })
    }
}

/// What is in the VISE folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    NotInstalled,
    /// The pinned release, put here by VIgilante, files unchanged.
    Installed(String),
    /// An older release put here by VIgilante, files unchanged: the download updates it.
    Update(String),
    /// A core is here that VIgilante did not put here: it is used as it is and never replaced.
    Foreign,
    /// VIgilante's install, but this file has changed or gone since.
    Changed(String),
}

/// Reads the folder: the marker, then each file it lists.
pub fn status(root: &Path) -> Status {
    status_with(root, &PIN)
}

pub fn status_with(root: &Path, pin: &Pin) -> Status {
    let Some(marker) = std::fs::read_to_string(root.join(MARKER)).ok().and_then(|t| Marker::parse(&t)) else {
        return if crate::vise::core_dll(root).is_file() { Status::Foreign } else { Status::NotInstalled };
    };
    for (p, h) in &marker.files {
        if !hash_file(&dest_for(root, p)).is_ok_and(|now| now == *h) {
            return Status::Changed(p.clone());
        }
    }
    if marker.zip_sha256.eq_ignore_ascii_case(pin.zip_sha256) { Status::Installed(marker.version) } else { Status::Update(marker.version) }
}

/// [`status`] for this person.
pub fn status_now() -> Status {
    crate::vise::root(crate::vise::local_dir().as_deref()).map_or(Status::NotInstalled, |r| status(&r))
}

/// What the install did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    Fresh,
    AlreadyThere,
    /// The old files went to this folder.
    Updated(PathBuf),
}

/// What the MODS page shows for a state: the line under the row's name, the button, whether it is the main
/// button and whether pressing it can do anything (before the check that nothing else is installing).
pub struct Row {
    pub text: String,
    pub label: &'static str,
    pub accent: bool,
    pub enabled: bool,
}

/// The row for `status`, with `dir` (the VISE folder) named in the lines that name it.
pub fn row(status: &Status, dir: &str) -> Row {
    let (text, label, accent, enabled) = match status {
        Status::NotInstalled => (format!("Not installed. Get VISE downloads v{VERSION} (about {MB} MB, SHA-256 checked)."), "Get VISE", true, true),
        Status::Installed(v) => (format!("Installed: v{v} in {dir}"), "VISE installed", false, false),
        Status::Update(v) => (format!("Installed: v{v}. Update VISE downloads v{VERSION} and keeps the old files."), "Update VISE", true, true),
        Status::Foreign => (format!("A VISE that VIgilante did not install is in {dir}. It is used as it is and never replaced."), "Get VISE", false, false),
        Status::Changed(f) => (format!("{f} was changed after the install. Nothing is replaced; remove the folder {dir} to install again."), "Get VISE", false, false),
    };
    Row { text, label, accent, enabled }
}

/// The question asked before anything is downloaded.
pub fn confirm_text(dir: &str) -> String {
    format!("Download VISE v{VERSION} (about {MB} MB)?\n\nA third-party mod loader, Luau scripting and trainer menu by letilav0 (github.com/letilav0/VISE), MIT licence. It runs inside the game and can edit the game and your save. It is not made by VIgilante, and VIgilante has not played with it. The file is checked against a pinned SHA-256 before anything is put in {dir}. Nothing is put beside vigilante.exe.\n\nDownload now?")
}

/// Where a plugin goes: beside where its older copy is (`plugins\` if it is on, `plugins\.disabled\` if
/// it is off), a new one off (the layer moves the ones that are wanted).
pub fn dest_for(root: &Path, dest: &str) -> PathBuf {
    if let Some(file) = dest.strip_prefix("plugins/") {
        let on = root.join("plugins").join(file);
        return if on.is_file() { on } else { root.join("plugins").join(".disabled").join(file) };
    }
    root.join(dest)
}

fn stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The downloaded zip into `root`: size and SHA-256 of the zip, the allow-listed files out of it, each
/// against the bundle's checksum list, then the places. `work` is a folder of ours, empty, for the unpacked files.
pub fn install_zip(zip: &Path, work: &Path, root: &Path, pin: &Pin, stamp: u64) -> Result<Placed> {
    check_zip(zip, pin)?;
    let items = select(&super::unzip::list(zip)?, pin.prefix)?;
    let stage = work.join("stage");
    for i in &items {
        let to = stage.join(&i.rel);
        std::fs::create_dir_all(to.parent().context("no folder")?)?;
        super::unzip::extract_path(zip, &format!("{}{}", pin.prefix, i.rel), &to).map_err(|e| anyhow::anyhow!("unpacking failed: {e:#}"))?;
    }
    let sums = parse_sums(&std::fs::read_to_string(stage.join("sha256sums.txt")).context("the checksum list is not text")?);
    let mut files = Vec::new();
    for i in &items {
        if i.rel == "sha256sums.txt" {
            continue;
        }
        let got = hash_file(&stage.join(&i.rel))?;
        if sums.iter().find(|(p, _)| *p == i.rel).is_none_or(|(_, h)| *h != got) {
            return Err(Refused::Inside(i.rel.clone()).into());
        }
        files.push((i.dest.clone(), got));
    }
    // The checksum list is kept too, so it can be looked at later.
    let list = items.iter().find(|i| i.rel == "sha256sums.txt").context("no checksum list")?;
    files.push((list.dest.clone(), hash_file(&stage.join("sha256sums.txt"))?));
    match status_with(root, pin) {
        Status::Installed(_) => return Ok(Placed::AlreadyThere),
        Status::Foreign => return Err(Refused::Foreign { dir: root.to_path_buf(), file: "vise_core.dll".to_owned() }.into()),
        Status::Changed(file) => return Err(Refused::Foreign { dir: root.to_path_buf(), file }.into()),
        Status::NotInstalled | Status::Update(_) => {}
    }
    place(&stage, &items, &files, root, pin, stamp)
}

/// Copies each file beside its place, checks the copy, moves what was there to `previous-<stamp>`, puts the
/// copies in place, writes the marker last. A failure puts back what was moved.
fn place(stage: &Path, items: &[Item], files: &[(String, String)], root: &Path, pin: &Pin, stamp: u64) -> Result<Placed> {
    std::fs::create_dir_all(root).with_context(|| format!("{} not made", root.display()))?;
    let mut staged: Vec<(PathBuf, PathBuf)> = Vec::new(); // (part, final)
    let back_out = |staged: &[(PathBuf, PathBuf)], e: anyhow::Error| {
        for (part, _) in staged {
            let _ = std::fs::remove_file(part);
        }
        e
    };
    for i in items {
        let final_path = dest_for(root, &i.dest);
        let want = &files.iter().find(|(d, _)| *d == i.dest).context("a file has no hash")?.1;
        let part = final_path.with_file_name(format!("{}.part", final_path.file_name().and_then(|n| n.to_str()).unwrap_or("file")));
        let step = (|| -> Result<()> {
            std::fs::create_dir_all(part.parent().context("no folder")?)?;
            std::fs::copy(stage.join(&i.rel), &part).with_context(|| format!("{} not written", part.display()))?;
            if hash_file(&part)? != *want {
                bail!("the copy in {} did not come out whole; nothing was changed", part.display());
            }
            Ok(())
        })();
        match step {
            Ok(()) => staged.push((part, final_path)),
            Err(e) => return Err(back_out(&staged, e)),
        }
    }
    let previous = root.join(format!("previous-{stamp}"));
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new(); // (where it was, where it went)
    let mut put: Vec<PathBuf> = Vec::new();
    let result = (|| -> Result<()> {
        for (_, final_path) in &staged {
            if final_path.exists() {
                let to = previous.join(final_path.strip_prefix(root).unwrap_or(final_path));
                std::fs::create_dir_all(to.parent().context("no folder")?)?;
                std::fs::rename(final_path, &to).with_context(|| format!("{} is in use and was not replaced", final_path.display()))?;
                moved.push((final_path.clone(), to));
            }
        }
        for (part, final_path) in &staged {
            std::fs::rename(part, final_path).with_context(|| format!("{} not put in place", final_path.display()))?;
            put.push(final_path.clone());
        }
        let marker = Marker { version: VERSION.to_owned(), zip_sha256: pin.zip_sha256.to_owned(), files: files.to_vec() };
        let part = root.join(format!("{MARKER}.part"));
        std::fs::write(&part, marker.text())?;
        std::fs::rename(&part, root.join(MARKER)).context("the install record was not written")?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(if moved.is_empty() { Placed::Fresh } else { Placed::Updated(previous) }),
        Err(e) => {
            for p in &put {
                let _ = std::fs::remove_file(p);
            }
            for (from, to) in moved.iter().rev() {
                let _ = std::fs::rename(to, from);
            }
            Err(back_out(&staged, e))
        }
    }
}

/// The whole job: download the pinned release into a new empty folder, check it, put it in place, clean up.
/// `say` is told what is happening. Nothing is run.
pub fn install(say: &dyn Fn(&str)) -> Result<Placed> {
    let root = crate::vise::root(crate::vise::local_dir().as_deref()).context("%LOCALAPPDATA% is not set")?;
    match status(&root) {
        Status::Installed(_) => return Ok(Placed::AlreadyThere),
        Status::Foreign => return Err(Refused::Foreign { dir: root, file: "vise_core.dll".to_owned() }.into()),
        Status::Changed(file) => return Err(Refused::Foreign { dir: root, file }.into()),
        Status::NotInstalled | Status::Update(_) => {}
    }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let work = std::env::temp_dir().join(format!("vigilante-vise-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&work).with_context(|| format!("{} not made", work.display()))?;
    let zip = work.join("VISE.zip");
    let result = (|| {
        say(&format!("{NAME}: downloading v{VERSION}"));
        super::http::download(PIN.url, &zip, 60, &mut |bytes| say(&format!("{NAME}: downloading v{VERSION}   {:.1} MB", bytes as f64 / f64::from(1 << 20)))).context("download failed")?;
        say(&format!("{NAME}: checking the SHA-256"));
        install_zip(&zip, &work, &root, &PIN, stamp())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vig-vise-inst-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn sha(bytes: &[u8]) -> String {
        hex(&super::super::signature::sha256(bytes).unwrap())
    }

    /// Every sentence the VISE row, its question, its progress and its refusals can show has an entry in each
    /// language (a text with none would show in English, which is allowed, but not for these).
    #[test]
    fn every_text_of_the_vise_row_is_in_every_language() {
        use super::super::i18n::{self, Lang};
        use super::super::modlist::MODS;
        let _turn = i18n::LANG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = r"C:\Users\x\AppData\Local\VIgilante\vise";
        let m = MODS.iter().find(|m| m.name == "VISE").unwrap();
        let mut texts: Vec<String> = vec![m.about.to_owned(), m.takes_over.to_owned(), "VISE files".into()];
        texts.extend(m.settings.iter().flat_map(|s| [s.label.to_owned(), s.about.to_owned()]));
        for st in [Status::NotInstalled, Status::Installed("0.3.2".into()), Status::Update("0.3.1".into()), Status::Foreign, Status::Changed("vise_core.dll".into())] {
            let r = row(&st, dir);
            texts.extend([r.text, r.label.to_owned()]);
        }
        texts.push(confirm_text(dir));
        texts.extend([
            format!("{NAME}: downloading v{VERSION}"),
            format!("{NAME}: downloading v{VERSION}   {:.1} MB", 1.5),
            format!("{NAME}: checking the SHA-256"),
            "VISE is on, but not downloaded yet: press Get VISE below. Until then the game starts without it.".into(),
            "VISE and Kerosene both hook the game's script thread: use one at a time.".into(),
        ]);
        for r in [
            Refused::Size { got: 10, expected: 20 },
            Refused::Hash { got: "ab".repeat(32), expected: "cd".repeat(32) },
            Refused::Inside("vise_core.dll".into()),
            Refused::Missing("vise_core.dll".into()),
            Refused::Foreign { dir: PathBuf::from(dir), file: "vise_core.dll".into() },
        ] {
            texts.push(r.to_string());
        }
        for (lang, name) in [(Lang::Fr, "fr"), (Lang::Es, "es"), (Lang::De, "de"), (Lang::Ru, "ru")] {
            i18n::set(lang);
            for t in &texts {
                let got = i18n::tr(t);
                assert_ne!(got.as_ref(), t.as_str(), "{name}: no translation for: {t}");
                // A value put into a sentence comes through it whole.
                for v in ["0.3.2", "vise_core.dll"] {
                    if t.contains(v) && t.len() < 400 {
                        assert!(got.contains(v), "{name}: {v} lost in: {got}");
                    }
                }
            }
        }
        i18n::set(Lang::En);
    }

    const PREFIX: &str = "vise-runner-bundle-9.9.9-windows-x64/";

    /// The files of a small stand-in bundle: (path below the prefix, bytes).
    fn bundle(extra: &[(&str, &[u8])]) -> Vec<(String, Vec<u8>)> {
        let mut files: Vec<(String, Vec<u8>)> = vec![
            ("vise_core.dll".into(), b"core".to_vec()),
            ("vise-bundle.json".into(), b"{}".to_vec()),
            ("profiles/1.0.2.1.json".into(), b"p".to_vec()),
            ("profiles/natives.1.0.2.1.json".into(), b"n".to_vec()),
            ("plugins/vise-menu.asi".into(), b"menu".to_vec()),
            ("plugins/vise-luau.asi".into(), b"luau".to_vec()),
            ("plugins/vise-vfs.asi".into(), b"vfs".to_vec()),
            ("scripts/lib/util.luau".into(), b"return {}".to_vec()),
            ("LICENSE".into(), b"MIT".to_vec()),
            // What must stay in the zip.
            ("xinput1_4.dll".into(), b"proxy".to_vec()),
            ("Install-VISE.cmd".into(), b"@echo".to_vec()),
            ("plugins/vise-mnk.asi".into(), b"mnk".to_vec()),
            ("plugins/.disabled/hello.asi".into(), b"hello".to_vec()),
            ("tools/vise-manage.py".into(), b"print".to_vec()),
            ("scripts/examples/x.luau".into(), b"x".to_vec()),
        ];
        files.extend(extra.iter().map(|(p, b)| ((*p).to_owned(), b.to_vec())));
        let sums: String = files.iter().map(|(p, b)| format!("{}  {}\n", sha(b), p)).collect();
        files.push(("SHA256SUMS.txt".into(), sums.into_bytes()));
        files
    }

    /// A zip of `files` under the prefix, and a pin for it.
    fn zip_of(d: &Path, files: &[(String, Vec<u8>)]) -> (PathBuf, Pin) {
        let zip = d.join("r.zip");
        let entries: Vec<(String, Vec<u8>)> = files.iter().map(|(p, b)| (format!("VISE-Runner-Bundle-9.9.9-windows-x64/{p}"), b.clone())).collect();
        crate::ziplogs::write_zip(&zip, &entries).unwrap();
        let bytes = std::fs::read(&zip).unwrap();
        let pin = Pin { url: "unused", zip_size: bytes.len() as u64, zip_sha256: Box::leak(sha(&bytes).into_boxed_str()), prefix: PREFIX };
        (zip, pin)
    }

    fn names(files: &[(String, Vec<u8>)]) -> Vec<String> {
        files.iter().map(|(p, _)| format!("{PREFIX}{p}").to_lowercase()).collect()
    }

    #[test]
    fn the_pin_is_the_release_audited_and_names_its_own_folder() {
        assert_eq!(PIN.zip_sha256.len(), 64);
        assert!(PIN.zip_sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
        assert!(PIN.url.starts_with("https://github.com/letilav0/VISE/releases/download/v"));
        assert!(PIN.url.contains(&format!("v{VERSION}/")) && PIN.url.ends_with("-windows-x64.zip"));
        assert!(PIN.prefix.contains(VERSION) && PIN.prefix.ends_with('/') && PIN.prefix == PIN.prefix.to_lowercase());
        assert_eq!(PIN.zip_size, 3_768_827);
        assert!(MB >= 4);
    }

    #[test]
    fn the_allow_list_takes_the_core_plugins_profiles_modules_and_licences_only() {
        let items = select(&names(&bundle(&[])), PREFIX).unwrap();
        let got: Vec<&str> = items.iter().map(|i| i.rel.as_str()).collect();
        for want in ["vise_core.dll", "vise-bundle.json", "profiles/1.0.2.1.json", "plugins/vise-menu.asi", "plugins/vise-luau.asi", "plugins/vise-vfs.asi", "scripts/lib/util.luau", "license", "sha256sums.txt"] {
            assert!(got.contains(&want), "{want} in {got:?}");
        }
        for never in ["xinput1_4.dll", "install-vise.cmd", "plugins/vise-mnk.asi", "plugins/.disabled/hello.asi", "tools/vise-manage.py", "scripts/examples/x.luau"] {
            assert!(!got.contains(&never), "{never} must stay in the zip");
        }
        assert_eq!(items.iter().find(|i| i.rel == "license").unwrap().dest, "licenses/license");
        // Another folder's files, odd names and traversal are not picked, even under a name on the list.
        let mut odd = names(&bundle(&[]));
        odd.extend([format!("{PREFIX}../vise_core.dll"), format!("{PREFIX}a//vise_core.dll"), "other/vise_core.dll".to_owned(), format!("{PREFIX}plugins/..\\x.asi"), format!("{PREFIX}scripts/lib/..%2fx.luau")]);
        assert_eq!(select(&odd, PREFIX).unwrap(), items);
        // A zip without a required file is refused by name.
        let short: Vec<String> = names(&bundle(&[])).into_iter().filter(|n| !n.ends_with("natives.1.0.2.1.json")).collect();
        let e = select(&short, PREFIX).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Missing("profiles/natives.1.0.2.1.json".to_owned())));
    }

    #[test]
    fn a_zip_that_is_not_the_pinned_one_is_refused_before_anything_is_read() {
        let d = folder("pin");
        let (zip, pin) = zip_of(&d, &bundle(&[]));
        check_zip(&zip, &pin).unwrap();
        let wrong_hash = Pin { zip_sha256: "00".repeat(32).leak(), ..Pin { ..pin } };
        let e = check_zip(&zip, &wrong_hash).unwrap_err();
        assert!(matches!(e.downcast_ref::<Refused>(), Some(Refused::Hash { .. })), "{e:#}");
        let wrong_size = Pin { zip_size: wrong_hash.zip_size + 1, zip_sha256: wrong_hash.zip_sha256, ..wrong_hash };
        let e = check_zip(&zip, &wrong_size).unwrap_err();
        assert!(matches!(e.downcast_ref::<Refused>(), Some(Refused::Size { .. })), "{e:#}");
        // And installing one puts nothing anywhere.
        let root = d.join("vise");
        let work = d.join("work");
        std::fs::create_dir_all(&work).unwrap();
        assert!(install_zip(&zip, &work, &root, &wrong_hash, 1).is_err());
        assert!(!root.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_fresh_install_puts_the_files_where_the_layer_looks_and_records_them() {
        let d = folder("fresh");
        let (zip, pin) = zip_of(&d, &bundle(&[]));
        let (root, work) = (d.join("vise"), d.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        assert_eq!(status_with(&root, &pin), Status::NotInstalled);
        assert_eq!(install_zip(&zip, &work, &root, &pin, 7).unwrap(), Placed::Fresh);
        assert_eq!(std::fs::read(root.join("vise_core.dll")).unwrap(), b"core");
        assert_eq!(std::fs::read(root.join("profiles/1.0.2.1.json")).unwrap(), b"p");
        assert_eq!(std::fs::read(root.join("scripts/lib/util.luau")).unwrap(), b"return {}");
        // Plugins wait in `.disabled`; the layer moves the wanted ones.
        for f in ["vise-menu.asi", "vise-luau.asi", "vise-vfs.asi"] {
            assert!(root.join("plugins/.disabled").join(f).is_file() && !root.join("plugins").join(f).exists(), "{f}");
        }
        assert!(root.join("licenses/license").is_file() && root.join("SHA256SUMS.txt").is_file());
        for never in ["xinput1_4.dll", "Install-VISE.cmd", "tools", "plugins/vise-mnk.asi"] {
            assert!(!root.join(never).exists(), "{never}");
        }
        assert!(!root.join("vise.ini").exists(), "no settings file is written");
        // The record lists what was put there, and the folder reads as installed (of this pin's zip).
        let marker = Marker::parse(&std::fs::read_to_string(root.join(MARKER)).unwrap()).unwrap();
        assert_eq!(marker.zip_sha256, pin.zip_sha256);
        assert!(marker.files.iter().any(|(p, h)| p == "vise_core.dll" && *h == sha(b"core")));
        assert!(marker.files.iter().any(|(p, _)| p == "plugins/vise-menu.asi"));
        assert_eq!(marker, Marker::parse(&marker.text()).unwrap());
        // A second press changes nothing.
        assert_eq!(install_zip(&zip, &work, &root, &pin, 8).unwrap(), Placed::AlreadyThere);
        assert!(!root.join("previous-8").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_in_the_zip_that_its_own_checksum_list_does_not_vouch_for_is_refused() {
        let d = folder("sums");
        let mut files = bundle(&[]);
        // The core is not what the list says.
        files.iter_mut().find(|f| f.0 == "vise_core.dll").unwrap().1 = b"swapped".to_vec();
        let (zip, pin) = zip_of(&d, &files);
        let (root, work) = (d.join("vise"), d.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        let e = install_zip(&zip, &work, &root, &pin, 1).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Inside("vise_core.dll".to_owned())));
        assert!(!root.exists(), "nothing was put anywhere");
        // A file the list does not mention at all is refused the same way.
        let mut files = bundle(&[]);
        let sums = files.iter_mut().find(|f| f.0 == "SHA256SUMS.txt").unwrap();
        sums.1 = String::from_utf8(sums.1.clone()).unwrap().lines().filter(|l| !l.ends_with("plugins/vise-vfs.asi")).map(|l| format!("{l}\n")).collect::<String>().into_bytes();
        let (zip, pin) = zip_of(&d, &files);
        let e = install_zip(&zip, &work, &root, &pin, 1).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Inside("plugins/vise-vfs.asi".to_owned())));
        assert!(!root.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_core_that_is_not_ours_or_a_file_changed_since_is_never_replaced() {
        let d = folder("foreign");
        let (zip, pin) = zip_of(&d, &bundle(&[]));
        let (root, work) = (d.join("vise"), d.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        // Someone else's VISE.
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("vise_core.dll"), "theirs").unwrap();
        assert_eq!(status_with(&root, &pin), Status::Foreign);
        let e = install_zip(&zip, &work, &root, &pin, 1).unwrap_err();
        assert!(matches!(e.downcast_ref::<Refused>(), Some(Refused::Foreign { .. })));
        assert_eq!(std::fs::read(root.join("vise_core.dll")).unwrap(), b"theirs");
        assert!(!root.join("plugins").exists() && !root.join(MARKER).exists());
        // Ours, then edited by hand.
        std::fs::remove_file(root.join("vise_core.dll")).unwrap();
        install_zip(&zip, &work, &root, &pin, 2).unwrap();
        std::fs::write(root.join("vise_core.dll"), "patched by someone").unwrap();
        assert_eq!(status_with(&root, &pin), Status::Changed("vise_core.dll".to_owned()));
        let e = install_zip(&zip, &work, &root, &pin, 3).unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>(), Some(&Refused::Foreign { dir: root.clone(), file: "vise_core.dll".to_owned() }));
        assert_eq!(std::fs::read(root.join("vise_core.dll")).unwrap(), b"patched by someone");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_update_keeps_the_old_files_and_the_users_own_and_the_plugins_where_they_were() {
        let d = folder("update");
        let (root, work) = (d.join("vise"), d.join("work"));
        std::fs::create_dir_all(&work).unwrap();
        let old = bundle(&[]);
        let (zip, pin) = zip_of(&d, &old);
        install_zip(&zip, &work, &root, &pin, 1).unwrap();
        // The layer switched the menu on; the person added a script, a setting file and a log exists.
        std::fs::rename(root.join("plugins/.disabled/vise-menu.asi"), root.join("plugins/vise-menu.asi")).unwrap();
        std::fs::write(root.join("plugins/vise-menu-settings.json"), "{\"theme\":2}").unwrap();
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        std::fs::write(root.join("scripts/mine.luau"), "print(1)").unwrap();
        std::fs::write(root.join("vise.log"), "log").unwrap();
        // A newer release (other bytes, so another zip hash).
        let mut newer = bundle(&[]);
        for f in &mut newer {
            if f.0 == "vise_core.dll" {
                f.1 = b"core v2".to_vec();
            }
            if f.0 == "plugins/vise-menu.asi" {
                f.1 = b"menu v2".to_vec();
            }
        }
        let sums: String = newer.iter().filter(|f| f.0 != "SHA256SUMS.txt").map(|(p, b)| format!("{}  {}\n", sha(b), p)).collect();
        newer.iter_mut().find(|f| f.0 == "SHA256SUMS.txt").unwrap().1 = sums.into_bytes();
        let d2 = folder("update2");
        let (zip2, pin2) = zip_of(&d2, &newer);
        assert_eq!(status_with(&root, &pin2), Status::Update(VERSION.to_owned()));
        let placed = install_zip(&zip2, &work, &root, &pin2, 9).unwrap();
        assert_eq!(placed, Placed::Updated(root.join("previous-9")));
        assert_eq!(std::fs::read(root.join("vise_core.dll")).unwrap(), b"core v2");
        // The menu stays on (in plugins), the others stay off; the person's own files are untouched.
        assert_eq!(std::fs::read(root.join("plugins/vise-menu.asi")).unwrap(), b"menu v2");
        assert!(!root.join("plugins/.disabled/vise-menu.asi").exists() && root.join("plugins/.disabled/vise-vfs.asi").is_file());
        assert_eq!(std::fs::read_to_string(root.join("plugins/vise-menu-settings.json")).unwrap(), "{\"theme\":2}");
        assert_eq!(std::fs::read_to_string(root.join("scripts/mine.luau")).unwrap(), "print(1)");
        assert_eq!(std::fs::read_to_string(root.join("vise.log")).unwrap(), "log");
        // What was replaced is kept.
        assert_eq!(std::fs::read(root.join("previous-9/vise_core.dll")).unwrap(), b"core");
        assert_eq!(std::fs::read(root.join("previous-9/plugins/vise-menu.asi")).unwrap(), b"menu");
        assert_eq!(status_with(&root, &pin2), Status::Installed(VERSION.to_owned()));
        let _ = std::fs::remove_dir_all(&d2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
