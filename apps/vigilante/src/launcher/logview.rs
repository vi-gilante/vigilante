//! The live log pane's lines and scroll position, and the reading of a log
//! file as it grows. No window code, so it is tested.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use super::scroll::View;

/// The most lines kept to scroll back through.
pub const KEEP: usize = 5000;
/// Lines moved by one notch of the wheel.
const WHEEL_LINES: i32 = 3;
/// One notch of the wheel, as Windows counts it.
const NOTCH: i32 = 120;
/// The most read of one file in one go; older text is skipped.
const CHUNK: u64 = 512 * 1024;
/// A line longer than this without its end is shown as it is.
const LINE_MAX: usize = 16 * 1024;

/// What a line is, for the filter: one level and one source (bit flags of `tags`).
pub const INFO: u8 = 1;
pub const WARN: u8 = 2;
pub const ERROR: u8 = 4;
pub const SERVER: u8 = 8;
pub const COMMAND: u8 = 16;
pub const GAME: u8 = 32;
pub const ENGINE: u8 = 64;
const LEVELS: u8 = INFO | WARN | ERROR;
const SOURCES: u8 = SERVER | COMMAND | GAME | ENGINE;

/// The flags of one log line. A tracing line (`<time>Z  LEVEL target: message`) has its own level, and its
/// source is the Server/Online layer (its target, or a message that starts `online:`), the title (`title:`) or
/// the engine (everything else). The box's echoes (`> `, `< ` for the server's reply, `! ` for a failure) are
/// commands. A plain line is information from the engine, or from the server when it starts `online:`.
pub fn classify(line: &str) -> u8 {
    if line.starts_with("! ") {
        return ERROR | COMMAND;
    }
    if line.starts_with("> ") || line.starts_with("< ") {
        return INFO | COMMAND;
    }
    let mut words = line.split_whitespace();
    if let (Some(stamp), Some(level), Some(target)) = (words.next(), words.next(), words.next())
        && stamp.contains('T')
        && stamp.ends_with('Z')
        && target.ends_with(':')
    {
        let flag = match level {
            "ERROR" => ERROR,
            "WARN" => WARN,
            _ => INFO,
        };
        let message = line.find(target).map_or("", |at| line[at + target.len()..].trim_start());
        let source = if target.starts_with("vg_online") || message.starts_with("online:") {
            SERVER
        } else if target == "title:" {
            GAME
        } else {
            ENGINE
        };
        return flag | source;
    }
    INFO | if line.starts_with("online:") { SERVER } else { ENGINE }
}

#[derive(Default)]
pub struct LogView {
    lines: VecDeque<(String, u8)>,
    /// The indexes of the lines the filter lets through, oldest first. Everything the pane shows and scrolls is these.
    shown: Vec<usize>,
    /// The chosen level and source flags; a group with none chosen lets everything through.
    pick: u8,
    /// The first line shown while scrolled up (among the shown ones); `None` follows the newest line.
    top: Option<usize>,
    /// How many lines the pane holds (set when it is drawn).
    rows: usize,
    /// Wheel movement not yet worth a line (touchpads send small steps).
    wheel: i32,
}

