//! The SETUP page: where VIgilante's folders are, what a first run creates, and
//! the upscaler components that can be fetched. Nothing is created or
//! downloaded without a click or an answer to a question.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};


use super::super::mfg::{self, Plan, Status};
use super::super::migrate::{self, Phase};
use super::super::setup::{self, COMPONENTS, DIRS};
use super::super::update;
use super::*;

/// Posted to the window when the installer has something to say.
pub(super) const WM_SETUP: u32 = 0x8002;
/// Posted when the cache-archive row's scan or run has something to say.
pub(super) const WM_MIGRATE: u32 = 0x8003;
static MIG_MAIN: AtomicIsize = AtomicIsize::new(0);

fn post_mig() {
    // SAFETY: the window handle of this process; a failed post is harmless.
    unsafe { PostMessageW(MIG_MAIN.load(Ordering::SeqCst) as HWND, WM_MIGRATE, 0, 0) };
}

/// The first time the SETUP page is opened: a read-only look at the cache, on a thread of its own.
pub(super) fn mig_scan_first(hwnd: HWND) {
    MIG_MAIN.store(hwnd as isize, Ordering::SeqCst);
    with_ui(|ui| {
        if ui.mig.phase == Phase::Unchecked {
            let cache = ui.paths.get(setup::Dir::Cache).to_path_buf();
            ui.mig.start_scan(cache, post_mig);
        }
    });
}

/// The row's buttons. Nothing starts without a click, and the move asks first.
fn mig_click(hwnd: HWND, a: Action) {
    MIG_MAIN.store(hwnd as isize, Ordering::SeqCst);
    let cache = with_ui(|ui| ui.paths.get(setup::Dir::Cache).to_path_buf()).unwrap_or_default();
    match a {
        Action::MigScan => {
            with_ui(|ui| ui.mig.start_scan(cache, post_mig));
        }
        Action::MigCancel => {
            with_ui(|ui| ui.mig.cancel());
        }
        Action::MigStart => {
            let Some(Some(p)) = with_ui(|ui| match &ui.mig.phase {
                Phase::Ready(p) => Some(p.clone()),
                _ => None,
            }) else { return };
            // MB_OKCANCEL | MB_ICONQUESTION. The sentence is translated whole, then shown.
            let text = super::super::i18n::tr(&migrate::ask_text(&p, crate::archive_migrate::free_space(&cache.join(crate::archive_migrate::ARCHIVE_DIR)))).into_owned();
            if ask_yes_no(hwnd, &text, &super::super::i18n::tr(migrate::TITLE), 0x1 | 0x20) != 1 {
                return;
            }
            let started = with_ui(|ui| ui.mig.start_run(&p, &cache, post_mig)).unwrap_or(Ok(()));
            if let Err(e) = started {
                with_ui(|ui| ui.mig.phase = Phase::Failed(e));
            }
        }
        _ => {}
    }
}

struct Progress {
    text: String,
    finished: bool,
    errors: Vec<String>,
    done: Vec<&'static str>,
}

static PROGRESS: Mutex<Progress> = Mutex::new(Progress { text: String::new(), finished: false, errors: Vec::new(), done: Vec::new() });
static MAIN: AtomicIsize = AtomicIsize::new(0);

fn post() {
    // SAFETY: the window handle of this process; a failed post is harmless.
    unsafe { PostMessageW(MAIN.load(Ordering::SeqCst) as HWND, WM_SETUP, 0, 0) };
}

fn ask_yes_no(hwnd: HWND, text: &str, caption: &str, flags: u32) -> i32 {
    super::msgbox::show(hwnd, text, caption, flags)
}

