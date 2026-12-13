//! The launcher: what `vigilante.exe` shows when it is started without a
//! command (or as `vigilante launcher`). A pre-game window that lists named
//! profiles, edits one's start settings, and starts the title with it.
//!
//! The design follows ReVictory's launcher (a profile list, an editor for
//! the choices, a launch button); the code is written for VIgilante's own
//! settings model and shares none of theirs. See `profile.rs` for what a
//! profile is and how it reaches `settings.ini`, the menu file and
//! `controls.ini`, and `window.rs` for the window.

mod detect;
mod envvars;
mod i18n;
mod layout;
mod mfg;
mod migrate;
pub mod setup;
#[cfg(windows)]
mod heap;
#[cfg(windows)]
mod logview;
pub(crate) mod modlist;
mod scroll;
mod textfield;
mod vcredist;
#[cfg(windows)]
mod driver;
#[cfg(windows)]
mod trust;
pub mod profile;
pub mod http;
pub mod saves;
pub mod sessions;
mod theme;
pub mod update;
mod signature;
mod unzip;
pub(crate) mod vise_install;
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
/// file beside the title's saves (as `vigilante run` finds them), `controls.ini`
/// where the layer looks for it.
pub fn live_files(title_exe: &Path) -> Result<Live> {
    let dir = title_exe.parent().unwrap_or(Path::new("."));
    let manifest = std::fs::read_to_string(dir.join("MicrosoftGame.config")).unwrap_or_default();
    let title = vg_hle::runtime::Title::from_manifest(&manifest);
    // The saves folder as chosen on the Setup page (else the environment, else beside the VIgilante home).
    let storage = paths().data.join(format!("{:08X}/storage", title.id));
    std::fs::create_dir_all(&storage).with_context(|| format!("creating {}", storage.display()))?;
    let settings = storage.with_file_name("settings.ini");
    Ok(Live { menu: settings.with_file_name("menu_style.ini"), settings, controls: controls_path() })
}

