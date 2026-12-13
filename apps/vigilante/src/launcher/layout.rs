//! What the settings page shows: the options sorted into groups, and how
//! each one reads and writes a [`Profile`]. No window code, so it is
//! tested.

use vg_game::settings::{Page, SETTINGS};
use vg_gpu::adapters::Adapter;

use super::detect;
use super::profile::{Profile, STARTS, Store, start};

/// One row of the settings page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    /// `SETTINGS[i]`.
    Setting(usize),
    /// `STARTS[i]`.
    Start(usize),
    /// `ENV_TOGGLES[i]`: an off/on switch kept as a variable of the profile's [env].
    Env(usize),
    /// The `controls.ini` lines that are not a known option (key bindings).
    Bindings,
    /// Basics only: the memory preset suggested for this PC (a row with its own button, no value).
    Recommend,
}

/// An off/on option that is an environment variable of the profile (off = not set).
pub struct EnvToggle {
    pub env: &'static str,
    pub label: &'static str,
    pub about: &'static str,
}

pub const ENV_TOGGLES: &[EnvToggle] = &[EnvToggle {
    env: "VIGILANTE_SCOPED_COPY_BARRIER",
    label: "Scoped copy barrier",
    about: "Opt-in, off by default. The layer's waits around buffer copies name only the buffer stages instead of the whole GPU. Measured as no significant gain on an RTX 4070 (within run-to-run noise); it may help other cards. If you see stale data or flicker, turn it off.",
}];

pub struct Group {
    pub name: &'static str,
    pub items: Vec<Item>,
    /// Section titles: the title shown before the item at this index.
    pub heads: Vec<(usize, &'static str)>,
    /// Marked "new" in the sidebar (Basics, for 3.1.1).
    pub new: bool,
}

/// The first group: the options most people change, each also in its home group below (the same
/// option, so a change in one shows in the other).
pub const BASICS: &str = "Basics";

/// The Basics sections and their options; `@recommend` is the memory preset row.
const BASICS_ROWS: &[(&str, &[&str])] = &[
    ("Console and window", &["console", "display_mode", "language"]),
    ("Picture", &["resolution", "frame_rate", "upscaler", "upscaler_mode", "depth_of_field"]),
    ("Frame generation", &["frame_generation", "frame_generator"]),
    ("World", &["draw_scale", "traffic_density", "crowd_density"]),
    ("Ray tracing", &["ray_tracing"]),
    ("Memory", &["stream_budget", "card_budget", "@recommend"]),
];

/// The height of a section title in the Basics page, before scaling.
pub const HEAD_H: i32 = 34;

impl Group {
    pub fn is_basics(&self) -> bool {
        self.name == BASICS
    }

    /// Where the rows go: the y of each row of `visible` (indexes into `items`) and of the section
    /// titles that have a row under them, from 0, and the whole height. A section with no visible row
    /// shows no title.
    pub fn place(&self, visible: &[usize], row_h: i32) -> Placed {
        let mut out = Placed { rows: Vec::new(), heads: Vec::new(), total: 0 };
        let mut last = None;
        for &i in visible {
            let head = self.heads.iter().rev().find(|(at, _)| *at <= i).copied();
            if let Some((at, title)) = head.filter(|(at, _)| last != Some(*at)) {
                out.heads.push((out.total, title));
                out.total += HEAD_H;
                last = Some(at);
            }
            out.rows.push(out.total);
            out.total += row_h;
        }
        out
    }

    /// The title of an item as this group shows it.
    pub fn label(&self, item: Item) -> &'static str {
        item.label_in(self.is_basics())
    }
}

