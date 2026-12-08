//! The live log pane's lines and scroll position, and the reading of a log
//! file as it grows. No window code, so it is tested.

use std::collections::VecDeque;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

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

#[derive(Default)]
pub struct LogView {
    lines: VecDeque<String>,
    /// The first line shown while scrolled up; `None` follows the newest line.
    top: Option<usize>,
    /// How many lines the pane holds (set when it is drawn).
    rows: usize,
    /// Wheel movement not yet worth a line (touchpads send small steps).
    wheel: i32,
}

impl LogView {
    pub fn clear(&mut self) {
        self.lines.clear();
        self.top = None;
        self.wheel = 0;
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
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
        self.lines.extend(new);
        let over = self.lines.len().saturating_sub(KEEP);
        if over > 0 {
            self.lines.drain(..over);
            self.top = self.top.map(|t| t.saturating_sub(over));
        }
    }

    fn max_first(&self) -> usize {
        self.lines.len().saturating_sub(self.rows)
    }

    /// The index of the first line shown.
    pub fn first(&self) -> usize {
        self.top.map_or(self.max_first(), |t| t.min(self.max_first()))
    }

    pub fn following(&self) -> bool {
        self.top.is_none()
    }

    pub fn visible(&self) -> impl Iterator<Item = &String> {
        self.lines.iter().skip(self.first()).take(self.rows)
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

    /// One pane's worth, keeping a line of what was there.
    pub fn page(&mut self, older: bool) {
        let step = self.rows.saturating_sub(1).max(1) as i64;
        self.scroll_by(if older { -step } else { step });
    }

    pub fn home(&mut self) {
        self.set_first(0);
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

    /// The thumb in a track `track` long: where it starts and how long it is.
    /// `None` when everything fits.
    pub fn thumb(&self, track: i32, least: i32) -> Option<(i32, i32)> {
        let max = self.max_first();
        if max == 0 || track <= 0 {
            return None;
        }
        let len = ((i64::from(track) * self.rows as i64 / self.lines.len() as i64) as i32).max(least).min(track);
        let free = i64::from(track - len);
        let at = (free * self.first() as i64 + max as i64 / 2) / max as i64;
        Some((at as i32, len))
    }

    /// Dragging: the thumb's start is put at `at`.
    pub fn drag_to(&mut self, at: i32, track: i32, least: i32) {
        let Some((_, len)) = self.thumb(track, least) else { return };
        let free = track - len;
        if free <= 0 {
            return;
        }
        let max = self.max_first() as i64;
        let first = (i64::from(at.clamp(0, free)) * max + i64::from(free) / 2) / i64::from(free);
        self.set_first(first as usize);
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
        v.page(true);
        assert_eq!(v.first(), 78);
        v.page(false);
        assert_eq!(v.first(), 87);
        v.home();
        assert_eq!(v.first(), 0);
        v.scroll_by(-1);
        assert_eq!(v.first(), 0);
        v.end();
        assert_eq!(v.first(), 90);
    }

    #[test]
    fn a_short_log_has_no_scrollbar_and_does_not_scroll() {
        let mut v = view(5, 10);
        assert_eq!(v.thumb(200, 30), None);
        v.wheel(120);
        v.home();
        assert_eq!((v.first(), v.following()), (0, true));
        v.drag_to(50, 200, 30);
        assert!(v.following());
    }

    #[test]
    fn the_thumb_and_dragging_agree() {
        let mut v = view(100, 10);
        assert_eq!(v.thumb(400, 30), Some((360, 40)));
        v.home();
        assert_eq!(v.thumb(400, 30), Some((0, 40)));
        v.drag_to(180, 400, 30);
        assert_eq!(v.first(), 45);
        assert_eq!(v.thumb(400, 30), Some((180, 40)));
        v.drag_to(-50, 400, 30);
        assert_eq!(v.first(), 0);
        v.drag_to(9999, 400, 30);
        assert!(v.following());
        // The least length holds on a long log, and the ends are still reachable.
        let mut v = view(KEEP, 10);
        assert_eq!(v.thumb(400, 30), Some((370, 30)));
        v.drag_to(0, 400, 30);
        assert_eq!(v.first(), 0);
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
