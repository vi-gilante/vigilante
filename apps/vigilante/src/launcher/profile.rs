//! Launcher profiles: a named set of the values VIgilante keeps in its three
//! files, saved as one ini beside the binary and written into those files
//! when the title is started with it.
//!
//! A profile holds only what differs from the default: a key that is not
//! in it is at its default, and applying the profile puts that key back to
//! its default in the live files too, so what runs is exactly the profile.
//!
//! * `[settings]`: keys of `vg_game::settings::SETTINGS`, the values as
//!   `settings.ini` has them (the choice's text) -> `settings.ini`.
//! * `[menu]`: the start options and the console of the F1 menu ->
//!   `menu_style.ini` beside `settings.ini`.
//! * `[controls]`: mouse and key lines -> `controls.ini`.
//!
//! A profile can be **derived**: `base = <profile name>` in its `[profile]` section. Its file then holds only
//! what it overrides; a key the base has and it does not is `key = @default` (back to the default). The
//! launcher keeps every profile in memory as its *effective* values (the base chain applied), so the rest of the
//! code never sees the difference; [`ProfileStore::save`] writes the overrides again.
//!
//! The file formats are the layer's own and are left as they are: this
//! module only edits lines, keeping every comment and unknown key.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use vg_game::settings::{Page, SETTINGS};

/// The folder of profiles, beside the binary.
pub const STORE_DIR: &str = "profiles";

/// Where a start option is kept (as `vg_hle::settings::extra::Store`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Store {
    Menu,
    Controls,
}

/// A start option the launcher offers. Mirrors the F1 menu's `STARTS`
/// (`vg-hle` keeps that table private), with the labels in English.
pub struct Start {
    pub key: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    pub store: Store,
    /// Value as kept and its label; the first is the default.
    pub values: &'static [(&'static str, &'static str)],
}

const OFF_ON: &[(&str, &str)] = &[("0", "off"), ("1", "on")];
const ON_OFF: &[(&str, &str)] = &[("1", "on"), ("0", "off")];

/// The console choice, the start options and the controls, in the order
/// the launcher shows them.
pub const STARTS: &[Start] = &[
    Start {
        key: "console",
        label: "Console",
        about: "The console the title sees: Series X (16 GB, the title's best settings) or Series S (10 GB, lighter).",
        store: Store::Menu,
        values: &[("", "default (as last chosen)"), ("series-x", "Series X"), ("series-s", "Series S")],
    },
    Start {
        key: "display_mode",
        label: "Display mode",
        about: "Window style of the title.",
        store: Store::Menu,
        values: &[("windowed", "windowed"), ("borderless", "borderless")],
    },
    Start { key: "stretch", label: "Stretch to window", about: "Stretch the picture over the whole window.", store: Store::Menu, values: OFF_ON },
    Start {
        key: "prompts",
        label: "Button prompts",
        about: "Which button glyphs the title shows.",
        store: Store::Menu,
        values: &[("auto", "auto"), ("xbox", "Xbox"), ("playstation", "PlayStation"), ("keys", "keyboard keys")],
    },
    Start { key: "ds_triggers", label: "DualSense triggers", about: "Adaptive trigger effects on a DualSense pad.", store: Store::Menu, values: OFF_ON },
    Start { key: "mfg_unlocker", label: "Frame-generation unlocker", about: "Loads MFG Unlocker, a third-party DLL (MIT licence, by dashdogy), so DLSS frame generation is offered on cards where it is otherwise hidden (RTX 20 and 30 series, some 40-series setups). Not needed where the game already lists DLSS frame generation. Download it on the SETUP page (nothing is downloaded unless you press Download). Not tested with VIgilante yet. Same as VIGILANTE_MFG_UNLOCKER=1.", store: Store::Menu, values: OFF_ON },
    Start { key: "perf_overlay", label: "Performance overlay", about: "The F3 frame-rate card (name, version, frame rate and time), shown from the start; F3 steps through more detail. On by default.", store: Store::Menu, values: ON_OFF },
    Start { key: "prewarm", label: "Pre-warm cache before launch", about: "Before the game starts, compile the pipelines recorded in earlier runs (vigilante shaders precompile) in a box with a progress bar; the game starts when it is done, or at once on Skip, and its own warm-up does the rest. Also a shortcut on the PLAY page. Useful after a driver or build change; costs time at every launch when everything is cached already (a few seconds).", store: Store::Menu, values: OFF_ON },
    Start { key: "ray_tracing", label: "Ray tracing", about: "Off builds no ray-tracing structures and drops the programs that need them (the picture loses what ray tracing adds: reflections, shadows, lighting), and frees the structures' memory and the positions' pool (512 MB). On is the default. Same as LARP_RT=0.", store: Store::Menu, values: ON_OFF },
    Start { key: "even_pace", label: "Even frame pacing", about: "Hold a present that is ready early so frames reach the screen at an even beat (not with frame generation or Reflex). Off by default; aimed at 1% lows.", store: Store::Menu, values: OFF_ON },
    Start {
        key: "live_frame_log",
        label: "Debug: live frame stream log",
        about: "Writes one line per frame (time, draws, pipelines being made, compiles, GPU wait, memory) to logs\\frames-live.csv while the game runs, to watch live: Get-Content -Wait. Slows nothing noticeable; off by default.",
        store: Store::Menu,
        values: OFF_ON,
    },
    Start { key: "advisor", label: "Advisor", about: "Start-up check of the machine with advice.", store: Store::Menu, values: ON_OFF },
    Start {
        key: "stream_budget",
        label: "Streaming memory budget",
        about: "Memory the title may stream textures and geometry in, lower than the console's: for a card with less memory.",
        store: Store::Menu,
        values: &[("", "default"), ("2000", "2000 MB"), ("2500", "2500 MB"), ("3000", "3000 MB"), ("4000", "4000 MB"), ("5000", "5000 MB"), ("6000", "6000 MB")],
    },
    Start {
        key: "card_budget",
        label: "Card memory budget",
        about: "Card memory the layer goes by, for a card other programs share or to run as a smaller card.",
        store: Store::Menu,
        values: &[("", "default"), ("4096", "4096 MB"), ("6144", "6144 MB"), ("8192", "8192 MB"), ("10240", "10240 MB"), ("12288", "12288 MB")],
    },
    Start { key: "vehicle_auto_center", label: "Vehicle auto-centre", about: "Centre the steering when the mouse is idle in a vehicle.", store: Store::Controls, values: ON_OFF },
    Start {
        key: "sensitivity",
        label: "Mouse sensitivity",
        about: "Mouse look sensitivity, 0.1 to 10 (1 is the default).",
        store: Store::Controls,
        values: &[("1", "1"), ("0.1", "0.1"), ("0.15", "0.15"), ("0.2", "0.2"), ("0.25", "0.25"), ("0.3", "0.3"), ("0.4", "0.4"), ("0.5", "0.5"), ("0.6", "0.6"), ("0.7", "0.7"), ("0.8", "0.8"), ("0.9", "0.9"), ("1.25", "1.25"), ("1.5", "1.5"), ("1.75", "1.75"), ("2", "2"), ("2.5", "2.5"), ("3", "3"), ("3.5", "3.5"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"), ("10", "10")],
    },
    Start {
        key: "aim_sensitivity",
        label: "Aim sensitivity",
        about: "Mouse look sensitivity while the aim button is held, 0.1 to 10. Independent of the normal one.",
        store: Store::Controls,
        values: &[("1", "1"), ("0.1", "0.1"), ("0.15", "0.15"), ("0.2", "0.2"), ("0.25", "0.25"), ("0.3", "0.3"), ("0.4", "0.4"), ("0.5", "0.5"), ("0.6", "0.6"), ("0.7", "0.7"), ("0.8", "0.8"), ("0.9", "0.9"), ("1.25", "1.25"), ("1.5", "1.5"), ("1.75", "1.75"), ("2", "2"), ("2.5", "2.5"), ("3", "3"), ("3.5", "3.5"), ("4", "4"), ("5", "5"), ("6", "6"), ("7", "7"), ("8", "8"), ("9", "9"), ("10", "10")],
    },
    Start { key: "invert_y", label: "Invert mouse Y", about: "Invert the vertical mouse look.", store: Store::Controls, values: OFF_ON },
    Start { key: "wheel_invert", label: "Invert wheel scroll", about: "Invert the mouse wheel in menus.", store: Store::Controls, values: OFF_ON },
];

/// One start option by its key.
pub fn start(key: &str) -> Option<&'static Start> {
    STARTS.iter().find(|s| s.key == key)
}

/// What a derived profile's file holds for a key its base has and it has not: back to the default.
pub const UNSET: &str = "@default";

/// A named set of values.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// `base = <name>`: the profile this one is derived from (its values are the base's, but for what it overrides).
    pub base: Option<String>,
    /// `default = 1` in the file: a profile that ships with the launcher. It is written again at every
    /// update and cannot be renamed or deleted; a copy of it (Duplicate) is not one.
    pub default: bool,
    /// `settings.ini` keys -> the choice's text.
    pub settings: BTreeMap<String, String>,
    /// `menu_style.ini` keys -> value.
    pub menu: BTreeMap<String, String>,
    /// `controls.ini` keys -> value (the known ones and any key binding).
    pub controls: BTreeMap<String, String>,
    /// `VIGILANTE_*` environment variables the game is started with (the ADVANCED page).
    pub env: BTreeMap<String, String>,
}

