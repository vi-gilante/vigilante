//! The SAVES page (load a save archive into the game's saves, backup first; bring a backup back)
//! and the live log of a game the launcher started and stays open for.

use std::path::PathBuf;

use super::super::saves;
use super::*;

const MB_YESNO_QUESTION: u32 = 0x4 | 0x20;
const MB_INFO: u32 = 0x40;
const MB_WARN: u32 = 0x30;
const MB_ERROR: u32 = 0x10;
const YES: i32 = 6;

/// Where the archives are kept and where backups go: beside the VIgilante home's other folders.
fn library_dir(ui: &Ui) -> PathBuf {
    ui.paths.home.join("saves-library")
}

fn backups_dir(ui: &Ui) -> PathBuf {
    ui.paths.home.join("saves-backups")
}

/// The saves folder of the chosen title and the label backups carry.
fn target(ui: &Ui) -> Option<(PathBuf, String)> {
    let prefer = (!ui.title.is_empty()).then(|| super::super::title_folder(std::path::Path::new(&ui.title))).flatten();
    let saves = saves::saves_folder(&ui.paths.data, prefer.as_deref())?;
    let id = saves.parent().and_then(|p| p.file_name()).map_or("saves".to_owned(), |n| n.to_string_lossy().into_owned());
    Some((saves, id))
}

fn trim_to(text: &str, n: usize) -> String {
    let c: Vec<char> = text.chars().collect();
    if c.len() <= n { text.to_owned() } else { format!("\u{2026}{}", c[c.len() - n + 1..].iter().collect::<String>()) }
}

pub(super) fn page_saves(g: &mut G, ui: &mut Ui) {
    g.line(g.r(28, 66, 400, 36), g.f.title, "Saves", theme::ACCENT_FROM, 0);
    let (ly, row) = (110, 40);
    let area = g.r(28, ly, 440, row * 12);
    if ui.lib.is_empty() {
        g.round(area, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
        g.line(g.r(48, ly + 16, 400, 26), g.f.bold, "No save archives yet", theme::MARK, 0);
        g.line(g.r(48, ly + 48, 400, 22), g.f.small, "Put save .zip files in the saves-library folder", theme::DIM, 0);
        g.line(g.r(48, ly + 70, 400, 22), g.f.small, "of the VIgilante folder, or load a .zip you have.", theme::DIM, 0);
    }
    for (n, (name, _)) in ui.lib.iter().enumerate().take(12) {
        let r = g.r(28, ly + n as i32 * row, 440, row - 6);
        let on = ui.save_sel == Some(n);
        let a = Action::SaveRow(n);
        g.round(r, 8, Some(if on { theme::SELECTED_BAND } else { theme::TITLE_BAND }), Some(if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER }));
        if on {
            let bar = RECT { left: r.left + 1, top: r.top + g.s(8), right: r.left + g.s(5), bottom: r.bottom - g.s(8) };
            g.grad(bar, theme::ACCENT_FROM, theme::ACCENT_TO, true);
        }
        g.line(RECT { left: r.left + g.s(20), right: r.right - g.s(12), ..r }, g.f.bold, name, theme::MARK, 0);
        g.hit(r, a);
    }
    let have = ui.save_sel.is_some_and(|n| n < ui.lib.len());
    let has_target = target(ui).is_some();
    let has_backups = !saves::backups(&backups_dir(ui)).is_empty();
    g.button(g.r(500, 110, 210, 46), "Load selected", Action::SaveLoad, true, have && has_target);
    g.button(g.r(500, 166, 210, 46), "Load a zip\u{2026}", Action::SaveZip, false, has_target);
    g.button(g.r(500, 222, 210, 46), "Update the list", Action::SaveFetch, false, true);
    g.button(g.r(500, 278, 210, 46), "Restore a backup\u{2026}", Action::SaveRestore, false, has_backups && has_target);
    g.button(g.r(500, 334, 210, 46), "Open saves folder", Action::SaveOpen, false, has_target);
    g.button(g.r(500, 390, 210, 46), "Open backups", Action::SaveBackups, false, has_backups);

    g.round(g.r(740, 110, W - 28 - 740, 214), 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(760, 124, 300, 26), g.f.small, "GAME SAVES", theme::ACCENT_FROM, 0);
    let w = W - 28 - 760 - 16;
    match target(ui) {
        Some((s, id)) => {
            let (files, bytes) = saves::count(&s);
            g.line(g.r(760, 150, w, 30), g.f.bold, &format!("Title {id}"), theme::MARK, 0);
            g.line(g.r(760, 188, w, 24), g.f.small, &trim_to(&s.to_string_lossy(), 46), theme::TEXT, 0);
            g.line(g.r(760, 216, w, 24), g.f.small, &format!("{files} files \u{b7} {} KB", bytes / 1024), theme::TEXT, 0);
            g.line(g.r(760, 244, w, 24), g.f.small, &format!("{} backups kept", saves::backups(&backups_dir(ui)).len()), theme::TEXT, 0);
            g.line(g.r(760, 272, w, 24), g.f.small, "A backup is made before every load.", theme::DIM, 0);
        }
        None => {
            g.line(g.r(760, 150, w, 30), g.f.bold, "No saves folder yet", theme::MARK, 0);
            g.line(g.r(760, 188, w, 48), g.f.small, "Choose the title on the PLAY page, or start the game once so it makes its saves.", theme::DIM, DT_WORDBREAK);
        }
    }
    if running() {
        g.line(g.r(500, 452, W - 28 - 500, 24), g.f.small, "The game is running: stop it before changing its saves.", theme::FIXED, 0);
    }
}

