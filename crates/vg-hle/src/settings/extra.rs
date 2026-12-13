//! The new look's rows for what the layer reads at its start from
//! elsewhere than the settings file: the start options kept in the menu's
//! own file (read by `vigilante run` before the title starts, the environment
//! and the command line going first), the mouse and camera lines of
//! `controls.ini` (read by `crate::modules::gameinput`), and NVIDIA's
//! shader heap (read at the start, set by `vigilante nv-profile` as
//! Administrator).

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use super::State;
use super::menu;
use crate::modules::gameinput::mnk;

/// Where a start option is kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Store {
    /// The menu's own file, by its key.
    Menu,
    /// `controls.ini`, by its key.
    Controls,
}

/// A row the layer takes at its next start.
pub(super) struct Start {
    pub(super) key: &'static str,
    pub(super) store: Store,
    /// Its values as kept and the message key of each one's name (or the
    /// name itself when it has no key); the first is the default.
    pub(super) values: &'static [(&'static str, &'static str)],
    /// The variable or option of the command line that goes first.
    pub(super) first: Option<&'static str>,
}

const OFF_ON: &[(&str, &str)] = &[("0", "menu.choice.off"), ("1", "menu.choice.on")];
const ON_OFF: &[(&str, &str)] = &[("1", "menu.choice.on"), ("0", "menu.choice.off")];

/// Every start option, by its key in `LAYOUT` (`+key`).
pub(super) const STARTS: &[Start] = &[
    Start { key: "vehicle_auto_center", store: Store::Controls, values: ON_OFF, first: Some("VIGILANTE_VEHICLE_AUTO_CENTER") },
    Start {
        key: "sensitivity",
        store: Store::Controls,
        values: &[("0.1", "0.1"), ("0.15", "0.15"), ("0.2", "0.2"), ("0.25", "0.25"), ("0.3", "0.3"), ("0.4", "0.4"), ("0.5", "0.5"), ("0.6", "0.6"), ("0.7", "0.7"), ("0.8", "0.8"), ("0.9", "0.9"), ("1", "1"), ("1.25", "1.25"), ("1.5", "1.5"), ("1.75", "1.75"), ("2", "2"), ("2.5", "2.5"), ("3", "3"), ("3.5", "3.5"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"), ("10", "10")],
        first: Some("VIGILANTE_MOUSE_SENS"),
    },
    Start {
        key: "aim_sensitivity",
        store: Store::Controls,
        values: &[("0.1", "0.1"), ("0.15", "0.15"), ("0.2", "0.2"), ("0.25", "0.25"), ("0.3", "0.3"), ("0.4", "0.4"), ("0.5", "0.5"), ("0.6", "0.6"), ("0.7", "0.7"), ("0.8", "0.8"), ("0.9", "0.9"), ("1", "1"), ("1.25", "1.25"), ("1.5", "1.5"), ("1.75", "1.75"), ("2", "2"), ("2.5", "2.5"), ("3", "3"), ("3.5", "3.5"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"), ("10", "10")],
        first: None,
    },
    Start { key: "invert_y", store: Store::Controls, values: OFF_ON, first: Some("VIGILANTE_MOUSE_INVERT_Y") },
    Start { key: "keyboard_driving", store: Store::Controls, values: ON_OFF, first: Some("VIGILANTE_KEYBOARD_DRIVING") },
    Start { key: "wheel_invert", store: Store::Controls, values: OFF_ON, first: Some("VIGILANTE_WHEEL_SCROLL_INVERT") },
    Start {
        key: "prompts",
        store: Store::Menu,
        values: &[("auto", "menu.choice.auto"), ("xbox", "Xbox"), ("playstation", "PlayStation"), ("keys", "look.prompts.keys")],
        first: Some("VIGILANTE_PROMPTS"),
    },
    Start { key: "ds_triggers", store: Store::Menu, values: OFF_ON, first: Some("VIGILANTE_DS_TRIGGERS") },
    Start { key: "mfg_unlocker", store: Store::Menu, values: OFF_ON, first: Some("VIGILANTE_MFG_UNLOCKER") },
    Start { key: "wordmark", store: Store::Menu, values: OFF_ON, first: Some("VIGILANTE_WORDMARK") },
    Start { key: "perf_overlay", store: Store::Menu, values: ON_OFF, first: Some("VIGILANTE_PERF_OVERLAY") },
    Start { key: "live_frame_log", store: Store::Menu, values: OFF_ON, first: Some("VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME") },
    Start { key: "advisor", store: Store::Menu, values: ON_OFF, first: Some("VIGILANTE_NO_ADVISOR") },
    Start {
        key: "display_mode",
        store: Store::Menu,
        values: &[("windowed", "look.display.windowed"), ("borderless", "look.display.borderless")],
        first: Some("VIGILANTE_DISPLAY_MODE"),
    },
    Start { key: "stretch", store: Store::Menu, values: OFF_ON, first: Some("VIGILANTE_STRETCH") },
    Start {
        key: "stream_budget",
        store: Store::Menu,
        values: &[("", "menu.value.default"), ("2000", "2000 MB"), ("2500", "2500 MB"), ("3000", "3000 MB"), ("4000", "4000 MB"), ("5000", "5000 MB"), ("6000", "6000 MB")],
        first: Some("--stream-budget"),
    },
    Start {
        key: "card_budget",
        store: Store::Menu,
        values: &[("", "menu.value.default"), ("4096", "4096 MB"), ("6144", "6144 MB"), ("8192", "8192 MB"), ("10240", "10240 MB"), ("12288", "12288 MB")],
        first: Some("--card-budget"),
    },
];

pub(super) fn start(key: &str) -> Option<usize> {
    STARTS.iter().position(|s| s.key == key)
}

/// A value's name as shown.
pub(super) fn name(text: &'static str) -> &'static str {
    vg_core::i18n::lookup(text).unwrap_or(text)
}

/// The `controls.ini` the layer reads: the first of its places that is
/// there (as `crate::modules::gameinput` looks), else one beside larp.exe.
fn controls_path() -> &'static PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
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
    })
}

pub(super) fn controls_value(key: &str) -> Option<String> {
    let text = std::fs::read_to_string(controls_path()).ok()?;
    text.lines().find_map(|l| {
        let t = l.split([';', '#']).next()?.trim();
        let (k, v) = t.split_once('=')?;
        k.trim().eq_ignore_ascii_case(key).then(|| v.trim().to_owned())
    })
}

/// `key = to` in `controls.ini`, its other lines kept.
pub(super) fn set_controls_value(key: &str, to: &str) -> std::io::Result<()> {
    let path = controls_path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            let k = l.split([';', '#']).next().unwrap_or("").split_once('=').map(|(k, _)| k.trim().to_owned());
            if k.is_some_and(|k| k.eq_ignore_ascii_case(key)) {
                found = true;
                format!("{key} = {to}")
            } else {
                l.to_owned()
            }
        })
        .collect();
    if !found {
        out.push(format!("{key} = {to}"));
    }
    std::fs::write(path, out.join("\r\n") + "\r\n")
}