/// Installs the components `ids` on a thread of its own.
pub(super) fn start_install(hwnd: HWND, ids: Vec<&'static str>) {
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    {
        let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        *p = Progress { text: "Starting...".to_owned(), finished: false, errors: Vec::new(), done: Vec::new() };
    }
    with_ui(|ui| ui.installing = Some("Starting...".to_owned()));
    let bin = super::super::bin_dir();
    std::thread::spawn(move || {
        for id in ids {
            let Some(c) = COMPONENTS.iter().find(|c| c.id == id) else { continue };
            let say = |t: &str| {
                PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).text = t.to_owned();
                post();
            };
            match setup::install(c, &bin, &say) {
                Ok(()) => PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).done.push(c.name),
                // MFG Unlocker's errors name it themselves (and are translated as whole sentences).
                Err(e) if c.id == "mfg" => PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).errors.push(format!("{e:#}")),
                Err(e) => PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).errors.push(format!("{}: {e:#}", c.name)),
            }
            post();
        }
        PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).finished = true;
        post();
    });
}

/// Downloads and installs VISE (the MODS page's button) on a thread of its own; what it has to say and its
/// end come back as the installer's do.
pub(super) fn start_vise(hwnd: HWND) {
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    {
        let mut p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        *p = Progress { text: "Starting...".to_owned(), finished: false, errors: Vec::new(), done: Vec::new() };
    }
    with_ui(|ui| ui.installing = Some("Starting...".to_owned()));
    std::thread::spawn(|| {
        let say = |t: &str| {
            PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).text = t.to_owned();
            post();
        };
        match super::super::vise_install::install(&say) {
            Ok(_) => PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).done.push(super::super::vise_install::NAME),
            Err(e) => PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).errors.push(format!("{e:#}")),
        }
        PROGRESS.lock().unwrap_or_else(|e| e.into_inner()).finished = true;
        post();
    });
}

/// What the update thread has to say: the newest release, or the end of the install.
enum Update {
    Latest(Result<update::Release, String>),
    /// `Err`: what went wrong, and whether it was refused for its signature.
    Installed(Result<(), (String, bool)>),
}
static UPDATE: Mutex<Option<Update>> = Mutex::new(None);

/// UPDATE: asks the releases for the newest version, on a thread of its own.
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The check made when the launcher opens: nothing is said unless a newer version is out.
pub(super) fn check_update_at_start(hwnd: HWND) {
    QUIET.store(true, Ordering::SeqCst);
    check_update(hwnd);
}

pub(super) fn check_update(hwnd: HWND) {
    if with_ui(|ui| ui.installing.is_some()) != Some(false) {
        return;
    }
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    with_ui(|ui| ui.installing = Some("Checking for a new version...".to_owned()));
    std::thread::spawn(|| {
        *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Update::Latest(update::latest().map_err(|e| format!("{e:#}"))));
        post();
    });
}