fn explorer(path: &std::path::Path) {
    let _ = std::process::Command::new("explorer.exe").arg(path).spawn();
}

fn rect_of(ui: &Ui, a: Action) -> RECT {
    ui.hits.iter().rev().find(|(_, x)| *x == a).map_or(RECT { left: 0, top: 0, right: 0, bottom: 0 }, |(r, _)| *r)
}

/// Loads `zip` after asking; says where the backup went.
fn load(hwnd: HWND, zip: PathBuf, name: &str) {
    if running() {
        super::actions::message(hwnd, "The game is running. Stop it first: it would write over the saves.", "Saves", MB_WARN);
        return;
    }
    let Some(Some((saves_dir, id, backups))) = with_ui(|ui| target(ui).map(|(s, id)| (s, id, backups_dir(ui)))) else { return };
    let q = format!("Load \"{name}\" into the game's saves?\n\nWhat is there now is copied to\n{}\nfirst, then replaced.", backups.display());
    if super::actions::message(hwnd, &q, "Load a save", MB_YESNO_QUESTION) != YES {
        return;
    }
    match saves::load_zip(&zip, &saves_dir, &backups, &format!("{id}-before-load")) {
        Ok(done) => {
            let kept = done.backup.map_or("There was nothing to back up.".to_owned(), |b| format!("The saves from before are kept in\n{}", b.display()));
            with_ui(|ui| ui.say(&format!("Loaded \"{name}\": {} files", done.files), true));
            super::actions::message(hwnd, &format!("Loaded \"{name}\" ({} files).\n\n{kept}", done.files), "Saves", MB_INFO);
        }
        Err(e) => {
            with_ui(|ui| ui.say("The save was not loaded", false));
            super::actions::message(hwnd, &format!("The save was not loaded; the saves are as they were.\n\n{e:#}"), "Saves", MB_ERROR);
        }
    }
}

