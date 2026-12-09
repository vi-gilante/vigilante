//! Kerosene's menu and notices as one panel of the program's overlay, top right, drawn as the
//! performance panel is. The menu arrives as rows (`vendor/kerosene/src/ui.cpp`, `drawMenu`);
//! the panel is published only when it changes.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use larp_gpu::overlay::{Band, Panel, Row, Span, Tone};

/// The panel's width in characters.
const COLUMNS: usize = 46;
/// Lines of a description at most, notices shown at most, and how long one stays.
const DESCRIPTION_LINES: usize = 4;
const NOTICES: usize = 4;
const NOTICE_LASTS: Duration = Duration::from_secs(5);

struct State {
    building: Vec<Row>,
    menu: Option<Vec<Row>>,
    notices: Vec<(Instant, String)>,
    shown: Option<Panel>,
}

static STATE: Mutex<State> = Mutex::new(State { building: Vec::new(), menu: None, notices: Vec::new(), shown: None });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn span(column: usize, text: String, tone: Tone) -> Span {
    Span { column: column as u16, text, tone }
}

/// `text` cut to `width` characters.
fn cut(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_owned();
    }
    let mut cut: String = text.chars().take(width.saturating_sub(2)).collect();
    cut.push_str("..");
    cut
}

/// `text` in lines of at most the panel's width, `most` of them at most.
fn wrap(text: &str, most: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = cut(word, COLUMNS);
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > COLUMNS {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(&word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    if lines.len() > most {
        lines.truncate(most);
        if let Some(last) = lines.last_mut() {
            *last = cut(&format!("{last}  ..."), COLUMNS);
        }
    }
    lines
}

/// The rows of one row of the menu. `kind`: 0 title, 1 plain, 2 selected, 3 rule, 4 a
/// description to wrap. `tone` is the right-hand text's: 0 a value, 1 on, 2 dim, 3 amber, 4 red.
fn rows(kind: i32, left: &str, right: &str, tone: i32) -> Vec<Row> {
    let band = match kind {
        0 => Band::Title,
        2 => Band::Selected,
        3 => return vec![Row { band: Band::Rule, spans: Vec::new() }],
        4 => {
            return wrap(left, DESCRIPTION_LINES)
                .into_iter()
                .map(|l| Row { band: Band::Plain, spans: vec![span(0, l, Tone::Dim)] })
                .collect();
        }
        _ => Band::Plain,
    };
    let right_tone = match tone {
        1 => Tone::Now,
        2 => Tone::Dim,
        3 => Tone::Fixed,
        4 => Tone::Later,
        _ => Tone::Value,
    };
    // The value takes what it needs, up to half; the label what is left.
    let right = cut(right, COLUMNS / 2);
    let taken = if right.is_empty() { 0 } else { right.chars().count() + 1 };
    let left_tone = match kind {
        0 | 2 => Tone::Heading,
        _ if tone == 3 && right.is_empty() => Tone::Fixed,
        _ => Tone::Text,
    };
    let mut spans = vec![span(0, cut(left, COLUMNS - taken), left_tone)];
    if !right.is_empty() {
        spans.push(span(COLUMNS - right.chars().count(), right, right_tone));
    }
    vec![Row { band, spans }]
}

/// A new picture of the menu starts.
pub fn begin() {
    state().building.clear();
}

/// The next row of it.
pub fn row(kind: i32, left: &str, right: &str, tone: i32) {
    let more = rows(kind, left, right, tone);
    state().building.extend(more);
}

/// The picture is whole.
pub fn end() {
    let mut s = state();
    let built = std::mem::take(&mut s.building);
    s.menu = Some(built);
}

/// The menu is closed.
pub fn hide() {
    state().menu = None;
}

/// A message for a few seconds.
pub fn notice(text: String) {
    let mut s = state();
    s.notices.push((Instant::now(), text));
    let over = s.notices.len().saturating_sub(NOTICES);
    s.notices.drain(..over);
}

/// The panel as things stand at `now`: the menu, then the notices. None with neither.
fn compose(menu: Option<&[Row]>, notices: &[(Instant, String)], now: Instant) -> Option<Panel> {
    let mut out: Vec<Row> = menu.map(<[Row]>::to_vec).unwrap_or_default();
    let live: Vec<&String> =
        notices.iter().filter(|(at, _)| now.duration_since(*at) < NOTICE_LASTS).map(|(_, t)| t).collect();
    if !live.is_empty() {
        if !out.is_empty() {
            out.push(Row { band: Band::Rule, spans: Vec::new() });
        }
        for text in live {
            out.extend(wrap(text, 3).into_iter().map(|l| Row { band: Band::Plain, spans: vec![span(0, l, Tone::Value)] }));
        }
    }
    (!out.is_empty()).then(|| Panel { columns: COLUMNS as u16, rows: out })
}

/// Shows what stands now, if it changed. Once each tick.
pub fn publish() {
    let mut s = state();
    let now = Instant::now();
    s.notices.retain(|(at, _)| now.duration_since(*at) < NOTICE_LASTS);
    let panel = compose(s.menu.as_deref(), &s.notices, now);
    if panel == s.shown {
        return;
    }
    match &panel {
        Some(p) => larp_gpu::overlay::show_side(p.clone()),
        None => larp_gpu::overlay::hide_side(),
    }
    s.shown = panel;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_its_value_at_the_right_edge_and_cuts_a_long_label() {
        let r = &rows(2, &"x".repeat(80), "ON", 1)[0];
        assert_eq!(r.band, Band::Selected);
        assert_eq!(r.spans[1].column as usize + 2, COLUMNS);
        assert_eq!(r.spans[1].tone, Tone::Now);
        assert!(r.spans[0].text.chars().count() < r.spans[1].column as usize);
    }

    #[test]
    fn a_long_description_wraps_and_is_bounded() {
        let lines = rows(4, &"word ".repeat(200), "", 2);
        assert_eq!(lines.len(), DESCRIPTION_LINES);
        assert!(lines.iter().all(|l| l.spans[0].text.chars().count() <= COLUMNS));
    }

    #[test]
    fn notices_follow_the_menu_and_lapse() {
        let at = Instant::now();
        let notices = vec![(at, "Spawned".to_owned())];
        assert!(compose(None, &[], at).is_none());
        let menu = rows(0, "KEROSENE", "1/3", 2);
        assert_eq!(compose(Some(&menu), &notices, at).unwrap().rows.len(), 3);
        assert!(compose(None, &notices, at + NOTICE_LASTS).is_none());
    }
}