/// The result of [`Group::place`].
pub struct Placed {
    pub rows: Vec<i32>,
    pub heads: Vec<(i32, &'static str)>,
    pub total: i32,
}

/// The group (not Basics) an item belongs to: where "also in ..." leads.
pub fn home_group(groups: &[Group], item: Item) -> Option<usize> {
    groups.iter().position(|g| !g.is_basics() && g.items.contains(&item))
}

const DISPLAY: &[&str] = &["console", "display_mode", "stretch", "resolution", "hud_placement", "hud_scale", "safezone_min_x", "safezone_min_y", "loading_art", "uw_prompt_fix", "fov_scale", "frame_rate", "sync_interval", "gamma", "exposure", "scaling_mode", "language", "first_person"];
const UPSCALING: &[&str] = &[
    "upscaler",
    "upscaler_mode",
    "upscaler_sharpening",
    "frame_generation",
    "frame_generator",
    "mfg_unlocker",
    "reflex",
    "taa",
    "motion_blur",
    "motion_blur_limit",
    "motion_blur_scale",
    "depth_of_field",
];
const ENGINE: &[&str] = &["stream_budget", "card_budget", "texture_detail", "nvapi_cvv", "advisor", "perf_overlay", "prewarm", "ray_tracing", "even_pace", "live_frame_log", "draw_scale", "crowd_density", "traffic_density"];
const GAME: &[&str] = &["prompts", "ds_triggers", "vehicle_auto_center", "sensitivity", "aim_sensitivity", "invert_y", "wheel_invert"];

/// The groups in the order of the sidebar. Every option is in exactly one;
/// the untested settings are the last group.
pub fn groups() -> Vec<Group> {
    let find = |key: &str| -> Option<Item> {
        SETTINGS.iter().position(|s| s.key == key).map(Item::Setting).or_else(|| STARTS.iter().position(|s| s.key == key).map(Item::Start))
    };
    let make = |name, keys: &[&str]| Group { name, items: keys.iter().filter_map(|k| find(k)).collect(), heads: Vec::new(), new: false };
    let mut game = make("Game & Cache", GAME);
    game.items.push(Item::Bindings);
    let mut engine = make("Engine & Memory", ENGINE);
    engine.items.extend((0..ENV_TOGGLES.len()).map(Item::Env));
    let advanced = Group { name: "Advanced Quality", items: SETTINGS.iter().enumerate().filter(|(_, s)| s.page == Page::Untested).map(|(i, _)| Item::Setting(i)).collect(), heads: Vec::new(), new: false };
    let mut basics = Group { name: BASICS, items: Vec::new(), heads: Vec::new(), new: true };
    for (title, keys) in BASICS_ROWS {
        let at = basics.items.len();
        let items: Vec<Item> = keys.iter().filter_map(|k| if *k == "@recommend" { Some(Item::Recommend) } else { find(k) }).collect();
        if !items.is_empty() {
            basics.heads.push((at, *title));
            basics.items.extend(items);
        }
    }
    vec![basics, make("Display & Output", DISPLAY), make("Upscaling & Quality", UPSCALING), engine, game, advanced]
}

impl Item {
    pub fn label(self) -> &'static str {
        match self {
            Item::Setting(i) => SETTINGS[i].label,
            Item::Start(i) => STARTS[i].label,
            Item::Env(i) => ENV_TOGGLES[i].label,
            Item::Bindings => "Key bindings",
            Item::Recommend => "Recommended memory preset",
        }
    }

