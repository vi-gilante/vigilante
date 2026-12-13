//! The window's state and what it can say about itself.

use super::*;

pub(super) struct Fonts {
    pub(super) title: HFONT,
    pub(super) brand: HFONT,
    pub(super) tab: HFONT,
    pub(super) body: HFONT,
    pub(super) bold: HFONT,
    pub(super) small: HFONT,
    pub(super) big: HFONT,
}

pub(super) struct Ui {
    pub(super) scale: f32,
    pub(super) fonts: Fonts,
    pub(super) brush_bg: HBRUSH,
    pub(super) page: Page,
    pub(super) group: usize,
    /// The mod shown on the MODS page.
    pub(super) msel: usize,
    pub(super) scroll: Vec<i32>,
    pub(super) pscroll: i32,
    /// The SESSIONS page: the sessions read so far (newest first), the chosen one by its log name, the
    /// list's scroll, whether a read is going on / has not delivered yet, and the chosen session's
    /// recorded profile (read once).
    pub(super) sess: Vec<super::super::sessions::Session>,
    pub(super) sess_sel: Option<String>,
    pub(super) sess_scroll: i32,
    pub(super) sess_loading: bool,
    pub(super) sess_fresh: bool,
    pub(super) sess_rec: Option<(String, Option<Profile>)>,
    pub(super) focus: Option<(usize, usize)>,
    /// A derived profile's settings page shows only what it overrides.
    pub(super) only_over: bool,
    pub(super) hover: Option<Action>,
    pub(super) hits: Vec<(RECT, Action)>,
    pub(super) groups: Vec<Group>,
    pub(super) store: ProfileStore,
    pub(super) profiles: Vec<Stored>,
    pub(super) sel: Option<usize>,
    pub(super) title: String,
    pub(super) gpu: String,
    /// Every display adapter the system lists, and the one chosen in the title bar (empty: Windows picks).
    pub(super) gpus: Vec<String>,
    pub(super) gpu_pick: String,
    pub(super) cache: String,
    pub(super) note: Option<(String, bool)>,
    pub(super) banner: Option<(i32, i32, Vec<u32>)>,
    pub(super) tracking: bool,
    pub(super) heap: Heap,
    pub(super) heap_choice: usize,
    pub(super) heap_waiting: Option<u32>,
    /// Why the last try to set the heap did not work.
    pub(super) heap_note: Option<String>,
    /// The Visual C++ runtime files the game would load, and why an install did not work.
    pub(super) runtime: Vec<super::super::vcredist::Found>,
    pub(super) runtime_note: Option<String>,
    /// MFG Unlocker's `winmm.dll` as the game's loader would find it (read at start and after an install).
    pub(super) mfg: super::super::mfg::Status,
    /// What is in the VISE folder (read at start and after an install).
    pub(super) vise: super::super::vise_install::Status,
    /// The graphics adapters as the run lists them; `gpus` holds their saved names.
    pub(super) adapters: Vec<vg_gpu::adapters::Adapter>,
    /// The installed memory in MiB (read at start); the Basics page's memory suggestion.
    pub(super) ram_mib: Option<u64>,
    /// The run command's arguments when the launcher opened in its place.
    pub(super) orig: Option<Vec<String>>,
    /// launcher-off.txt exists: the launcher is skipped when the game starts.
    pub(super) skip: bool,
    /// The folders as chosen on the Setup page.
    pub(super) paths: super::super::setup::Paths,
    /// What the installer says while it runs.
    pub(super) installing: Option<String>,
    /// LAUNCH was pressed for downloads: start the game when they are done.
    pub(super) launch_after: bool,
    /// The ADVANCED page: scroll, the filter text and whether only the set variables show.
    pub(super) escroll: i32,
    /// The SETUP page's scroll offset.
    pub(super) sscroll: i32,
    /// The SETUP page's cache-archive row (what the cache holds, the proposal, the run).
    pub(super) mig: super::super::migrate::Model,
    pub(super) search: super::wfield::Input,
    /// The server's command box on the PLAY page (Server/Online): its text, whether it has the keyboard,
    /// and the file its lines are appended to while a server game runs.
    pub(super) command: super::wfield::Input,
    pub(super) cfocus: bool,
    /// When STOP SERVER was pressed (the server was asked to stop).
    pub(super) stop_asked: Option<std::time::Instant>,
    pub(super) command_file: Option<std::path::PathBuf>,
    pub(super) eonly: bool,
    /// The search box has the keyboard, and the group the list is narrowed to (empty: all).
    pub(super) efocus: bool,
    pub(super) egroup: String,
    /// Keep the launcher open while the game runs (launcher-keep-open.txt).
    pub(super) keep: bool,
    /// The SAVES page: the library of archives, the chosen row, and the saves folder shown.
    pub(super) lib: Vec<(String, std::path::PathBuf)>,
    pub(super) save_sel: Option<usize>,
    /// The game this launcher started and still watches, its log lines, and whether the pane shows.
    pub(super) game: Option<std::process::Child>,
    pub(super) log: LogView,
    /// How far play.log and play.log.err have been read.
    pub(super) log_out: Follower,
    pub(super) log_err: Follower,
    /// The page's scrollbar as last drawn, and where in the thumb a drag took hold (pixels).
    pub(super) bar: Option<super::wscroll::Bar>,
    pub(super) bar_grab: Option<i32>,
    pub(super) log_head: String,
    pub(super) show_log: bool,
}

