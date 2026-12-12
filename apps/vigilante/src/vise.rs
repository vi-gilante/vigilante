//! VISE (VI Script Extender, MIT, by letilav0): a third-party mod loader, Luau scripting and trainer menu
//! that runs inside the game process. The option is `VIGILANTE_VISE=1` (read here as `VIGILANTE_VISE`), set per
//! profile on the launcher's MODS page; it is off unless set.
//!
//! VISE is **not** shipped with VIgilante. The launcher downloads one pinned release on a click
//! (`launcher/vise_install.rs`) into `%LOCALAPPDATA%\VIgilante\vise`. This file is the other half: with the
//! option on, load `vise_core.dll` from there before the title starts, the way `mods.rs` loads the other
//! DLLs, and call its `vise_core_bootstrap(root)`. VISE's own installer drops an `xinput1_4.dll` proxy
//! beside the exe whose only job is to do that call; we do it ourselves, so nothing is written beside
//! `vigilante.exe`, and the proxy is never used (`vise-mnk`, the one plugin that needs the proxy's
//! exports, is not installed: TrueKeys is our mouse and keyboard).
//!
//! What the core does after that is its own: it polls the process for the game image (size, timestamp
//! and the bytes at the script thread's address must be build 1.0.2.1's), detours the script thread and
//! loads the plugins in `<root>\plugins`. We say in the log whether that build check passed.
//! `VIGILANTE_VISE_MENU`, `_LUAU` and `_VFS` choose which plugins are in `plugins\`; the others wait in
//! `plugins\.disabled\`, which the core does not read.

use std::path::{Path, PathBuf};

/// One plugin file of the release that can be switched.
pub struct Plugin {
    /// File name, lower case.
    pub file: &'static str,
    /// Variable (read name) that switches it: `1` on, `0` off, unset: `default_on`.
    pub env: &'static str,
    pub default_on: bool,
}

/// The plugins the launcher installs. `vise-mnk.asi` (mouse and keyboard) is left out on purpose: it needs
/// VISE's `xinput1_4.dll` proxy, and TrueKeys does its job.
pub const PLUGINS: [Plugin; 3] = [
    Plugin { file: "vise-menu.asi", env: "VIGILANTE_VISE_MENU", default_on: true },
    Plugin { file: "vise-luau.asi", env: "VIGILANTE_VISE_LUAU", default_on: true },
    Plugin { file: "vise-vfs.asi", env: "VIGILANTE_VISE_VFS", default_on: false },
];

/// The folder VISE lives in: `%LOCALAPPDATA%\VIgilante\vise`. Per user, needs no administrator rights,
/// shared by every profile (a profile only says on or off and which plugins), and outside the program's
/// folder so replacing or moving `vigilante.exe` leaves it alone.
pub fn root(local: Option<&Path>) -> Option<PathBuf> {
    local.map(|l| l.join("VIgilante").join("vise"))
}

pub fn local_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn core_dll(root: &Path) -> PathBuf {
    root.join("vise_core.dll")
}

/// Whether `p` is on, given a way to read a variable.
pub fn plugin_on(p: &Plugin, get: &dyn Fn(&str) -> Option<String>) -> bool {
    match get(p.env).as_deref().map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => p.default_on,
    }
}

/// The files of the plugins that are on.
pub fn wanted(get: &dyn Fn(&str) -> Option<String>) -> Vec<&'static str> {
    PLUGINS.iter().filter(|p| plugin_on(p, get)).map(|p| p.file).collect()
}

/// What [`sync_plugins`] did, for the log.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Synced {
    pub enabled: Vec<&'static str>,
    pub disabled: Vec<&'static str>,
    /// Wanted but in neither folder.
    pub missing: Vec<&'static str>,
    /// Both folders hold it: nothing was moved.
    pub twice: Vec<&'static str>,
    /// `.asi` files in `plugins\` that are not ours: the core loads them too.
    pub foreign: Vec<String>,
}