    /// The option's key in `SETTINGS` (`None` for the other kinds).
    pub fn key(self) -> Option<&'static str> {
        match self {
            Item::Setting(i) => Some(SETTINGS[i].key),
            _ => None,
        }
    }

    /// The title in the Basics group, where a few options have a plainer name.
    pub fn label_in(self, basics: bool) -> &'static str {
        match (basics, self.key()) {
            (true, Some("draw_scale")) => "View distance",
            _ => self.label(),
        }
    }

    /// The choices as the group shows them. Basics writes the render size and scale into the upscaler
    /// modes, and the frame generator's first entry says what "Auto" is on `card`; every other row (and every
    /// other group) lists what `options` does. The index of a choice is the same everywhere.
    pub fn options_in(self, basics: bool, p: &Profile, card: Option<&Adapter>) -> Vec<String> {
        let mut o = self.options();
        let (true, Item::Setting(i)) = (basics, self) else { return o };
        match SETTINGS[i].key {
            "upscaler_mode" => {
                let size = p.settings.get("resolution").and_then(|r| detect::parse_size(r));
                for (n, c) in SETTINGS[i].choices.iter().enumerate() {
                    o[n + 1] = detect::mode_label(c.text, c.value as f32, size);
                }
                // The first entry is what the layer does with no key: its own default mode.
                let default = SETTINGS[i].target.layer_default().and_then(|d| SETTINGS[i].choices.iter().find(|c| c.text == d));
                if let Some(c) = default {
                    o[0] = format!("Default: {}", detect::mode_label(c.text, c.value as f32, size));
                }
            }
            "frame_generator" => o[0] = detect::auto_generator(card).label().to_owned(),
            _ => {}
        }
        o
    }

    /// The text of the choice now, as the group shows it.
    pub fn shown_in(self, basics: bool, p: &Profile, card: Option<&Adapter>) -> String {
        match self {
            Item::Bindings => self.shown(p),
            _ => self.options_in(basics, p, card).get(self.current(p)).cloned().unwrap_or_default(),
        }
    }

    /// [`choose`](Self::choose) from a group's row. Turning frame generation on in Basics, on a card whose
    /// "Auto" is MVFG (RTX 20 and 30), also names MVFG as the generator in the same change, so what
    /// the Auto entry says is what runs; the text says so. Choosing another generator (or the original
    /// row) is not touched.
    pub fn choose_in(self, basics: bool, p: &mut Profile, idx: usize, card: Option<&Adapter>) -> Option<&'static str> {
        self.choose(p, idx);
        if basics && self.key() == Some("frame_generation") && idx > 0 && !p.settings.contains_key("frame_generator") && detect::auto_generator(card) == detect::Auto::Mvfg {
            p.set_setting("frame_generator", Some("mvfg"));
            return Some("Frame generator set to MVFG, which is Auto on this card");
        }
        None
    }

    pub fn about(self) -> &'static str {
        match self {
            Item::Setting(i) => SETTINGS[i].about,
            Item::Start(i) => STARTS[i].about,
            Item::Env(i) => ENV_TOGGLES[i].about,
            Item::Recommend => "A memory preset for this PC's card. It is a suggestion: nothing changes until you press Apply preset, and it sets only the streaming and card memory budgets.",
            Item::Bindings => "Extra lines of controls.ini (key = value), one per line. Keys set here are for the older mouse and keyboard (VIGILANTE_KBM_EXPERIMENTAL=0); the default one reads bindings.ini, changed in the game with F1 > Keys.",
        }
    }

    /// The choices as shown. A `settings.ini` option starts with its default.
    pub fn options(self) -> Vec<String> {
        match self {
            Item::Setting(i) => std::iter::once("default".to_owned()).chain(SETTINGS[i].choices.iter().map(|c| vg_game::settings::choice_label(SETTINGS[i].target, c.text))).collect(),
            Item::Start(i) => STARTS[i].values.iter().map(|v| v.1.to_owned()).collect(),
            Item::Env(_) => vec!["off".to_owned(), "on".to_owned()],
            Item::Bindings | Item::Recommend => Vec::new(),
        }
    }

    /// The option that loads MFG Unlocker (`mfg_unlocker`).
    pub fn is_mfg(self) -> bool {
        matches!(self, Item::Start(i) if STARTS[i].key == "mfg_unlocker")
    }

    /// For an off/on start option: the index of "off" and of "on".
    pub fn switch(self) -> Option<(usize, usize)> {
        if matches!(self, Item::Env(_)) {
            return Some((0, 1));
        }
        let Item::Start(i) = self else { return None };
        let v = STARTS[i].values;
        let at = |t: &str| v.iter().position(|x| x.1 == t);
        (v.len() == 2).then(|| at("off").zip(at("on"))).flatten()
    }

    /// The index of the profile's choice among [`options`](Self::options).
    pub fn current(self, p: &Profile) -> usize {
        match self {
            Item::Setting(i) => {
                let def = &SETTINGS[i];
                p.settings.get(def.key).and_then(|v| def.choices.iter().position(|c| c.text.eq_ignore_ascii_case(v))).map_or(0, |n| n + 1)
            }
            Item::Start(i) => {
                let s = &STARTS[i];
                let v = p.start_value(s);
                s.values.iter().position(|x| x.0 == v).unwrap_or(0)
            }
            Item::Env(i) => usize::from(p.env.get(ENV_TOGGLES[i].env).is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))),
            Item::Bindings | Item::Recommend => 0,
        }
    }

    /// The text of the choice now.
    pub fn shown(self, p: &Profile) -> String {
        match self {
            Item::Bindings => match bindings(p).lines().count() {
                0 => "none".to_owned(),
                1 => "1 line".to_owned(),
                n => format!("{n} lines"),
            },
            _ => self.options().get(self.current(p)).cloned().unwrap_or_default(),
        }
    }

    /// Whether the profile's value of this option is not `base`'s.
    pub fn differs(self, p: &Profile, base: &Profile) -> bool {
        match self {
            Item::Setting(i) => p.settings.get(SETTINGS[i].key) != base.settings.get(SETTINGS[i].key),
            Item::Start(i) => {
                let s = &STARTS[i];
                let of = |q: &Profile| match s.store {
                    Store::Menu => q.menu.get(s.key).cloned(),
                    Store::Controls => q.controls.get(s.key).cloned(),
                };
                of(p) != of(base)
            }
            Item::Env(i) => p.env.get(ENV_TOGGLES[i].env) != base.env.get(ENV_TOGGLES[i].env),
            Item::Bindings => bindings(p) != bindings(base),
            Item::Recommend => false,
        }
    }

    /// Puts this option back to what `base` has.
    pub fn reset_to(self, p: &mut Profile, base: &Profile) {
        fn copy(to: &mut std::collections::BTreeMap<String, String>, from: &std::collections::BTreeMap<String, String>, key: &str) {
            match from.get(key) {
                Some(v) => to.insert(key.to_owned(), v.clone()),
                None => to.remove(key),
            };
        }
        match self {
            Item::Setting(i) => copy(&mut p.settings, &base.settings, SETTINGS[i].key),
            Item::Env(i) => copy(&mut p.env, &base.env, ENV_TOGGLES[i].env),
            Item::Start(i) => {
                let s = &STARTS[i];
                match s.store {
                    Store::Menu => copy(&mut p.menu, &base.menu, s.key),
                    Store::Controls => copy(&mut p.controls, &base.controls, s.key),
                }
            }
            Item::Bindings => {
                p.controls.retain(|k, _| start(k).is_some());
                for (k, v) in &base.controls {
                    if start(k).is_none() {
                        p.controls.insert(k.clone(), v.clone());
                    }
                }
            }
            Item::Recommend => {}
        }
    }

    /// Sets choice `idx` in the profile.
    pub fn choose(self, p: &mut Profile, idx: usize) {
        match self {
            Item::Setting(i) => {
                let def = &SETTINGS[i];
                p.set_setting(def.key, idx.checked_sub(1).and_then(|c| def.choices.get(c)).map(|c| c.text));
            }
            Item::Start(i) => {
                if let Some(v) = STARTS[i].values.get(idx) {
                    p.set_start(&STARTS[i], v.0);
                }
            }
            Item::Env(i) => {
                if idx == 1 {
                    p.env.insert(ENV_TOGGLES[i].env.to_owned(), "1".to_owned());
                } else {
                    p.env.remove(ENV_TOGGLES[i].env);
                }
            }
            Item::Bindings | Item::Recommend => {}
        }
    }
}