impl LogView {
    /// Forgets the lines; the filter stays as chosen.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.shown.clear();
        self.top = None;
        self.wheel = 0;
    }

    /// The lines the filter lets through.
    pub fn len(&self) -> usize {
        self.shown.len()
    }

    /// Every line kept, shown or not.
    pub fn total(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }

    fn allows(&self, tags: u8) -> bool {
        let (levels, sources) = (self.pick & LEVELS, self.pick & SOURCES);
        (levels == 0 || tags & levels != 0) && (sources == 0 || tags & sources != 0)
    }

    fn rebuild(&mut self) {
        self.shown = self.lines.iter().enumerate().filter(|(_, (_, tags))| self.allows(*tags)).map(|(i, _)| i).collect();
    }

    /// A chip was pressed. From "everything" it picks just that flag; after that it adds or removes the flag, and
    /// taking the last one away lets everything through again.
    pub fn toggle(&mut self, flag: u8) {
        let group = if flag & LEVELS != 0 { LEVELS } else { SOURCES };
        let chosen = self.pick & group;
        let chosen = if chosen == 0 { flag } else { chosen ^ flag };
        self.pick = (self.pick & !group) | chosen;
        self.rebuild();
        self.top = None;
    }

    pub fn picked(&self, flag: u8) -> bool {
        self.pick & flag != 0
    }

    /// True while some flag is chosen.
    pub fn filtering(&self) -> bool {
        self.pick != 0
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn set_rows(&mut self, rows: usize) {
        self.rows = rows;
        // A taller pane may now reach the end.
        if self.top.is_some_and(|t| t >= self.max_first()) {
            self.top = None;
        }
    }

    /// New lines at the end. A view that is scrolled up stays on the same text.
    pub fn push(&mut self, new: impl IntoIterator<Item = String>) {
        let from = self.lines.len();
        self.lines.extend(new.into_iter().map(|l| {
            let tags = classify(&l);
            (l, tags)
        }));
        let over = self.lines.len().saturating_sub(KEEP);
        if over > 0 {
            // The shown ones that went with the oldest lines.
            let gone = self.shown.iter().take_while(|&&i| i < over).count();
            self.lines.drain(..over);
            self.rebuild();
            self.top = self.top.map(|t| t.saturating_sub(gone));
        } else {
            let more: Vec<usize> = (from..self.lines.len()).filter(|&i| self.allows(self.lines[i].1)).collect();
            self.shown.extend(more);
        }
    }

    fn max_first(&self) -> usize {
        self.shown.len().saturating_sub(self.rows)
    }

    /// The index of the first line shown.
    pub fn first(&self) -> usize {
        self.top.map_or(self.max_first(), |t| t.min(self.max_first()))
    }

    pub fn following(&self) -> bool {
        self.top.is_none()
    }

    pub fn visible(&self) -> impl Iterator<Item = &String> {
        self.shown.iter().skip(self.first()).take(self.rows).map(|&i| &self.lines[i].0)
    }

    /// Reaching the end means following it again.
    pub fn set_first(&mut self, first: usize) {
        self.top = (first < self.max_first()).then_some(first);
    }

    /// Negative is towards older lines.
    pub fn scroll_by(&mut self, lines: i64) {
        let to = (self.first() as i64 + lines).clamp(0, self.max_first() as i64);
        self.set_first(to as usize);
    }

    pub fn end(&mut self) {
        self.top = None;
    }

    /// A wheel message's delta (positive: away from the user, towards older lines).
    pub fn wheel(&mut self, delta: i32) {
        self.wheel += delta * WHEEL_LINES;
        let lines = self.wheel / NOTCH;
        self.wheel -= lines * NOTCH;
        self.scroll_by(-i64::from(lines));
    }

    /// The pane as the scrollbar and the keys see it, in lines.
    pub fn view(&self) -> View {
        View { first: self.first() as i64, shown: self.rows as i64, total: self.shown.len() as i64, line: 1 }
    }
}

/// The text of `raw` without terminal colour codes and carriage returns.
pub fn clean(raw: &str) -> String {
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

/// One growing log file: how far it has been read, and the line not yet ended.
#[derive(Default)]
pub struct Follower {
    offset: u64,
    partial: Vec<u8>,
}

impl Follower {
    /// The lines completed since the last call. Empty lines are left out.
    pub fn read(&mut self, path: &Path) -> Vec<String> {
        let Ok(mut f) = std::fs::File::open(path) else { return Vec::new() };
        let len = f.metadata().map_or(0, |m| m.len());
        if len < self.offset {
            // Made again by a new run.
            *self = Follower::default();
        }
        let mut cut = false;
        if len - self.offset > CHUNK {
            self.offset = len - CHUNK;
            self.partial.clear();
            cut = true;
        }
        if f.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut bytes = Vec::new();
        if f.take(CHUNK).read_to_end(&mut bytes).is_err() {
            return Vec::new();
        }
        self.offset += bytes.len() as u64;
        let mut lines = self.feed(&bytes);
        if cut && !lines.is_empty() {
            lines.remove(0); // the first line may be cut
        }
        lines
    }

    fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        self.partial.extend_from_slice(bytes);
        let end = self.partial.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        let end = if self.partial.len() - end > LINE_MAX { self.partial.len() } else { end };
        let done: Vec<u8> = self.partial.drain(..end).collect();
        split(&done)
    }

    /// What is left without an end, once the writer has stopped.
    pub fn finish(&mut self) -> Vec<String> {
        split(&std::mem::take(&mut self.partial))
    }
}