/// Puts the wanted plugins in `<root>\plugins` and the others in `<root>\plugins\.disabled`. Only files
/// of the release's own names are moved (renamed within the folder; nothing is copied or deleted).
pub fn sync_plugins(root: &Path, wanted: &[&str]) -> std::io::Result<Synced> {
    let (on_dir, off_dir) = (root.join("plugins"), root.join("plugins").join(".disabled"));
    let mut done = Synced::default();
    for p in &PLUGINS {
        let (on, off) = (on_dir.join(p.file), off_dir.join(p.file));
        if wanted.contains(&p.file) {
            match (on.is_file(), off.is_file()) {
                (true, _) => {}
                (false, true) => {
                    std::fs::rename(&off, &on)?;
                    done.enabled.push(p.file);
                }
                (false, false) => done.missing.push(p.file),
            }
        } else {
            match (on.is_file(), off.is_file()) {
                (true, true) => done.twice.push(p.file),
                (true, false) => {
                    std::fs::create_dir_all(&off_dir)?;
                    std::fs::rename(&on, &off)?;
                    done.disabled.push(p.file);
                }
                _ => {}
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(&on_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".asi") && !PLUGINS.iter().any(|p| p.file == name) && e.path().is_file() {
                done.foreign.push(name);
            }
        }
        done.foreign.sort();
    }
    Ok(done)
}

/// `VIGILANTE_VISE` (as `VIGILANTE_VISE`) is `1`, read through `get`.
pub fn enabled_in(get: &dyn Fn(&str) -> Option<String>) -> bool {
    get("VIGILANTE_VISE").is_some_and(|v| v.trim() == "1")
}

pub fn enabled() -> bool {
    enabled_in(&|n| std::env::var(n).ok())
}

/// The core's own status record, as `vise_core_get_status` fills it (`core_runtime.h`: 40 bytes).
#[repr(C)]
#[derive(Default, Clone, Copy, Debug)]
pub struct CoreStatus {
    pub size: u32,
    /// 0 stopped, 1 waiting for the game image, 2 active, 3 failed.
    pub state: i32,
    pub loaded_plugins: u32,
    pub failed_plugins: u32,
    /// Non-zero once the build check passed: where the matched game image is.
    pub matched_image_base: u64,
    /// Script ticks the core has run.
    pub tick_count: u64,
    pub luau_watch_active: u32,
    pub reserved: u32,
}

pub fn state_name(state: i32) -> &'static str {
    match state {
        0 => "stopped",
        1 => "waiting for the game image",
        2 => "active",
        3 => "failed",
        _ => "unknown",
    }
}

/// What the log says after a poll of the core, for a state not logged yet; `None` while nothing new.
pub fn describe(s: &CoreStatus, last_state: i32) -> Option<String> {
    if s.state == last_state {
        return None;
    }
    Some(match s.state {
        2 => format!(
            "VISE build check: matched build 1.0.2.1 (game image at {:#x}); {} plugin(s) loaded, {} failed",
            s.matched_image_base, s.loaded_plugins, s.failed_plugins
        ),
        3 => "VISE build check: the core failed to start (see vise.log in the VISE folder)".to_owned(),
        n => format!("VISE core: {}", state_name(n)),
    })
}

#[cfg(windows)]
mod live {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    fn wide(p: &Path) -> Vec<u16> {
        p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    type Bootstrap = unsafe extern "C" fn(*const u16) -> i32;
    type GetStatus = unsafe extern "C" fn(*mut CoreStatus) -> i32;

    /// Loads the core and starts it. The core's `DllMain` does nothing; `vise_core_bootstrap` starts
    /// its own thread that waits for the game image.
    pub fn start(root: &Path) -> Result<GetStatus, String> {
        let core = core_dll(root);
        let path = wide(&core);
        // SAFETY: NUL-terminated absolute path; the DLL's own entry point only records its module.
        let module = unsafe { LoadLibraryW(path.as_ptr()) };
        if module.is_null() {
            return Err(format!("{} did not load (Windows error {})", core.display(), std::io::Error::last_os_error().raw_os_error().unwrap_or(0)));
        }
        // SAFETY: NUL-terminated export names; the signatures are `core_runtime.h`'s.
        let (boot, status) = unsafe { (GetProcAddress(module, c"vise_core_bootstrap".as_ptr().cast()), GetProcAddress(module, c"vise_core_get_status".as_ptr().cast())) };
        let (Some(boot), Some(status)) = (boot, status) else {
            return Err("vise_core.dll does not export vise_core_bootstrap / vise_core_get_status: not a VISE core this program knows".to_owned());
        };
        // SAFETY: the exports checked above, called as `core_runtime.h` declares them (`int __cdecl(const wchar_t*)`).
        let boot: Bootstrap = unsafe { std::mem::transmute(boot) };
        // SAFETY: as above (`int __cdecl(vise_core_status_info_t*)`).
        let status: GetStatus = unsafe { std::mem::transmute(status) };
        let root_w = wide(root);
        // SAFETY: a NUL-terminated folder path that outlives the call.
        if unsafe { boot(root_w.as_ptr()) } == 0 {
            return Err("vise_core_bootstrap refused to start (its log is vise.log in the VISE folder)".to_owned());
        }
        Ok(status)
    }