pub(super) fn click(hwnd: HWND, a: Action) {
    match a {
        Action::SaveRow(n) => {
            with_ui(|ui| ui.save_sel = Some(n));
        }
        Action::SaveLoad => {
            let Some(Some((name, path))) = with_ui(|ui| ui.save_sel.and_then(|n| ui.lib.get(n).cloned())) else { return };
            load(hwnd, path, &name);
        }
        Action::SaveZip => {
            let start = with_ui(|ui| library_dir(ui)).unwrap_or_default();
            let Some(zip) = super::files::pick(hwnd, super::files::Mode::Open, "Choose a save archive", "Save archives;*.zip", "", &start) else { return };
            let name = zip.file_stem().map_or("save".to_owned(), |s| s.to_string_lossy().into_owned());
            load(hwnd, zip, &name);
        }
        Action::SaveFetch => {
            let Some(dir) = with_ui(|ui| library_dir(ui)) else { return };
            let _ = std::fs::create_dir_all(&dir);
            // The list and the files come on a thread of its own, with a box over the launcher: the
            // window does not look frozen while it is asked.
            let busy = super::updatebox::Busy::new("Asking for the list of saves\u{2026}");
            let finished = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let result: std::sync::Arc<std::sync::Mutex<Option<Result<(usize, usize), String>>>> = Default::default();
            {
                let (busy, finished, result, dir) = (busy.clone(), finished.clone(), result.clone(), dir.clone());
                std::thread::spawn(move || {
                    let done = saves::fetch_list().and_then(|list| {
                        let mut got = 0;
                        for (n, (name, url)) in list.iter().enumerate() {
                            // A file name from the network stays a plain name inside the library folder.
                            let Some(file) = std::path::Path::new(name).file_name() else { continue };
                            let to = dir.join(file);
                            if !to.is_file() {
                                busy.set(&format!("Downloading {} of {}: {}", n + 1, list.len(), name), Some(n as f32 / list.len() as f32));
                                saves::download(url, &to)?;
                                got += 1;
                            }
                        }
                        Ok((list.len(), got))
                    });
                    *result.lock().unwrap_or_else(|e| e.into_inner()) = Some(done.map_err(|e| format!("{e:#}")));
                    finished.store(true, std::sync::atomic::Ordering::SeqCst);
                });
            }
            super::updatebox::run_job(hwnd, "Fetching the saves", busy, &finished);
            let result = result.lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_else(|| Err("the fetch did not finish".to_owned()));
            match result {
                Ok((all, got)) => {
                    with_ui(|ui| {
                        ui.lib = saves::library(&dir);
                        ui.say(&format!("{all} saves listed, {got} downloaded"), true);
                    });
                }
                Err(e) => {
                    with_ui(|ui| {
                        ui.lib = saves::library(&dir);
                        ui.say("The list was not fetched", false);
                    });
                    super::actions::message(hwnd, &e, "Saves", MB_ERROR);
                }
            }
        }
        Action::SaveRestore => {
            if running() {
                super::actions::message(hwnd, "The game is running. Stop it first.", "Saves", MB_WARN);
                return;
            }
            let Some(Some((rect, backups_root, saves_dir, id))) = with_ui(|ui| target(ui).map(|(s, id)| (rect_of(ui, a), backups_dir(ui), s, id))) else { return };
            let list = saves::backups(&backups_root);
            let names: Vec<String> = list.iter().map(|b| b.0.clone()).collect();
            let Some(n) = drop_down(hwnd, rect, &names, None) else { return };
            let q = format!("Bring back \"{}\"?\n\nWhat is in the saves now is copied to\n{}\nfirst.", list[n].0, backups_root.display());
            if super::actions::message(hwnd, &q, "Restore a backup", MB_YESNO_QUESTION) != YES {
                return;
            }
            match saves::restore(&list[n].1, &saves_dir, &backups_root, &format!("{id}-before-restore")) {
                Ok(done) => {
                    with_ui(|ui| ui.say(&format!("Restored \"{}\": {} files", list[n].0, done.files), true));
                }
                Err(e) => {
                    with_ui(|ui| ui.say("The backup was not restored", false));
                    super::actions::message(hwnd, &format!("The backup was not restored; the saves are as they were.\n\n{e:#}"), "Saves", MB_ERROR);
                }
            }
        }
        Action::SaveOpen => {
            if let Some(Some((s, _))) = with_ui(|ui| target(ui)) {
                explorer(&s);
            }
        }
        Action::SaveBackups => {
            if let Some(d) = with_ui(|ui| backups_dir(ui)) {
                explorer(&d);
            }
        }
        _ => {}
    }
}

