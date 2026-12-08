//! The launcher's own one-line input (the ADVANCED search box, the file
//! picker's name): drawing, mouse and keys over `textfield.rs`. A click puts
//! the caret, a drag selects, a double click selects all.

use std::time::{Duration, Instant};

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetDoubleClickTime, GetKeyState, VK_CONTROL, VK_DELETE, VK_LEFT, VK_RIGHT, VK_SHIFT};

use super::*;

#[derive(Default)]
pub(super) struct Input {
    pub(super) field: Field,
    /// Where each caret position was last drawn (pixels).
    xs: Vec<i32>,
    /// How far long text is moved left to keep the caret in sight (pixels).
    scroll: i32,
    /// The last press, to know a double click.
    last: Option<(Instant, i32)>,
    /// The mouse is held and selects.
    pub(super) dragging: bool,
}

/// What a typed character did.
#[derive(PartialEq, Debug)]
pub(super) enum Typed {
    /// The text is different.
    Changed,
    /// Used, the text is as it was (select all, copy).
    Used,
    /// Not the field's.
    No,
}

fn held(key: u16) -> bool {
    // SAFETY: reads this thread's key state.
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

impl Input {
    /// Draws the text in `area` (pixels), with the selection and, when `focused`, the caret.
    pub(super) fn draw(&mut self, g: &G, area: RECT, font: HFONT, colour: Rgb, focused: bool) {
        let text = self.field.text();
        let widths: Vec<i32> = std::iter::once(0).chain(text.char_indices().map(|(i, c)| g.pixels(font, &text[..i + c.len_utf8()]))).collect();
        let (room, whole) = (area.right - area.left - g.s(2), widths.last().copied().unwrap_or(0));
        let caret = widths.get(self.field.caret()).copied().unwrap_or(whole);
        self.scroll = if focused { self.scroll.clamp(caret - room, caret.max(caret - room)) } else { 0 };
        self.scroll = self.scroll.clamp(0, (whole - room).max(0));
        let left = area.left - self.scroll;
        self.xs = widths.iter().map(|w| left + w).collect();
        let rgn = g.clip(area);
        if focused && let Some((a, b)) = self.field.selection() {
            let band = RECT { left: self.xs[a], right: self.xs[b], top: area.top + g.s(6), bottom: area.bottom - g.s(6) };
            g.fill(band, theme::SELECTED_BAND);
        }
        g.text(RECT { left, right: left + whole + g.s(4), ..area }, text, font, colour, DT_SINGLELINE | DT_VCENTER);
        if focused && self.field.selection().is_none() {
            let x = self.xs.get(self.field.caret()).copied().unwrap_or(left);
            g.fill(RECT { left: x, right: x + g.s(1).max(1), top: area.top + g.s(8), bottom: area.bottom - g.s(8) }, theme::MARK);
        }
        g.unclip(rgn);
    }

    /// A press at `x` (pixels).
    pub(super) fn press(&mut self, x: i32) {
        // SAFETY: a system setting.
        let time = Duration::from_millis(u64::from(unsafe { GetDoubleClickTime() }));
        let now = Instant::now();
        let twice = self.last.is_some_and(|(at, px)| now.duration_since(at) <= time && (px - x).abs() <= 4);
        self.last = Some((now, x));
        if twice {
            self.field.select_all();
            self.dragging = false;
        } else {
            self.field.place(nearest(&self.xs, x), held(VK_SHIFT));
            self.dragging = true;
        }
    }

    pub(super) fn drag(&mut self, x: i32) {
        if self.dragging {
            self.field.place(nearest(&self.xs, x), true);
        }
    }

    /// Forgets the last press (the field was left), so the next one is not a double click.
    pub(super) fn leave(&mut self) {
        self.last = None;
        self.dragging = false;
        self.field.deselect();
    }

    /// The editing keys of a key-down message. True when the key was one.
    pub(super) fn key(&mut self, key: u16) -> bool {
        let (shift, word) = (held(VK_SHIFT), held(VK_CONTROL));
        match key {
            VK_LEFT => self.field.left(shift, word),
            VK_RIGHT => self.field.right(shift, word),
            VK_HOME => self.field.place(0, shift),
            VK_END => self.field.place(self.field.len(), shift),
            VK_DELETE => self.field.delete(word),
            _ => return false,
        }
        true
    }

    /// A character message, the clipboard's control characters among them.
    pub(super) fn character(&mut self, c: u32, owner: HWND, max: usize, allowed: fn(char) -> bool) -> Typed {
        let before = self.field.text().to_owned();
        let owner = owner.cast::<std::ffi::c_void>();
        match c {
            // Ctrl+A, Ctrl+C, Ctrl+V, Ctrl+X.
            1 => self.field.select_all(),
            3 | 24 => {
                if self.field.selection().is_some() {
                    clip::set_text(owner, self.field.selected());
                    if c == 24 {
                        self.field.delete_selection();
                    }
                }
            }
            22 => {
                if let Some(text) = clip::get_text(owner) {
                    let line: String = text.lines().next().unwrap_or("").chars().filter(|&c| allowed(c)).collect();
                    if !line.is_empty() {
                        self.field.insert(&line, max);
                    }
                }
            }
            // Backspace, and Ctrl+Backspace.
            8 => self.field.backspace(false),
            127 => self.field.backspace(true),
            _ => match char::from_u32(c).filter(|&ch| c >= 32 && allowed(ch)) {
                Some(ch) => self.field.insert(ch.encode_utf8(&mut [0; 4]), max),
                None => return Typed::No,
            },
        }
        if self.field.text() == before { Typed::Used } else { Typed::Changed }
    }
}