/// The update thread has something: ask before downloading, say what happened after.
fn update_arrived(hwnd: HWND) -> bool {
    let Some(msg) = UPDATE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return false };
    let quiet = matches!(msg, Update::Latest(_)) && QUIET.swap(false, Ordering::SeqCst);
    let current = env!("CARGO_PKG_VERSION");
    match msg {
        Update::Latest(Err(e)) => {
            with_ui(|ui| {
                ui.installing = None;
                if !quiet {
                    ui.say(&format!("No update check: {e}"), false);
                }
            });
        }
        Update::Latest(Ok(r)) if !update::newer(current, &r.tag) => {
            with_ui(|ui| {
                ui.installing = None;
                if !quiet {
                    ui.say(&format!("VIgilante v{current} is the newest ({})", r.tag), true);
                }
            });
        }
        Update::Latest(Ok(r)) => {
            let mb = r.size.div_ceil(1 << 20);
            // MB_OKCANCEL | MB_ICONQUESTION
            let yes = ask_yes_no(hwnd, &format!("{} is out (you have v{current}).

Download it (about {mb} MB) and replace vigilante.exe? The launcher then restarts by itself with the new version. The old one is kept as vigilante.exe.old until the next start.\n\nThe Default profiles are replaced by the new ones: Duplicate one first to keep changes to it.", r.tag), "Update", 0x1 | 0x20) == 1;
            if !yes {
                with_ui(|ui| ui.installing = None);
                return true;
            }
            with_ui(|ui| ui.installing = Some(format!("Downloading {}...", r.tag)));
            // The update box stays over the launcher while the work is done on a thread of its own.
            let progress = std::sync::Arc::new(update::Progress::default());
            let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (p, f, tag) = (progress.clone(), finished.clone(), r.tag.clone());
            std::thread::spawn(move || {
                let res = std::env::current_exe().map_err(anyhow::Error::from).and_then(|exe| update::install(&r, &exe, &p)).map_err(|e| (format!("{e:#}"), e.downcast_ref::<update::Refused>().is_some()));
                *UPDATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Update::Installed(res));
                f.store(true, Ordering::SeqCst);
            });
            super::updatebox::run(hwnd, &tag, progress, &finished);
            post();
        }
        Update::Installed(res) => {
            with_ui(|ui| ui.installing = None);
            match res {
                Ok(()) => match update::relaunch() {
                    // The new launcher is up: this one is done.
                    Ok(()) => std::process::exit(0),
                    Err(e) => {
                        ask_yes_no(hwnd, &format!("Updated, but the new version did not start by itself ({e:#}). Close the launcher and open it again."), "Update", 0x40);
                    }
                },
                Err((e, refused)) => {
                    with_ui(|ui| ui.say(&format!("Not updated: {e}"), false));
                    if refused {
                        // MB_ICONWARNING, one button.
                        ask_yes_no(hwnd, &format!("{e}\n\nYour VIgilante was not changed. If this keeps happening, do not run a copy from elsewhere: get the release from {} and check its SHA-256 against the release notes.", update::RELEASES_PAGE), "Update refused", 0x30);
                    }
                }
            }
        }
    }
    true
}

/// A message from the installer thread arrives.
pub(super) fn arrived(hwnd: HWND) {
    if update_arrived(hwnd) {
        return;
    }
    let (text, finished, errors, done) = {
        let p = PROGRESS.lock().unwrap_or_else(|e| e.into_inner());
        (p.text.clone(), p.finished, p.errors.clone(), p.done.clone())
    };
    if !finished {
        with_ui(|ui| ui.installing = Some(text));
        return;
    }
    // MFG Unlocker: what is in place now, and a refusal told in a box of its own (a footer line is easily missed).
    let mfg_now = done.iter().any(|d| d.starts_with(mfg::NAME)).then(|| mfg::status_now(&super::super::bin_dir()));
    if let Some(e) = errors.iter().find(|e| e.starts_with(mfg::NAME)) {
        // The box is titled with the name; the sentence is in the tables without it.
        say_box(hwnd, e.strip_prefix(&format!("{}: ", mfg::NAME)).unwrap_or(e), 0x30);
    }
    let again = with_ui(|ui| {
        if let Some(s) = mfg_now {
            ui.mfg = s;
        }
        ui.installing = None;
        ui.vise = super::super::vise_install::status_now();
        if errors.is_empty() {
            ui.say(&format!("Installed: {}", if done.is_empty() { "nothing to do".to_owned() } else { done.join(", ") }), true);
        } else {
            ui.say(&errors.join(" | "), false);
        }
        std::mem::take(&mut ui.launch_after)
    })
    .unwrap_or(false);
    if again && errors.is_empty() {
        super::actions::launch_now(hwnd);
    } else if again {
        ask_yes_no(hwnd, &format!("Some downloads failed, so the game was not started:\n\n{}", errors.join("\n")), "VIgilante", 0x30);
    }
}

