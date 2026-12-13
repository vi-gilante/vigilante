//! What a click does: tabs, menus, the profile buttons, Browse and LAUNCH.

use super::*;

pub(super) fn message(owner: HWND, text: &str, caption: &str, flags: u32) -> i32 {
    super::msgbox::show(owner, text, caption, flags)
}

/// A popup menu under `below` (client pixels); the chosen index.
fn popup(hwnd: HWND, below: RECT, items: &[String], checked: Option<usize>) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    drop_down(hwnd, below, items, checked)
}

fn rect_of(ui: &Ui, a: Action) -> RECT {
    ui.hits.iter().rev().find(|(_, x)| *x == a).map_or(RECT { left: 0, top: 0, right: 0, bottom: 0 }, |(r, _)| *r)
}

fn console_index(p: &Profile) -> usize {
    start("console").map_or(0, |s| s.values.iter().position(|v| v.0 == p.start_value(s)).unwrap_or(0))
}

pub(super) fn apply_choice(ui: &mut Ui, g: usize, i: usize, n: usize) {
    let item = ui.groups[g].items[i];
    let basics = ui.groups[g].is_basics();
    let Some(sel) = ui.sel else { return };
    let card = ui.card().cloned();
    // One change of the profile, one save: the same option as at home, whichever group the row is in.
    let note = item.choose_in(basics, &mut ui.profiles[sel].profile, n, card.as_ref());
    ui.save_current();
    if let Some(text) = note {
        ui.say(text, true);
    }
}

/// Basics: the suggested memory budgets, set on the click and only then (nothing else is touched).
pub(super) fn apply_preset(ui: &mut Ui) {
    let (Some(sel), Some(preset)) = (ui.sel, ui.memory_preset()) else { return };
    super::super::detect::apply(&mut ui.profiles[sel].profile, &preset);
    ui.save_current();
    ui.say(&format!("Memory preset applied ({}): streaming {}, card {}", preset.name, if preset.stream.is_empty() { "default" } else { preset.stream }, if preset.card.is_empty() { "default" } else { preset.card }), true);
}

/// The option of row `i` in group `g` is the unlocker, on, with no file for the game to load.
fn mfg_hint(ui: &Ui, g: usize, i: usize) -> bool {
    ui.current().is_some_and(|s| ui.mfg_hint(ui.groups[g].items[i], &s.profile))
}