/// `controls.ini` as `vg-hle` looks for it: `VIGILANTE_CONTROLS_INI`, one
/// beside the VIgilante folder's root, one beside vigilante.exe, one in the current
/// folder; else the place beside vigilante.exe where it would be made.
fn controls_path() -> PathBuf {
    let mut places = Vec::new();
    if let Ok(p) = std::env::var("VIGILANTE_CONTROLS_INI")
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

/// The game folder: `VIGILANTE_GAME_DIR`, else `game-dir.txt` in the VIgilante folder
/// (the one above `bin`), as the package's scripts read it.
pub fn game_dir() -> Option<PathBuf> {
    if let Ok(cfg) = vg_core::Config::load()
        && let Some(d) = cfg.game_dir
    {
        return Some(d);
    }
    let text = std::fs::read_to_string(paths().home.join("game-dir.txt")).ok()?;
    let line = text.lines().next()?.trim().trim_matches('"');
    (!line.is_empty()).then(|| PathBuf::from(line))
}

/// The folder `vigilante.exe` is in.
pub fn bin_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// The folders as chosen on the Setup page (see `setup::Paths`).
/// The card the user chose in the title bar, kept in `launcher-gpu.txt` in the VIgilante home: the name
/// of an adapter (empty is the card Windows prefers). A machine's choice, not a profile's.
pub fn gpu_choice() -> String {
    std::fs::read_to_string(paths().home.join("launcher-gpu.txt")).map(|t| t.trim().to_owned()).unwrap_or_default()
}

/// Saves the choice (empty removes it).
pub fn set_gpu_choice(name: &str) -> std::io::Result<()> {
    let file = paths().home.join("launcher-gpu.txt");
    if name.trim().is_empty() {
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    std::fs::write(file, format!("{}\n", name.trim()))
}

pub fn paths() -> setup::Paths {
    setup::Paths::load(&bin_dir())
}

/// What the launcher is opened for when the game is started without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start {
    /// The title's executable from the run command.
    pub title: PathBuf,
    /// Every other argument of the run command, as given (flags and the
    /// title's own after `--`).
    pub args: Vec<String>,
}

const VALUE_FLAGS: [&str; 4] = ["--unimplemented", "--console", "--stream-budget", "--card-budget"];

fn flag_name(a: &str) -> &str {
    a.split('=').next().unwrap_or(a)
}

/// Whether `vigilante run` shows the launcher first: not when the launcher
/// started it (`from_launcher`: VIGILANTE_FROM_LAUNCHER set), not when it is
/// switched off (`opt`: VIGILANTE_LAUNCHER=0 / off / false / no, or the off
/// file), and only with a desktop to show it on.
pub fn should_show(from_launcher: Option<&str>, opt: Option<&str>, off_file: bool, desktop: bool) -> bool {
    let from = from_launcher.is_some_and(|v| !v.trim().is_empty() && v.trim() != "0");
    let off = opt.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"));
    !from && !off && !off_file && desktop
}

/// The run command's arguments without `run` and the title: `raw` is the
/// command line after the program name.
pub fn rest_args(raw: &[String], exe: &Path) -> Vec<String> {
    let at = raw.iter().position(|a| a == "run").map_or(0, |i| i + 1);
    let mut out: Vec<String> = raw[at.min(raw.len())..].to_vec();
    let stop = out.iter().position(|a| a == "--").unwrap_or(out.len());
    if let Some(i) = out[..stop].iter().position(|a| Path::new(a) == exe) {
        out.remove(i);
    }
    out
}

/// The command line of the run the launcher starts: `run <title>`, the
/// original arguments as they were (`--execute` added if missing), then what
/// the profile asks for in `extra` unless the original names that flag
/// already (the original wins), and the title's own arguments last.
pub fn run_args(exe: &Path, original: &[String], extra: &[String]) -> Vec<String> {
    let split = original.iter().position(|a| a == "--").unwrap_or(original.len());
    let (mut head, tail) = (original[..split].to_vec(), original[split..].to_vec());
    if !head.iter().any(|a| a == "--execute") {
        head.push("--execute".to_owned());
    }
    let mut i = 0;
    while i < extra.len() {
        let flag = flag_name(&extra[i]).to_owned();
        let n = if VALUE_FLAGS.contains(&flag.as_str()) && !extra[i].contains('=') { 2 } else { 1 };
        if !head.iter().any(|a| flag_name(a) == flag) {
            head.extend(extra[i..(i + n).min(extra.len())].iter().cloned());
        }
        i += n;
    }
    let mut out = vec!["run".to_owned(), exe.to_string_lossy().into_owned()];
    out.extend(head);
    out.extend(tail);
    out
}

/// The VIgilante folder: the one above `bin`.
pub fn vg_root() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent()?.parent().map(Path::to_path_buf)
}

const OFF_FILE: &str = "launcher-off.txt";

pub fn skip_file() -> Option<PathBuf> {
    vg_root().map(|r| r.join(OFF_FILE))
}

pub fn skipped() -> bool {
    skip_file().is_some_and(|f| f.is_file())
}

/// Writes or removes launcher-off.txt.
pub fn set_skipped(on: bool) -> std::io::Result<()> {
    let Some(f) = skip_file() else { return Ok(()) };
    if on {
        std::fs::write(f, "The launcher is skipped when the game is started. Delete this file, or tick the box on the launcher's PLAY page, to show it again.\n")
    } else if f.is_file() {
        std::fs::remove_file(f)
    } else {
        Ok(())
    }
}

const KEEP_FILE: &str = "launcher-keep-open.txt";

/// True when the launcher stays open while the game runs (to show its live log).
pub fn keep_open() -> bool {
    vg_root().is_some_and(|r| r.join(KEEP_FILE).is_file())
}

