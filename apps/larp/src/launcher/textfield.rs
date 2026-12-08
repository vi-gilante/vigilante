//! A one-line text field's text, caret and selection, as a normal input
//! behaves. Positions count characters. No window code, so it is tested.

#[derive(Default, Debug, Clone)]
pub struct Field {
    text: String,
    /// Where typing goes.
    caret: usize,
    /// The other end of the selection; equal to `caret` when there is none.
    anchor: usize,
}

impl Field {
    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.chars().count()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    /// New text, the caret after it.
    pub fn set(&mut self, text: &str) {
        text.clone_into(&mut self.text);
        self.caret = self.len();
        self.anchor = self.caret;
    }

    pub fn clear(&mut self) {
        self.set("");
    }

    fn byte(&self, at: usize) -> usize {
        self.text.char_indices().nth(at).map_or(self.text.len(), |(i, _)| i)
    }

    /// The selected characters, first and one past the last.
    pub fn selection(&self) -> Option<(usize, usize)> {
        (self.caret != self.anchor).then(|| (self.caret.min(self.anchor), self.caret.max(self.anchor)))
    }

    pub fn selected(&self) -> &str {
        self.selection().map_or("", |(a, b)| &self.text[self.byte(a)..self.byte(b)])
    }

    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.caret = self.len();
    }

    pub fn deselect(&mut self) {
        self.anchor = self.caret;
    }

    /// The caret to `at`; with `extend` the selection reaches there.
    pub fn place(&mut self, at: usize, extend: bool) {
        self.caret = at.min(self.len());
        if !extend {
            self.anchor = self.caret;
        }
    }

    fn remove(&mut self, from: usize, to: usize) {
        let (a, b) = (self.byte(from), self.byte(to));
        self.text.replace_range(a..b, "");
        self.caret = from;
        self.anchor = from;
    }

    /// Takes the selection out. False when there is none.
    pub fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else { return false };
        self.remove(a, b);
        true
    }

    /// Types or pastes `new` over the selection, keeping at most `max` characters in all.
    pub fn insert(&mut self, new: &str, max: usize) {
        self.delete_selection();
        let new: String = new.chars().take(max.saturating_sub(self.len())).collect();
        let at = self.byte(self.caret);
        self.text.insert_str(at, &new);
        self.caret += new.chars().count();
        self.anchor = self.caret;
    }

    /// The start of the word before `at`.
    fn word_before(&self, at: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = at;
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    /// The start of the word after `at`.
    fn word_after(&self, at: usize) -> usize {
        let chars: Vec<char> = self.text.chars().collect();
        let mut i = at;
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    /// Backspace; with `word` (Ctrl) the whole word before the caret.
    pub fn backspace(&mut self, word: bool) {
        if !self.delete_selection() && self.caret > 0 {
            let from = if word { self.word_before(self.caret) } else { self.caret - 1 };
            self.remove(from, self.caret);
        }
    }

    /// Delete; with `word` (Ctrl) up to the next word.
    pub fn delete(&mut self, word: bool) {
        if !self.delete_selection() && self.caret < self.len() {
            let to = if word { self.word_after(self.caret) } else { self.caret + 1 };
            self.remove(self.caret, to);
        }
    }

    pub fn left(&mut self, extend: bool, word: bool) {
        // Without Shift a selection closes to its start.
        let to = match self.selection() {
            Some((a, _)) if !extend && !word => a,
            _ if word => self.word_before(self.caret),
            _ => self.caret.saturating_sub(1),
        };
        self.place(to, extend);
    }

    pub fn right(&mut self, extend: bool, word: bool) {
        let to = match self.selection() {
            Some((_, b)) if !extend && !word => b,
            _ if word => self.word_after(self.caret),
            _ => self.caret + 1,
        };
        self.place(to, extend);
    }
}

/// The caret position nearest to `x`, given where each position was drawn.
pub fn nearest(positions: &[i32], x: i32) -> usize {
    positions.iter().enumerate().min_by_key(|(_, p)| (**p - x).abs()).map_or(0, |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(s: &str) -> Field {
        let mut f = Field::default();
        f.set(s);
        f
    }

    #[test]
    fn typing_goes_at_the_caret_and_over_the_selection() {
        let mut f = field("mouse");
        f.place(0, false);
        f.insert("raw ", usize::MAX);
        assert_eq!((f.text(), f.caret()), ("raw mouse", 4));
        f.select_all();
        assert_eq!(f.selected(), "raw mouse");
        f.insert("x", usize::MAX);
        assert_eq!((f.text(), f.caret(), f.selection()), ("x", 1, None));
        f.insert("yz123", 4);
        assert_eq!(f.text(), "xyz1");
        // Not only ASCII.
        let mut f = field("été");
        f.place(1, false);
        f.place(2, true);
        assert_eq!(f.selected(), "t");
        f.insert("à", usize::MAX);
        assert_eq!(f.text(), "éàé");
    }

    #[test]
    fn arrows_shift_and_words() {
        let mut f = field("one two");
        f.left(true, false);
        f.left(true, false);
        assert_eq!(f.selected(), "wo");
        f.left(false, false);
        assert_eq!((f.caret(), f.selection()), (5, None), "closes to the start");
        f.place(0, true);
        assert_eq!(f.selected(), "one t");
        f.right(false, false);
        assert_eq!(f.caret(), 5, "closes to the end");
        f.place(7, false);
        f.left(false, true);
        assert_eq!(f.caret(), 4);
        f.left(true, true);
        assert_eq!(f.selected(), "one ");
        f.place(0, false);
        f.right(false, true);
        assert_eq!(f.caret(), 4);
        f.left(false, false);
        f.place(0, false);
        f.left(false, false);
        assert_eq!(f.caret(), 0);
        f.place(99, false);
        f.right(false, false);
        assert_eq!(f.caret(), 7);
    }

    #[test]
    fn backspace_and_delete() {
        let mut f = field("one two");
        f.backspace(false);
        assert_eq!(f.text(), "one tw");
        f.backspace(true);
        assert_eq!(f.text(), "one ");
        f.place(0, false);
        f.backspace(false);
        f.delete(false);
        assert_eq!(f.text(), "ne ");
        f.delete(true);
        assert_eq!(f.text(), "");
        f.delete(false);
        f.backspace(true);
        assert!(f.is_empty());
        let mut f = field("abcd");
        f.place(1, false);
        f.place(3, true);
        f.delete(false);
        assert_eq!(f.text(), "ad");
    }

    #[test]
    fn a_click_takes_the_nearest_position() {
        let xs = [10, 18, 30, 33];
        assert_eq!(nearest(&xs, -5), 0);
        assert_eq!(nearest(&xs, 15), 1);
        assert_eq!(nearest(&xs, 25), 2);
        assert_eq!(nearest(&xs, 900), 3);
        assert_eq!(nearest(&[], 5), 0);
    }
}