// ---- the live log ----

/// True while the game this launcher started is still running.
pub(super) fn running() -> bool {
    with_ui(|ui| ui.game.is_some()).unwrap_or(false)
}

/// Starts watching `child` and shows the log on the PLAY page.
pub(super) fn watch(hwnd: HWND, child: std::process::Child) {
    with_ui(|ui| {
        ui.game = Some(child);
        ui.show_log = true;
        ui.page = Page::Play;
        ui.log.clear();
        ui.log_head = "GAME RUNNING".to_owned();
        ui.say("Game running: its log is on the PLAY page", true);
    });
    // SAFETY: our own window.
    unsafe { SetTimer(hwnd, 1, 500, None) };
    tick();
}

/// The text of `raw` without terminal colour codes.
fn clean(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for n in chars.by_ref() {
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if c != '\r' {
            out.push(c);
        }
    }
    out
}

/// The last `keep` lines of a file (reads only its end).
fn tail(path: &std::path::Path, keep: usize) -> Vec<String> {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
    let len = f.metadata().map_or(0, |m| m.len());
    let from = len.saturating_sub(48 * 1024);
    if f.seek(SeekFrom::Start(from)).is_err() {
        return Vec::new();
    }
    let mut bytes = Vec::new();
    if f.read_to_end(&mut bytes).is_err() {
        return Vec::new();
    }
    let text = clean(&String::from_utf8_lossy(&bytes));
    let mut lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if from > 0 && !lines.is_empty() {
        lines.remove(0); // the first line may be cut
    }
    lines.iter().rev().take(keep).rev().map(|l| (*l).to_owned()).collect()
}

/// Every half second while a game is watched: its exit, and the log's end. True when the window needs a repaint.
pub(super) fn tick() -> bool {
    with_ui(|ui| {
        if ui.game.is_none() {
            return false;
        }
        let logs = super::super::paths().logs();
        let mut lines = tail(&logs.join("play.log"), 18);
        lines.extend(tail(&logs.join("play.log.err"), 18));
        let skip = lines.len().saturating_sub(18);
        let lines: Vec<String> = lines.into_iter().skip(skip).collect();
        let mut changed = lines != ui.log;
        ui.log = lines;
        if let Some(Ok(Some(status))) = ui.game.as_mut().map(std::process::Child::try_wait) {
            ui.game = None;
            ui.log_head = format!("GAME STOPPED ({status})");
            ui.say(&format!("The game stopped ({status})"), status.success());
            changed = true;
        }
        changed
    })
    .unwrap_or(false)
}

/// The log pane, drawn where the banner is while a watched game runs (and after it, until hidden).
pub(super) fn draw_log(g: &mut G, ui: &Ui, r: RECT) {
    g.round(r, 12, Some(theme::TITLE_BAND), Some(theme::BORDER));
    let running = ui.game.is_some();
    g.line(g.r(48, 84, 600, 24), g.f.small, &format!("LIVE LOG \u{b7} {}", ui.log_head), if running { theme::NOW } else { theme::ACCENT_FROM }, 0);
    g.button(g.r(W - 28 - 20 - 120, 80, 120, 32), "Hide log", Action::LogHide, false, true);
    for (n, l) in ui.log.iter().enumerate() {
        g.line(g.r(48, 120 + n as i32 * 18, W - 56 - 40, 18), g.f.small, l, theme::TEXT, 0);
    }
    if ui.log.is_empty() {
        g.line(g.r(48, 120, 600, 18), g.f.small, "Waiting for output\u{2026}", theme::DIM, 0);
    }
}