impl Profile {
    pub fn new(name: &str) -> Profile {
        Profile { name: name.trim().to_owned(), ..Profile::default() }
    }

    /// The map a start option lives in.
    pub fn start_map(&mut self, store: Store) -> &mut BTreeMap<String, String> {
        match store {
            Store::Menu => &mut self.menu,
            Store::Controls => &mut self.controls,
        }
    }

    /// Sets a start option's value (the first value, the default, takes the key out).
    pub fn set_start(&mut self, s: &Start, value: &str) {
        let map = self.start_map(s.store);
        if value.is_empty() || s.values.first().is_some_and(|d| d.0 == value) {
            map.remove(s.key);
        } else {
            map.insert(s.key.to_owned(), value.to_owned());
        }
    }

    pub fn start_value(&self, s: &Start) -> &str {
        let map = match s.store {
            Store::Menu => &self.menu,
            Store::Controls => &self.controls,
        };
        map.get(s.key).map_or(s.values[0].0, String::as_str)
    }

    /// Sets a `settings.ini` option; `None` is the default.
    pub fn set_setting(&mut self, key: &str, text: Option<&str>) {
        match text {
            Some(t) => self.settings.insert(key.to_owned(), t.to_owned()),
            None => self.settings.remove(key),
        };
    }

    /// The profile as text.
    pub fn to_text(&self) -> String {
        let mut out = String::from("; VIgilante launcher profile: values that differ from the default\n[profile]\n");
        out.push_str(&format!("name = {}\n", one_line(&self.name)));
        if self.default {
            out.push_str("default = 1\n");
        }
        if let Some(base) = &self.base {
            out.push_str(&format!("base = {}\n", one_line(base)));
        }
        for (head, map) in [("settings", &self.settings), ("menu", &self.menu), ("controls", &self.controls), ("env", &self.env)] {
            out.push_str(&format!("\n[{head}]\n"));
            for (k, v) in map {
                out.push_str(&format!("{} = {}\n", one_line(k), one_line(v)));
            }
        }
        out
    }

    /// A profile from its text. Unknown sections are ignored; a missing
    /// name is `fallback_name`.
    pub fn from_text(text: &str, fallback_name: &str) -> Profile {
        let mut p = Profile::default();
        let mut section = String::new();
        for line in text.lines() {
            let t = line.trim();
            if t.is_empty() || t.starts_with([';', '#']) {
                continue;
            }
            if let Some(h) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
                section = h.trim().to_ascii_lowercase();
                continue;
            }
            let Some((k, v)) = t.split_once('=') else { continue };
            let (k, v) = (k.trim(), v.trim());
            if k.is_empty() {
                continue;
            }
            match section.as_str() {
                "profile" if k == "name" => p.name = v.to_owned(),
                "profile" if k == "base" && !v.is_empty() => p.base = Some(v.to_owned()),
                "profile" if k == "default" => p.default = matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"),
                "settings" if !v.is_empty() => {
                    p.settings.insert(k.to_owned(), v.to_owned());
                }
                "menu" if !v.is_empty() => {
                    p.menu.insert(k.to_owned(), v.to_owned());
                }
                "controls" if !v.is_empty() => {
                    p.controls.insert(k.to_owned(), v.to_owned());
                }
                "env" if !v.is_empty() => {
                    p.env.insert(k.to_owned(), v.to_owned());
                }
                _ => {}
            }
        }
        if p.name.trim().is_empty() {
            p.name = fallback_name.to_owned();
        }
        p
    }

    /// The profile as a standalone file: no base, every value.
    pub fn flat_text(&self) -> String {
        Profile { base: None, ..self.clone() }.to_text()
    }

    /// How many keys of this profile (effective values) differ from `base`'s: what it overrides.
    pub fn overrides_vs(&self, base: &Profile) -> usize {
        diff_maps(&self.settings, &base.settings).len()
            + diff_maps(&self.menu, &base.menu).len()
            + diff_maps(&self.controls, &base.controls).len()
            + diff_maps(&self.env, &base.env).len()
    }

    /// This profile as its file holds it when derived from `base` (both effective): the overrides only.
    pub fn raw_against(&self, base: &Profile) -> Profile {
        Profile {
            name: self.name.clone(),
            default: false,
            base: self.base.clone(),
            settings: diff_maps(&self.settings, &base.settings),
            menu: diff_maps(&self.menu, &base.menu),
            controls: diff_maps(&self.controls, &base.controls),
            env: diff_maps(&self.env, &base.env),
        }
    }

    /// Takes the values the live files have now (a new profile starting
    /// from what the title runs with today). Only keys the launcher knows
    /// in `settings.ini` and the menu file; every line of `controls.ini`.
    pub fn capture(name: &str, settings: &str, menu: &str, controls: &str) -> Profile {
        let mut p = Profile::new(name);
        for (k, v) in Ini::parse(settings).entries() {
            if v.eq_ignore_ascii_case("default") || v.is_empty() {
                continue;
            }
            if SETTINGS.iter().any(|s| s.key == k) {
                p.settings.insert(k, v);
            }
        }
        for (k, v) in Ini::parse(menu).entries() {
            if STARTS.iter().any(|s| s.store == Store::Menu && s.key == k) {
                p.menu.insert(k, v);
            }
        }
        for (k, v) in Ini::parse(controls).entries() {
            p.controls.insert(k, v);
        }
        p
    }
}

/// The keys of `own` that differ from `base`, and `UNSET` for those only `base` has.
fn diff_maps(own: &BTreeMap<String, String>, base: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (k, v) in own {
        if base.get(k) != Some(v) {
            out.insert(k.clone(), v.clone());
        }
    }
    for k in base.keys() {
        if !own.contains_key(k) {
            out.insert(k.clone(), UNSET.to_owned());
        }
    }
    out
}