/// Writes or removes launcher-keep-open.txt.
pub fn set_keep_open(on: bool) -> std::io::Result<()> {
    let Some(f) = vg_root().map(|r| r.join(KEEP_FILE)) else { return Ok(()) };
    if on {
        std::fs::write(f, "The launcher stays open while the game runs and shows its log. Delete this file, or untick the box on the PLAY page, to close it at launch.\n")
    } else if f.is_file() {
        std::fs::remove_file(f)
    } else {
        Ok(())
    }
}

/// The folder name of a title's data (`<id:08X>`), from the MicrosoftGame.config beside its executable.
pub fn title_folder(title_exe: &Path) -> Option<String> {
    let dir = title_exe.parent()?;
    let manifest = std::fs::read_to_string(dir.join("MicrosoftGame.config")).ok()?;
    Some(format!("{:08X}", vg_hle::runtime::Title::from_manifest(&manifest).id))
}

#[cfg(windows)]
fn has_desktop() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS};
    // SAFETY: a plain query.
    unsafe { GetSystemMetrics(SM_CMONITORS) > 0 }
}

/// For `vigilante run <exe> --execute ...` started without the launcher: the
/// launcher's own window instead, or `None` to go on and run the title.
#[cfg(windows)]
pub fn before_run(exe: &Path) -> Option<Result<()>> {
    #[cfg(windows)]
    let desktop = has_desktop();
    if !should_show(std::env::var("VIGILANTE_FROM_LAUNCHER").ok().as_deref(), std::env::var("VIGILANTE_LAUNCHER").ok().as_deref(), skipped(), desktop) {
        return None;
    }
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let start = Start { title: exe.to_path_buf(), args: rest_args(&raw, exe) };
    Some(window::run(Some(start)))
}

/// The title's executable in a game folder, if it is there.
pub fn title_in(dir: &Path) -> Option<PathBuf> {
    let p = dir.join("game_scarlett_master.exe");
    p.is_file().then_some(p)
}

/// The file a running Server/Online server reads its console lines from (the PLAY page's command box
/// appends to it), or none when the game started is not a server.
pub(crate) static COMMAND_FILE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Writes the profile into the live files and starts `vigilante run <title>
/// --execute` in a console of its own. Returns once it has started.
pub fn launch(profile: &Profile, title_exe: &Path, original: Option<&[String]>) -> Result<std::process::Child> {
    launch_as(profile, title_exe, original, false)
}

/// `vigilante shaders precompile` with the profile's environment, in a console window of its own (its
/// progress shows there): the recorded pipelines of earlier runs compiled before the game starts,
/// so its start does not wait for them.
pub fn prewarm(profile: &Profile, title_exe: &Path, original: Option<&[String]>) -> Result<std::process::Child> {
    launch_as(profile, title_exe, original, true)
}