/// The line of `key` taken out of `controls.ini` (the control has its default again).
pub(super) fn unset_controls_value(key: &str) -> std::io::Result<()> {
    let path = controls_path();
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(()) };
    let out: Vec<&str> = text
        .lines()
        .filter(|l| {
            let k = l.split([';', '#']).next().unwrap_or("").split_once('=').map(|(k, _)| k.trim());
            !k.is_some_and(|k| k.eq_ignore_ascii_case(key))
        })
        .collect();
    std::fs::write(path, out.join("\r\n") + "\r\n")
}

/// The index of a start option's value as kept (0, the default, when not kept).
pub(super) fn current(s: &State, i: usize) -> usize {
    let o = &STARTS[i];
    let kept = match o.store {
        Store::Menu => menu::value(s, o.key),
        // Without a line there, `bindings.ini`'s `InvertY` is what runs.
        Store::Controls => controls_value(o.key).or_else(|| {
            (o.key == "invert_y" && mnk::active())
                .then(|| mnk::aim_settings().is_some_and(|a| a.invert_y))
                .map(|on| u8::from(on).to_string())
        }),
    };
    // The sensitivities run from 0.1 to 10; unset, they stand at 1.
    let default = if o.key.ends_with("sensitivity") { o.values.iter().position(|(v, _)| *v == "1").unwrap_or(0) } else { 0 };
    kept.and_then(|k| o.values.iter().position(|(v, _)| *v == k)).unwrap_or(default)
}

/// Whether what goes first (the environment, the command line) fixes the option.
pub(super) fn fixed(i: usize) -> bool {
    match STARTS[i].first {
        Some(first) if first.starts_with("--") => std::env::args().any(|a| a == first || a.starts_with(&format!("{first}="))),
        Some(var) => std::env::var_os(var).is_some_and(|v| !v.is_empty()) && !SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).contains(&var),
        None => false,
    }
}

/// The variables `vigilante run` set from the menu's file (not fixed by the user).
static SET_BY_MENU: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Notes that `var` was set from the menu's file at the start.
pub fn set_by_menu(var: &'static str) {
    SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).push(var);
}