fn split(bytes: &[u8]) -> Vec<String> {
    clean(&String::from_utf8_lossy(bytes)).lines().filter(|l| !l.trim().is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(n: usize, rows: usize) -> LogView {
        let mut v = LogView::default();
        v.set_rows(rows);
        v.push((0..n).map(|i| i.to_string()));
        v
    }

    #[test]
    fn follows_the_end_until_scrolled_up_and_again_at_the_end() {
        let mut v = view(100, 10);
        assert_eq!((v.first(), v.following()), (90, true));
        v.push(["a".to_owned()]);
        assert_eq!(v.first(), 91);
        v.scroll_by(-5);
        assert_eq!((v.first(), v.following()), (86, false));
        v.push(["b".to_owned(), "c".to_owned()]);
        assert_eq!(v.first(), 86, "new lines do not move a scrolled view");
        assert_eq!(v.visible().next().map(String::as_str), Some("86"));
        v.scroll_by(1000);
        assert!(v.following());
        v.push(["d".to_owned()]);
        assert_eq!(v.visible().last().map(String::as_str), Some("d"));
    }

    #[test]
    fn wheel_pages_home_and_end() {
        let mut v = view(100, 10);
        v.wheel(120);
        assert_eq!(v.first(), 87);
        v.wheel(-120);
        assert!(v.following());
        // Four small touchpad steps of a quarter notch: 3 lines in all, none lost.
        for _ in 0..4 {
            v.wheel(30);
        }
        assert_eq!(v.first(), 87);
        v.set_first(v.view().page(true) as usize);
        assert_eq!(v.first(), 78);
        v.set_first(v.view().page(false) as usize);
        assert_eq!(v.first(), 87);
        v.set_first(0);
        v.scroll_by(-1);
        assert_eq!(v.first(), 0);
        v.set_first(v.view().max() as usize);
        assert_eq!((v.first(), v.following()), (90, true));
    }

    #[test]
    fn a_short_log_has_no_scrollbar_and_does_not_scroll() {
        let mut v = view(5, 10);
        assert_eq!(v.view().thumb(200, 30), None);
        v.wheel(120);
        v.set_first(0);
        assert_eq!((v.first(), v.following()), (0, true));
    }

    #[test]
    fn a_long_log_keeps_a_thumb_that_can_be_held() {
        let mut v = view(KEEP, 10);
        assert_eq!(v.view().thumb(400, 30), Some((370, 30)));
        v.set_first(v.view().at(0, 400, 30).unwrap() as usize);
        assert_eq!((v.first(), v.following()), (0, false));
        v.set_first(v.view().at(9999, 400, 30).unwrap() as usize);
        assert!(v.following());
    }

    #[test]
    fn the_oldest_lines_go_and_a_scrolled_view_keeps_its_text() {
        let mut v = view(KEEP, 10);
        v.set_first(100);
        v.push((0..40).map(|i| format!("n{i}")));
        assert_eq!(v.len(), KEEP);
        assert_eq!(v.first(), 60);
        assert_eq!(v.visible().next().map(String::as_str), Some("100"));
    }

    #[test]
    fn a_line_is_a_level_and_a_source() {
        let t = "2026-12-13T11:42:34.135857Z";
        assert_eq!(classify(&format!("{t}  INFO vg_online::server: online: server listening")), INFO | SERVER);
        assert_eq!(classify(&format!("{t}  WARN vg_online::server: online: cannot listen")), WARN | SERVER);
        assert_eq!(classify(&format!("{t}  INFO vg_kerosene::online: online: puppet 1 made")), INFO | SERVER);
        assert_eq!(classify(&format!("{t}  ERROR vg_gpu::queue: lost")), ERROR | ENGINE);
        assert_eq!(classify(&format!("{t}  INFO title: BacktraceBreakpad:c:\\code: x")), INFO | GAME);
        assert_eq!(classify(&format!("{t}  INFO vg_gpu::headless: headless: 29.9 ticks/s")), INFO | ENGINE);
        assert_eq!(classify("> /set pvp on"), INFO | COMMAND);
        assert_eq!(classify("< friendly fire on"), INFO | COMMAND);
        assert_eq!(classify("! the command could not be written"), ERROR | COMMAND);
        assert_eq!(classify("online: server listening on 127.0.0.1:7778"), INFO | SERVER);
        assert_eq!(classify("bound          bink2scarlett.dll: 10 hle"), INFO | ENGINE);
        assert_eq!(classify("12 is not a time"), INFO | ENGINE);
    }

    #[test]
    fn chips_pick_one_then_add_and_the_last_one_off_shows_everything() {
        let t = "2026-12-13T11:42:34.135857Z";
        let mut v = LogView::default();
        v.set_rows(10);
        v.push([
            format!("{t}  INFO vg_online::server: online: a"),
            format!("{t}  WARN vg_online::server: online: b"),
            format!("{t}  INFO vg_gpu::x: c"),
            "> /time".to_owned(),
            "< ok".to_owned(),
        ]);
        let shown = |v: &LogView| v.visible().map(|s| s.rsplit(' ').next().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!((v.len(), v.total(), v.filtering()), (5, 5, false));
        v.toggle(COMMAND);
        assert_eq!(shown(&v), ["/time", "ok"]);
        assert_eq!((v.len(), v.total(), v.filtering()), (2, 5, true));
        v.toggle(SERVER);
        assert_eq!(v.len(), 4, "sources add up");
        // Levels narrow the sources: only the warnings of those.
        v.toggle(WARN);
        assert_eq!(shown(&v), ["b"]);
        // A line that comes later is held to the same filter.
        v.push([format!("{t}  WARN vg_online::server: online: d"), format!("{t}  WARN vg_gpu::y: e"), "> /stop".to_owned()]);
        assert_eq!(shown(&v), ["b", "d"]);
        v.toggle(WARN);
        v.toggle(SERVER);
        v.toggle(COMMAND);
        assert_eq!((v.len(), v.filtering()), (v.total(), false));
    }

    #[test]
    fn the_filter_survives_a_new_run_and_the_oldest_lines_going() {
        let mut v = LogView::default();
        v.set_rows(10);
        v.toggle(COMMAND);
        v.push((0..KEEP + 20).map(|i| if i % 2 == 0 { format!("> c{i}") } else { format!("e{i}") }));
        assert_eq!(v.total(), KEEP);
        assert_eq!(v.len(), KEEP / 2);
        assert!(v.visible().all(|l| l.starts_with("> ")));
        v.clear();
        assert!(v.is_empty() && v.filtering());
        v.push(["> x".to_owned(), "y".to_owned()]);
        assert_eq!(v.len(), 1);
    }

    #[test]
    fn a_growing_file_is_read_once_and_in_whole_lines() {
        let path = std::env::temp_dir().join(format!("vig-follow-{}.log", std::process::id()));
        std::fs::write(&path, "one\r\n\u{1b}[32mtwo\u{1b}[0m\n\nthr").unwrap();
        let mut f = Follower::default();
        assert_eq!(f.read(&path), ["one", "two"]);
        assert!(f.read(&path).is_empty());
        std::fs::write(&path, "one\r\n\u{1b}[32mtwo\u{1b}[0m\n\nthree\nfour").unwrap();
        assert_eq!(f.read(&path), ["three"]);
        assert_eq!(f.finish(), ["four"]);
        // Shorter than before: a new run's file, read from its start.
        std::fs::write(&path, "new\n").unwrap();
        assert_eq!(f.read(&path), ["new"]);
        let _ = std::fs::remove_file(&path);
    }
}