pub(super) fn click(hwnd: HWND, a: Action) {
    match a {
        Action::Tab(p) => {
            let empty_library = with_ui(|ui| {
                ui.page = p;
                ui.efocus = false;
                p == Page::Saves && ui.lib.is_empty()
            })
            .unwrap_or(false);
            // The SESSIONS page reads the logs on a thread (kept summaries come at once).
            if p == Page::Sessions {
                with_ui(|ui| super::wsessions::start_scan(hwnd, ui));
            }
            // The SETUP page looks (read-only) at the cache for files that could move into the archive, once.
            if p == Page::Setup {
                super::wsetup::mig_scan_first(hwnd);
            }
            // A release holds only the program, so the save library may not be there: the first time the
            // SAVES page is opened with an empty one, the same download as "Update the list" runs.
            static TRIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if empty_library && !TRIED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                // The SAVES page is drawn first, then the box goes over it.
                // SAFETY: our own window.
                unsafe {
                    InvalidateRect(hwnd, null(), 0);
                    UpdateWindow(hwnd);
                }
                super::wsaves::click(hwnd, Action::SaveFetch);
            }
        }
        Action::GpuChip => {
            let Some((rect, gpus, labels, pick)) = with_ui(|ui| (rect_of(ui, Action::GpuChip), ui.gpus.clone(), (0..ui.gpus.len()).map(|i| ui.label(i)).collect::<Vec<_>>(), ui.gpu_pick.clone())) else { return };
            let mut items = vec!["Automatic (Windows chooses)".to_owned()];
            items.extend(labels);
            let checked = if pick.is_empty() { 0 } else { gpus.iter().position(|g| *g == pick).map_or(0, |i| i + 1) };
            let Some(n) = popup(hwnd, rect, &items, Some(checked)) else { return };
            // The saved name, without what the list says about the adapter.
            let chosen = if n == 0 { String::new() } else { gpus[n - 1].clone() };
            match super::super::set_gpu_choice(&chosen) {
                Ok(()) => with_ui(|ui| {
                    ui.gpu_pick = chosen.clone();
                    let said = if chosen.is_empty() { "Graphics card: Windows chooses".to_owned() } else { format!("Graphics card: {chosen} (used at the next start)") };
                    ui.say(&said, true);
                }),
                Err(e) => with_ui(|ui| ui.say(&format!("The graphics card was not saved: {e}"), false)),
            };
        }
        // SAFETY (both): our own window.
        Action::Minimize => unsafe {
            ShowWindow(hwnd, SW_MINIMIZE);
        },
        Action::Close => unsafe {
            DestroyWindow(hwnd);
        },
        Action::Launch => launch(hwnd),
        // Handled by the pre-warm box itself.
        Action::PrewarmLaunch | Action::PrewarmSkip | Action::PromptOk | Action::PromptCancel | Action::MsgButton(_) | Action::FileRow(_) | Action::FileUp | Action::FileDrive(_) | Action::FileAll | Action::FileOk | Action::FileCancel | Action::FileName | Action::FrameClose => {}
        Action::SaveRow(_) | Action::SaveLoad | Action::SaveZip | Action::SaveFetch | Action::SaveRestore | Action::SaveOpen | Action::SaveBackups => super::wsaves::click(hwnd, a),
        Action::KeepOpen => {
            let want = with_ui(|ui| !ui.keep).unwrap_or(false);
            match super::super::set_keep_open(want) {
                Ok(()) => {
                    with_ui(|ui| ui.keep = want);
                }
                Err(e) => {
                    with_ui(|ui| ui.say(&format!("Not saved: {e}"), false));
                }
            }
        }
        Action::LogHide => {
            with_ui(|ui| ui.show_log = false);
        }
        Action::SessRow(i) => {
            with_ui(|ui| super::wsessions::choose(ui, i));
        }
        Action::SessOpenLog => {
            with_ui(|ui| super::wsessions::open_log(ui));
        }
        Action::SessCopy => {
            if let Some(Some(text)) = with_ui(|ui| super::wsessions::summary_text(ui)) {
                let ok = super::clip::set_text(hwnd.cast(), &text);
                with_ui(|ui| ui.say(if ok { "Summary copied" } else { "The summary could not be copied" }, ok));
            }
        }
        Action::LogShow => {
            with_ui(|ui| ui.show_log = true);
        }
        Action::PrewarmCell => with_ui(|ui| {
            let Some(sel) = ui.sel else { return };
            let Some(def) = start("prewarm") else { return };
            let p = &mut ui.profiles[sel].profile;
            let on = p.menu.get("prewarm").is_some_and(|v| v == "1");
            p.set_start(def, if on { "0" } else { "1" });
            ui.save_current();
            ui.say(if on { "Pre-warm off" } else { "Pre-warm on: LAUNCH compiles the cache first" }, true);
        })
        .unwrap_or(()),
        Action::Browse => browse(hwnd),
        Action::Group(g) => {
            with_ui(|ui| {
                ui.group = g;
                ui.scroll[g] = 0;
                ui.focus = None;
            });
        }
        Action::DisplayCell => {
            with_ui(|ui| {
                ui.page = Page::Settings;
                ui.group = ui.groups.iter().position(|g| g.name == "Display & Output").unwrap_or(0);
            });
        }
        Action::CacheCell | Action::Row(..) => {}
        Action::ProfileCell | Action::ProfileChip => {
            let Some((r, names, cur)) = with_ui(|ui| (rect_of(ui, a), ui.profiles.iter().map(|s| s.profile.name.clone()).collect::<Vec<_>>(), ui.sel)) else { return };
            if let Some(n) = popup(hwnd, r, &names, cur) {
                with_ui(|ui| {
                    ui.sel = Some(n);
                    ui.note = None;
                });
            }
        }
        Action::TargetCell => {
            let Some((r, cur)) = with_ui(|ui| (rect_of(ui, a), ui.current().map(|s| console_index(&s.profile)))) else { return };
            let items: Vec<String> = start("console").map(|s| s.values.iter().map(|v| v.1.to_owned()).collect()).unwrap_or_default();
            if let Some(n) = popup(hwnd, r, &items, cur) {
                with_ui(|ui| {
                    if let (Some(i), Some(s)) = (ui.sel, start("console")) {
                        ui.profiles[i].profile.set_start(s, s.values[n].0);
                        ui.save_current();
                    }
                });
            }
        }
        Action::Drop(g, i) => {
            let Some(Some((r, options, cur))) = with_ui(|ui| ui.current().map(|s| (rect_of(ui, a), ui.groups[g].items[i].options_in(ui.groups[g].is_basics(), &s.profile, ui.card()), ui.groups[g].items[i].current(&s.profile)))) else { return };
            if let Some(n) = popup(hwnd, r, &options, Some(cur)) {
                let hint = with_ui(|ui| {
                    apply_choice(ui, g, i, n);
                    mfg_hint(ui, g, i)
                });
                if hint == Some(true) {
                    super::wsetup::offer_mfg(hwnd);
                }
            }
        }
        Action::Seg(g, i, on) => {
            let hint = with_ui(|ui| {
                if let Some((off_i, on_i)) = ui.groups[g].items[i].switch() {
                    apply_choice(ui, g, i, if on { on_i } else { off_i });
                }
                on && mfg_hint(ui, g, i)
            });
            // The unlocker was just turned on and there is no file for it: offer the download.
            if hint == Some(true) {
                super::wsetup::offer_mfg(hwnd);
            }
        }
        Action::Bindings(..) => edit_bindings(hwnd),
        Action::ApplyPreset => {
            with_ui(apply_preset);
        }
        Action::ModPick(n) => {
            with_ui(|ui| ui.msel = n);
        }
        Action::ModSwitch(n, on) => super::wmods::switch_mod(n, on),
        Action::ModSet(n, i, on) => super::wmods::switch_setting(n, i, on),
        Action::ModDrop(n, i) => super::wmods::choose(hwnd, n, i),
        Action::ModLink(n) => super::wmods::open_link(hwnd, n),
        Action::ModFile(n) => super::wmods::open_file(hwnd, n),
        Action::ModGet(n) => super::wmods::get(hwnd, n),
        Action::SkipLauncher => {
            let want = with_ui(|ui| !ui.skip).unwrap_or(false);
            match super::super::set_skipped(want) {
                Ok(()) => {
                    with_ui(|ui| ui.skip = want);
                }
                Err(e) => {
                    with_ui(|ui| ui.say(&format!("Not saved: {e}"), false));
                }
            }
        }
        Action::PathBrowse(_) | Action::PathDefault(_) | Action::CreateAll | Action::Install(_) | Action::InstallAll | Action::MigScan | Action::MigStart | Action::MigCancel => super::wsetup::click(hwnd, a),
        Action::HeapSet => set_chosen(hwnd),
        Action::HeapFix => set_recommended(hwnd),
        Action::DriverPage => open_driver_page(hwnd),
        Action::RuntimeFix => super::wruntime::offer(hwnd),
        Action::HeapRefresh => refresh(hwnd),
        // The mouse's own messages move the bar (win_proc).
        Action::ScrollBar => {}
        Action::LogEnd => {
            with_ui(|ui| ui.log.end());
        }
        Action::CommandBox => {
            with_ui(|ui| ui.cfocus = true);
        }
        Action::LogSend => {
            with_ui(|ui| {
                super::wsaves::send_command(ui);
                ui.cfocus = true;
            });
        }
        Action::LogFilter(n) => {
            with_ui(|ui| {
                if let Some(&(_, flag, _)) = super::wsaves::CHIPS.get(usize::from(n)) {
                    ui.log.toggle(flag);
                }
            });
        }
        Action::StopServer => {
            with_ui(|ui| super::wsaves::stop_server(ui));
        }
        Action::HeapSize => {
            let Some((r, cur)) = with_ui(|ui| (rect_of(ui, a), ui.heap_choice)) else { return };
            let names: Vec<String> = heap::CHOICES.iter().map(|m| format!("{m} MB")).collect();
            if let Some(n) = popup(hwnd, r, &names, Some(cur)) {
                with_ui(|ui| ui.heap_choice = n);
            }
        }
        Action::ProfSel(n) => {
            with_ui(|ui| {
                ui.sel = Some(n);
                ui.note = None;
            });
        }
        Action::EnvRow(i) => edit_row(hwnd, i),
        Action::EnvClear(i) => clear_row(i),
        Action::EnvFilter => {
            with_ui(|ui| ui.efocus = true);
        }
        Action::EnvFilterClear => {
            with_ui(|ui| {
                ui.search.field.clear();
                ui.escroll = 0;
                ui.efocus = true;
            });
        }
        Action::EnvGroup => pick_group(hwnd),
        Action::EnvOnlySet => {
            with_ui(|ui| {
                ui.eonly = !ui.eonly;
                ui.escroll = 0;
            });
        }
        Action::EnvAdd => add_row(hwnd),
        Action::EnvClearAll => {
            if message(hwnd, "Put every variable of this profile back to unset?", "Clear all", 0x24) == 6 {
                with_ui(|ui| {
                    if let Some(sel) = ui.sel {
                        ui.profiles[sel].profile.env.clear();
                        ui.save_current();
                    }
                });
            }
        }
        Action::ResetRow(g, i) => {
            with_ui(|ui| {
                let Some(sel) = ui.sel else { return };
                let item = ui.groups[g].items[i];
                let Some(base) = ui.profiles[sel].base.clone() else { return };
                item.reset_to(&mut ui.profiles[sel].profile, &base);
                ui.save_current();
            });
        }
        Action::OverrideFilter => {
            with_ui(|ui| {
                ui.only_over = !ui.only_over;
                ui.scroll.iter_mut().for_each(|s| *s = 0);
            });
        }
        Action::ProfDerive => derive_profile(hwnd),
        Action::ProfRebase => rebase_profile(hwnd, a),
        Action::ProfStandalone => standalone_profile(),
        Action::New => new_profile(hwnd),
        Action::Rename => rename_profile(hwnd),
        Action::Duplicate => duplicate_profile(),
        Action::Export => export_profile(hwnd),
        Action::UpdateCheck => super::wsetup::check_update(hwnd),
        Action::LangDrop => super::play::choose_language(hwnd),
        Action::Import => import_profile(hwnd),
        Action::Delete => delete_profile(hwnd),
    }
}

