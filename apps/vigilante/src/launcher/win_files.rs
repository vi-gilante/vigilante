//! The launcher's file and folder picker: open a file, save one under a name, or choose a
//! folder, in the launcher's own look (smooth corners, plum face, pink buttons) in place of
//! the system's file dialogs. Drive chips, an Up button, the folder's list (folders first,
//! the wheel scrolls it; a double click opens a folder or takes a file), a name field, and
//! an "All files" switch where the picker was asked for a kind of file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use super::*;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Mode {
    Open,
    Save,
    Folder,
}

struct Entry {
    name: String,
    dir: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Cmd {
    Accept,
}

struct Fp {
    mode: Mode,
    title: String,
    /// The kinds of file shown: `*.ext` or a whole name, lower case.
    patterns: Vec<String>,
    all: bool,
    dir: PathBuf,
    entries: Vec<Entry>,
    scroll: usize,
    /// Where in the scrollbar's thumb a drag took hold.
    grab: Option<i32>,
    sel: Option<usize>,
    /// The file name typed (Save) or taken from the list (Open).
    name: wfield::Input,
    /// Save: the name has the keys (not the list).
    typing: bool,
    drives: Vec<u8>,
    hits: Vec<(RECT, Action)>,
    hover: Option<Action>,
    last_click: Option<(usize, Instant)>,
    cmd: Option<Cmd>,
    result: Option<Option<PathBuf>>,
}

thread_local! {
    /// The folder the last pick ended in, where the next starts without one given.
    static LAST: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    static FP: RefCell<Option<Fp>> = const { RefCell::new(None) };
}

fn with_fp<R>(f: impl FnOnce(&mut Fp) -> R) -> Option<R> {
    FP.with(|p| p.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

const BOX_W: i32 = 640;
const BOX_H: i32 = 520;
const ROWS: usize = 10;
const ROW_PX: i32 = 28;
const LIST_Y: i32 = 128;

const VK_BACK_: u32 = 0x08;
const VK_PRIOR_: u32 = 0x21;
const VK_NEXT_: u32 = 0x22;
const VK_END_: u32 = 0x23;
const VK_HOME_: u32 = 0x24;
const VK_UP_: u32 = 0x26;
const VK_DOWN_: u32 = 0x28;
const WM_CHAR_: u32 = 0x102;
const WM_MOUSEWHEEL_: u32 = 0x20A;

impl Fp {
    fn matches(&self, name: &str) -> bool {
        if self.all || self.patterns.is_empty() {
            return true;
        }
        let low = name.to_lowercase();
        self.patterns.iter().any(|p| match p.strip_prefix('*') {
            Some(tail) => low.ends_with(tail),
            None => low == *p,
        })
    }

    fn load(&mut self) {
        let mut v: Vec<Entry> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let Ok(md) = e.metadata() else { continue };
                // Hidden or system entries stay out of the list.
                if std::os::windows::fs::MetadataExt::file_attributes(&md) & 0x6 != 0 {
                    continue;
                }
                let dir = md.is_dir();
                if dir || (self.mode != Mode::Folder && self.matches(&name)) {
                    v.push(Entry { name, dir });
                }
            }
        }
        v.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        self.entries = v;
        self.scroll = 0;
        self.sel = None;
    }

    fn enter(&mut self, dir: PathBuf) {
        self.dir = dir;
        if self.mode != Mode::Save {
            self.name.field.clear();
        }
        self.load();
    }

    fn up(&mut self) {
        if let Some(p) = self.dir.parent() {
            let p = p.to_path_buf();
            self.enter(p);
        }
    }

    fn select(&mut self, i: usize) {
        if i >= self.entries.len() {
            return;
        }
        self.sel = Some(i);
        if i < self.scroll {
            self.scroll = i;
        } else if i >= self.scroll + ROWS {
            self.scroll = i + 1 - ROWS;
        }
        let e = &self.entries[i];
        if !e.dir && self.mode != Mode::Folder {
            self.name.field.set(&e.name);
        }
    }

    fn max_scroll(&self) -> usize {
        self.entries.len().saturating_sub(ROWS)
    }

    fn view(&self) -> View {
        View { first: self.scroll as i64, shown: ROWS as i64, total: self.entries.len() as i64, line: 1 }
    }

    /// What Enter or a double click on the selected row does: open a folder, or take the choice.
    fn activate(&mut self, i: usize) {
        let Some(e) = self.entries.get(i) else { return };
        if e.dir {
            let p = self.dir.join(&e.name);
            self.enter(p);
        } else {
            self.select(i);
            self.cmd = Some(Cmd::Accept);
        }
    }

    fn click(&mut self, a: Action) {
        match a {
            Action::FileRow(i) => {
                self.typing = false;
                let now = Instant::now();
                let twice = self.last_click.is_some_and(|(j, at)| j == i && now.duration_since(at) < Duration::from_millis(450));
                self.last_click = Some((i, now));
                self.select(i);
                if twice {
                    self.activate(i);
                }
            }
            Action::FileUp => self.up(),
            Action::FileDrive(d) => self.enter(PathBuf::from(format!("{}:\\", char::from(b'A' + d)))),
            Action::FileAll => {
                self.all = !self.all;
                self.load();
            }
            Action::FileOk => self.cmd = Some(Cmd::Accept),
            Action::FileCancel | Action::FrameClose => self.result = Some(None),
            _ => {}
        }
    }
}

fn paint(hwnd: HWND) {
    let mut rc = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: our window.
    unsafe { GetClientRect(hwnd, &mut rc) };
    super::aa::present(hwnd, rc.right, rc.bottom, 0, |mem| {
        let _ = with_ui(|ui| {
            let hover = with_fp(|p| p.hover).flatten();
            let mut hits = Vec::new();
            {
                let mut g = G { dc: mem, k: ui.scale, f: &ui.fonts, hits: &mut hits, hover };
                let _ = with_fp(|p| {
                    wframe::draw(&mut g, rc, BOX_W, &p.title, true);
                    // Drive chips.
                    let mut x = 26;
                    for &d in &p.drives {
                        let here = p.dir.to_string_lossy().to_uppercase().starts_with(char::from(b'A' + d));
                        g.button(g.r(x, 58, 46, 28), &format!("{}:", char::from(b'A' + d)), Action::FileDrive(d), here, true);
                        x += 52;
                    }
                    // The folder's path, and Up.
                    g.button(g.r(26, 92, 60, 28), "Up", Action::FileUp, false, p.dir.parent().is_some());
                    g.panel(g.r(96, 92, BOX_W - 96 - 26, 28), theme::radius::FIELD);
                    g.line(g.r(106, 92, BOX_W - 96 - 46, 28), g.f.body, &p.dir.to_string_lossy(), theme::VALUE, 0);
                    // The list.
                    let list = g.r(26, LIST_Y, BOX_W - 52, ROW_PX * ROWS as i32 + 8);
                    g.panel(list, theme::radius::FIELD);
                    if p.entries.is_empty() {
                        g.line(g.r(40, LIST_Y + 8, BOX_W - 80, ROW_PX), g.f.body, "Nothing here to choose.", theme::DIM, 0);
                    }
                    for (n, e) in p.entries.iter().enumerate().skip(p.scroll).take(ROWS) {
                        let y = LIST_Y + 4 + (n - p.scroll) as i32 * ROW_PX;
                        let row = g.r(30, y, BOX_W - 60 - 12, ROW_PX);
                        let a = Action::FileRow(n);
                        if p.sel == Some(n) {
                            g.round(row, 5, Some(theme::SELECTED_BAND), None);
                        } else if g.hovered(a) {
                            g.round(row, 5, Some(theme::BACKGROUND), None);
                        }
                        g.hit(row, a);
                        let (label, colour) = if e.dir { (format!("\u{25b8}  {}", e.name), theme::VALUE) } else { (format!("     {}", e.name), theme::TEXT) };
                        g.line(g.r(40, y, BOX_W - 90 - 12, ROW_PX), g.f.body, &label, colour, 0);
                    }
                    let bar = g.r(BOX_W - 28 - wscroll::WIDTH, LIST_Y + 4, wscroll::WIDTH, ROW_PX * ROWS as i32);
                    wscroll::draw(&mut g, bar, p.view(), p.grab.is_some(), theme::BACKGROUND);
                    // The name.
                    let (label, text) = match p.mode {
                        Mode::Folder => ("Folder", match p.sel.and_then(|i| p.entries.get(i)) {
                            Some(e) if e.dir => p.dir.join(&e.name).to_string_lossy().into_owned(),
                            _ => p.dir.to_string_lossy().into_owned(),
                        }),
                        Mode::Save => ("Name", String::new()),
                        Mode::Open => ("File", p.name.field.text().to_owned()),
                    };
                    g.line(g.r(26, 424, 60, 30), g.f.small, label, theme::DIM, 0);
                    g.panel(g.r(96, 424, BOX_W - 96 - 26, 30), theme::radius::FIELD);
                    let inner = g.r(106, 424, BOX_W - 96 - 46, 30);
                    if p.mode == Mode::Save {
                        let font = g.f.body;
                        p.name.draw(&g, inner, font, theme::TEXT, p.typing);
                        g.hit(g.r(96, 424, BOX_W - 96 - 26, 30), Action::FileName);
                    } else {
                        g.line(inner, g.f.body, &text, theme::TEXT, 0);
                    }
                    // The buttons.
                    let y = BOX_H - 26 - 34;
                    if p.mode != Mode::Folder && !p.patterns.is_empty() {
                        g.button(g.r(26, y, 140, 34), if p.all { "Only matching" } else { "All files" }, Action::FileAll, false, true);
                    }
                    let ok = match p.mode {
                        Mode::Open => "Open",
                        Mode::Save => "Save",
                        Mode::Folder => "Choose",
                    };
                    g.button(g.r(BOX_W - 26 - 116 * 2 - 12, y, 116, 34), "Cancel", Action::FileCancel, false, true);
                    g.button(g.r(BOX_W - 26 - 116, y, 116, 34), ok, Action::FileOk, true, true);
                });
            }
            let _ = with_fp(|p| p.hits = hits);
        });
    });
}

fn at(l: LPARAM) -> (i32, i32) {
    (((l & 0xFFFF) as i16) as i32, (((l >> 16) & 0xFFFF) as i16) as i32)
}

pub(super) unsafe extern "system" fn files_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let l = if (0x200..=0x209).contains(&msg) { super::aa::mirror_mouse(hwnd, l) } else { l };
    if let Some(r) = wframe::message(hwnd, msg, l) {
        return r;
    }
    // SAFETY: Win32 calls with this window's own handles.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
                paint(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                let (x, y) = at(l);
                let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
                let changed = with_fp(|p| {
                    if p.name.dragging {
                        p.name.drag(x);
                        return true;
                    }
                    if let Some(grab) = p.grab {
                        let Some(&(t, _)) = p.hits.iter().find(|h| h.1 == Action::ScrollBar) else { return false };
                        let Some(first) = p.view().at(y - grab - t.top, t.bottom - t.top, wscroll::thumb_least(k)) else { return false };
                        p.scroll = first as usize;
                        return true;
                    }
                    let found = p.hits.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom).map(|(_, a)| *a);
                    let c = found != p.hover;
                    p.hover = found;
                    c
                });
                if changed == Some(true) {
                    paint(hwnd);
                }
                0
            }
            WM_MOUSEWHEEL_ => {
                let delta = ((w >> 16) & 0xFFFF) as u16 as i16 as i32;
                with_fp(|p| {
                    let step = (delta / 120).unsigned_abs() as usize * 3;
                    p.scroll = if delta > 0 { p.scroll.saturating_sub(step) } else { (p.scroll + step).min(p.max_scroll()) };
                });
                paint(hwnd);
                0
            }
            WM_LBUTTONDOWN => {
                let (x, y) = at(l);
                let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
                let held = with_fp(|p| {
                    let (r, a) = p.hits.iter().find(|(r, _)| inside(r, x, y)).copied()?;
                    if a == Action::FileName {
                        p.typing = true;
                        p.name.press(x);
                        return p.name.dragging.then_some(());
                    }
                    if a != Action::ScrollBar {
                        p.click(a);
                        return None;
                    }
                    match p.view().press(y - r.top, r.bottom - r.top, wscroll::thumb_least(k))? {
                        Press::Page(first) => p.scroll = first as usize,
                        Press::Grab(by) => p.grab = Some(by),
                    }
                    p.grab.map(|_| ())
                });
                if held.flatten().is_some() {
                    SetCapture(hwnd);
                }
                paint(hwnd);
                0
            }
            WM_LBUTTONUP => {
                if with_fp(|p| std::mem::take(&mut p.name.dragging) | p.grab.take().is_some()) == Some(true) {
                    ReleaseCapture();
                    paint(hwnd);
                }
                0
            }
            WM_CAPTURECHANGED => {
                with_fp(|p| {
                    p.grab = None;
                    p.name.dragging = false;
                });
                0
            }
            WM_SETCURSOR if with_fp(|p| p.name.dragging || p.hover == Some(Action::FileName)) == Some(true) => {
                SetCursor(LoadCursorW(null_mut(), IDC_IBEAM));
                1
            }
            WM_CLOSE => {
                with_fp(|p| p.result = Some(None));
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

fn bad_in_name(c: char) -> bool {
    c.is_control() || "<>:\"/\\|?*".contains(c)
}

/// What a key does: the list moves, Enter takes the choice, Esc leaves.
fn key(p: &mut Fp, k: u32) {
    let typing = p.mode == Mode::Save && p.typing;
    if typing && p.name.key(k as u16) {
        return;
    }
    if matches!(k, VK_UP_ | VK_DOWN_ | VK_PRIOR_ | VK_NEXT_) {
        p.typing = false;
    }
    let n = p.entries.len();
    let at = p.sel;
    match k {
        0x1B => p.result = Some(None),
        0x0D => match at {
            Some(i) => p.activate(i),
            None => p.cmd = Some(Cmd::Accept),
        },
        VK_UP_ if n > 0 => p.select(at.map_or(n - 1, |i| i.saturating_sub(1))),
        VK_DOWN_ if n > 0 => p.select(at.map_or(0, |i| (i + 1).min(n - 1))),
        VK_PRIOR_ if n > 0 => p.select(at.map_or(0, |i| i.saturating_sub(ROWS))),
        VK_NEXT_ if n > 0 => p.select(at.map_or(0, |i| (i + ROWS).min(n - 1))),
        VK_HOME_ if n > 0 => p.select(0),
        VK_END_ if n > 0 => p.select(n - 1),
        VK_BACK_ if !(typing && !p.name.field.is_empty()) => p.up(),
        _ => {}
    }
}

/// The picker's keyboard messages, whichever of its windows they are for. False when
/// the message is another.
fn keyboard(win: HWND, msg: &MSG) -> bool {
    if msg.message == WM_KEYDOWN {
        let k = msg.wParam as u32;
        with_fp(|p| key(p, k));
        // The characters of the key are made here; Enter and Escape have done their work.
        if k != 0x0D && k != 0x1B {
            // SAFETY: the message just read.
            unsafe { TranslateMessage(msg) };
        }
    } else if msg.message == WM_CHAR_ {
        with_fp(|p| {
            let c = msg.wParam as u32;
            // A letter typed with the list lit goes to the name; Backspace there went up a folder.
            if p.mode == Mode::Save && (p.typing || c >= 32 && c != 127) && p.name.character(c, win, 120, |c| !bad_in_name(c)) != Typed::No {
                p.typing = true;
            }
        });
    } else {
        return false;
    }
    paint(win);
    true
}

/// The chosen path for the state as it stands, if it is one; a save over a file asks first.
fn accept(owner: HWND) -> Option<PathBuf> {
    let (mode, dir, name, sel, ext) = with_fp(|p| {
        let sel = p.sel.and_then(|i| p.entries.get(i)).map(|e| (e.name.clone(), e.dir));
        (p.mode, p.dir.clone(), p.name.field.text().to_owned(), sel, p.patterns.iter().find_map(|s| s.strip_prefix("*.")).map(str::to_owned))
    })?;
    match mode {
        Mode::Folder => Some(match sel {
            Some((n, true)) => dir.join(n),
            _ => dir,
        }),
        Mode::Open => {
            let path = dir.join(name.trim());
            path.is_file().then_some(path)
        }
        Mode::Save => {
            let name = name.trim().trim_end_matches('.').to_owned();
            if name.is_empty() {
                return None;
            }
            let name = match (&ext, name.contains('.')) {
                (Some(e), false) => format!("{name}.{e}"),
                _ => name,
            };
            let path = dir.join(&name);
            if path.exists() && super::msgbox::show(owner, &format!("{name} is already there. Replace it?"), "Save", 0x4 | 0x30 | 0x100) != 6 {
                return None;
            }
            Some(path)
        }
    }
}

/// The patterns of a filter: the words after the label, `*.ini` or `a.exe;*.exe`.
fn patterns(filter: &str) -> Vec<String> {
    filter.split_whitespace().last().unwrap_or("").split(';').filter(|s| !s.is_empty()).map(str::to_lowercase).collect()
}

fn start_dir(start: &Path) -> PathBuf {
    let mut p = start.to_path_buf();
    while !p.is_dir() {
        if !p.pop() {
            return std::env::var_os("USERPROFILE").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or_else(|| PathBuf::from("C:\\"));
        }
    }
    p
}

/// Shows the picker over `owner`: `filter` is a label then patterns (`Label *.ini`, empty for
/// any), `name` the file name to start with, `start` the folder (or a file in it).
pub(super) fn pick(owner: HWND, mode: Mode, title: &str, filter: &str, name: &str, start: &Path) -> Option<PathBuf> {
    let remembered = LAST.with(|l| l.borrow().clone());
    let start = if start.as_os_str().is_empty() { remembered.as_deref().unwrap_or(start) } else { start };
    let drives: Vec<u8> = (2u8..26).filter(|d| Path::new(&format!("{}:\\", char::from(b'A' + d))).exists()).collect();
    let mut fp = Fp {
        mode,
        title: title.to_owned(),
        patterns: patterns(filter),
        all: false,
        dir: start_dir(start),
        entries: Vec::new(),
        scroll: 0,
        grab: None,
        sel: None,
        name: Default::default(),
        typing: mode == Mode::Save,
        drives,
        hits: Vec::new(),
        hover: None,
        last_click: None,
        cmd: None,
        result: None,
    };
    fp.name.field.set(name);
    fp.load();
    FP.with(|p| *p.borrow_mut() = Some(fp));
    let k = with_ui(|ui| ui.scale).unwrap_or(1.0);
    let px = |v: i32| (v as f32 * k).round() as i32;
    // SAFETY: Win32 calls on this thread; strings and structs live through their calls.
    let answer = unsafe {
        let have_owner = !owner.is_null();
        let (w, h) = (px(BOX_W), px(BOX_H));
        let (x, y) = wframe::place(owner, w, h);
        let class = wide("VigilanteFiles");
        let win = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TOPMOST, class.as_ptr(), null(), WS_POPUP, x, y, w, h, owner, null_mut(), GetModuleHandleW(null()), null());
        if win.is_null() {
            FP.with(|p| p.borrow_mut().take());
            return None;
        }
        if have_owner {
            EnableWindow(owner, 0);
        }
        ShowWindow(win, SW_SHOW);
        paint(win);
        SetForegroundWindow(win);
        let mut msg: MSG = std::mem::zeroed();
        let mut chosen: Option<PathBuf> = None;
        while chosen.is_none() && with_fp(|p| p.result.is_none()).unwrap_or(false) {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                PostQuitMessage(0);
                with_fp(|p| p.result = Some(None));
                break;
            }
            if !keyboard(win, &msg) {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if with_fp(|p| p.cmd.take().is_some()).unwrap_or(false) {
                chosen = accept(win);
                paint(win);
            }
        }
        let result = chosen.or_else(|| with_fp(|p| p.result.clone()).flatten().flatten());
        if have_owner {
            EnableWindow(owner, 1);
        }
        DestroyWindow(win);
        if have_owner {
            SetForegroundWindow(owner);
            InvalidateRect(owner, null(), 0);
            UpdateWindow(owner);
        }
        result
    };
    FP.with(|p| p.borrow_mut().take());
    if let Some(p) = &answer {
        let dir = if mode == Mode::Folder { Some(p.as_path()) } else { p.parent() };
        LAST.with(|l| *l.borrow_mut() = dir.map(Path::to_path_buf));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_list_scrolls_by_its_bar_without_choosing() {
        // SAFETY: a window of this thread, never shown, destroyed at the end.
        unsafe {
            let inst = GetModuleHandleW(null());
            let name = wide("VigilanteFilesTest");
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(files_proc);
            wc.hInstance = inst;
            wc.lpszClassName = name.as_ptr();
            assert!(RegisterClassExW(&wc) != 0);
            let hwnd = CreateWindowExW(WS_EX_LAYERED, name.as_ptr(), null(), WS_POPUP, 0, 0, BOX_W, BOX_H, null_mut(), null_mut(), inst, null());
            assert!(!hwnd.is_null());
            let dir = std::env::temp_dir().join(format!("vig-files-test-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            for n in 0..40 {
                std::fs::write(dir.join(format!("file{n:02}.ini")), "").unwrap();
            }
            let ui = startup::blank_ui(1.0, startup::fonts_at(1.0), null_mut(), ProfileStore::new(dir.clone()), layout::groups());
            UI.with(|u| *u.borrow_mut() = Some(ui));
            let mut fp = Fp { mode: Mode::Open, title: "Test".to_owned(), patterns: Vec::new(), all: false, dir: dir.clone(), entries: Vec::new(), scroll: 0, grab: None, sel: None, name: Default::default(), typing: false, drives: Vec::new(), hits: Vec::new(), hover: None, last_click: None, cmd: None, result: None };
            fp.load();
            FP.with(|p| *p.borrow_mut() = Some(fp));
            paint(hwnd);

            let (track, _) = with_fp(|p| p.hits.iter().copied().find(|h| h.1 == Action::ScrollBar)).flatten().expect("a scrollbar");
            for (r, a) in with_fp(|p| p.hits.clone()).unwrap() {
                assert!(a == Action::ScrollBar || r.right <= track.left || r.bottom <= track.top || r.top >= track.bottom);
            }
            let point = |x: i32, y: i32| ((y as u32) << 16 | (x as u32 & 0xFFFF)) as LPARAM;
            let state = || with_fp(|p| (p.scroll, p.sel, p.grab.is_some())).unwrap();
            let x = (track.left + track.right) / 2;
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.bottom - 2));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, track.bottom - 2));
            assert_eq!(state(), (9, None, false));
            let (at, _) = with_fp(|p| p.view().thumb(track.bottom - track.top, 36)).flatten().unwrap();
            SendMessageW(hwnd, WM_LBUTTONDOWN, 1, point(x, track.top + at + 3));
            SendMessageW(hwnd, WM_MOUSEMOVE, 1, point(x - 100, 2000));
            assert_eq!(state(), (30, None, true));
            SendMessageW(hwnd, WM_LBUTTONUP, 0, point(x, 2000));
            SendMessageW(hwnd, WM_MOUSEMOVE, 0, point(x, track.top));
            assert_eq!(state(), (30, None, false));

            FP.with(|p| *p.borrow_mut() = None);
            UI.with(|u| *u.borrow_mut() = None);
            DestroyWindow(hwnd);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn the_save_name_is_typed_with_the_keys() {
        // SAFETY: a window of this thread, never shown, destroyed at the end.
        unsafe {
            let inst = GetModuleHandleW(null());
            let name = wide("VigilanteSaveNameTest");
            let mut wc: WNDCLASSEXW = std::mem::zeroed();
            wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
            wc.lpfnWndProc = Some(files_proc);
            wc.hInstance = inst;
            wc.lpszClassName = name.as_ptr();
            assert!(RegisterClassExW(&wc) != 0);
            let hwnd = CreateWindowExW(WS_EX_LAYERED, name.as_ptr(), null(), WS_POPUP, 0, 0, BOX_W, BOX_H, null_mut(), null_mut(), inst, null());
            let ui = startup::blank_ui(1.0, startup::fonts_at(1.0), null_mut(), ProfileStore::new(std::env::temp_dir()), layout::groups());
            UI.with(|u| *u.borrow_mut() = Some(ui));
            let mut fp = Fp { mode: Mode::Save, title: "Test".to_owned(), patterns: Vec::new(), all: false, dir: std::env::temp_dir(), entries: Vec::new(), scroll: 0, grab: None, sel: None, name: Default::default(), typing: true, drives: Vec::new(), hits: Vec::new(), hover: None, last_click: None, cmd: None, result: None };
            fp.name.field.set("profile.ini");
            FP.with(|p| *p.borrow_mut() = Some(fp));
            paint(hwnd);
            let mut msg: MSG = std::mem::zeroed();
            // A key press as the picker's loop gets it, then whatever characters it made.
            let mut press = |key: u32| {
                let mut down: MSG = std::mem::zeroed();
                down.hwnd = hwnd;
                down.message = WM_KEYDOWN;
                down.wParam = key as usize;
                down.lParam = 1;
                assert!(keyboard(hwnd, &down));
                while PeekMessageW(&mut msg, hwnd, WM_CHAR_, WM_CHAR_, PM_REMOVE) != 0 {
                    assert!(keyboard(hwnd, &msg));
                }
            };
            let text = || with_fp(|p| p.name.field.text().to_owned()).unwrap();
            press(0x08);
            assert_eq!(text(), "profile.in", "one Backspace takes one character");
            press(u32::from(b'7'));
            assert_eq!(text(), "profile.in7", "a typed key reaches the name");
            press(VK_HOME_);
            press(u32::from(b'1'));
            assert_eq!(text(), "1profile.in7");

            // A double click on the field selects all.
            let (r, _) = with_fp(|p| p.hits.iter().copied().find(|h| h.1 == Action::FileName)).flatten().unwrap();
            let at = ((((r.top + r.bottom) / 2) as u32) << 16 | (r.left + 60) as u32) as LPARAM;
            for _ in 0..2 {
                SendMessageW(hwnd, WM_LBUTTONDOWN, 1, at);
                SendMessageW(hwnd, WM_LBUTTONUP, 0, at);
            }
            assert_eq!(with_fp(|p| p.name.field.selected().to_owned()).unwrap(), "1profile.in7");

            FP.with(|p| *p.borrow_mut() = None);
            UI.with(|u| *u.borrow_mut() = None);
            DestroyWindow(hwnd);
        }
    }
}

/// A picker that saves, painted off-screen with sample entries.
#[cfg(test)]
pub(super) fn preview(hwnd: HWND) {
    let entries = ["backups", "profiles", "Balanced.ini", "Performance.ini", "Quality.ini"]
        .iter()
        .map(|n| Entry { name: (*n).to_owned(), dir: !n.contains('.') })
        .collect();
    let mut fp = Fp { mode: Mode::Save, title: "Export the profile".to_owned(), patterns: vec!["*.ini".to_owned()], all: false, dir: PathBuf::from("D:\\VIgilante"), entries, scroll: 0, grab: None, sel: Some(3), name: Default::default(), typing: true, drives: vec![2, 3, 4], hits: Vec::new(), hover: None, last_click: None, cmd: None, result: None };
    fp.name.field.set("Quality copy.ini");
    FP.with(|p| *p.borrow_mut() = Some(fp));
    paint(hwnd);
    FP.with(|p| p.borrow_mut().take());
}