    /// Polls the core's status on a thread of its own: says each change, and after the build matched, how
    /// many script ticks it has run a minute later (zero means the core runs but never gets its tick).
    pub fn watch(status: GetStatus) {
        let spawned = std::thread::Builder::new().name("vise-watch".into()).spawn(move || {
            let (mut last, mut waited, mut matched_at) = (-1i32, 0u32, None::<u32>);
            while waited < 900 {
                std::thread::sleep(std::time::Duration::from_secs(1));
                waited += 1;
                let mut s = CoreStatus { size: size_of::<CoreStatus>() as u32, ..Default::default() };
                // SAFETY: `s` is the 40-byte record with its size set, as the export requires.
                if unsafe { status(&mut s) } == 0 {
                    continue;
                }
                if let Some(text) = describe(&s, last) {
                    tracing::info!("{text}");
                    println!("{text}");
                }
                last = s.state;
                if s.state == 2 && matched_at.is_none() {
                    matched_at = Some(waited);
                }
                if let Some(at) = matched_at.filter(|at| waited >= at + 60) {
                    let line = if s.tick_count > 0 {
                        format!("VISE script ticks: {} in the minute after the build matched", s.tick_count)
                    } else {
                        "VISE script ticks: none in the minute after the build matched; the core runs but its plugins get no tick (see vise.log in the VISE folder)".to_owned()
                    };
                    tracing::info!(at, "{line}");
                    println!("{line}");
                    return;
                }
                if s.state == 3 {
                    return;
                }
            }
            if last == 1 {
                let line = "VISE build check: the game image was not found in 15 minutes (this needs build 1.0.2.1)";
                tracing::warn!("{line}");
                println!("{line}");
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("VISE: its status was not watched: {e}");
        }
    }
}

/// Loads VISE when the option is on. Called with the other mods, before the title starts. Never fatal:
/// a missing file is a log line and a message, and the game starts without it.
#[cfg(windows)]
pub fn load() {
    if !enabled() {
        return;
    }
    let Some(root) = root(local_dir().as_deref()) else {
        tracing::warn!("VIGILANTE_VISE=1 is set, but %LOCALAPPDATA% is not: VISE was not loaded");
        return;
    };
    if !core_dll(&root).is_file() {
        tracing::warn!(root = %root.display(), "VIGILANTE_VISE=1 is set, but VISE is not installed there; the launcher's MODS page (VISE) downloads it");
        eprintln!("VISE is on but not installed ({}): starting without it. The launcher's MODS page downloads it.", root.display());
        return;
    }
    let env = |name: &str| std::env::var(name).ok();
    let want = wanted(&env);
    match sync_plugins(&root, &want) {
        Ok(s) => {
            tracing::info!(on = ?want, enabled = ?s.enabled, disabled = ?s.disabled, "VISE plugins");
            for f in &s.missing {
                tracing::warn!("VISE plugin {f} is wanted but not in {}\\plugins: reinstall VISE from the MODS page", root.display());
            }
            for f in &s.twice {
                tracing::warn!("VISE plugin {f} is in plugins\\ and plugins\\.disabled\\: left as it is");
            }
            for f in &s.foreign {
                tracing::warn!("VISE loads {f} too: it is in {}\\plugins and was not installed by VIgilante", root.display());
            }
        }
        Err(e) => tracing::warn!("VISE plugins were not sorted: {e}"),
    }
    if std::env::var("VIGILANTE_KEROSENE").is_ok_and(|v| v.trim() == "1") {
        tracing::warn!("VISE and Kerosene are both on: each hooks the game's script thread; if the game misbehaves, switch one off");
    }
    match live::start(&root) {
        Ok(status) => {
            tracing::info!(root = %root.display(), "VISE loaded");
            println!("VISE loaded ({}). F4 or Insert opens its menu once the game is running.", root.display());
            live::watch(status);
        }
        Err(e) => {
            tracing::warn!("VISE did not load: {e}");
            eprintln!("VISE did not load: {e}. Running without it.");
        }
    }
}

#[cfg(not(windows))]
pub fn load() {}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vig-vise-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn it_lives_under_the_local_app_data_folder_and_nowhere_else() {
        assert_eq!(root(Some(Path::new("C:/Users/x/AppData/Local"))), Some(PathBuf::from("C:/Users/x/AppData/Local/VIgilante/vise")));
        assert_eq!(root(None), None);
    }

    #[test]
    fn the_menu_and_scripts_are_on_and_the_file_overrides_are_off_until_asked() {
        let none = |_: &str| None;
        assert_eq!(wanted(&none), ["vise-menu.asi", "vise-luau.asi"]);
        let env = |n: &str| match n {
            "VIGILANTE_VISE_MENU" => Some("0".to_owned()),
            "VIGILANTE_VISE_VFS" => Some(" 1 ".to_owned()),
            "VIGILANTE_VISE_LUAU" => Some("garbage".to_owned()),
            _ => None,
        };
        assert_eq!(wanted(&env), ["vise-luau.asi", "vise-vfs.asi"]);
        // The mouse and keyboard plugin is never one of ours: it needs the proxy.
        assert!(PLUGINS.iter().all(|p| p.file != "vise-mnk.asi"));
    }

    #[test]
    fn the_plugins_move_between_the_two_folders_and_nothing_else_is_touched() {
        let root = folder("sync");
        let (on, off) = (root.join("plugins"), root.join("plugins").join(".disabled"));
        std::fs::create_dir_all(&off).unwrap();
        for f in ["vise-menu.asi", "vise-luau.asi", "vise-vfs.asi"] {
            std::fs::write(off.join(f), f).unwrap();
        }
        std::fs::write(on.join("menu-settings.json"), "{}").unwrap();
        std::fs::write(on.join("Their.ASI"), "x").unwrap();
        let first = sync_plugins(&root, &["vise-menu.asi", "vise-luau.asi"]).unwrap();
        assert_eq!(first.enabled, ["vise-menu.asi", "vise-luau.asi"]);
        assert!(first.disabled.is_empty() && first.missing.is_empty() && first.twice.is_empty());
        assert_eq!(first.foreign, ["their.asi"]);
        assert!(on.join("vise-menu.asi").is_file() && !off.join("vise-menu.asi").exists() && off.join("vise-vfs.asi").is_file());
        // A second run changes nothing, and the settings file stays where it was.
        let again = sync_plugins(&root, &["vise-menu.asi", "vise-luau.asi"]).unwrap();
        assert!(again.enabled.is_empty() && again.disabled.is_empty());
        assert!(on.join("menu-settings.json").is_file());
        // Switching a plugin off moves it back, bytes intact.
        let off_now = sync_plugins(&root, &["vise-luau.asi"]).unwrap();
        assert_eq!(off_now.disabled, ["vise-menu.asi"]);
        assert_eq!(std::fs::read(off.join("vise-menu.asi")).unwrap(), b"vise-menu.asi");
        // Wanted but absent is said, not invented; in both folders is left alone.
        std::fs::remove_file(off.join("vise-vfs.asi")).unwrap();
        let gone = sync_plugins(&root, &["vise-luau.asi", "vise-vfs.asi"]).unwrap();
        assert_eq!(gone.missing, ["vise-vfs.asi"]);
        std::fs::write(on.join("vise-menu.asi"), "again").unwrap();
        let twice = sync_plugins(&root, &["vise-luau.asi"]).unwrap();
        assert_eq!(twice.twice, ["vise-menu.asi"]);
        assert_eq!(std::fs::read(off.join("vise-menu.asi")).unwrap(), b"vise-menu.asi");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_core_status_record_is_the_cores_forty_bytes() {
        assert_eq!(size_of::<CoreStatus>(), 40);
        assert_eq!(std::mem::offset_of!(CoreStatus, matched_image_base), 16);
        assert_eq!(std::mem::offset_of!(CoreStatus, tick_count), 24);
    }

    #[test]
    fn each_new_state_is_said_once_and_the_match_names_the_build() {
        let s = CoreStatus { state: 1, ..Default::default() };
        assert_eq!(describe(&s, 1), None);
        assert_eq!(describe(&s, -1).as_deref(), Some("VISE core: waiting for the game image"));
        let m = CoreStatus { state: 2, matched_image_base: 0x1_4000_0000, loaded_plugins: 2, failed_plugins: 0, ..Default::default() };
        let text = describe(&m, 1).unwrap();
        assert!(text.contains("matched build 1.0.2.1") && text.contains("0x140000000") && text.contains("2 plugin(s) loaded, 0 failed"), "{text}");
        assert!(describe(&CoreStatus { state: 3, ..Default::default() }, 1).unwrap().contains("failed"));
    }
}