fn edit_bindings(hwnd: HWND) {
    let Some(Some(text)) = with_ui(|ui| ui.current().map(|s| layout::bindings(&s.profile))) else { return };
    let Some(new) = ask(hwnd, "Key bindings", "controls.ini lines, key = value, one per line:", &text, true) else { return };
    with_ui(|ui| {
        if let Some(i) = ui.sel {
            layout::set_bindings(&mut ui.profiles[i].profile, &new);
            ui.save_current();
        }
    });
}

fn new_profile(hwnd: HWND) {
    let Some(suggest) = with_ui(|ui| ui.store.free_name("Profile")) else { return };
    let Some(name) = ask(hwnd, "New profile", "Name of the new profile (every option at its default):", &suggest, false) else { return };
    with_ui(|ui| match ui.store.create(Profile::new(&name)) {
        Ok(s) => {
            let n = s.profile.name.clone();
            ui.reload(Some(&n));
            ui.say(&format!("Made profile \"{n}\""), true);
        }
        Err(e) => ui.say(&format!("Not made: {e}"), false),
    });
}

/// A profile whose values follow the selected one: it starts with every value inherited.
fn derive_profile(hwnd: HWND) {
    let Some(Some((cur, suggest))) = with_ui(|ui| ui.current().cloned().map(|c| (ui.store.free_name(&format!("{} custom", c.profile.name)), c)).map(|(n, c)| (c, n))) else { return };
    let Some(name) = ask(hwnd, "New profile from this one", &format!("Name of the new profile. It starts as {} and follows it: only what you change is its own.", cur.profile.name), &suggest, false) else { return };
    with_ui(|ui| match ui.store.derive(&cur, &name) {
        Ok(s) => {
            let n = s.profile.name.clone();
            ui.reload(Some(&n));
            ui.say(&format!("Made \"{n}\", based on \"{}\"", cur.profile.name), true);
        }
        Err(e) => ui.say(&format!("Not made: {e}"), false),
    });
}