fn launch_as(profile: &Profile, title_exe: &Path, original: Option<&[String]>, prewarm: bool) -> Result<std::process::Child> {
    anyhow::ensure!(title_exe.is_file(), "the title is not there: {}", title_exe.display());
    let live = live_files(title_exe)?;
    apply(profile, &live)?;
    let me = std::env::current_exe().context("own path")?;
    let mut cmd = std::process::Command::new(me);
    // Started from the run command: its arguments as they were; else the plain run. Either way
    // the new process does not open the launcher again.
    match original {
        _ if prewarm => cmd.args(["shaders", "precompile"]),
        Some(orig) => cmd.args(run_args(title_exe, orig, &[])),
        None => cmd.arg("run").arg(title_exe).arg("--execute"),
    };
    cmd.env("VIGILANTE_FROM_LAUNCHER", "1");
    if std::env::var_os("VIGILANTE_GAME_DIR").is_none()
        && let Some(d) = original.and_then(|_| title_exe.parent().map(Path::to_path_buf)).or_else(game_dir)
    {
        cmd.env("VIGILANTE_GAME_DIR", d);
    }
    // As the package's launch.ps1 starts it: from the VIgilante folder (the one above `bin`), not from
    // the game's folder (a process started with that as its folder failed with "the request is
    // not supported"), with the cache, data and upscaler folders beside it, and the output in
    // logs\play.log.
    let bin = bin_dir();
    let chosen = paths();
    {
        let root = &chosen.home;
        // Paths::load already counts the environment, so these are the final values.
        for (var, dir) in chosen.env() {
            cmd.env(var, dir);
        }
        for (var, sub) in [("VIGILANTE_DLSS_PATH", "dlss"), ("VIGILANTE_FSR_PATH", "fsr")] {
            if std::env::var_os(var).is_none() {
                cmd.env(var, bin.join(sub));
            }
        }
        if root.is_dir() {
            cmd.current_dir(root);
        }
        // The game looks for the replacement shaders beside its executable. With vigilante.exe out of
        // the package's `bin`, name the VIgilante home's folders too; the game picks by its card.
        if let Ok(roots) = std::env::join_paths(shader_places(&bin, root).into_iter().skip(1)) {
            cmd.env("VIGILANTE_SHADER_ROOTS", roots);
        }
        let logs = chosen.logs();
        // A Server/Online server reads console lines from a file the PLAY page's command box appends to.
        if !prewarm {
            let server = profile.env.get("VIGILANTE_ONLINE").is_some_and(|v| v.trim().eq_ignore_ascii_case("server"));
            let file = server.then(|| logs.join("online-commands.txt"));
            if let Some(file) = &file {
                if std::env::var_os("VIGILANTE_ONLINE_COMMANDS").is_none() {
                    cmd.env("VIGILANTE_ONLINE_COMMANDS", file);
                }
            }
            *COMMAND_FILE.lock().unwrap_or_else(|e| e.into_inner()) = file;
        }
        // The run's profile log goes to the same `logs` folder as play.log.
        if std::env::var_os("VIGILANTE_LOGS_DIR").is_none() {
            cmd.env("VIGILANTE_LOGS_DIR", &logs);
        }
        if std::env::var_os("VIGILANTE_LIVE_FRAME_FILE").is_none() {
            cmd.env("VIGILANTE_LIVE_FRAME_FILE", logs.join("frames-live.csv"));
        }
        // The run's log gets a name the launcher knows, and the profile as it is now is kept under it
        // (`sessions\<log>.profile.ini`, for the SESSIONS page), so a later edit of the profile does
        // not change what a past session used. A start does not wait for the record.
        if !prewarm
            && std::env::var_os("VIGILANTE_PROFILE_LOG_NAME").is_none()
            && !profile.env.get("VIGILANTE_PROFILE_LOG").is_some_and(|v| v.trim() == "0")
            && let Ok(now) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        {
            let name = sessions::log_name_at(now.as_secs() as i64);
            cmd.env("VIGILANTE_PROFILE_LOG_NAME", &name);
            let _ = sessions::write_record(&root.join("sessions"), &name, profile, env!("CARGO_PKG_VERSION"));
        }
        if !prewarm
            && std::fs::create_dir_all(&logs).is_ok()
            && let (Ok(out), Ok(err)) = (std::fs::File::create(logs.join("play.log")), std::fs::File::create(logs.join("play.log.err")))
        {
            cmd.stdout(out).stderr(err);
        }
        // The pre-warm box reads the progress from the output.
        if prewarm {
            cmd.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    // The card chosen in the title bar; the profile's environment below can still say otherwise.
    let gpu = gpu_choice();
    if !gpu.is_empty() {
        cmd.env("VIGILANTE_GPU", &gpu);
    }
    // The profile's own environment (the ADVANCED page) goes last, so it has the final word.
    for (k, v) in &profile.env {
        if vg_core::envnames::is_ours(k) && !v.trim().is_empty() {
            cmd.env(k, v.trim());
        }
    }
    // A launcher has no console, so its standard input is not a handle the child can take: give
    // the game none. If Windows still refuses ("the request is not supported", os error 50) with
    // the VIgilante folder as its folder, start it once more from the folder of vigilante.exe's own.
    cmd.stdin(std::process::Stdio::null());
    match cmd.spawn() {
        Ok(child) => Ok(child),
        Err(first) => {
            let _ = cmd.current_dir(&bin);
            cmd.spawn().with_context(|| format!("vigilante run not started: {first} (and again from {}: it failed too)", bin.display()))
        }
    }
}

/// Where replacement shaders may be: beside vigilante.exe, `<home>\bin`, `<home>`, or the `bin`
/// beside the executable's folder.
pub fn shader_places(bin: &Path, home: &Path) -> Vec<PathBuf> {
    let mut places = vec![bin.to_path_buf(), home.join("bin"), home.to_path_buf()];
    places.extend(bin.parent().map(|d| d.join("bin")));
    places
}

/// The last lines of the run's error output (what a game that stopped at once said).
pub fn run_error_tail(logs: &Path) -> String {
    let text = std::fs::read_to_string(logs.join("play.log.err")).unwrap_or_default();
    // Strip the colour codes of the log lines.
    let mut clean = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            clean.push(c);
        }
    }
    let lines: Vec<&str> = clean.lines().filter(|l| !l.trim().is_empty()).collect();
    let keep: Vec<&str> = lines.iter().rev().take(6).rev().copied().collect();
    keep.join("\n")
}