/// `raw`'s maps laid over `under`'s: `UNSET` takes a key out.
fn overlay(under: &BTreeMap<String, String>, raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = under.clone();
    for (k, v) in raw {
        if v == UNSET {
            out.remove(k);
        } else {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

/// The effective profile of `raw` (as its file holds it) among all the raw profiles, and its base's effective
/// profile when it has one that exists. `seen` holds the names being resolved: a base that leads back to one is
/// treated as missing, so a cycle ends.
fn resolve(raw: &Profile, all: &[Profile], seen: &mut Vec<String>) -> (Profile, Option<Profile>) {
    let flat = |p: &Profile| Profile { settings: overlay(&BTreeMap::new(), &p.settings), menu: overlay(&BTreeMap::new(), &p.menu), controls: overlay(&BTreeMap::new(), &p.controls), env: overlay(&BTreeMap::new(), &p.env), ..p.clone() };
    let Some(base_name) = raw.base.clone() else { return (flat(raw), None) };
    seen.push(raw.name.to_lowercase());
    let base = (seen.len() < 12 && !seen.contains(&base_name.to_lowercase())).then(|| all.iter().find(|p| p.name.eq_ignore_ascii_case(&base_name))).flatten();
    let out = match base {
        Some(b) => {
            let (base_eff, _) = resolve(b, all, seen);
            let eff = Profile {
                name: raw.name.clone(),
                default: raw.default,
                base: raw.base.clone(),
                settings: overlay(&base_eff.settings, &raw.settings),
                menu: overlay(&base_eff.menu, &raw.menu),
                controls: overlay(&base_eff.controls, &raw.controls),
                env: overlay(&base_eff.env, &raw.env),
            };
            (eff, Some(base_eff))
        }
        None => (flat(raw), None),
    };
    seen.pop();
    out
}


fn one_line(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

/// An ini as lines, edited in place so comments and unknown keys stay.
pub struct Ini {
    lines: Vec<String>,
    crlf: bool,
}

fn entry(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with([';', '#', '[']) {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.split([';', '#']).next().unwrap_or("").trim()))
}

impl Ini {
    pub fn parse(text: &str) -> Ini {
        Ini { lines: text.lines().map(str::to_owned).collect(), crlf: text.contains("\r\n") }
    }

    pub fn entries(&self) -> Vec<(String, String)> {
        self.lines.iter().filter_map(|l| entry(l)).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    /// Sets `key` to `value` (its last line replaced, else added at the end
    /// of `section` or of the file, the section made if need be); `None`
    /// puts the key back to its default: `default_word` in a line that is
    /// there, no line otherwise (no line at all when the word is `None`).
    pub fn set(&mut self, key: &str, value: Option<&str>, section: Option<&str>, default_word: Option<&str>) {
        let at = self.lines.iter().rposition(|l| entry(l).is_some_and(|(k, _)| k.eq_ignore_ascii_case(key)));
        let Some(value) = value else {
            match (at, default_word) {
                (Some(i), Some(w)) => self.lines[i] = format!("{key} = {w}"),
                (Some(i), None) => {
                    self.lines.remove(i);
                }
                (None, _) => {}
            }
            return;
        };
        let line = format!("{key} = {value}");
        if let Some(i) = at {
            self.lines[i] = line;
            return;
        }
        let Some(section) = section else {
            self.lines.push(line);
            return;
        };
        let header = format!("[{section}]");
        match self.lines.iter().position(|l| l.trim().eq_ignore_ascii_case(&header)) {
            Some(start) => {
                let end = self.lines[start + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(self.lines.len(), |n| start + 1 + n);
                let after = (start + 1..end).rev().find(|&i| entry(&self.lines[i]).is_some()).unwrap_or(start);
                self.lines.insert(after + 1, line);
            }
            None => {
                if self.lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    self.lines.push(String::new());
                }
                self.lines.push(header);
                self.lines.push(line);
            }
        }
    }

    pub fn text(&self) -> String {
        let nl = if self.crlf { "\r\n" } else { "\n" };
        let mut out = self.lines.join(nl);
        if !self.lines.is_empty() {
            out.push_str(nl);
        }
        out
    }
}

/// What a profile makes of the three files' texts.
pub struct Applied {
    pub settings: String,
    pub menu: String,
    pub controls: String,
}

/// The files' new texts with `profile` applied. Every key the launcher
/// knows is set to the profile's value or put back to its default; lines
/// of other keys are left alone, except that `controls.ini` takes the
/// profile's controls whole (its key lines are the profile's, since the
/// profile's controls were captured from it).
pub fn apply(profile: &Profile, settings: &str, menu: &str, controls: &str) -> Applied {
    let mut s = Ini::parse(settings);
    for def in SETTINGS {
        let section = match def.page {
            Page::Picture => "picture",
            Page::Untested => "untested",
        };
        let value = profile.settings.get(def.key).filter(|v| def.choices.iter().any(|c| c.text.eq_ignore_ascii_case(v)));
        s.set(def.key, value.map(String::as_str), Some(section), Some("default"));
    }
    let mut m = Ini::parse(menu);
    let mut c = Ini::parse(controls);
    for o in STARTS {
        let (ini, map) = match o.store {
            Store::Menu => (&mut m, &profile.menu),
            Store::Controls => (&mut c, &profile.controls),
        };
        let value = map.get(o.key).filter(|v| o.values.iter().any(|x| x.0 == v.as_str()));
        ini.set(o.key, value.map(String::as_str), None, None);
    }
    // Key bindings and other control lines.
    for (k, v) in &profile.controls {
        if start(k).is_none() {
            c.set(k, Some(v), None, None);
        }
    }
    Applied { settings: s.text(), menu: m.text(), controls: c.text() }
}

// ------------------------------------------------------------------ store

/// A file name for a profile name: letters, digits, `-`, `_` and spaces
/// kept, the rest `_`, never empty, never a reserved device name.
pub fn file_stem(name: &str) -> String {
    let mut s: String = name.trim_matches(|c: char| c == '.' || c.is_whitespace()).chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ') { c } else { '_' }).collect();
    s = s.trim_matches(|c| c == '.' || c == ' ').to_owned();
    if s.is_empty() {
        s = "profile".to_owned();
    }
    let upper = s.to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&upper.as_str())
        || (upper.len() == 4 && (upper.starts_with("COM") || upper.starts_with("LPT")) && upper.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        s.push('_');
    }
    s
}

/// The profiles that ship with the launcher: "Default - ..." profiles for a Series S and a Series X
/// run with the options of the smooth-play tests. They are written again whenever the launcher's
/// version changes (an update replaces them), so a change to one is kept only until then: copy it
/// first (Duplicate).
pub const SHIPPED: &[&str] = &[
    include_str!("default-profiles/series-x-2160p-high.ini"),
    include_str!("default-profiles/series-x-2160p-mid.ini"),
    include_str!("default-profiles/series-x-2160p-low.ini"),
    include_str!("default-profiles/series-x-1440p-high.ini"),
    include_str!("default-profiles/series-x-1440p-benchmark.ini"),
    include_str!("default-profiles/series-x-1440p-mid.ini"),
    include_str!("default-profiles/series-x-1440p-low.ini"),
    include_str!("default-profiles/series-x-1080p-high.ini"),
    include_str!("default-profiles/series-x-1080p-mid.ini"),
    include_str!("default-profiles/series-x-1080p-low.ini"),
    include_str!("default-profiles/series-s-1080p-high.ini"),
    include_str!("default-profiles/series-s-1080p-mid.ini"),
    include_str!("default-profiles/series-s-1080p-low.ini"),
    include_str!("default-profiles/series-s-720p-high.ini"),
    include_str!("default-profiles/series-s-720p-mid.ini"),
    include_str!("default-profiles/series-s-720p-low.ini"),
    include_str!("default-profiles/series-s-1080p-fair-bench.ini"),
    include_str!("default-profiles/series-x-2160p-fair-bench.ini"),
];

/// Default profiles of earlier versions, taken away at the update that stops shipping them.
const RETIRED: &[&str] = &["Default - Series S Medium 1080p-1440p", "Default - Series X High 1440p"];

/// The note kept in the profiles folder: the launcher version that wrote the shipped profiles.
const SHIPPED_MARK: &str = ".shipped-version";

/// What a change to a shipped profile gets said.
pub const SHIPPED_WARNING: &str = "A Default profile is replaced at every update: Duplicate it to keep your changes";

/// The profiles that ship with the launcher, as profiles.
pub fn shipped() -> Vec<Profile> {
    SHIPPED.iter().map(|t| Profile::from_text(t, "Default")).collect()
}

/// A profile of the directory, by file, is one of the shipped ones.
pub fn is_shipped(path: &Path) -> bool {
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    shipped().iter().any(|p| file_stem(&p.name).to_lowercase() == stem)
}

/// The profiles of a directory, by name, with the file each is in.
pub struct ProfileStore {
    pub dir: PathBuf,
}

/// One profile and its file.
#[derive(Clone, Debug)]
pub struct Stored {
    /// The effective values (a derived profile's base applied).
    pub profile: Profile,
    pub path: PathBuf,
    /// For a derived profile whose base exists: the base's effective values.
    pub base: Option<Profile>,
}

impl ProfileStore {
    pub fn new(dir: impl Into<PathBuf>) -> ProfileStore {
        ProfileStore { dir: dir.into() }
    }

    /// Every `*.ini` profile of the directory except `launcher.ini`, by
    /// name (case-insensitive).
    pub fn list(&self) -> Vec<Stored> {
        let raw = self.list_raw();
        let all: Vec<Profile> = raw.iter().map(|s| s.profile.clone()).collect();
        let mut out: Vec<Stored> = raw
            .into_iter()
            .map(|s| {
                let (profile, base) = resolve(&s.profile, &all, &mut Vec::new());
                Stored { profile, path: s.path, base }
            })
            .collect();
        out.sort_by_key(|s| s.profile.name.to_lowercase());
        out
    }

    /// The profiles as their files hold them (the overrides of a derived one).
    fn list_raw(&self) -> Vec<Stored> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return out };
        for e in rd.flatten() {
            let path = e.path();
            let is_ini = path.extension().is_some_and(|x| x.eq_ignore_ascii_case("ini"));
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            if !is_ini || stem.eq_ignore_ascii_case("launcher") {
                continue;
            }
            if let Ok(text) = std::fs::read_to_string(&path) {
                out.push(Stored { profile: Profile::from_text(&text, &stem), path, base: None });
            }
        }
        out
    }

    /// `name`'s effective profile, with `own` kept out of its chain (a profile cannot lead back to itself).
    fn effective(&self, name: &str, own: &str) -> Option<Profile> {
        let raw: Vec<Profile> = self.list_raw().into_iter().map(|s| s.profile).collect();
        if name.eq_ignore_ascii_case(own) {
            return None;
        }
        let b = raw.iter().find(|p| p.name.eq_ignore_ascii_case(name))?;
        Some(resolve(b, &raw, &mut vec![own.to_lowercase()]).0)
    }

    fn taken(&self, name: &str, except: Option<&Path>) -> bool {
        let stem = file_stem(name).to_lowercase();
        self.list().iter().any(|s| {
            except.is_none_or(|x| x != s.path) && (s.profile.name.eq_ignore_ascii_case(name.trim()) || s.path.file_stem().is_some_and(|f| f.to_string_lossy().to_lowercase() == stem))
        })
    }

    /// Writes the shipped profiles when this version has not (a first start, an update, or a file
    /// missing): over what is there. Returns how many were written.
    pub fn install_shipped(&self, version: &str) -> usize {
        let mark = self.dir.join(SHIPPED_MARK);
        let current = std::fs::read_to_string(&mark).is_ok_and(|v| v.trim() == version);
        let mut written = 0;
        for profile in shipped() {
            let path = self.path_for(&profile.name);
            if current && path.is_file() {
                continue;
            }
            if self.save(&path, &profile).is_ok() {
                written += 1;
            }
        }
        if !current {
            for name in RETIRED {
                let _ = std::fs::remove_file(self.path_for(name));
            }
            let _ = std::fs::write(&mark, version);
        }
        written
    }

    /// `name`, or `name 2`, `name 3`... when taken.
    pub fn free_name(&self, name: &str) -> String {
        let base = name.trim();
        let base = if base.is_empty() { "Profile" } else { base };
        if !self.taken(base, None) {
            return base.to_owned();
        }
        (2..).map(|n| format!("{base} {n}")).find(|n| !self.taken(n, None)).unwrap_or_else(|| base.to_owned())
    }

    fn path_for(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{}.ini", file_stem(name)))
    }

    /// Writes `profile` to its file (through a new file put in place), the
    /// directory made first.
    ///
    /// `profile` holds effective values. One with a base that exists is written as its overrides; with a
    /// base that does not (deleted, or leading back to itself) as it stands, so nothing it has is lost.
    pub fn save(&self, path: &Path, profile: &Profile) -> io::Result<()> {
        let text = match profile.base.as_deref().and_then(|b| self.effective(b, &profile.name)) {
            Some(base) => profile.raw_against(&base).to_text(),
            None => profile.to_text(),
        };
        self.write_text(path, &text)
    }

    /// Writes `profile` exactly as it is (already the overrides of a derived one).
    fn save_raw(&self, path: &Path, profile: &Profile) -> io::Result<()> {
        self.write_text(path, &profile.to_text())
    }

    fn write_text(&self, path: &Path, text: &str) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = path.with_extension("ini.new");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)
    }

    /// A new profile; the name must be free.
    pub fn create(&self, mut profile: Profile) -> io::Result<Stored> {
        // Only the launcher ships a Default profile: a new, copied or imported one never is.
        profile.default = false;
        let name = profile.name.trim();
        if name.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a profile needs a name"));
        }
        if self.taken(name, None) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("a profile named {name} exists")));
        }
        let path = self.path_for(name);
        let profile = Profile { name: name.to_owned(), ..profile };
        self.save(&path, &profile)?;
        let base = profile.base.as_deref().and_then(|b| self.effective(b, &profile.name));
        Ok(Stored { profile, path, base })
    }

    /// A new profile derived from `from`: its effective values, every one inherited.
    pub fn derive(&self, from: &Stored, name: &str) -> io::Result<Stored> {
        self.create(Profile { name: name.to_owned(), default: false, base: Some(from.profile.name.clone()), ..from.profile.clone() })
    }

    /// A profile read from exported text, kept under a free name (the file's own name, or
    /// `fallback`, with a number added if taken). Text with nothing of a profile in it is refused.
    pub fn import_text(&self, text: &str, fallback: &str) -> io::Result<Stored> {
        let mut profile = Profile::from_text(text, fallback);
        // A file with a base: its values are overrides. With the base here they become effective values (and are
        // written as overrides again); without it the profile is kept as it stands, standalone.
        if let Some(base) = profile.base.clone() {
            let all: Vec<Profile> = self.list_raw().into_iter().map(|s| s.profile).collect();
            profile = resolve(&profile, &all, &mut Vec::new()).0;
            if !all.iter().any(|p| p.name.eq_ignore_ascii_case(&base)) {
                profile.base = None;
            }
        }
        if profile.settings.is_empty() && profile.menu.is_empty() && profile.controls.is_empty() && profile.env.is_empty() && !text.contains("[profile]") {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "that file is not a VIgilante profile"));
        }
        profile.name = self.free_name(&profile.name);
        profile.default = false;
        self.create(profile)
    }

    /// The profile under a new name, its file renamed to match.
    pub fn rename(&self, from: &Stored, to: &str) -> io::Result<Stored> {
        if from.profile.default {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "a Default profile cannot be renamed: Duplicate it"));
        }
        let to = to.trim();
        if to.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a profile needs a name"));
        }
        if self.taken(to, Some(&from.path)) {
            return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("a profile named {to} exists")));
        }
        let path = self.path_for(to);
        let profile = Profile { name: to.to_owned(), ..from.profile.clone() };
        // A file system that ignores case sees one file under both names:
        // move it, or the old name would be removed after the new one is made.
        let same_file = path.to_string_lossy().to_lowercase() == from.path.to_string_lossy().to_lowercase();
        if same_file && path != from.path {
            std::fs::rename(&from.path, &path)?;
        }
        self.save(&path, &profile)?;
        if !same_file {
            let _ = std::fs::remove_file(&from.path);
        }
        // The profiles derived from it follow the new name.
        for child in self.list_raw() {
            if child.profile.base.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&from.profile.name)) {
                let _ = self.save_raw(&child.path, &Profile { base: Some(to.to_owned()), ..child.profile.clone() });
            }
        }
        let base = profile.base.as_deref().and_then(|b| self.effective(b, &profile.name));
        Ok(Stored { profile, path, base })
    }

    /// A copy under a free name (`<name> copy`, `<name> copy 2`, ...).
    pub fn duplicate(&self, from: &Stored) -> io::Result<Stored> {
        let name = self.free_name(&format!("{} copy", from.profile.name));
        self.create(Profile { name, default: false, base: None, ..from.profile.clone() })
    }

    pub fn delete(&self, from: &Stored) -> io::Result<()> {
        if from.profile.default {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "a Default profile cannot be deleted"));
        }
        // What derives from it keeps its values, standalone.
        for child in self.list() {
            if child.profile.base.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&from.profile.name)) {
                let _ = self.save_raw(&child.path, &Profile { base: None, ..child.profile.clone() });
            }
        }
        std::fs::remove_file(&from.path)
    }

    /// `profile` (effective values) under another base, or none: the values stay, what is overridden changes.
    pub fn rebase(&self, from: &Stored, base: Option<&str>) -> io::Result<()> {
        self.save(&from.path, &Profile { base: base.map(str::to_owned), ..from.profile.clone() })
    }
}