/// Another base for the selected profile (or none): the values it has now stay, what it overrides changes.
fn rebase_profile(hwnd: HWND, a: Action) {
    let Some(Some((r, cur, names, cur_at, ids))) = with_ui(|ui| {
        let sel = ui.sel?;
        let skip = ui.with_descendants(sel);
        let mut names = vec!["(none: a profile of its own)".to_owned()];
        let mut ids = vec![None];
        for (i, s) in ui.profiles.iter().enumerate() {
            if !skip.contains(&i) {
                names.push(s.profile.name.clone());
                ids.push(Some(i));
            }
        }
        let cur_base = ui.profiles[sel].profile.base.clone().unwrap_or_default();
        let at = ids.iter().position(|i| i.is_some_and(|i| ui.profiles[i].profile.name.eq_ignore_ascii_case(&cur_base))).unwrap_or(0);
        Some((rect_of(ui, a), ui.profiles[sel].clone(), names, at, ids))
    }) else {
        return;
    };
    let Some(n) = popup(hwnd, r, &names, Some(cur_at)) else { return };
    with_ui(|ui| {
        let base = ids[n].map(|i| ui.profiles[i].profile.name.clone());
        match ui.store.rebase(&cur, base.as_deref()) {
            Ok(()) => {
                ui.reload(Some(&cur.profile.name));
                match base {
                    Some(b) => ui.say(&format!("\"{}\" is now based on \"{b}\": its values are unchanged, what differs from \"{b}\" is its own", cur.profile.name), true),
                    None => ui.say(&format!("\"{}\" has no base now: all its values are its own", cur.profile.name), true),
                }
            }
            Err(e) => ui.say(&format!("Not changed: {e}"), false),
        }
    });
}