/// A start option set to its value `to` and kept.
pub(super) fn set(s: &mut State, i: usize, to: usize) {
    let o = &STARTS[i];
    let value = o.values[to].0;
    match o.store {
        Store::Menu => menu::set_value(s, o.key, (to != 0 && !value.is_empty()).then_some(value)),
        Store::Controls => {
            if let Err(e) = set_controls_value(o.key, value) {
                println!("settings       menu: controls.ini not written ({e})");
            }
            // Read again: the mouse takes it at once.
            crate::modules::gameinput::mouse::reload_config();
            println!("settings       menu: {} at once -> {}", o.key, name(o.values[to].1));
            return;
        }
    }
    if o.key == "wordmark" {
        vg_gpu::overlay::wordmark::set(value == "1");
        println!("settings       menu: wordmark at once -> {}", name(o.values[to].1));
        return;
    }
    if o.key == "display_mode" {
        // Also at once, as Alt+Enter does.
        let now = vg_gpu::set_borderless(value == "borderless");
        println!("settings       menu: display_mode -> {}{}", name(o.values[to].1), if now { "" } else { " at the next start" });
        return;
    }
    println!("settings       menu: {} at the next start -> {}", o.key, name(o.values[to].1));
}

// ---------------------------------------------------------------- restart

/// Starts VIgilante again with the same command line and ends this run. The
/// variables `vigilante run` set from the menu's file are left out, so the new
/// run reads that file again. False if the new run could not be started.
pub(super) fn restart() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut cmd = std::process::Command::new(exe);
    cmd.args(std::env::args_os().skip(1));
    for var in SET_BY_MENU.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        cmd.env_remove(var);
    }
    match cmd.spawn() {
        Ok(_) => {
            println!("settings       menu: restarting");
            std::process::exit(0);
        }
        Err(e) => {
            println!("settings       menu: restart not started ({e})");
            false
        }
    }
}

// ------------------------------------------------------------ shader heap

/// NVIDIA's shader heap for larp.exe as read at the start: none if it
/// could not be read (no NVIDIA driver), else the profile's size in MiB
/// (none: the driver's default, 512).
static HEAP: Mutex<Option<Option<u32>>> = Mutex::new(None);

/// The shader heap as `vigilante run` read it at the start.
pub fn shader_heap_is(read: Option<Option<u32>>) {
    *HEAP.lock().unwrap_or_else(|e| e.into_inner()) = read;
}

pub(super) fn heap() -> Option<Option<u32>> {
    *HEAP.lock().unwrap_or_else(|e| e.into_inner())
}

/// The sizes `vigilante nv-profile` sets.
pub(super) const HEAPS: [u32; 2] = [1024, 2048];

/// The heap's size asked of `vigilante nv-profile` in this run, if any.
static ASKED: Mutex<Option<u32>> = Mutex::new(None);

pub(super) fn asked() -> Option<u32> {
    *ASKED.lock().unwrap_or_else(|e| e.into_inner())
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut std::ffi::c_void,
        verb: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}

/// Runs `vigilante nv-profile --mb <mb>` as Administrator (Windows asks first)
/// for larp.exe and the title's executable. True if it was started.
pub(super) fn set_heap(mb: u32) -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let mut params = format!("nv-profile --mb {mb}");
    // `vigilante run <title exe> ...`: the title's executable by its name.
    if let Some(title) = std::env::args().nth(2).as_deref().and_then(|a| std::path::Path::new(a).file_name().map(|n| n.to_string_lossy().into_owned()))
        && title.to_ascii_lowercase().ends_with(".exe")
    {
        params.push_str(&format!(" --exe \"{title}\""));
    }
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (verb, file, params) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&params));
    // SAFETY: zero-ended strings that live through the call; no window.
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), 0) };
    let started = r > 32;
    if started {
        *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(mb);
    }
    println!("settings       menu: shader heap {mb} MiB {}", if started { "asked as Administrator" } else { "not asked (refused)" });
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_start_option_has_a_default_first_and_distinct_values() {
        for o in STARTS {
            let mut seen: Vec<&str> = Vec::new();
            for (v, _) in o.values {
                assert!(!seen.contains(v), "{}: {v} twice", o.key);
                seen.push(v);
            }
        }
    }

    /// The overlay is on and the bare label is off when nothing is chosen: the first value of each is its default.
    #[test]
    fn the_overlay_is_on_and_the_label_off_by_default() {
        let first = |key: &str| STARTS.iter().find(|o| o.key == key).map(|o| o.values[0].0);
        assert_eq!(first("perf_overlay"), Some("1"));
        assert_eq!(first("wordmark"), Some("0"));
    }
}