// --------------------------------------------------------------- launcher

/// What the launcher itself keeps (`profiles/launcher.ini`): the title and
/// the profile picked last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Last {
    pub title: String,
    pub profile: String,
}

impl Last {
    pub fn load(dir: &Path) -> Last {
        let text = std::fs::read_to_string(dir.join("launcher.ini")).unwrap_or_default();
        let mut last = Last::default();
        for (k, v) in Ini::parse(&text).entries() {
            match k.as_str() {
                "title" => last.title = v,
                "profile" => last.profile = v,
                _ => {}
            }
        }
        last
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join("launcher.ini"), format!("title = {}\nprofile = {}\n", one_line(&self.title), one_line(&self.profile)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vg-launcher-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn every_start_option_has_distinct_values_and_a_default_first() {
        for s in STARTS {
            let mut seen = Vec::new();
            for (v, _) in s.values {
                assert!(!seen.contains(v), "{}: {v} twice", s.key);
                seen.push(v);
            }
            assert!(!s.values.is_empty());
        }
        let mut keys: Vec<_> = STARTS.iter().map(|s| s.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), STARTS.len());
    }

    #[test]
    fn environment_variables_are_kept_in_the_profile() {
        let mut p = Profile::new("debug");
        p.env.insert("VIGILANTE_PROFILE_LOG".into(), "full".into());
        p.env.insert("VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME".into(), "1".into());
        let back = Profile::from_text(&p.to_text(), "x");
        assert_eq!(back.env, p.env);
        assert_eq!(back, p);
    }

    /// One of these four bands the picture's colours (flat steps in sky, water, skin), found by play
    /// tests for 2.0.15; which one is not known, so no Default profile turns any of them on.
    #[test]
    fn no_shipped_profile_turns_on_an_extra_that_bands_colours() {
        for p in shipped() {
            for name in ["VIGILANTE_QUAD_ASYNC", "VIGILANTE_SCRATCH_AHEAD", "VIGILANTE_SCREEN_EARLY", "VIGILANTE_TEXTURE_AHEAD"] {
                let value = p.env.get(name).map(String::as_str);
                assert!(matches!(value, None | Some("0")), "{}: {name} = {value:?}", p.name);
            }
        }
    }

    /// Experimental and unplayed: it can stall the title for good (a wait never met), so no shipped profile sets it
    /// but the two fair-bench ones (3.1.4), which are for measuring and say so.
    #[test]
    fn no_shipped_profile_turns_on_strict_present() {
        for p in shipped().into_iter().filter(|p| !is_fair(p)) {
            let value = p.env.get("VIGILANTE_STRICT_PRESENT").map(String::as_str);
            assert!(matches!(value, None | Some("0")), "{}: {value:?}", p.name);
        }
    }

    /// The two profiles for the actiVIty fair bench (a build's "bench config", read 2026-12-14).
    fn is_fair(p: &Profile) -> bool {
        p.name.ends_with(" - Fair Bench")
    }

    /// Every row of the bench's table of the game's own settings that has an option here: our key, the
    /// Series S value, the Series X value. An empty Series S value is a value our option lists do not
    /// offer (the profile cannot hold it: Grass detail distance 0.8, Texture level bias -1.5 for Series S; Volumetrics quality 4 and Water quality 4 for both: the quality lists are low to ultra, the title's 4 is "custom").
    /// Not here: Render scale (the game's) 1/1, whose meaning with the title's own upscaler is not clear.
    const FAIR_TABLE: &[(&str, &str, &str)] = &[
        ("resolution", "1920x1080", "3840x2160"),
        ("frame_rate", "60", "60"),
        ("taa", "2", "2"),
        ("motion_blur", "on", "on"),
        ("motion_blur_limit", "16", "16"),
        ("motion_blur_scale", "1", "1"),
        ("gamma", "15", "15"),
        ("sync_interval", "1", "1"),
        ("desired_fps", "60", "60"),
        ("directional_shadow_quality", "medium", "high"),
        ("global_illumination_quality", "medium", "medium"),
        ("graphics_quality_preset", "0", "0"),
        ("lighting_quality", "medium", "medium"),
        ("local_shadow_quality", "low", "high"),
        ("mirror_quality", "high", "high"),
        ("particle_quality", "medium", "medium"),
        ("reflection_quality", "low", "low"),
        ("subsurface_scatter_quality", "medium", "medium"),
        ("tessellation", "low", "high"),
        ("texture_quality", "medium", "high"),
        ("volumetrics_quality", "", ""),
        ("water_quality", "", ""),
        ("async_compute_enabled", "on", "on"),
        ("alpha_transmission", "high", "high"),
        ("bvh_quality", "low", "high"),
        ("damage_models_enabled", "on", "on"),
        ("decal_quality", "high", "high"),
        ("decoration_resolution_shift", "1", "0"),
        ("deepsurface_quality", "high", "high"),
        ("directional_screen_space_shadow_quality", "0", "0"),
        ("fur_display_quality", "medium", "medium"),
        ("grass_lod", "", "1"),
        ("hair_gpu_memory_budget", "low", "high"),
        ("hair_simulation_quality", "low", "high"),
        ("lod_scale", "1", "1"),
        ("tex_lod_scale_global", "1", "1"),
        ("tex_lod_scale_mat_high", "0.25", "0.25"),
        ("tex_lod_scale_mat_med", "0.5", "0.5"),
        ("tex_lod_scale_mat_low", "1", "1"),
        ("tex_lod_scale_buildings", "1", "1"),
        ("tex_lod_scale_objects", "1", "1"),
        ("tex_lod_scale_hd", "1", "1"),
        ("tex_lod_scale_orphan_hd", "1", "1"),
        ("tex_lod_scale_lod", "2", "2"),
        ("tex_lod_scale_slod1", "4", "4"),
        ("tex_lod_scale_slod2", "8", "8"),
        ("tex_lod_scale_slod3", "16", "16"),
        ("tex_lod_scale_slod4", "32", "32"),
        ("small_cull_threshold", "1", "1"),
        ("max_tex_upgrades_per_frame", "5", "5"),
        ("texture_streaming_quality", "low", "medium"),
        ("lens_flares_screen_res_div_exponent", "2", "2"),
        ("ped_max_texture_quality", "ultra", "ultra"),
        ("ped_prop_max_texture_quality", "ultra", "ultra"),
        ("pom_quality", "medium", "medium"),
        ("rt_directional_shadows", "low", "low"),
        ("rt_local_shadows", "low", "low"),
        ("rt_lod_light_shadows", "off", "off"),
        ("rt_dynamic_shadows", "on", "on"),
        ("shadow_alpha_shadow_quality", "low", "medium"),
        ("shadow_alpha_tinted_shadows", "off", "on"),
        ("shadow_grass_shadows", "low", "medium"),
        ("shadow_long_shadows", "off", "off"),
        ("shadow_particle_shadows", "on", "on"),
        ("shadow_soft_shadows", "high", "high"),
        ("sharpen_intensity", "1", "1"),
        ("ssro_sample_count", "2", "2"),
        ("transfer_queues_enabled", "on", "on"),
        ("tree_quality", "low", "medium"),
        ("tree_tessellation_enabled", "off", "off"),
        ("imposter_quality", "low", "medium"),
        ("vehicle_lod_bias", "0", "0"),
        ("vehicle_max_texture_quality", "medium", "ultra"),
        ("vehicle_hd_count", "0", "2"),
        ("volumetrics_lighting_quality", "low", "medium"),
        ("volumetrics_raymarch_resolution_unclamped", "off", "off"),
        ("water_lighting_quality", "high", "high"),
        ("water_reflection_res_x", "512", "512"),
        ("water_reflection_res_y", "256", "256"),
        ("water_reflection_ssr", "on", "on"),
        ("water_simulation_quality", "medium", "high"),
        ("water_surface_wave_sim_quality", "medium", "high"),
        ("water_tessellation_quality", "low", "low"),
        ("weapon_max_texture_quality", "low", "medium"),
        ("world_height_shadow_quality", "0", "0"),
        ("map_msaa", "off", "off"),
        ("vrs_enabled", "off", "off"),
        ("timecycle_quality", "low", "medium"),
        ("manual_mip_bias", "", "0"),
    ];

    /// The values the bench sets itself on every build, and the ones it says are its own (the console's).
    #[test]
    fn the_fair_bench_profiles_hold_the_bench_config() {
        let all = shipped();
        let s = all.iter().find(|p| p.name == "Default - Series S - 1080p - Fair Bench").expect("the Series S fair profile");
        let x = all.iter().find(|p| p.name == "Default - Series X - 2160p - Fair Bench").expect("the Series X fair profile");
        assert_eq!(all.iter().filter(|p| is_fair(p)).count(), 2);
        let mut not_offered: Vec<String> = Vec::new();
        for (p, col, console, res) in [(s, 1, "series-s", "1920x1080"), (x, 2, "series-x", "3840x2160")] {
            let get = |k: &str| p.settings.get(k).map(String::as_str);
            for row in FAIR_TABLE {
                let want = if col == 1 { row.1 } else { row.2 };
                if want.is_empty() {
                    assert_eq!(get(row.0), None, "{}: {} is not set (not in our list)", p.name, row.0);
                    continue;
                }
                assert_eq!(get(row.0), Some(want), "{}: {}", p.name, row.0);
                // Each value is one our option has, so apply() keeps it.
                let def = SETTINGS.iter().find(|d| d.key == row.0).unwrap_or_else(|| panic!("no option {}", row.0));
                if !def.choices.iter().any(|c| c.text.eq_ignore_ascii_case(want)) {
                    not_offered.push(format!("{}: {} = {want}", p.name, row.0));
                }
            }
            // The title's own upscaler from two thirds, the cap raised to 60 and the sync interval of 1.
            assert_eq!(get("resolution"), Some(res));
            // Series X: the title's own upscaler (it renders at two thirds). Series S: the title's own path is
            // FidelityFX, which the layer answers: with "off" it answers DLSS at the default half size (seen in the
            // 3.1.3 logs), so the profile names FSR at two thirds, the console's own.
            if console == "series-s" {
                assert_eq!(get("upscaler"), Some("fsr"));
                assert_eq!(get("upscaler_mode"), Some("quality"));
            } else {
                assert_eq!(get("upscaler"), Some("off"));
                assert_eq!(get("upscaler_mode"), None, "no mode: it is for DLSS, FSR and DittoSR");
            }
            assert_eq!(get("frame_rate"), Some("60"));
            assert_eq!(get("sync_interval"), Some("1"));
            assert_eq!(get("desired_fps"), Some("60"));
            // Set by the bench on every build: nothing of ours that is a shortcut.
            assert_eq!(get("frame_generation"), Some("off"));
            assert_eq!(get("reflex"), Some("off"));
            assert_eq!(get("texture_detail"), Some("full"));
            assert_eq!(get("upscaler_sharpening"), Some("off"));
            assert_eq!(get("depth_of_field"), Some("100"));
            for key in ["draw_scale", "crowd_density", "traffic_density", "exposure", "scaling_mode", "frame_generator", "first_person"] {
                assert_eq!(get(key), None, "{}: {key}", p.name);
            }
            assert_eq!(p.menu.get("console").map(String::as_str), Some(console));
            // No memory cap: the page runs with none (stream_budget lowers the title's texture pool).
            assert_eq!(p.menu.keys().map(String::as_str).collect::<Vec<_>>(), ["console"], "{}", p.name);
            // Environment variables that make work ahead or place memory, none of which changes what is drawn or leaves work out, and the strict ones (3.1.4: STRICT_WORK, STRICT_PRESENT, PACE 0) that stop the layer cutting work short.
            let mut want: Vec<(&str, &str)> = vec![
                ("VIGILANTE_HEAP_ONE", "1"), ("VIGILANTE_PACE", "0"), ("VIGILANTE_PATCH_ZERO", "1"), ("VIGILANTE_PIPE_URGENT", "3"), ("VIGILANTE_PREMAKE_DRAWN", "1"),
                ("VIGILANTE_READ_HANDLES", "1"), ("VIGILANTE_RT_COUNTERS_VRAM", "1"), ("VIGILANTE_SAMPLER_ORDER", "1"), ("VIGILANTE_SKIP_INTRO", "1"),
                ("VIGILANTE_STRICT_PRESENT", "1"), ("VIGILANTE_STRICT_WORK", "1"), ("VIGILANTE_TITLE_PRIORITY_MAX", "0"),
            ];
            if console == "series-s" {
                want.extend([("VIGILANTE_DRAWN_KEEP_MAX", "20000"), ("VIGILANTE_PREMAKE_EXTRA", "10000")]);
            } else {
                want.extend([("VIGILANTE_DRAWN_KEEP_MAX", "30000"), ("VIGILANTE_PREMAKE_EXTRA", "20000"), ("VIGILANTE_UPLOAD_AHEAD", "1")]);
            }
            let have: std::collections::BTreeMap<&str, &str> = p.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let want: std::collections::BTreeMap<&str, &str> = want.into_iter().collect();
            assert_eq!(have, want, "{}", p.name);
            assert!(p.default);
        }
        assert!(not_offered.is_empty(), "values the option lists do not offer: {not_offered:#?}");
        // Every value of the table that the bench lists is in each profile, and nothing else of the table's keys.
        for p in [s, x] {
            let keys: Vec<&str> = FAIR_TABLE.iter().map(|r| r.0).collect();
            for k in p.settings.keys() {
                assert!(keys.contains(&k.as_str()) || ["upscaler", "upscaler_mode", "frame_generation", "reflex", "texture_detail", "upscaler_sharpening", "depth_of_field"].contains(&k.as_str()), "{}: stray {k}", p.name);
            }
        }
    }

    /// The shortcuts the bench switches off, each one named: no fair-bench profile sets any of them.
    #[test]
    fn the_fair_bench_profiles_set_no_shortcut() {
        const SHORTCUTS: &[&str] = &[
            "VIGILANTE_UPSCALER", "VIGILANTE_UPSCALER_SCALE", "VIGILANTE_FRAME_GENERATION", "VIGILANTE_FRAME_GENERATOR", "VIGILANTE_REFLEX",
            "VIGILANTE_TEXTURE_DETAIL", "VIGILANTE_DRAW_SCALE", "VIGILANTE_DOF", "VIGILANTE_SHARPENING", "VIGILANTE_EXPOSURE",
            "VIGILANTE_COMPILE_ASYNC", "VIGILANTE_COMPILE_ASYNC_AFTER", "VIGILANTE_QUAD_ASYNC", "VIGILANTE_PIPELINE_WAIT_MS", "VIGILANTE_RT",
            "VIGILANTE_LOCAL_SHADOW_FIX", "VIGILANTE_SCRATCH_AHEAD", "VIGILANTE_SCREEN_EARLY", "VIGILANTE_TEXTURE_AHEAD", "VIGILANTE_TEXTURE_AHEAD_MB",
            "VIGILANTE_STRICT_LOOPS", "VIGILANTE_STRICT_MESH", "VIGILANTE_FP16", "VIGILANTE_FAST_MATH", "VIGILANTE_RECORD_PRIORITY", "VIGILANTE_BARRIER_SUBSUME",
            "VIGILANTE_LICM", "VIGILANTE_CACHE_ARCHIVE", "VIGILANTE_ZEROED_HEAPS", "VIGILANTE_TILED_LANE_PAIRS",
            "VIGILANTE_BARRIER_DEDUP", "VIGILANTE_BARRIER_SUBSUME", "VIGILANTE_VPROTECT_COALESCE", "VIGILANTE_BLOB_EARLY_SCAN",
            "VIGILANTE_FREEZE_LOG", "VIGILANTE_READINGS", "VIGILANTE_GPU_PASSES", "VIGILANTE_PERF_OVERLAY",
        ];
        for p in shipped().iter().filter(|p| is_fair(p)) {
            for name in SHORTCUTS {
                assert!(!p.env.contains_key(*name), "{}: {name}", p.name);
            }
        }
    }

    /// Experimental and unplayed (a loop that never ends can hang the card; a mesh program may assume one dimension):
    /// no shipped profile sets any of the options that run shader and mesh work uncut, but the two fair-bench ones (3.1.4).
    #[test]
    fn no_shipped_profile_turns_on_strict_work() {
        for p in shipped().into_iter().filter(|p| !is_fair(p)) {
            for name in ["VIGILANTE_STRICT_WORK", "VIGILANTE_STRICT_LOOPS", "VIGILANTE_STRICT_MESH"] {
                let value = p.env.get(name).map(String::as_str);
                assert!(matches!(value, None | Some("0")), "{}: {name} = {value:?}", p.name);
            }
        }
    }

    /// The fair-bench profiles hold the strict options on (and only the umbrella: the finer switches follow it) and pace off.
    #[test]
    fn the_fair_bench_profiles_run_strict() {
        let fair: Vec<Profile> = shipped().into_iter().filter(|p| is_fair(p)).collect();
        assert_eq!(fair.len(), 2);
        for p in fair {
            for (name, want) in [("VIGILANTE_STRICT_WORK", "1"), ("VIGILANTE_STRICT_PRESENT", "1"), ("VIGILANTE_PACE", "0")] {
                assert_eq!(p.env.get(name).map(String::as_str), Some(want), "{}: {name}", p.name);
            }
            for name in ["VIGILANTE_STRICT_LOOPS", "VIGILANTE_STRICT_MESH"] {
                assert!(!p.env.contains_key(name), "{}: {name} follows the umbrella", p.name);
            }
        }
    }

    /// The honest-benchmark example is a file in docs, not a shipped default: it parses, turns every strict option on and
    /// pace off, and is not one of the shipped profiles.
    #[test]
    fn the_honest_benchmark_example_is_strict_and_not_shipped() {
        let text = include_str!("../../../../docs/test-profiles/benchmark-honest/Benchmark honest - strict.ini");
        let p = Profile::from_text(text, "example");
        assert_eq!(p.name, "Benchmark honest - strict");
        for (name, want) in [("VIGILANTE_STRICT_WORK", "1"), ("VIGILANTE_STRICT_PRESENT", "1"), ("VIGILANTE_PACE", "0")] {
            assert_eq!(p.env.get(name).map(String::as_str), Some(want), "{name}");
        }
        assert!(shipped().iter().all(|s| s.name != p.name), "shipped");
    }

    /// What the play tests ran with; the logging options of those tests stay out.
    #[test]
    fn every_shipped_profile_has_the_tested_smoothness_options_and_no_logging() {
        for p in shipped().into_iter().filter(|p| !is_fair(p)) {
            for (name, value) in [
                ("VIGILANTE_HEAP_ONE", "1"),
                ("VIGILANTE_PATCH_ZERO", "1"),
                ("VIGILANTE_PIPE_URGENT", "3"),
                ("VIGILANTE_PREMAKE_DRAWN", "1"),
                ("VIGILANTE_READ_HANDLES", "1"),
                ("VIGILANTE_SAMPLER_ORDER", "1"),
                ("VIGILANTE_BARRIER_DEDUP", "1"),
                ("VIGILANTE_RT_COUNTERS_VRAM", "1"),
            ] {
                assert_eq!(p.env.get(name).map(String::as_str), Some(value), "{}: {name}", p.name);
            }
            for name in ["VIGILANTE_FREEZE_LOG", "VIGILANTE_HEAP_TIMES", "VIGILANTE_PIPE_TIMES", "VIGILANTE_SLOW_FRAMES", "VIGILANTE_READINGS", "VIGILANTE_GPU_PASSES"] {
                assert!(!p.env.contains_key(name), "{}: {name}", p.name);
            }
        }
    }

    /// Draws skipped while their pipeline is made, a cache archive that hides the loose cache from
    /// an existing install, and options that change the picture or are not measured are not shipped on.
    /// A size setting of an option that is not on does nothing, so it is not shipped either.
    #[test]
    fn no_shipped_profile_turns_on_a_risky_or_unproven_option_or_sets_a_size_for_an_off_one() {
        for p in shipped() {
            for name in [
                "VIGILANTE_COMPILE_ASYNC",
                "VIGILANTE_CACHE_ARCHIVE",
                "VIGILANTE_ZEROED_HEAPS",
                "VIGILANTE_TILED_LANE_PAIRS",
                "VIGILANTE_LOCAL_SHADOW_FIX",
                "VIGILANTE_TRUEKEYS",
            ] {
                let value = p.env.get(name).map(String::as_str);
                assert!(matches!(value, None | Some("0")), "{}: {name} = {value:?}", p.name);
            }
            for (size, option) in [("VIGILANTE_TEXTURE_AHEAD_MB", "VIGILANTE_TEXTURE_AHEAD"), ("VIGILANTE_COMPILE_ASYNC_AFTER", "VIGILANTE_COMPILE_ASYNC")] {
                assert!(!p.env.contains_key(size) || p.env.get(option).map(String::as_str) == Some("1"), "{}: {size} without {option}", p.name);
            }
        }
    }

    /// The pipeline keep sizes: three sets (full, lean, benchmark = full), each key the same in every
    /// profile of its set, and the kept pipelines never above the cap.
    #[test]
    fn shipped_profiles_keep_the_same_env_keys_per_class_and_a_sane_pipeline_keep() {
        let all: Vec<Profile> = shipped().into_iter().filter(|p| !is_fair(p)).collect();
        let keys = |p: &Profile| p.env.keys().cloned().collect::<Vec<_>>();
        let lean = |p: &Profile| p.menu.get("console").map(String::as_str) == Some("series-s") || p.name.ends_with(" - Low");
        let full: Vec<_> = all.iter().filter(|p| !lean(p) && !p.name.ends_with(" - Benchmark")).collect();
        let lean_set: Vec<_> = all.iter().filter(|p| lean(p)).collect();
        assert_eq!((full.len(), lean_set.len()), (6, 9));
        for set in [&full, &lean_set] {
            for p in set.iter() {
                assert_eq!(p.env, set[0].env, "{}", p.name);
            }
        }
        // The benchmark is the full set plus its measuring keys.
        let bench = all.iter().find(|p| p.name.ends_with(" - Benchmark")).unwrap();
        let mut plus = keys(bench);
        plus.retain(|k| !full[0].env.contains_key(k));
        plus.sort();
        assert_eq!(plus, ["VIGILANTE_LICM", "VIGILANTE_PACE", "VIGILANTE_PERF_OVERLAY"]);
        for p in &all {
            let num = |k: &str| p.env.get(k).and_then(|v| v.parse::<u64>().ok()).unwrap_or_else(|| panic!("{}: {k}", p.name));
            // Drawn pipelines (about 7,000 in a played cache) and the extras must fit under the cap.
            assert!(num("VIGILANTE_DRAWN_KEEP_MAX") >= num("VIGILANTE_PREMAKE_EXTRA") + 7_000, "{}", p.name);
            assert!(num("VIGILANTE_DRAWN_KEEP_MAX") <= 30_000, "{}", p.name);
            // Upload memory made ahead (up to 768 MB of RAM) is for the full set only.
            assert_eq!(p.env.contains_key("VIGILANTE_UPLOAD_AHEAD"), !lean(p), "{}", p.name);
        }
    }

    #[test]
    fn shipped_profiles_cap_the_memory_by_output_size() {
        for p in shipped() {
            let four_k = p.settings.get("resolution").map(String::as_str) == Some("3840x2160");
            assert_eq!(four_k, p.name.contains(" - 2160p - "), "{}", p.name);
            if is_fair(&p) {
                // The fair bench sets no memory cap: the page runs with no texture memory cap.
                assert!(!p.menu.contains_key("stream_budget") && !p.menu.contains_key("card_budget"), "{}", p.name);
                continue;
            }
            // Series S Mid and Low stay lower: they are for the smallest cards.
            let s = p.menu.get("console").map(String::as_str) == Some("series-s");
            let stream = match () {
                () if s && p.name.ends_with(" - Mid") => "2500",
                () if s && p.name.ends_with(" - Low") => "2000",
                () => "3000",
            };
            assert_eq!(p.menu.get("stream_budget").map(String::as_str), Some(stream), "{}", p.name);
            assert_eq!(p.menu.get("card_budget").map(String::as_str), Some(if four_k { "12288" } else { "10240" }), "{}", p.name);
            // A value the option's list does not have is applied but not shown as chosen.
            for key in ["stream_budget", "card_budget"] {
                let value = p.menu.get(key).map(String::as_str);
                assert!(start(key).unwrap().values.iter().any(|(v, _)| Some(*v) == value), "{}: {key}", p.name);
            }
        }
        assert_eq!(shipped().iter().filter(|p| p.name.contains(" - 2160p - ")).count(), 4);
    }

    #[test]
    fn shipped_profiles_are_read_whole_and_replaced_once_per_version() {
        let all = shipped();
        assert_eq!(all.len(), 18);
        assert_eq!(all.iter().filter(|p| p.menu.get("console").map(String::as_str) == Some("series-s")).count(), 7);
        assert!(all.iter().filter(|p| !is_fair(p)).all(|p| p.name.starts_with("Default - ") && p.env.get("VIGILANTE_PREMAKE_DRAWN").map(String::as_str) == Some("1") && p.env.get("VIGILANTE_SKIP_INTRO").map(String::as_str) == Some("1")));
        let by = |n: &str| all.iter().find(|p| p.name == n).unwrap_or_else(|| panic!("{n}"));
        let s = by("Default - Series S - 720p - Low");
        assert_eq!(s.settings.get("resolution").map(String::as_str), Some("1280x720"));
        assert_eq!(s.settings.get("upscaler_mode").map(String::as_str), Some("performance"));
        assert_eq!(s.menu.get("stream_budget").map(String::as_str), Some("2000"));
        assert_eq!(s.menu.get("card_budget").map(String::as_str), Some("10240"));
        let x = by("Default - Series X - 1440p - High");
        assert_eq!(x.settings.get("frame_rate").map(String::as_str), Some("60"));
        assert_eq!(x.settings.get("upscaler_mode").map(String::as_str), Some("quality"));
        // The texts are what the launcher itself would write.
        for p in &all {
            assert_eq!(&Profile::from_text(&p.to_text(), "x"), p);
        }
        let dir = std::env::temp_dir().join(format!("vg-shipped-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = ProfileStore::new(&dir);
        assert_eq!(store.install_shipped("1.2.1"), 18);
        assert_eq!(store.list().len(), 18);
        assert!(store.list().iter().all(|s| is_shipped(&s.path)));
        // A change of the user's stays within the same version...
        let mut first = store.list().remove(0);
        first.profile.set_setting("frame_rate", Some("30"));
        store.save(&first.path, &first.profile).unwrap();
        assert_eq!(store.install_shipped("1.2.1"), 0);
        assert_eq!(store.list().iter().find(|s| s.path == first.path).unwrap().profile.settings.get("frame_rate").map(String::as_str), Some("30"));
        // ...and an update puts the shipped ones back, leaving the user's own copy.
        let copy = store.duplicate(&first).unwrap();
        let retired = dir.join(format!("{}.ini", file_stem(RETIRED[0])));
        std::fs::write(&retired, "[profile]
name = old
").unwrap();
        assert!(!is_shipped(&copy.path));
        assert!(first.profile.default && !copy.profile.default);
        assert!(store.rename(&first, "Mine").is_err() && store.delete(&first).is_err());
        assert!(store.delete(&copy).is_ok());
        let copy = store.duplicate(&first).unwrap();
        assert_eq!(store.install_shipped("1.3.1"), 18);
        let again = store.list();
        assert_eq!(again.len(), 19);
        assert!(!retired.exists(), "an earlier Default profile is taken away at the update");
        assert_ne!(again.iter().find(|s| s.path == first.path).unwrap().profile.settings.get("frame_rate").map(String::as_str), Some("30"));
        assert_eq!(again.iter().find(|s| s.path == copy.path).unwrap().profile.settings.get("frame_rate").map(String::as_str), Some("30"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_round_trips() {
        let mut p = Profile::new("Fast 1080p");
        p.set_setting("upscaler", Some("fsr"));
        p.set_start(start("console").unwrap(), "series-s");
        p.set_start(start("sensitivity").unwrap(), "1.5");
        p.controls.insert("jump".into(), "space".into());
        let back = Profile::from_text(&p.to_text(), "x");
        assert_eq!(back, p);
    }

    #[test]
    fn default_values_are_not_kept_and_unknown_text_is_ignored() {
        let mut p = Profile::new("a");
        p.set_start(start("sensitivity").unwrap(), "1");
        p.set_start(start("console").unwrap(), "");
        assert!(p.controls.is_empty() && p.menu.is_empty());
        p.set_setting("upscaler", Some("fsr"));
        p.set_setting("upscaler", None);
        assert!(p.settings.is_empty());
        let q = Profile::from_text("[profile]\nname =\n[weird]\nk = v\n; c\nnoise\n[menu]\nconsole = series-x\n", "fallback");
        assert_eq!(q.name, "fallback");
        assert_eq!(q.menu.get("console").map(String::as_str), Some("series-x"));
    }

    #[test]
    fn apply_sets_resets_and_keeps_the_rest() {
        let mut p = Profile::new("p");
        p.set_setting("upscaler", Some("fsr"));
        p.set_start(start("console").unwrap(), "series-s");
        p.set_start(start("invert_y").unwrap(), "1");
        p.controls.insert("jump".into(), "space".into());
        // The live files: an upscaler line to put back, a comment, a stranger key.
        let settings = "; mine\n[picture]\nupscaler = dlss\nframe_rate = 60\n";
        let menu = "style = classic\nstretch = 1\n";
        let controls = "sensitivity = 2\r\nother = 5\r\n";
        let a = apply(&p, settings, menu, controls);
        assert!(a.settings.contains("upscaler = fsr"));
        assert!(a.settings.contains("; mine") && a.settings.contains("frame_rate = default"));
        // Absent from the profile: back to default.
        assert!(a.menu.contains("style = classic"));
        assert!(!a.menu.contains("stretch"));
        assert!(a.menu.contains("console = series-s"));
        assert!(a.controls.contains("invert_y = 1") && a.controls.contains("jump = space") && a.controls.contains("other = 5"));
        assert!(!a.controls.contains("sensitivity"));
        assert!(a.controls.contains("\r\n") && !a.menu.contains('\r'));
    }

    #[test]
    fn apply_to_a_missing_file_makes_sections_and_ignores_bad_values() {
        let mut p = Profile::new("p");
        p.set_setting("upscaler", Some("fsr"));
        p.set_setting("frame_rate", Some("999"));
        p.set_setting("not_a_key", Some("x"));
        let a = apply(&p, "", "", "");
        assert_eq!(a.settings, "[picture]\nupscaler = fsr\n");
        assert!(!a.settings.contains("999") && !a.settings.contains("not_a_key"));
    }

    #[test]
    fn apply_twice_is_the_same_and_capture_reads_it_back() {
        let mut p = Profile::new("p");
        p.set_setting("upscaler", Some("dlss"));
        p.set_start(start("display_mode").unwrap(), "borderless");
        p.set_start(start("stream_budget").unwrap(), "4000");
        let a = apply(&p, "", "", "");
        let b = apply(&p, &a.settings, &a.menu, &a.controls);
        assert_eq!(a.settings, b.settings);
        assert_eq!(a.menu, b.menu);
        let back = Profile::capture("p", &a.settings, &a.menu, &a.controls);
        assert_eq!(back, p);
    }

    #[test]
    fn file_stems_are_safe() {
        assert_eq!(file_stem("a/b:c"), "a_b_c");
        assert_eq!(file_stem("  "), "profile");
        assert_eq!(file_stem("con"), "con_");
        assert_eq!(file_stem("..x.."), "x");
    }

    #[test]
    fn store_creates_renames_duplicates_and_deletes() {
        let dir = temp("store");
        let store = ProfileStore::new(&dir);
        assert!(store.list().is_empty());
        let mut p = Profile::new("Low");
        p.set_setting("upscaler", Some("fsr"));
        let low = store.create(p.clone()).unwrap();
        assert!(dir.join("Low.ini").is_file());
        // Same name in another case, or a name with the same file: refused.
        assert!(store.create(Profile::new("low")).is_err());
        assert!(store.create(Profile::new("")).is_err());
        let copy = store.duplicate(&low).unwrap();
        assert_eq!(copy.profile.name, "Low copy");
        assert_eq!(store.duplicate(&low).unwrap().profile.name, "Low copy 2");
        let renamed = store.rename(&low, "Potato").unwrap();
        assert!(!dir.join("Low.ini").exists() && dir.join("Potato.ini").is_file());
        assert_eq!(renamed.profile.settings, p.settings);
        // Renaming onto another profile is refused; onto itself in another case works.
        assert!(store.rename(&renamed, "Low copy").is_err());
        let again = store.rename(&renamed, "POTATO").unwrap();
        assert_eq!(again.profile.name, "POTATO");
        let names: Vec<_> = store.list().into_iter().map(|s| s.profile.name).collect();
        assert_eq!(names, ["Low copy", "Low copy 2", "POTATO"]);
        store.delete(&again).unwrap();
        assert_eq!(store.list().len(), 2);
        assert_eq!(store.free_name("Low copy"), "Low copy 3");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exported_profiles_import_under_a_free_name_with_their_variables() {
        let store = ProfileStore::new(temp("import"));
        let mut p = Profile::new("Fast");
        p.env.insert("VIGILANTE_PERF_OVERLAY".into(), "1".into());
        let a = store.create(p.clone()).unwrap();
        let text = std::fs::read_to_string(&a.path).unwrap();
        let b = store.import_text(&text, "x").unwrap();
        assert_eq!(b.profile.name, "Fast 2");
        assert_eq!(b.profile.env.get("VIGILANTE_PERF_OVERLAY").map(String::as_str), Some("1"));
        assert!(store.import_text("hello world", "x").is_err());
        assert_eq!(store.import_text("[settings]
foo = 1
", "Bare").unwrap().profile.name, "Bare");
    }

    #[test]
    fn last_pick_round_trips_and_is_not_a_profile() {
        let dir = temp("last");
        let store = ProfileStore::new(&dir);
        store.create(Profile::new("A")).unwrap();
        let last = Last { title: "D:\\game\\game_scarlett_master.exe".into(), profile: "A".into() };
        last.save(&dir).unwrap();
        assert_eq!(Last::load(&dir), last);
        assert_eq!(store.list().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod derived_tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vg-launcher-derived-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn base_profile(store: &ProfileStore) -> Stored {
        let mut p = Profile::new("Base");
        p.settings.insert("frame_rate".into(), "60".into());
        p.settings.insert("upscaler".into(), "dlss".into());
        p.env.insert("VIGILANTE_PACE".into(), "1".into());
        store.create(p).unwrap()
    }

    #[test]
    fn a_derived_file_holds_only_its_overrides() {
        let dir = temp("file");
        let store = ProfileStore::new(&dir);
        let base = base_profile(&store);
        let mut d = store.derive(&base, "Child").unwrap();
        let text = std::fs::read_to_string(&d.path).unwrap();
        assert!(text.contains("base = Base") && !text.contains("frame_rate"), "{text}");
        d.profile.settings.insert("frame_rate".into(), "30".into());
        d.profile.settings.remove("upscaler");
        d.profile.env.insert("VIGILANTE_SCREEN_EARLY".into(), "1".into());
        store.save(&d.path, &d.profile).unwrap();
        let text = std::fs::read_to_string(&d.path).unwrap();
        assert!(text.contains("frame_rate = 30") && text.contains("upscaler = @default") && text.contains("VIGILANTE_SCREEN_EARLY = 1"), "{text}");
        assert!(!text.contains("VIGILANTE_PACE"), "inherited keys are not written: {text}");
        let again = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert_eq!(again.profile.settings.get("frame_rate").map(String::as_str), Some("30"));
        assert!(!again.profile.settings.contains_key("upscaler"));
        assert_eq!(again.profile.env.get("VIGILANTE_PACE").map(String::as_str), Some("1"));
        assert_eq!(again.profile.overrides_vs(again.base.as_ref().unwrap()), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_of_the_base_reaches_the_child_but_not_what_it_overrides() {
        let dir = temp("follow");
        let store = ProfileStore::new(&dir);
        let base = base_profile(&store);
        let mut d = store.derive(&base, "Child").unwrap();
        d.profile.settings.insert("frame_rate".into(), "30".into());
        store.save(&d.path, &d.profile).unwrap();
        let mut b = base.profile.clone();
        b.settings.insert("upscaler".into(), "fsr".into());
        b.settings.insert("frame_rate".into(), "90".into());
        store.save(&base.path, &b).unwrap();
        let child = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert_eq!(child.profile.settings.get("upscaler").map(String::as_str), Some("fsr"), "inherited value follows the base");
        assert_eq!(child.profile.settings.get("frame_rate").map(String::as_str), Some("30"), "the override stays");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_override_equal_to_the_base_is_not_kept() {
        let dir = temp("equal");
        let store = ProfileStore::new(&dir);
        let base = base_profile(&store);
        let mut d = store.derive(&base, "Child").unwrap();
        d.profile.settings.insert("frame_rate".into(), "30".into());
        store.save(&d.path, &d.profile).unwrap();
        d.profile.settings.insert("frame_rate".into(), "60".into());
        store.save(&d.path, &d.profile).unwrap();
        assert!(!std::fs::read_to_string(&d.path).unwrap().contains("frame_rate"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn renaming_the_base_moves_its_children_and_deleting_it_keeps_their_values() {
        let dir = temp("rename");
        let store = ProfileStore::new(&dir);
        let base = base_profile(&store);
        store.derive(&base, "Child").unwrap();
        let renamed = store.rename(&base, "Root").unwrap();
        let child = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert_eq!(child.profile.base.as_deref(), Some("Root"));
        assert_eq!(child.profile.settings.get("frame_rate").map(String::as_str), Some("60"));
        store.delete(&renamed).unwrap();
        let child = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert!(child.profile.base.is_none() && child.base.is_none());
        assert_eq!(child.profile.settings.get("frame_rate").map(String::as_str), Some("60"), "its values stay");
        let text = std::fs::read_to_string(&child.path).unwrap();
        assert!(!text.contains("base ="), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_base_or_a_cycle_loses_nothing() {
        let dir = temp("cycle");
        let store = ProfileStore::new(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ini"), "[profile]\nname = A\nbase = B\n[settings]\nframe_rate = 30\n").unwrap();
        std::fs::write(dir.join("b.ini"), "[profile]\nname = B\nbase = A\n[settings]\nupscaler = dlss\n").unwrap();
        std::fs::write(dir.join("c.ini"), "[profile]\nname = C\nbase = Gone\n[settings]\nframe_rate = 45\n").unwrap();
        let list = store.list();
        assert_eq!(list.len(), 3);
        let c = list.iter().find(|s| s.profile.name == "C").unwrap();
        assert!(c.base.is_none() && c.profile.settings.get("frame_rate").map(String::as_str) == Some("45"));
        store.save(&c.path, &c.profile).unwrap();
        assert!(std::fs::read_to_string(&c.path).unwrap().contains("frame_rate = 45"), "saved as it stood: the base is not here to diff against");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rebasing_keeps_the_effective_values() {
        let dir = temp("rebase");
        let store = ProfileStore::new(&dir);
        let base = base_profile(&store);
        let mut other = Profile::new("Other");
        other.settings.insert("frame_rate".into(), "30".into());
        let other = store.create(other).unwrap();
        let child = store.derive(&base, "Child").unwrap();
        store.rebase(&child, Some(&other.profile.name)).unwrap();
        let c = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert_eq!(c.profile.base.as_deref(), Some("Other"));
        assert_eq!(c.profile.settings.get("frame_rate").map(String::as_str), Some("60"), "the value it had stays, now an override");
        assert_eq!(c.profile.overrides_vs(c.base.as_ref().unwrap()), 3);
        store.rebase(&c, None).unwrap();
        let c = store.list().into_iter().find(|s| s.profile.name == "Child").unwrap();
        assert!(c.profile.base.is_none() && c.profile.settings.len() == 2 && c.profile.env.len() == 1);
        assert!(!c.profile.flat_text().contains("base ="));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