/// The selected profile keeps its values and stops following its base.
fn standalone_profile() {
    with_ui(|ui| {
        let Some(cur) = ui.current().cloned() else { return };
        match ui.store.rebase(&cur, None) {
            Ok(()) => {
                ui.reload(Some(&cur.profile.name));
                ui.say(&format!("\"{}\" is a profile of its own now", cur.profile.name), true);
            }
            Err(e) => ui.say(&format!("Not changed: {e}"), false),
        }
    });
}

fn rename_profile(hwnd: HWND) {
    let Some(Some(cur)) = with_ui(|ui| ui.current().cloned()) else { return };
    let Some(name) = ask(hwnd, "Rename profile", "New name:", &cur.profile.name, false) else { return };
    with_ui(|ui| match ui.store.rename(&cur, &name) {
        Ok(s) => {
            let n = s.profile.name.clone();
            ui.reload(Some(&n));
            ui.say(&format!("Renamed to \"{n}\""), true);
        }
        Err(e) => ui.say(&format!("Not renamed: {e}"), false),
    });
}

fn duplicate_profile() {
    with_ui(|ui| {
        let Some(cur) = ui.current().cloned() else { return };
        match ui.store.duplicate(&cur) {
            Ok(s) => {
                let name = s.profile.name.clone();
                ui.reload(Some(&name));
                ui.say(&format!("Duplicated as \"{name}\""), true);
            }
            Err(e) => ui.say(&format!("Not duplicated: {e}"), false),
        }
    });
}

/// A file chosen (or named, if `save`) in the launcher's picker.
fn pick_file(hwnd: HWND, save: bool, filter: &str, name: &str) -> Option<std::path::PathBuf> {
    let (mode, title) = if save { (super::files::Mode::Save, "Save profile") } else { (super::files::Mode::Open, "Open profile") };
    super::files::pick(hwnd, mode, title, filter, name, std::path::Path::new(""))
}

/// Writes the selected profile (picture settings, start options, controls and VIGILANTE_ variables) to a file.
fn export_profile(hwnd: HWND) {
    let Some(Some(cur)) = with_ui(|ui| ui.current().cloned()) else { return };
    let Some(to) = pick_file(hwnd, true, "VIgilante profile *.ini", &format!("{}.ini", super::super::profile::file_stem(&cur.profile.name))) else { return };
    with_ui(|ui| match std::fs::write(&to, cur.profile.flat_text()) {
        Ok(()) => ui.say(&format!("Exported to {}", to.display()), true),
        Err(e) => ui.say(&format!("Not exported: {e}"), false),
    });
}

/// Adds a profile from an exported file, under a free name.
fn import_profile(hwnd: HWND) {
    let Some(from) = pick_file(hwnd, false, "VIgilante profile *.ini", "") else { return };
    let fallback = from.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
    with_ui(|ui| match std::fs::read_to_string(&from).map_err(Into::into).and_then(|t: String| ui.store.import_text(&t, &fallback)) {
        Ok(s) => {
            let name = s.profile.name.clone();
            ui.reload(Some(&name));
            ui.say(&format!("Imported as \"{name}\""), true);
        }
        Err(e) => ui.say(&format!("Not imported: {e}"), false),
    });
}