/// What to do when LAUNCH is pressed and something is missing. True: start
/// the game now; false: stay (a question was cancelled, downloads run, or a
/// folder could not be made).
pub(super) fn preflight(hwnd: HWND) -> bool {
    let Some((installing, paths, gpu)) = with_ui(|ui| (ui.installing.is_some(), ui.paths.clone(), card(ui))) else { return true };
    if installing {
        ask_yes_no(hwnd, "Downloads are still running. The game starts when they are done if you pressed LAUNCH for them; otherwise wait for the footer to say so.", "VIgilante", 0x40);
        return false;
    }
    let missing = paths.missing();
    if !missing.is_empty() {
        let list: Vec<String> = missing.iter().map(setup::Missing::describe).collect();
        // MB_YESNO | MB_ICONQUESTION
        let a = ask_yes_no(hwnd, &format!("These do not exist yet:\n\n{}\n\nCreate them now?", list.join("\n")), "First run", 0x4 | 0x20);
        if a == 6 {
            match paths.create() {
                Ok(n) => {
                    with_ui(|ui| ui.say(&format!("Made {n} folder{} and file{}", if n == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }), true));
                }
                Err(e) => {
                    ask_yes_no(hwnd, &format!("{e:#}"), "Not made", 0x10);
                    return false;
                }
            }
        }
    }
    let bin = super::super::bin_dir();
    let declined = setup::declined(&bin);
    let wanted: Vec<_> = COMPONENTS.iter().filter(|c| c.wanted_for(&gpu) && !c.installed(&bin) && !declined.iter().any(|d| d == c.id)).collect();
    if wanted.is_empty() {
        return true;
    }
    let mb: u32 = wanted.iter().map(|c| c.mb).sum();
    let names: Vec<String> = wanted.iter().map(|c| format!("{} (about {} MB)", c.name, c.mb)).collect();
    // MB_YESNOCANCEL | MB_ICONQUESTION
    let a = ask_yes_no(
        hwnd,
        &format!(
            "Missing for {gpu}:\n\n{}\n\nThey are downloaded from the vendors' public repositories and the VIgilante release page (about {mb} MB in all).\n\nYes: download now, then start the game\nNo: start without them (not asked again; the Setup page can install them)\nCancel: stay here",
            names.join("\n")
        ),
        "Upscaler components",
        0x3 | 0x20,
    );
    match a {
        6 => {
            with_ui(|ui| ui.launch_after = true);
            start_install(hwnd, wanted.iter().map(|c| c.id).collect());
            false
        }
        7 => {
            let ids: Vec<&str> = wanted.iter().map(|c| c.id).collect();
            let _ = setup::decline(&bin, &ids);
            true
        }
        _ => false,
    }
}

/// The card the game will run on; the shader package that fits it is remembered with it.
pub(super) fn card(ui: &Ui) -> String {
    let gpu = setup::game_card(&ui.card().map(|c| c.name.clone()).unwrap_or_default(), &ui.gpus, &ui.gpu);
    setup::set_card(&gpu);
    gpu
}

/// A folder picked in the launcher's picker.
fn pick_folder(hwnd: HWND, title: &str, start: &std::path::Path) -> Option<std::path::PathBuf> {
    super::files::pick(hwnd, super::files::Mode::Folder, title, "", "", start)
}

fn save_paths(ui: &mut Ui) {
    match ui.paths.save(&super::super::bin_dir()) {
        Ok(()) => ui.say("Folders saved. They apply the next time the game starts.", true),
        Err(e) => ui.say(&format!("Not saved: {e}"), false),
    }
}