/// Opens the launcher window; returns when it is closed.
pub fn run() -> Result<()> {
    // The copy an update set aside is no longer needed.
    update::cleanup();
    #[cfg(windows)]
    {
        window::run(None)
    }
    #[cfg(not(windows))]
    {
        anyhow::bail!("the launcher window is for Windows")
    }
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn shader_replace_is_looked_for_in_the_homes_bin_when_larp_is_out_of_it() {
        let places = shader_places(Path::new("C:/Downloads"), Path::new("C:/Larp"));
        assert_eq!(places[0], Path::new("C:/Downloads"));
        assert!(places.contains(&PathBuf::from("C:/Larp/bin")));
    }

    #[test]
    fn the_launcher_shows_unless_something_says_not() {
        assert!(should_show(None, None, false, true));
        assert!(should_show(Some(""), Some("1"), false, true));
        assert!(!should_show(Some("1"), None, false, true));
        assert!(!should_show(None, Some("0"), false, true));
        assert!(!should_show(None, Some("Off"), false, true));
        assert!(!should_show(None, None, true, true));
        assert!(!should_show(None, None, false, false));
        assert!(should_show(Some("0"), None, false, true));
    }

    #[test]
    fn the_run_command_gives_its_arguments_back() {
        let exe = Path::new("G:\\GTA6\\Game\\game_scarlett_master.exe");
        let raw = v(&["run", "G:\\GTA6\\Game\\game_scarlett_master.exe", "--execute", "--console", "series-s", "--", "-windowed"]);
        assert_eq!(rest_args(&raw, exe), v(&["--execute", "--console", "series-s", "--", "-windowed"]));
        let raw = v(&["run", "--execute", "G:\\GTA6\\Game\\game_scarlett_master.exe", "--stream-budget", "4096"]);
        assert_eq!(rest_args(&raw, exe), v(&["--execute", "--stream-budget", "4096"]));
    }

    #[test]
    fn the_original_wins_and_the_title_arguments_stay_last() {
        let exe = Path::new("t.exe");
        let orig = v(&["--execute", "--console", "series-s", "--", "-x", "--console"]);
        let got = run_args(exe, &orig, &v(&["--console", "series-x", "--stream-budget", "3000", "--strict"]));
        assert_eq!(got, v(&["run", "t.exe", "--execute", "--console", "series-s", "--stream-budget", "3000", "--strict", "--", "-x", "--console"]));
        assert_eq!(run_args(exe, &[], &[]), v(&["run", "t.exe", "--execute"]));
        let eq = run_args(exe, &v(&["--stream-budget=2000"]), &v(&["--stream-budget", "3000"]));
        assert_eq!(eq, v(&["run", "t.exe", "--stream-budget=2000", "--execute"]));
    }
}
