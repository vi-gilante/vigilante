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
        g.item(r, 8, if on { theme::SELECTED_BAND } else { theme::TITLE_BAND }, if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER });
        if on {
            g.stripe(r);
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
        ui.log_out = Follower::default();
        ui.log_err = Follower::default();
        ui.command_file = super::super::COMMAND_FILE.lock().unwrap_or_else(|e| e.into_inner()).clone();
        ui.cfocus = false;
        ui.command.field.clear();
        ui.stop_asked = None;
        ui.log_head = "GAME RUNNING".to_owned();
        ui.say("Game running: its log is on the PLAY page", true);
    });
    // SAFETY: our own window.
    unsafe { SetTimer(hwnd, 1, 500, None) };
    tick();
}

/// The height of one line of the log, in window units.
const LINE_H: i32 = 18;

/// Adds what the two log files have gained since the last look. True when there is something new.
pub(super) fn follow(ui: &mut Ui, logs: &std::path::Path, ended: bool) -> bool {
    let mut lines = ui.log_out.read(&logs.join("play.log"));
    if ended {
        lines.extend(ui.log_out.finish());
    }
    lines.extend(ui.log_err.read(&logs.join("play.log.err")));
    if ended {
        lines.extend(ui.log_err.finish());
    }
    let new = !lines.is_empty();
    ui.log.push(lines);
    new
}

/// Every half second while a game is watched: its exit, and what its log gained. True when the window needs a repaint.
pub(super) fn tick() -> bool {
    with_ui(|ui| {
        if ui.game.is_none() {
            return false;
        }
        // Asked first: what a game wrote before it ended is then all in the files.
        let status = match ui.game.as_mut().map(std::process::Child::try_wait) {
            Some(Ok(Some(status))) => Some(status),
            _ => None,
        };
        let mut changed = follow(ui, &super::super::paths().logs(), status.is_some());
        if let Some(status) = status {
            ui.game = None;
            ui.command_file = None;
            ui.cfocus = false;
            ui.stop_asked = None;
            ui.log_head = format!("GAME STOPPED ({status})");
            ui.say(&format!("The game stopped ({status})"), status.success());
            changed = true;
        }
        changed
    })
    .unwrap_or(false)
}

/// The log pane, drawn where the banner is while a watched game runs (and after it, until hidden).
/// `(x, y, w, h)` is the pane in window units; it takes as many lines as fit.
pub(super) fn draw_log(g: &mut G, ui: &mut Ui, (x, y, w, h): (i32, i32, i32, i32)) {
    g.round(g.r(x, y, w, h), 12, Some(theme::TITLE_BAND), Some(theme::BORDER));
    let (head, text_top) = (y + 14, y + 50);
    // A running Server/Online server has a command box under the log.
    let boxed = ui.game.is_some() && ui.command_file.is_some();
    let rows = ((y + h - 12 - text_top - if boxed { COMMAND_H } else { FILTER_H }) / LINE_H).max(1);
    ui.log.set_rows(rows as usize);
    let running = ui.game.is_some();
    let mut words = format!("LIVE LOG \u{b7} {}", ui.log_head);
    if ui.log.filtering() {
        words.push_str(&format!(" \u{b7} filter: {} of {} lines", ui.log.len(), ui.log.total()));
    }
    g.line(g.r(x + 20, head, 500, 24), g.f.small, &words, if running { theme::NOW } else { theme::ACCENT_FROM }, 0);
    g.button(g.r(x + w - 20 - 120, y + 10, 120, 32), "Hide log", Action::LogHide, false, true);
    if !ui.log.following() {
        let n = ui.log.first() + ui.log.rows();
        let at = format!("line {n} of {} \u{b7} End returns to the newest", ui.log.len());
        g.line(g.r(x + w - 20 - 120 - 12 - 130 - 12 - 320, head, 320, 24), g.f.small, &at, theme::DIM, DT_RIGHT);
        g.button(g.r(x + w - 20 - 120 - 12 - 130, y + 10, 130, 32), "Newest \u{2193}", Action::LogEnd, false, true);
    }
    for (n, l) in ui.log.visible().enumerate() {
        g.line(g.r(x + 20, text_top + n as i32 * LINE_H, w - 20 - 40, LINE_H), g.f.small, l, theme::TEXT, 0);
    }
    if ui.log.is_empty() {
        let words = if ui.log.total() == 0 { "Waiting for output\u{2026}".to_owned() } else { format!("No line matches the filter ({} hidden)", ui.log.total()) };
        g.line(g.r(x + 20, text_top, 600, LINE_H), g.f.small, &words, theme::DIM, 0);
    }
    let track = g.r(x + w - 26, text_top, super::wscroll::WIDTH, rows * LINE_H);
    let view = ui.log.view();
    super::wscroll::main_bar(g, ui, track, view);
    // The bar under the log: the filter chips at its right end (a running server's command box and Send fill the rest).
    let bar = y + h - 12 - 40;
    let chips_x = x + w - 20 - chips_width();
    let mut cx = chips_x;
    for (n, &(label, flag, cw)) in CHIPS.iter().enumerate() {
        if n == LEVEL_CHIPS {
            cx += CHIP_GAP_GROUP - CHIP_GAP;
        }
        g.button(g.r(cx, if boxed { bar + 7 } else { bar + 14 }, cw, 26), label, Action::LogFilter(n as u8), ui.log.picked(flag), true);
        cx += cw + CHIP_GAP;
    }
    if boxed {
        // The hint line (what Tab offers) over the box.
        let hint = vg_online::commands::hint(ui.command.field.text());
        g.line(g.r(x + 20, y + h - 12 - 40 - 22, w - 40, 20), g.f.small, &hint, theme::DIM, DT_END_ELLIPSIS);
        let send = g.r(chips_x - 12 - SEND_W, bar, SEND_W, 40);
        g.button(send, "Send", Action::LogSend, !ui.command.field.is_empty(), true);
        let area = g.r(x + 20, bar, chips_x - 12 - SEND_W - 8 - (x + 20), 40);
        let hot = g.hovered(Action::CommandBox);
        g.round(area, 8, Some(theme::BACKGROUND), Some(if ui.cfocus || hot { theme::ACCENT_FROM } else { theme::BORDER }));
        g.hit(area, Action::CommandBox);
        let inner = RECT { left: area.left + g.s(14), right: area.right - g.s(14), ..area };
        if ui.command.field.is_empty() && !ui.cfocus {
            g.line(inner, g.f.body, "Server console: /set time 12:00, /set weather rain, /set money +1000 <id>, /clients list, /help", theme::DIM, DT_END_ELLIPSIS);
        } else {
            let font = g.f.body;
            ui.command.draw(g, inner, font, theme::MARK, ui.cfocus);
        }
    }
}