pub(super) fn click(hwnd: HWND, a: Action) {
    match a {
        Action::PathBrowse(d) => {
            let Some((title, cur)) = with_ui(|ui| (DIRS[d as usize].1, ui.paths.get(d).to_path_buf())) else { return };
            if let Some(p) = pick_folder(hwnd, &format!("Choose the folder for: {title}"), &cur) {
                with_ui(|ui| {
                    ui.paths.set(d, p);
                    save_paths(ui);
                });
            }
        }
        Action::PathDefault(d) => {
            with_ui(|ui| {
                ui.paths.reset(d, &super::super::bin_dir());
                save_paths(ui);
            });
        }
        Action::CreateAll => {
            with_ui(|ui| match ui.paths.create() {
                Ok(0) => ui.say("Nothing to make: every folder and file is there.", true),
                Ok(n) => ui.say(&format!("Made {n} missing folder{} or file{}", if n == 1 { "" } else { "s" }, if n == 1 { "" } else { "s" }), true),
                Err(e) => ui.say(&format!("Not made: {e:#}"), false),
            });
        }
        Action::MigScan | Action::MigStart | Action::MigCancel => mig_click(hwnd, a),
        Action::Install(n) => {
            let Some(c) = COMPONENTS.get(n) else { return };
            if with_ui(|ui| ui.installing.is_some()) == Some(true) {
                return;
            }
            if c.id == "mfg" {
                download_mfg(hwnd);
                return;
            }
            // MB_OKCANCEL | MB_ICONQUESTION
            if ask_yes_no(hwnd, &format!("Download {} (about {} MB)?\n\n{}", c.name, c.mb, c.about), "Install component", 0x1 | 0x20) == 1 {
                start_install(hwnd, vec![c.id]);
            }
        }
        Action::InstallAll => {
            if with_ui(|ui| ui.installing.is_some()) == Some(true) {
                return;
            }
            let bin = super::super::bin_dir();
            let gpu = with_ui(|ui| card(ui)).unwrap_or_default();
            let todo: Vec<_> = COMPONENTS.iter().filter(|c| c.wanted_for(&gpu) && !c.installed(&bin)).collect();
            if todo.is_empty() {
                with_ui(|ui| ui.say("Everything for this card is installed.", true));
                return;
            }
            let mb: u32 = todo.iter().map(|c| c.mb).sum();
            let names: Vec<&str> = todo.iter().map(|c| c.name).collect();
            if ask_yes_no(hwnd, &format!("Download {} (about {mb} MB)?", names.join(", ")), "Install missing", 0x1 | 0x20) == 1 {
                start_install(hwnd, todo.iter().map(|c| c.id).collect());
            }
        }
        _ => {}
    }
}

/// What is asked before MFG Unlocker is downloaded. Fixed texts (each is translated whole); a test keeps them in step with the pin.
pub(super) const ASK_FRESH: &str = "Download MFG Unlocker v1.7.3 (about 6 MB)?\n\nA third-party DLL by dashdogy (github.com/dashdogy/MFG-Unlocker), MIT licence; it also holds Intel XeSS frame generation data under Intel's own licence terms. It is only needed where DLSS frame generation is otherwise hidden (RTX 20/30 cards, some 40-series setups).\n\nFrom https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.3/MFGUnlocker-v1.7.3.zip\n\nIts SHA-256 is checked against the pinned value first; if it does not match, nothing is installed. It goes to %LOCALAPPDATA%\\VIgilante\\mfg\\winmm.dll (no administrator rights) and is loaded only when the option Frame-generation unlocker is on.";
pub(super) const ASK_REPLACE: &str = "A different winmm.dll is already in %LOCALAPPDATA%\\VIgilante\\mfg.\n\nReplace it with MFG Unlocker v1.7.3? Your file is not deleted: it is kept beside the new one as winmm.dll.old-<number>.";
pub(super) const BLOCKED: &str = "A different winmm.dll is already in {}.\n\nThe game loads that one first, so a downloaded copy would not be used. Nothing was changed. Move or rename that file, then press Download again.";
pub(super) const THERE: &str = "MFG Unlocker v1.7.3 is already in place in {}.";
pub(super) const ASK_HINT: &str = "MFG Unlocker is not installed, so this option has nothing to load yet.\n\nDownload MFG Unlocker v1.7.3 now (about 6 MB, from github.com/dashdogy/MFG-Unlocker, SHA-256 checked)? You can also do it later on the SETUP page.";

/// A themed box with the text translated (the box measures the text it is given, so it is translated first).
fn say_box(hwnd: HWND, text: &str, flags: u32) -> i32 {
    ask_yes_no(hwnd, &super::super::i18n::tr(text), mfg::NAME, flags)
}