fn delete_profile(hwnd: HWND) {
    let Some(Some(cur)) = with_ui(|ui| ui.current().cloned()) else { return };
    // MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2
    if message(hwnd, &format!("Delete the profile \"{}\"? Its file is removed.", cur.profile.name), "Delete profile", 0x4 | 0x30 | 0x100) != 6 {
        return;
    }
    with_ui(|ui| match ui.store.delete(&cur) {
        Ok(()) => {
            ui.sel = None;
            ui.reload(None);
            ui.say(&format!("Deleted \"{}\"", cur.profile.name), true);
        }
        Err(e) => ui.say(&format!("Not deleted: {e}"), false),
    });
}

fn browse(hwnd: HWND) {
    let start = with_ui(|ui| std::path::PathBuf::from(&ui.title)).unwrap_or_default();
    let Some(path) = super::files::pick(hwnd, super::files::Mode::Open, "Choose the title", "Title executable game_scarlett_master.exe;*.exe", "", &start) else {
        return;
    };
    with_ui(|ui| {
        ui.title = path.to_string_lossy().into_owned();
        ui.note = None;
    });
}

fn launch(hwnd: HWND) {
    if super::wsaves::running() {
        message(hwnd, "The game is running already.", "VIgilante", 0x40);
        return;
    }
    let Some((_profile, title)) = with_ui(|ui| (ui.current().map(|s| s.profile.clone()), ui.title.clone())).and_then(|(p, t)| p.map(|p| (p, t))) else {
        message(hwnd, "Choose or make a profile first.", "VIgilante", 0x30);
        return;
    };
    if title.is_empty() {
        message(hwnd, "Choose the title first: the game folder's game_scarlett_master.exe.", "VIgilante", 0x30);
        return;
    }
    // First run: folders to make, components to fetch. Asked, never done unasked.
    if !super::wsetup::preflight(hwnd) {
        return;
    }
    launch_now(hwnd);
}

/// Starts the title with the chosen profile (the questions are answered).
pub(super) fn launch_now(hwnd: HWND) {
    let orig = with_ui(|ui| ui.orig.clone()).flatten();
    let Some((profile, title)) = with_ui(|ui| (ui.current().map(|s| s.profile.clone()), ui.title.clone())).and_then(|(p, t)| p.map(|p| (p, t))) else { return };
    if profile.menu.get("prewarm").is_some_and(|v| v == "1") {
        // The pre-warm box: Skip hands the rest to the game's own warm-up; Esc backs out.
        if super::prewarm::run(hwnd, &profile, &title, orig.as_deref()) == super::prewarm::Outcome::Cancel {
            return;
        }
    }
    match super::super::launch(&profile, std::path::Path::new(&title), orig.as_deref()) {
        Ok(mut child) => {
            // A game that stops within three seconds failed to start: say why instead of closing.
            for _ in 0..30 {
                std::thread::sleep(std::time::Duration::from_millis(100));
                if let Ok(Some(status)) = child.try_wait() {
                    let logs = super::super::paths().logs();
                    let tail = super::super::run_error_tail(&logs);
                    let full = format!("The game stopped right away ({status}).\n\n{tail}\n\nFull output: {}", logs.join("play.log.err").display());
                    if tail.contains("no replacement shaders") {
                        // The replacement shaders are missing: offer to fetch (or repair) them from here.
                        // MB_YESNO | MB_ICONERROR
                        if super::msgbox::show(hwnd, &format!("{full}\n\nThe replacement shaders are missing. Download and repair them now, then start the game?"), "Not running", 0x4 | 0x10) == 6 {
                            with_ui(|ui| ui.launch_after = true);
                            super::wsetup::start_install(hwnd, vec!["shaders"]);
                        }
                        return;
                    }
                    message(hwnd, &full, "Not running", 0x10);
                    return;
                }
            }
            with_ui(|ui| {
                let dir = ui.store.dir.clone();
                let _ = (Last { title: title.clone(), profile: profile.name.clone() }).save(&dir);
            });
            if with_ui(|ui| ui.keep).unwrap_or(false) {
                // Stay open: watch the game and show its log on the PLAY page.
                super::wsaves::watch(hwnd, child);
            } else {
                // SAFETY: our own window.
                unsafe { DestroyWindow(hwnd) };
            }
        }
        Err(e) => {
            message(hwnd, &format!("{e:#}"), "Not started", 0x10);
        }
    }
}
