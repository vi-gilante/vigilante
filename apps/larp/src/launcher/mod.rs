//! The launcher: what `larp.exe` shows when it is started without a
//! command (or as `larp launcher`). A pre-game window that lists named
//! profiles, edits one's start settings, and starts the title with it.
//!
//! The design follows ReVictory's launcher (a profile list, an editor for
//! the choices, a launch button); the code is written for larp's own
//! settings model and shares none of theirs. See `profile.rs` for what a
//! profile is and how it reaches `settings.ini`, the menu file and
//! `controls.ini`, and `window.rs` for the window.

mod layout;
#[cfg(windows)]
mod heap;
pub mod profile;
mod theme;
#[cfg(windows)]
mod window;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use profile::{Applied, Profile};

/// The launcher's profile folder: `profiles` beside the binary.
pub fn profile_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join(profile::STORE_DIR))).unwrap_or_else(|| PathBuf::from(profile::STORE_DIR))
}

/// The three live files a title run reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Live {
    pub settings: PathBuf,
    pub menu: PathBuf,
    pub controls: PathBuf,
}

/// Where the live files of `title_exe` are: `settings.ini` and the menu
/// file beside the title's saves (as `larp run` finds them), `controls.ini`
/// where the layer looks for it.
pub fn live_files(title_exe: &Path) -> Result<Live> {
    let cfg = larp_core::Config::load()?;
    let dir = title_exe.parent().unwrap_or(Path::new("."));
    let manifest = std::fs::read_to_string(dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = larp_hle::runtime::Title::from_manifest(&manifest);
    let storage = cfg.data_subdir(&format!("{:08X}/storage", title.id))?;
    let settings = storage.with_file_name("settings.ini");
    Ok(Live { menu: settings.with_file_name("menu_style.ini"), settings, controls: controls_path() })
}

/// `controls.ini` as `larp-hle` looks for it: `LARP_CONTROLS_INI`, one
/// beside the Larp folder's root, one beside larp.exe, one in the current
/// folder; else the place beside larp.exe where it would be made.
fn controls_path() -> PathBuf {
    let mut places = Vec::new();
    if let Ok(p) = std::env::var("LARP_CONTROLS_INI")
        && !p.trim().is_empty()
    {
        places.push(PathBuf::from(p.trim()));
    }
    let exe = std::env::current_exe().ok();
    if let Some(root) = exe.as_deref().and_then(|e| e.parent()).and_then(|p| p.parent()) {
        places.push(root.join("controls.ini"));
        places.push(root.join("data").join("7952987A").join("controls.ini"));
    }
    let beside = exe.as_deref().and_then(|e| e.parent()).map(|b| b.join("controls.ini"));
    places.extend(beside.clone());
    if let Ok(cwd) = std::env::current_dir() {
        places.push(cwd.join("controls.ini"));
    }
    places.into_iter().find(|p| p.is_file()).or(beside).unwrap_or_else(|| PathBuf::from("controls.ini"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// Writes through a new file put in place, so a crash leaves the old text.
fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// A profile of what the live files hold now.
pub fn capture(name: &str, live: &Live) -> Profile {
    Profile::capture(name, &read(&live.settings), &read(&live.menu), &read(&live.controls))
}

/// Backs up each live file once (`<name>.launcher-backup`, never over an
/// older backup), then writes `profile` into the three files.
pub fn apply(profile: &Profile, live: &Live) -> Result<()> {
    let (s, m, c) = (read(&live.settings), read(&live.menu), read(&live.controls));
    let Applied { settings, menu, controls } = profile::apply(profile, &s, &m, &c);
    for (path, old, new) in [(&live.settings, &s, &settings), (&live.menu, &m, &menu), (&live.controls, &c, &controls)] {
        if old == new {
            continue;
        }
        if path.is_file() {
            let backup = path.with_extension("ini.launcher-backup");
            if !backup.exists() {
                let _ = std::fs::copy(path, &backup);
            }
        }
        write(path, new).with_context(|| format!("{} not written", path.display()))?;
    }
    Ok(())
}

/// The game folder: `LARP_GAME_DIR`, else `game-dir.txt` in the Larp folder
/// (the one above `bin`), as the package's scripts read it.
pub fn game_dir() -> Option<PathBuf> {
    if let Ok(cfg) = larp_core::Config::load()
        && let Some(d) = cfg.game_dir
    {
        return Some(d);
    }
    let exe = std::env::current_exe().ok()?;
    let root = exe.parent()?.parent()?;
    let text = std::fs::read_to_string(root.join("game-dir.txt")).ok()?;
    let line = text.lines().next()?.trim().trim_matches('"');
    (!line.is_empty()).then(|| PathBuf::from(line))
}

/// The title's executable in a game folder, if it is there.
pub fn title_in(dir: &Path) -> Option<PathBuf> {
    let p = dir.join("game_scarlett_master.exe");
    p.is_file().then_some(p)
}

/// Writes the profile into the live files and starts `larp run <title>
/// --execute` in a console of its own. Returns once it has started.
pub fn launch(profile: &Profile, title_exe: &Path) -> Result<()> {
    anyhow::ensure!(title_exe.is_file(), "the title is not there: {}", title_exe.display());
    let live = live_files(title_exe)?;
    apply(profile, &live)?;
    let me = std::env::current_exe().context("own path")?;
    let mut cmd = std::process::Command::new(me);
    cmd.arg("run").arg(title_exe).arg("--execute");
    if std::env::var_os("LARP_GAME_DIR").is_none()
        && let Some(d) = game_dir()
    {
        cmd.env("LARP_GAME_DIR", d);
    }
    // As the package's launch.ps1 starts it: from the Larp folder (the one above `bin`), not from
    // the game's folder (a process started with that as its folder failed with "the request is
    // not supported"), with the cache, data and upscaler folders beside it, and the output in
    // logs\play.log.
    let bin = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf));
    let root = bin.as_deref().and_then(Path::parent).map(Path::to_path_buf);
    if let Some(root) = &root {
        for (var, sub) in [("LARP_CACHE_DIR", "cache"), ("LARP_DATA_DIR", "data")] {
            if std::env::var_os(var).is_none() {
                cmd.env(var, root.join(sub));
            }
        }
        if let Some(bin) = &bin {
            for (var, sub) in [("LARP_DLSS_PATH", "dlss"), ("LARP_FSR_PATH", "fsr")] {
                if std::env::var_os(var).is_none() {
                    cmd.env(var, bin.join(sub));
                }
            }
        }
        cmd.current_dir(root);
        let logs = root.join("logs");
        if std::fs::create_dir_all(&logs).is_ok()
            && let (Ok(out), Ok(err)) = (std::fs::File::create(logs.join("play.log")), std::fs::File::create(logs.join("play.log.err")))
        {
            cmd.stdout(out).stderr(err);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().context("larp run not started")?;
    Ok(())
}

/// Opens the launcher window; returns when it is closed.
pub fn run() -> Result<()> {
    #[cfg(windows)]
    {
        window::run()
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("the launcher window is for Windows")
    }
}