/// A template text with its one `{}` filled.
fn filled(template: &str, with: &std::path::Path) -> String {
    super::super::i18n::tr(template).replacen("{}", &with.display().to_string(), 1)
}

/// The Download button of the MFG Unlocker row: says what is there, asks, then downloads on a thread of its own.
fn download_mfg(hwnd: HWND) {
    let (bin, local) = (super::super::bin_dir(), mfg::local_dir());
    mfg::allow_replace(false);
    match mfg::plan(Some(&bin), local.as_deref()) {
        Plan::AlreadyThere(p) => {
            with_ui(|ui| ui.mfg = Status::Pinned(p.clone()));
            ask_yes_no(hwnd, &filled(THERE, &p), mfg::NAME, 0x40);
            return;
        }
        Plan::Blocked(p) => {
            ask_yes_no(hwnd, &filled(BLOCKED, &p), mfg::NAME, 0x30);
            return;
        }
        // MB_OKCANCEL | MB_ICONQUESTION
        Plan::AskReplace(_) => {
            if say_box(hwnd, ASK_REPLACE, 0x1 | 0x20) != 1 {
                return;
            }
            mfg::allow_replace(true);
        }
        Plan::Fresh => {
            if say_box(hwnd, ASK_FRESH, 0x1 | 0x20) != 1 {
                return;
            }
        }
    }
    start_install(hwnd, vec!["mfg"]);
}

/// Asked when the option is turned on and the file is not there (Yes / No).
pub(super) fn offer_mfg(hwnd: HWND) {
    if with_ui(|ui| ui.installing.is_some()) == Some(true) {
        return;
    }
    if say_box(hwnd, ASK_HINT, 0x4 | 0x20) == 6 {
        download_mfg(hwnd);
    }
}

/// Height of the cache-archive block (its heading, its row and the space before it).
const MIG_BLOCK: i32 = 10 + 24 + 100;

/// The cache-archive heading and row at `y`: what is there, what is proposed, and the buttons for it.
fn mig_row(g: &mut G, ui: &Ui, y: i32, top: i32, bottom: i32) {
    g.line(g.r(28, y, W - 56, 22), g.f.small, migrate::SECTION, theme::ACCENT_FROM, 0);
    let y = y + 24;
    let live = y >= top && y + 92 <= bottom;
    let r = g.r(28, y, W - 56, 92);
    g.round(r, 8, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(44, y + 6, 300, 22), g.f.bold, migrate::TITLE, theme::MARK, 0);
    let wide = W - 56 - 16 - 290;
    let again = |g: &mut G, y: i32| g.button(g.r(W - 28 - 130 - 8, y + 10, 130, 34), "Check again", Action::MigScan, false, live);
    let m = &ui.mig;
    match &m.phase {
        Phase::Unchecked | Phase::Scanning => g.line(g.r(44, y + 34, wide, 20), g.f.small, migrate::CHECKING, theme::DIM, 0),
        Phase::Ready(p) => {
            g.line(g.r(44, y + 34, wide, 20), g.f.small, &migrate::counts_text(p), theme::VALUE, 0);
            g.line(g.r(44, y + 55, wide, 20), g.f.small, &migrate::estimate_text(p), theme::DIM, 0);
            if !p.other.is_empty() {
                g.line(g.r(44, y + 72, wide, 18), g.f.small, &migrate::other_text(p), theme::DIM, 0);
            }
            g.button(g.r(W - 28 - 130 - 8 - 130 - 8, y + 10, 130, 34), "Migrate", Action::MigStart, true, live);
            again(g, y);
        }
        Phase::UpToDate { .. } => {
            g.line(g.r(44, y + 34, wide, 20), g.f.small, migrate::NOTHING, theme::NOW, 0);
            again(g, y);
        }
        Phase::Running => {
            let (done, total) = (m.shared.done.load(std::sync::atomic::Ordering::Relaxed), m.shared.total.load(std::sync::atomic::Ordering::Relaxed));
            g.line(g.r(44, y + 34, wide, 20), g.f.small, &migrate::running_text(done, total), theme::VALUE, 0);
            // The bar: a dark track, a pink-to-cyan fill, the percent at its right.
            let track = g.r(44, y + 60, wide - 70, 14);
            g.round(track, 7, Some(theme::TITLE_BAND), Some(theme::BORDER));
            let frac = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let width = ((track.right - track.left) as f32 * frac) as i32;
            if width > g.s(10) {
                g.grad_round(RECT { right: track.left + width, ..track }, 7, theme::ACCENT_FROM, theme::ACCENT_TO);
            }
            g.line(g.r(44 + wide - 60, y + 56, 60, 22), g.f.bold, &format!("{}%", (frac * 100.0).round() as i32), theme::VALUE, DT_RIGHT);
            g.button(g.r(W - 28 - 130 - 8, y + 10, 130, 34), "Cancel", Action::MigCancel, false, live);
        }
        Phase::Done { added, skipped } => {
            g.line(g.r(44, y + 34, wide, 20), g.f.small, &migrate::done_text(*added, *skipped), theme::NOW, 0);
            again(g, y);
        }
        Phase::Stopped => {
            g.line(g.r(44, y + 34, wide, 20), g.f.small, migrate::STOPPED, theme::DIM, 0);
            again(g, y);
        }
        Phase::Failed(why) => {
            g.line(g.r(44, y + 34, wide, 20), g.f.small, &migrate::failed_text(why), theme::LATER, 0);
            again(g, y);
        }
    }
}

