//! The arithmetic of every scrollbar in the launcher: where the thumb is, and
//! where a drag, a press, a page or a key leads. In any unit (lines, rows or
//! window units), no window code, so it is tested.

/// A list or a page as scrolled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The first unit shown.
    pub first: i64,
    /// How many units fit.
    pub shown: i64,
    /// How many there are.
    pub total: i64,
    /// What the Up and Down keys move by.
    pub line: i64,
}

/// What a press on the track means.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Press {
    /// Beside the thumb: go a page towards the press, to this first unit.
    Page(i64),
    /// On the thumb: it is held this far from its start.
    Grab(i32),
}

impl View {
    pub fn max(&self) -> i64 {
        (self.total - self.shown).max(0)
    }

    /// Negative is towards the start.
    pub fn step(&self, lines: i64) -> i64 {
        (self.first + lines * self.line).clamp(0, self.max())
    }

    /// One screenful, keeping a line of what was there.
    pub fn page(&self, back: bool) -> i64 {
        let step = (self.shown - self.line).max(self.line);
        (self.first + if back { -step } else { step }).clamp(0, self.max())
    }

    /// The thumb in a track `track` long: where it starts and how long it is.
    /// `None` when everything fits.
    pub fn thumb(&self, track: i32, least: i32) -> Option<(i32, i32)> {
        let max = self.max();
        if max == 0 || track <= 0 {
            return None;
        }
        let len = ((i64::from(track) * self.shown / self.total) as i32).max(least).min(track);
        let free = i64::from(track - len);
        let at = (free * self.first.clamp(0, max) + max / 2) / max;
        Some((at as i32, len))
    }

    /// Dragging: the first unit shown when the thumb's start is put at `at`.
    pub fn at(&self, at: i32, track: i32, least: i32) -> Option<i64> {
        let (_, len) = self.thumb(track, least)?;
        let free = track - len;
        (free > 0).then(|| (i64::from(at.clamp(0, free)) * self.max() + i64::from(free) / 2) / i64::from(free))
    }

    /// A press `y` from the top of the track.
    pub fn press(&self, y: i32, track: i32, least: i32) -> Option<Press> {
        let (at, len) = self.thumb(track, least)?;
        Some(if y < at {
            Press::Page(self.page(true))
        } else if y >= at + len {
            Press::Page(self.page(false))
        } else {
            Press::Grab(y - at)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(first: i64) -> View {
        View { first, shown: 500, total: 2000, line: 60 }
    }

    #[test]
    fn steps_and_pages_stop_at_the_ends() {
        assert_eq!(view(0).max(), 1500);
        assert_eq!(view(0).step(1), 60);
        assert_eq!(view(30).step(-1), 0);
        assert_eq!(view(1490).step(1), 1500);
        assert_eq!(view(600).page(true), 160);
        assert_eq!(view(600).page(false), 1040);
        assert_eq!(view(1400).page(false), 1500);
        // A screen shorter than a line still moves.
        assert_eq!(View { first: 0, shown: 40, total: 200, line: 60 }.page(false), 60);
    }

    #[test]
    fn thumb_drag_and_press_agree() {
        assert_eq!(view(0).thumb(400, 30), Some((0, 100)));
        assert_eq!(view(1500).thumb(400, 30), Some((300, 100)));
        assert_eq!(view(0).at(150, 400, 30), Some(750));
        assert_eq!(view(750).thumb(400, 30), Some((150, 100)));
        assert_eq!(view(0).at(-50, 400, 30), Some(0));
        assert_eq!(view(0).at(999, 400, 30), Some(1500));
        assert_eq!(view(750).press(10, 400, 30), Some(Press::Page(310)));
        assert_eq!(view(750).press(390, 400, 30), Some(Press::Page(1190)));
        assert_eq!(view(750).press(170, 400, 30), Some(Press::Grab(20)));
    }

    #[test]
    fn what_fits_has_no_bar() {
        let v = View { first: 0, shown: 500, total: 500, line: 60 };
        assert_eq!((v.max(), v.thumb(400, 30), v.at(10, 400, 30), v.press(10, 400, 30)), (0, None, None, None));
        assert_eq!(v.step(3), 0);
    }
}