thread_local! {
    pub(super) static UI: RefCell<Option<Ui>> = const { RefCell::new(None) };
    pub(super) static PROMPT: RefCell<Option<String>> = const { RefCell::new(None) };
    pub(super) static PROMPT_DONE: Cell<bool> = const { Cell::new(false) };
}

/// Runs `f` on the state unless it is borrowed already or not made yet.
pub(super) fn with_ui<R>(f: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    UI.with(|u| u.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

impl Ui {
    /// The profile has the unlocker on, no DLL of its own named, and the game's loader would find none:
    /// the option would only log a warning, so the person is told how to get the file.
    pub(super) fn mfg_hint(&self, item: Item, p: &Profile) -> bool {
        item.is_mfg() && item.switch().is_some_and(|(_, on)| item.current(p) == on) && self.mfg == super::super::mfg::Status::NotInstalled && p.env.get("VIGILANTE_MFG_UNLOCKER_DLL").is_none_or(|v| v.trim().is_empty())
    }

    pub(super) fn current(&self) -> Option<&Stored> {
        self.sel.and_then(|i| self.profiles.get(i))
    }

    /// The card the game will run on: the profile's `VIGILANTE_GPU`, else the title bar's
    /// choice, else the launcher's environment, else the default one.
    pub(super) fn card(&self) -> Option<&vg_gpu::adapters::Adapter> {
        use vg_gpu::adapters::{automatic, select};
        let profile = self.current().and_then(|s| ["VIGILANTE_GPU", "VIGILANTE_GPU"].iter().find_map(|k| s.profile.env.get(*k)).map(|v| v.trim().to_owned())).filter(|v| !v.is_empty());
        let want = profile.or_else(|| Some(self.gpu_pick.clone()).filter(|v| !v.is_empty())).or_else(|| std::env::var("VIGILANTE_GPU").ok());
        want.and_then(|w| select(&w, &self.adapters)).or_else(|| automatic(&self.adapters)).and_then(|i| self.adapters.get(i))
    }

    /// An adapter's name as the list and the title bar write it.
    pub(super) fn label(&self, i: usize) -> String {
        let key = vg_gpu::adapters::keys(&self.adapters).get(i).cloned().unwrap_or_default();
        format!("{key}{}", self.adapters.get(i).map_or("", |a| a.kind.suffix()))
    }

    pub(super) fn say(&mut self, text: &str, ok: bool) {
        self.note = Some((text.to_owned(), ok));
    }

    pub(super) fn save_current(&mut self) {
        let Some(i) = self.sel else { return };
        let (path, profile) = (self.profiles[i].path.clone(), self.profiles[i].profile.clone());
        match self.store.save(&path, &profile) {
            Ok(()) if super::super::profile::is_shipped(&path) => {
                self.reload(Some(&profile.name));
                self.say(super::super::profile::SHIPPED_WARNING, false)
            }
            Ok(()) => {
                // What derives from it (and the override counts) are read again.
                self.reload(Some(&profile.name));
                self.say(&format!("Saved profile \"{}\"", profile.name), true)
            }
            Err(e) => self.say(&format!("Not saved: {e}"), false),
        }
    }

    pub(super) fn reload(&mut self, select: Option<&str>) {
        self.profiles = self.store.list();
        let at = select.and_then(|n| self.profiles.iter().position(|s| s.profile.name.eq_ignore_ascii_case(n)));
        self.sel = at.or(self.sel.filter(|&i| i < self.profiles.len())).or((!self.profiles.is_empty()).then_some(0));
    }

    /// The profiles as the PROFILES page lists them: each under its base, indented. (index, depth)
    pub(super) fn tree_order(&self) -> Vec<(usize, usize)> {
        fn walk(ps: &[Stored], at: usize, depth: usize, out: &mut Vec<(usize, usize)>, seen: &mut Vec<usize>) {
            if seen.contains(&at) || depth > 8 {
                return;
            }
            seen.push(at);
            out.push((at, depth));
            for (j, c) in ps.iter().enumerate() {
                if c.base.is_some() && c.profile.base.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&ps[at].profile.name)) {
                    walk(ps, j, depth + 1, out, seen);
                }
            }
        }
        let mut out = Vec::new();
        let mut seen = Vec::new();
        for (i, s) in self.profiles.iter().enumerate() {
            if s.base.is_none() {
                walk(&self.profiles, i, 0, &mut out, &mut seen);
            }
        }
        for i in 0..self.profiles.len() {
            if !seen.contains(&i) {
                out.push((i, 0));
            }
        }
        out
    }

    /// The indexes of the profile `i` and of every one derived from it, however far.
    pub(super) fn with_descendants(&self, i: usize) -> Vec<usize> {
        let mut out = vec![i];
        let mut k = 0;
        while k < out.len() {
            let name = self.profiles[out[k]].profile.name.clone();
            for (j, c) in self.profiles.iter().enumerate() {
                if !out.contains(&j) && c.profile.base.as_deref().is_some_and(|b| b.eq_ignore_ascii_case(&name)) {
                    out.push(j);
                }
            }
            k += 1;
        }
        out
    }

    fn setting(&self, key: &str) -> Option<String> {
        self.current().and_then(|s| s.profile.settings.get(key).cloned())
    }

    /// The status line: what is wrong, else the last note, else ready.
    pub(super) fn status(&self) -> (String, bool) {
        if self.current().is_none() {
            return ("Make or pick a profile first".to_owned(), false);
        }
        if self.title.is_empty() {
            return ("Choose the title: game_scarlett_master.exe".to_owned(), false);
        }
        self.note.clone().unwrap_or_else(|| ("Ready to launch".to_owned(), true))
    }

    pub(super) fn output_summary(&self) -> String {
        let res = self.setting("resolution").unwrap_or_else(|| "title default".to_owned());
        let fps = self.setting("frame_rate").map_or("default fps".to_owned(), |f| format!("{f} fps"));
        format!("{res} \u{b7} {fps}")
    }

    pub(super) fn render_summary(&self) -> String {
        let up = self.setting("upscaler").unwrap_or_else(|| "default".to_owned());
        match self.setting("upscaler_mode") {
            Some(m) => format!("{up} \u{b7} {m}"),
            None => up,
        }
    }

    /// The Frame generation cell: "Off", or the multiplier and what generates ("2x \u{b7} DLSS"). With no
    /// generator chosen it is what Auto means on the card (or "Auto" where the layer decides).
    pub(super) fn frame_generation_summary(&self) -> String {
        let how = self.setting("frame_generation").map_or("off".to_owned(), |m| m.to_ascii_lowercase());
        if how == "off" {
            return "Off".to_owned();
        }
        let generator = match self.setting("frame_generator").as_deref() {
            Some("dlss") => "DLSS",
            Some("fsr") => "FSR",
            Some("mvfg") => "MVFG",
            Some("ditto") => "DittoSR",
            _ => super::super::detect::auto_generator(self.card()).name().unwrap_or("Auto"),
        };
        format!("{how} \u{b7} {generator}")
    }

    /// The memory preset suggested for the card the game will run on (`None`: its memory is not known).
    pub(super) fn memory_preset(&self) -> Option<super::super::detect::Preset> {
        super::super::detect::memory_preset(self.card().and_then(|c| c.memory_mib))
    }

    pub(super) fn target_summary(&self) -> (String, String) {
        let Some(p) = self.current().map(|s| &s.profile) else { return ("-".to_owned(), String::new()) };
        let console = STARTS.iter().find(|s| s.key == "console").map_or("", |s| match p.start_value(s) {
            "series-x" => "Series X",
            "series-s" => "Series S",
            _ => "as last chosen",
        });
        let mode = if p.menu.get("display_mode").is_some_and(|m| m == "borderless") { "borderless" } else { "windowed" };
        (console.to_owned(), mode.to_owned())
    }
}