fn row(g: &mut G, y: i32) -> RECT {
    let r = g.r(28, y, W - 56, 50);
    g.round(r, 8, Some(theme::TITLE_BAND), Some(theme::BORDER));
    r
}

pub(super) fn page_setup(g: &mut G, ui: &mut Ui) {
    let bin = super::super::bin_dir();
    let gpu = card(ui);
    g.line(g.r(28, 62, 300, 36), g.f.title, "Setup", theme::ACCENT_FROM, 0);
    let busy = ui.installing.is_some();
    let missing = ui.paths.missing().len();
    g.button(g.r(W - 28 - 230 * 2 - 24 - 200, 62, 200, 38), "Check for update", Action::UpdateCheck, false, !busy);
    g.button(g.r(W - 28 - 230 - 12 - 230, 62, 230, 38), &if missing == 0 { "Folders: all there".to_owned() } else { format!("Create {missing} missing") }, Action::CreateAll, missing > 0, missing > 0);
    g.button(g.r(W - 28 - 230, 62, 230, 38), "Install missing components", Action::InstallAll, true, !busy);

    // Below the header the page scrolls (the wheel moves `sscroll`).
    let (top, bottom) = (106, H - FOOT - 8);
    let content = 132 + (DIRS.len() as i32 + 1) * 56 + 10 + 24 + COMPONENTS.len() as i32 * 54 + 30 + MIG_BLOCK;
    ui.sscroll = ui.sscroll.clamp(0, (content - bottom).max(0));
    let off = ui.sscroll;
    let rgn = g.clip(g.r(0, top, W, bottom - top));
    // A row is live only when whole inside the window, so a half-hidden one never takes a click meant for the header.
    let whole = |y: i32| y >= top && y + 50 <= bottom;
    g.line(g.r(28, 108 - off, 400, 22), g.f.small, "FOLDERS", theme::ACCENT_FROM, 0);
    let mut y = 132 - off;
    for (d, label, _, about) in DIRS {
        let live = whole(y);
        let r = row(g, y);
        g.line(g.r(44, y + 6, 250, 22), g.f.bold, label, theme::MARK, 0);
        g.line(g.r(44, y + 28, 290, 18), g.f.small, about, theme::DIM, 0);
        let p = ui.paths.get(d).to_string_lossy().into_owned();
        let there = ui.paths.get(d).is_dir();
        let tag = if ui.paths.chosen[d as usize] { "" } else { "  (default)" };
        g.line(g.r(340, y + 6, 540, 22), g.f.body, &format!("{p}{tag}"), if there { theme::VALUE } else { theme::LATER }, DT_END_ELLIPSIS);
        g.line(g.r(340, y + 28, 540, 18), g.f.small, if there { "exists" } else { "not made yet" }, theme::DIM, 0);
        g.button(g.r(W - 28 - 96 - 8 - 96 - 8, y + 8, 96, 34), "Browse", Action::PathBrowse(d), false, live);
        g.button(g.r(W - 28 - 96 - 8, y + 8, 96, 34), "Default", Action::PathDefault(d), false, live && ui.paths.chosen[d as usize]);
        let _ = r;
        y += 56;
    }
    // The game folder: the title chosen in the footer.
    let r = row(g, y);
    g.line(g.r(44, y + 6, 250, 22), g.f.bold, "Game folder", theme::MARK, 0);
    g.line(g.r(44, y + 28, 290, 18), g.f.small, "The unpacked game with game_scarlett_master.exe.", theme::DIM, 0);
    let shown = if ui.title.is_empty() { "not chosen".to_owned() } else { std::path::Path::new(&ui.title).parent().map_or(ui.title.clone(), |p| p.to_string_lossy().into_owned()) };
    g.line(g.r(340, y + 6, 540, 22), g.f.body, &shown, if ui.title.is_empty() { theme::LATER } else { theme::VALUE }, DT_END_ELLIPSIS);
    g.button(g.r(W - 28 - 96 - 8 - 96 - 8, y + 8, 96, 34), "Browse", Action::Browse, false, whole(y));
    let _ = r;
    y += 56 + 10;

    g.line(g.r(28, y, 600, 22), g.f.small, "COMPONENTS (fetched from the vendors' public repositories and the VIgilante release page, only when you ask)", theme::ACCENT_FROM, 0);
    y += 24;
    for (n, c) in COMPONENTS.iter().enumerate() {
        let live = whole(y);
        let r = row(g, y);
        let ok = c.installed(&bin);
        g.line(g.r(44, y + 6, 560, 22), g.f.bold, c.name, theme::MARK, 0);
        g.line(g.r(44, y + 28, 640, 18), g.f.small, c.about, theme::DIM, DT_END_ELLIPSIS);
        let tr = |s: &str| super::super::i18n::tr(s).into_owned();
        let (text, col) = if c.id == "mfg" {
            match &ui.mfg {
                Status::Pinned(_) => (format!("{} v{}", tr("Installed"), mfg::VERSION), theme::NOW),
                Status::Other(_) => (tr("Another file in use"), theme::FIXED),
                Status::NotInstalled => (format!("{} \u{b7} {} MB", tr("Not installed"), c.mb), theme::DIM),
            }
        } else if ok {
            ("Installed".to_owned(), theme::NOW)
        } else if !c.wanted_for(&gpu) {
            (format!("Optional \u{b7} {} MB", c.mb), theme::DIM)
        } else {
            let left = c.absent(&bin).len();
            (format!("{left} of {} files missing \u{b7} {} MB", c.files.len(), c.mb), theme::LATER)
        };
        g.line(g.r(700, y + 14, 200, 22), g.f.body, &text, col, DT_RIGHT);
        let label = match (c.id, &ui.mfg) {
            ("mfg", Status::NotInstalled) => "Download",
            ("mfg", Status::Other(_)) => "Replace",
            _ if ok => "Reinstall",
            _ => "Install",
        };
        g.button(g.r(W - 28 - 130 - 8, y + 8, 130, 34), label, Action::Install(n), !ok, !busy && live);
        let _ = r;
        y += 54;
    }
    // The cache archive: proposed, never started by itself.
    y += 10;
    mig_row(g, ui, y, top, bottom);
    y += MIG_BLOCK - 10;
    if let Some(t) = &ui.installing {
        g.line(g.r(28, y + 2, W - 56, 22), g.f.bold, t, theme::VALUE, 0);
    }
    g.unclip(rgn);
}