/// The profile's key bindings as the lines of an edit box.
pub fn bindings(p: &Profile) -> String {
    p.controls.iter().filter(|(k, _)| start(k).is_none()).map(|(k, v)| format!("{k} = {v}\r\n")).collect()
}

/// Replaces the profile's key bindings with the `key = value` lines of `text`.
pub fn set_bindings(p: &mut Profile, text: &str) {
    p.controls.retain(|k, _| start(k).is_some());
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with([';', '#']) {
            continue;
        }
        if let Some((k, v)) = t.split_once('=') {
            let (k, v) = (k.trim(), v.trim());
            if !k.is_empty() && !v.is_empty() && start(k).is_none() {
                p.controls.insert(k.to_owned(), v.to_owned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_is_in_exactly_one_home_group() {
        // Basics is the first group and only repeats options that have a home group below it.
        let gs = groups();
        assert!(gs[0].is_basics() && gs[0].new);
        assert_eq!(gs.iter().filter(|g| g.is_basics()).count(), 1);
        let all: Vec<Item> = gs.iter().filter(|g| !g.is_basics()).flat_map(|g| g.items.iter().copied()).collect();
        for item in &gs[0].items {
            assert!(*item == Item::Recommend || all.contains(item), "{} has no home group", item.label());
        }
        for i in 0..SETTINGS.len() {
            assert_eq!(all.iter().filter(|x| **x == Item::Setting(i)).count(), 1, "setting {}", SETTINGS[i].key);
        }
        for i in 0..STARTS.len() {
            assert_eq!(all.iter().filter(|x| **x == Item::Start(i)).count(), 1, "start {}", STARTS[i].key);
        }
        assert_eq!(all.iter().filter(|x| **x == Item::Bindings).count(), 1);
        for i in 0..ENV_TOGGLES.len() {
            assert_eq!(all.iter().filter(|x| **x == Item::Env(i)).count(), 1, "env toggle {}", ENV_TOGGLES[i].env);
        }
        assert_eq!(all.len(), SETTINGS.len() + STARTS.len() + ENV_TOGGLES.len() + 1);
    }

    fn setting(key: &str) -> Item {
        Item::Setting(SETTINGS.iter().position(|s| s.key == key).unwrap_or_else(|| panic!("{key}")))
    }

    fn startup(key: &str) -> Item {
        Item::Start(STARTS.iter().position(|s| s.key == key).unwrap_or_else(|| panic!("{key}")))
    }

    fn card(name: &str, vendor: u32) -> Adapter {
        Adapter { memory_mib: Some(12010), ..Adapter::new(name, vendor, vg_gpu::adapters::Kind::Hardware) }
    }

    #[test]
    fn basics_is_the_first_group_with_its_sections_and_names_no_row_twice() {
        let gs = groups();
        let b = &gs[0];
        assert_eq!(b.name, "Basics");
        assert_eq!(b.heads.iter().map(|h| h.1).collect::<Vec<_>>(), ["Console and window", "Picture", "Frame generation", "World", "Ray tracing", "Memory"]);
        let want = ["console", "display_mode", "language", "resolution", "frame_rate", "upscaler", "upscaler_mode", "depth_of_field", "frame_generation", "frame_generator", "draw_scale", "traffic_density", "crowd_density", "ray_tracing", "stream_budget", "card_budget"];
        let keys: Vec<&str> = b.items.iter().filter_map(|i| match i {
            Item::Setting(n) => Some(SETTINGS[*n].key),
            Item::Start(n) => Some(STARTS[*n].key),
            _ => None,
        }).collect();
        assert_eq!(keys, want);
        assert_eq!(b.items.last(), Some(&Item::Recommend));
        for (n, item) in b.items.iter().enumerate() {
            assert_eq!(b.items.iter().filter(|x| *x == item).count(), 1, "row {n}");
        }
        // The other groups keep their order and have no section titles.
        assert_eq!(gs.iter().skip(1).map(|g| g.name).collect::<Vec<_>>(), ["Display & Output", "Upscaling & Quality", "Engine & Memory", "Game & Cache", "Advanced Quality"]);
        assert!(gs.iter().skip(1).all(|g| g.heads.is_empty() && !g.new));
        // A name finds the group, whatever its place.
        assert_eq!(gs.iter().position(|g| g.name == "Display & Output"), Some(1));
        // The first row of a section is where its title points.
        assert_eq!(b.heads[0].0, 0);
        assert_eq!(b.items[b.heads[1].0], setting("resolution"));
    }

    #[test]
    fn a_row_of_basics_is_the_same_option_as_at_home_and_both_follow_each_other() {
        let gs = groups();
        for item in gs[0].items.iter().filter(|i| **i != Item::Recommend) {
            let home = home_group(&gs, *item).unwrap_or_else(|| panic!("{}", item.label()));
            let at = gs[home].items.iter().position(|x| x == item).unwrap();
            // The same Item value: the profile is the one place the value lives.
            assert_eq!(gs[home].items[at], *item);
            let mut p = Profile::new("p");
            let n = item.options().len();
            if n < 2 {
                continue;
            }
            // Flip in Basics: the home row reads it. Then flip at home: Basics reads it.
            item.choose_in(true, &mut p, n - 1, None);
            assert_eq!(gs[home].items[at].current(&p), n - 1, "{}", item.label());
            gs[home].items[at].choose_in(false, &mut p, 1, None);
            assert_eq!(item.current(&p), 1, "{}", item.label());
        }
        assert_eq!(home_group(&gs, setting("resolution")), Some(1));
        assert_eq!(home_group(&gs, setting("upscaler")), Some(2));
        assert_eq!(home_group(&gs, startup("stream_budget")), Some(3));
        assert_eq!(home_group(&gs, Item::Recommend), None);
    }

    #[test]
    fn a_flip_in_basics_writes_the_profile_once_and_resets_like_the_original() {
        let up = setting("upscaler");
        let mut p = Profile::new("p");
        up.choose_in(true, &mut p, 2, None);
        let text = p.to_text();
        assert_eq!(text.matches("upscaler =").count(), 1, "{text}");
        assert_eq!(Profile::from_text(&text, "x"), p);
        // The override badge and "from base" read the same Item: a change from the base differs, reset puts it back.
        let mut base = Profile::new("base");
        base.set_setting("upscaler", Some("dlss"));
        let mut own = base.clone();
        assert!(!up.differs(&own, &base));
        up.choose_in(true, &mut own, 3, None);
        assert!(up.differs(&own, &base));
        up.reset_to(&mut own, &base);
        assert!(!up.differs(&own, &base));
        assert_eq!(own.settings.get("upscaler").map(String::as_str), Some("dlss"));
        // Memory rows: a Start option through Basics reads at home and clears with the default.
        let sb = startup("stream_budget");
        sb.choose_in(true, &mut p, 3, None);
        assert_eq!(p.menu.get("stream_budget").map(String::as_str), Some("3000"));
        sb.choose_in(true, &mut p, 0, None);
        assert!(!p.menu.contains_key("stream_budget"));
    }

    #[test]
    fn the_mode_drop_down_in_basics_names_the_render_size_and_the_original_does_not() {
        let mode = setting("upscaler_mode");
        let mut p = Profile::new("p");
        p.set_setting("resolution", Some("2560x1440"));
        let basics = mode.options_in(true, &p, None);
        let home = mode.options_in(false, &p, None);
        assert_eq!(home, mode.options());
        assert_eq!(basics.len(), home.len());
        assert_eq!(basics[0], "Default: Performance (x0.50, 1280x720)");
        assert_eq!(basics[1], "Native (x1.00, 2560x1440)");
        assert_eq!(basics[3], "Quality (x0.67, 1712x960)");
        assert_eq!(basics[5], "Performance (x0.50, 1280x720)");
        // The same index means the same choice: picking "Quality" in Basics writes "quality".
        mode.choose_in(true, &mut p, 3, None);
        assert_eq!(p.settings.get("upscaler_mode").map(String::as_str), Some("quality"));
        assert_eq!(mode.shown_in(true, &p, None), "Quality (x0.67, 1712x960)");
        assert_eq!(mode.shown_in(false, &p, None), "quality");
        // A new output size changes the labels, not the choice.
        p.set_setting("resolution", Some("1920x1080"));
        assert_eq!(mode.shown_in(true, &p, None), "Quality (x0.67, 1280x720)");
        // No output size in the profile: the scale only.
        p.settings.remove("resolution");
        assert_eq!(mode.shown_in(true, &p, None), "Quality (x0.67)");
    }

    #[test]
    fn the_generator_drop_down_in_basics_starts_with_what_auto_is_here() {
        let generator = setting("frame_generator");
        let p = Profile::new("p");
        for (name, vendor, first) in [
            ("NVIDIA GeForce RTX 2070", vg_gpu::adapters::NVIDIA, "Auto (MVFG)"),
            ("NVIDIA GeForce RTX 3060", vg_gpu::adapters::NVIDIA, "Auto (MVFG)"),
            ("NVIDIA GeForce RTX 4070", vg_gpu::adapters::NVIDIA, "Auto (DLSS)"),
            ("AMD Radeon RX 7800 XT", 0x1002, "Auto (FSR)"),
            ("Intel(R) Arc(TM) A750", 0x8086, "Auto (the layer decides)"),
        ] {
            let c = card(name, vendor);
            let o = generator.options_in(true, &p, Some(&c));
            assert_eq!(o[0], first, "{name}");
            assert_eq!(&o[1..], &generator.options()[1..]);
            assert_eq!(generator.shown_in(true, &p, Some(&c)), first);
            // The original row keeps its own word for the same state.
            assert_eq!(generator.shown_in(false, &p, Some(&c)), "default");
        }
    }

    #[test]
    fn frame_generation_on_an_rtx_20_or_30_names_mvfg_in_the_same_change_and_nowhere_else_does() {
        let (fg, gen_) = (setting("frame_generation"), setting("frame_generator"));
        let rtx30 = card("NVIDIA GeForce RTX 3070", vg_gpu::adapters::NVIDIA);
        let rtx40 = card("NVIDIA GeForce RTX 4070", vg_gpu::adapters::NVIDIA);
        let mut p = Profile::new("p");
        assert_eq!(fg.choose_in(true, &mut p, 2, Some(&rtx30)), Some("Frame generator set to MVFG, which is Auto on this card"));
        assert_eq!(p.settings.get("frame_generation").map(String::as_str), Some("2x"));
        assert_eq!(p.settings.get("frame_generator").map(String::as_str), Some("mvfg"));
        assert_eq!(gen_.shown(&p), "mvfg");
        // Off writes nothing more; a generator already chosen stays; the original row never adds one.
        let mut q = Profile::new("q");
        q.set_setting("frame_generator", Some("fsr"));
        assert_eq!(fg.choose_in(true, &mut q, 2, Some(&rtx30)), None);
        assert_eq!(q.settings.get("frame_generator").map(String::as_str), Some("fsr"));
        let mut r = Profile::new("r");
        assert_eq!(fg.choose_in(false, &mut r, 2, Some(&rtx30)), None);
        assert!(!r.settings.contains_key("frame_generator"));
        let mut s = Profile::new("s");
        assert_eq!(fg.choose_in(true, &mut s, 2, Some(&rtx40)), None);
        assert!(!s.settings.contains_key("frame_generator"), "RTX 40: the layer picks DLSS, nothing is written");
        assert_eq!(fg.choose_in(true, &mut s, 0, Some(&rtx30)), None);
    }

    #[test]
    fn titles_sit_over_their_rows_and_a_filtered_page_drops_the_empty_ones() {
        let gs = groups();
        let b = &gs[0];
        let all: Vec<usize> = (0..b.items.len()).collect();
        let placed = b.place(&all, 68);
        assert_eq!(placed.heads.len(), 6);
        assert_eq!(placed.total, 68 * b.items.len() as i32 + 6 * HEAD_H);
        assert_eq!(placed.heads[0].0, 0);
        assert_eq!(placed.rows[0], HEAD_H);
        // Rows keep the standard height from one to the next, a title only between sections.
        assert_eq!(placed.rows[1] - placed.rows[0], 68);
        assert_eq!(placed.rows[3] - placed.rows[2], 68 + HEAD_H);
        // Only the frame generation rows: one title.
        let some: Vec<usize> = (0..b.items.len()).filter(|&i| matches!(b.items[i].key(), Some("frame_generation" | "frame_generator"))).collect();
        let p = b.place(&some, 68);
        assert_eq!(p.heads, [(0, "Frame generation")]);
        assert_eq!(p.rows, [HEAD_H, HEAD_H + 68]);
        // Another group has no titles: the old arithmetic.
        let d = &gs[1];
        let v: Vec<usize> = (0..d.items.len()).collect();
        let q = d.place(&v, 68);
        assert!(q.heads.is_empty() && q.rows[2] == 136 && q.total == 68 * d.items.len() as i32);
        assert_eq!(b.label(setting("draw_scale")), "View distance");
        assert_eq!(d.label(setting("draw_scale")), "Draw distance scale");
    }

    #[test]
    fn choosing_reads_back_and_default_clears() {
        let mut p = Profile::new("p");
        let ix = SETTINGS.iter().position(|s| s.key == "upscaler").unwrap();
        let up = Item::Setting(ix);
        up.choose(&mut p, 2);
        assert_eq!(up.current(&p), 2);
        assert_eq!(up.shown(&p), SETTINGS[ix].choices[1].text);
        up.choose(&mut p, 0);
        assert!(p.settings.is_empty());
        assert_eq!(up.shown(&p), "default");
        let console = Item::Start(STARTS.iter().position(|s| s.key == "console").unwrap());
        console.choose(&mut p, 2);
        assert_eq!(console.shown(&p), "Series S");
    }

    #[test]
    fn scoped_copy_barrier_toggle_is_off_by_default_and_sets_the_variable() {
        let at = ENV_TOGGLES.iter().position(|t| t.env == "VIGILANTE_SCOPED_COPY_BARRIER").unwrap();
        let item = Item::Env(at);
        let mut p = Profile::new("p");
        assert_eq!(item.current(&p), 0, "off by default");
        assert_eq!(item.switch(), Some((0, 1)));
        assert_eq!(item.shown(&p), "off");
        item.choose(&mut p, 1);
        assert_eq!(p.env.get("VIGILANTE_SCOPED_COPY_BARRIER").map(String::as_str), Some("1"));
        assert_eq!(item.current(&p), 1);
        // Set by hand in ADVANCED as "on" reads as on too.
        p.env.insert("VIGILANTE_SCOPED_COPY_BARRIER".to_owned(), "on".to_owned());
        assert_eq!(item.current(&p), 1);
        let base = Profile::new("base");
        assert!(item.differs(&p, &base));
        item.reset_to(&mut p, &base);
        assert!(!p.env.contains_key("VIGILANTE_SCOPED_COPY_BARRIER"));
        item.choose(&mut p, 1);
        item.choose(&mut p, 0);
        assert!(p.env.is_empty());
    }

    #[test]
    fn off_on_switches_are_found_whatever_their_order() {
        let adv = Item::Start(STARTS.iter().position(|s| s.key == "advisor").unwrap());
        assert_eq!(adv.switch(), Some((1, 0)));
        let ov = Item::Start(STARTS.iter().position(|s| s.key == "perf_overlay").unwrap());
        assert_eq!(ov.switch(), Some((1, 0)));
        let console = Item::Start(STARTS.iter().position(|s| s.key == "console").unwrap());
        assert_eq!(console.switch(), None);
    }

    #[test]
    fn bindings_round_trip_and_leave_known_controls() {
        let mut p = Profile::new("p");
        p.controls.insert("sensitivity".into(), "2".into());
        set_bindings(&mut p, "jump = space\r\n; no\r\nfire = mouse1\r\nsensitivity = 9\r\nbad\r\n");
        assert_eq!(bindings(&p), "fire = mouse1\r\njump = space\r\n");
        assert_eq!(p.controls.get("sensitivity").map(String::as_str), Some("2"));
        assert_eq!(Item::Bindings.shown(&p), "2 lines");
    }
}