/// The height of the command box and the gap above it, in window units.
const COMMAND_H: i32 = 66;
/// The height the filter chips alone take under the log (no server running), in window units.
const FILTER_H: i32 = 30;
/// The Send button's width.
const SEND_W: i32 = 84;
/// The space between chips, and between the two groups.
const CHIP_GAP: i32 = 6;
const CHIP_GAP_GROUP: i32 = 20;
/// The filter chips: label, flag, width. The first three pick a level, the rest a source (see `logview`).
pub(super) const CHIPS: [(&str, u8, i32); 7] = [
    ("Info", super::super::logview::INFO, 56),
    ("Warn", super::super::logview::WARN, 58),
    ("Error", super::super::logview::ERROR, 60),
    ("Server", super::super::logview::SERVER, 72),
    ("Commands", super::super::logview::COMMAND, 96),
    ("Game", super::super::logview::GAME, 62),
    ("Engine", super::super::logview::ENGINE, 72),
];
/// How many of the chips are levels.
const LEVEL_CHIPS: usize = 3;

/// The width of the whole chip row.
fn chips_width() -> i32 {
    CHIPS.iter().map(|c| c.2).sum::<i32>() + CHIP_GAP * (CHIPS.len() as i32 - 2) + CHIP_GAP_GROUP
}

/// Runs the line in the command box: appended to the file the server follows, and shown in the log.
pub(super) fn send_command(ui: &mut Ui) {
    let line = ui.command.field.text().trim().to_owned();
    if line.is_empty() {
        return;
    }
    ui.command.field.clear();
    append_command(ui, &line);
}

/// Appends `line` to the file the server follows, and echoes it in the log.
fn append_command(ui: &mut Ui, line: &str) {
    let Some(file) = ui.command_file.clone() else { return };
    use std::io::Write;
    let wrote = std::fs::OpenOptions::new().create(true).append(true).open(&file).and_then(|mut f| writeln!(f, "{line}")).is_ok();
    ui.log.push([format!("> {line}")]);
    if !wrote {
        ui.log.push([format!("! the command could not be written to {}", file.display())]);
    }
}

/// STOP SERVER: the first press asks the server to stop (it tells its players and closes); a press after
/// a few seconds with the game still running ends it.
pub(super) fn stop_server(ui: &mut Ui) {
    match ui.stop_asked {
        None => {
            append_command(ui, "/stop");
            ui.stop_asked = Some(std::time::Instant::now());
        }
        Some(at) if at.elapsed() >= STOP_PATIENCE => {
            if let Some(game) = ui.game.as_mut() {
                let _ = game.kill();
            }
        }
        Some(_) => {}
    }
}

/// How long a stop is waited for before the button offers to end the game.
pub(super) const STOP_PATIENCE: std::time::Duration = std::time::Duration::from_secs(8);
