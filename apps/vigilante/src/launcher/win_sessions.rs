//! The SESSIONS page: the track record of every play session. Left a scrollable list (newest first:
//! date and time, duration, average fps, the profile); right, for the chosen one, the numbers, the
//! fps over time, the frame-time percentiles, the recap of the profile it used, and two buttons.
//!
//! The logs are read on a thread of their own (`sessions::scan`, which keeps `sessions\index.json`);
//! the page shows what has arrived and fills in. The arithmetic is in `sessions.rs`, the places of
//! the page are [`layout`], which is tested.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

use super::super::sessions::{self, Card, Session, Summary};
use super::*;

pub(super) const WM_SESSIONS: u32 = 0x8010;

enum Msg {
    One(Session),
    Done,
}

static INBOX: Mutex<Vec<Msg>> = Mutex::new(Vec::new());
static MAIN: AtomicIsize = AtomicIsize::new(0);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// The rows of the list: their height, and the list's place (window units).
const ROW: i32 = 64;
const LIST: (i32, i32, i32) = (28, 110, 440);
const PANEL_X: i32 = 488;

/// A rectangle in window units.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct U {
    pub(super) x: i32,
    pub(super) y: i32,
    pub(super) w: i32,
    pub(super) h: i32,
}

impl U {
    fn within(self, o: U) -> bool {
        self.x >= o.x && self.y >= o.y && self.x + self.w <= o.x + o.w && self.y + self.h <= o.y + o.h
    }
    fn meets(self, o: U) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
}

/// Where everything of the right-hand panel goes, from the panel's size: the graph takes what the
/// fixed parts leave.
pub(super) struct Lay {
    pub(super) list: U,
    pub(super) panel: U,
    pub(super) header: U,
    pub(super) stats: [U; 8],
    pub(super) graph: U,
    pub(super) bars: U,
    pub(super) cards: [U; 6],
    pub(super) buttons: [U; 2],
}

pub(super) fn layout() -> Lay {
    let (h_total, pad, gap) = (H - FOOT - 110 - 12, 18, 10);
    let panel = U { x: PANEL_X, y: LIST.1, w: W - 28 - PANEL_X, h: h_total };
    let list = U { x: LIST.0, y: LIST.1, w: LIST.2, h: h_total };
    let inner = panel.w - 2 * pad;
    let header = U { x: panel.x + pad, y: panel.y + 12, w: inner, h: 52 };
    let (sw, sh) = ((inner - 3 * gap) / 4, 58);
    let sy = header.y + header.h + 8;
    let stats = std::array::from_fn(|i| U { x: panel.x + pad + (i as i32 % 4) * (sw + gap), y: sy + (i as i32 / 4) * (sh + gap), w: sw, h: sh });
    let bw = (inner - gap) / 2;
    let buttons = [0, 1].map(|i| U { x: panel.x + pad + i * (bw + gap), y: panel.y + panel.h - pad - 40, w: bw.min(330), h: 40 });
    let (cw, ch) = ((inner - 2 * gap) / 3, 80);
    let cy = buttons[0].y - 12 - (2 * ch + gap);
    let cards = std::array::from_fn(|i| U { x: panel.x + pad + (i as i32 % 3) * (cw + gap), y: cy + (i as i32 / 3) * (ch + gap), w: cw, h: ch });
    let gy = sy + 2 * sh + gap + 14;
    let gh = (cy - 14 - gy).max(60);
    let graph_w = inner * 64 / 100;
    let graph = U { x: panel.x + pad, y: gy, w: graph_w, h: gh };
    let bars = U { x: graph.x + graph.w + 16, y: gy, w: inner - graph_w - 16, h: gh };
    Lay { list, panel, header, stats, graph, bars, cards, buttons }
}

/// Reads the logs on a thread of its own; what arrives is taken in by [`arrived`] on `WM_SESSIONS`.
pub(super) fn start_scan(hwnd: HWND, ui: &mut Ui) {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    MAIN.store(hwnd as isize, Ordering::SeqCst);
    ui.sess_fresh = true;
    ui.sess_loading = true;
    let (logs, dir) = (ui.paths.logs(), ui.paths.home.join("sessions"));
    std::thread::spawn(move || {
        sessions::scan(&logs, &dir, |s| post(Msg::One(s)));
        RUNNING.store(false, Ordering::SeqCst);
        post(Msg::Done);
    });
}

fn post(m: Msg) {
    INBOX.lock().unwrap_or_else(|e| e.into_inner()).push(m);
    // SAFETY: the window handle of this process; a failed post is harmless.
    unsafe { PostMessageW(MAIN.load(Ordering::SeqCst) as HWND, WM_SESSIONS, 0, 0) };
}

/// Takes in what the thread has read: the first of a new read replaces the list.
pub(super) fn arrived(ui: &mut Ui) {
    let got: Vec<Msg> = std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
    for m in got {
        match m {
            Msg::One(s) => {
                if std::mem::take(&mut ui.sess_fresh) {
                    ui.sess.clear();
                }
                ui.sess.push(s);
            }
            Msg::Done => {
                if std::mem::take(&mut ui.sess_fresh) {
                    ui.sess.clear();
                }
                ui.sess_loading = false;
            }
        }
    }
}

fn avg_text(s: &Summary) -> String {
    s.avg_fps.map_or_else(|| super::super::i18n::tr("no play").into_owned(), |v| format!("{v:.1} fps"))
}

fn ms(v: Option<f64>) -> String {
    v.map_or("-".to_owned(), |v| format!("{v:.1} ms"))
}

fn num(v: Option<f64>) -> String {
    v.map_or("-".to_owned(), |v| format!("{v:.1}"))
}

fn tr(s: &str) -> String {
    super::super::i18n::tr(s).into_owned()
}

/// The text of a card line: the English template, translated, with its pieces put back.
fn card_text(s: &str) -> String {
    super::super::i18n::tr(s).into_owned()
}

/// A stat box: small label over a bold value.
fn stat(g: &mut G, r: U, label: &str, value: &str) {
    let b = g.r(r.x, r.y, r.w, r.h);
    g.round(b, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(r.x + 14, r.y + 8, r.w - 28, 18), g.f.small, &tr(label).to_uppercase(), theme::ACCENT_FROM, 0);
    g.line(g.r(r.x + 14, r.y + 28, r.w - 28, 26), g.f.bold, value, theme::MARK, 0);
}

fn card(g: &mut G, r: U, c: &Card) {
    let b = g.r(r.x, r.y, r.w, r.h);
    g.round(b, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(r.x + 14, r.y + 8, r.w - 28, 18), g.f.small, &tr(c.label).to_uppercase(), theme::ACCENT_FROM, 0);
    g.line(g.r(r.x + 14, r.y + 28, r.w - 28, 26), g.f.bold, &card_text(&c.value), theme::MARK, DT_END_ELLIPSIS);
    g.line(g.r(r.x + 14, r.y + 54, r.w - 28, 20), g.f.small, &card_text(&c.sub), theme::DIM, DT_END_ELLIPSIS);
}

fn polyline(g: &G, pts: &[POINT], c: Rgb, width: i32) {
    if pts.len() < 2 {
        return;
    }
    // SAFETY: a pen made, selected and freed here; the points live through the call.
    unsafe {
        let pen = CreatePen(PS_SOLID, width.max(1), rgb(c));
        let old = SelectObject(g.dc, pen);
        Polyline(g.dc, pts.as_ptr(), pts.len() as i32);
        SelectObject(g.dc, old);
        DeleteObject(pen);
    }
}

/// A "nice" top of the fps axis for `max` (30, 60, 90, 120, 144, 180, 240 ...).
pub(super) fn axis_top(max: f32) -> f32 {
    for t in [30.0, 60.0, 90.0, 120.0, 144.0, 165.0, 180.0, 240.0, 360.0] {
        if max <= t {
            return t;
        }
    }
    (max / 100.0).ceil() * 100.0
}

/// The fps over the session: play drawn as a line in the theme's colours, menus and loading as a
/// band along the time axis, the minimum and maximum marked.
fn graph(g: &mut G, r: U, s: &Summary) {
    let b = g.r(r.x, r.y, r.w, r.h);
    g.round(b, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(r.x + 14, r.y + 6, r.w - 28, 18), g.f.small, &tr("FPS OVER TIME"), theme::ACCENT_FROM, 0);
    // The plot: room on the left for the axis words, below for the time words.
    let plot = RECT { left: g.s(r.x + 48), top: g.s(r.y + 30), right: g.s(r.x + r.w - 16), bottom: g.s(r.y + r.h - 26) };
    let (pw, ph) = ((plot.right - plot.left).max(1), (plot.bottom - plot.top).max(1));
    let span = s.series.last().map_or(0.0, |p| p.t).max(s.duration as f32).max(1.0);
    let top = axis_top(s.series.iter().filter(|p| p.play).map(|p| p.fps).fold(0.0, f32::max));
    let at = |t: f32, fps: f32| POINT { x: plot.left + (pw as f32 * (t / span)).round() as i32, y: plot.bottom - (ph as f32 * (fps.min(top) / top)).round() as i32 };
    // Grid and the fps words.
    for k in 0..=2 {
        let y = plot.bottom - ph * k / 2;
        g.fill(RECT { left: plot.left, right: plot.right, top: y, bottom: y + 1 }, theme::RULE);
        let word = format!("{:.0}", top * k as f32 / 2.0);
        g.line(RECT { left: g.s(r.x + 6), right: plot.left - g.s(6), top: y - g.s(9), bottom: y + g.s(9) }, g.f.small, &word, theme::DIM, DT_RIGHT);
    }
    // The time words: start, middle, end.
    for (k, align) in [(0, 0), (1, DT_CENTER), (2, DT_RIGHT)] {
        let x = plot.left + pw * k / 2;
        let w = g.s(110);
        let (left, right) = match align {
            0 => (x, x + w),
            DT_CENTER => (x - w / 2, x + w / 2),
            _ => (x - w, x),
        };
        g.line(RECT { left, right, top: plot.bottom + g.s(4), bottom: plot.bottom + g.s(22) }, g.f.small, &sessions::duration_text(f64::from(span) * f64::from(k) / 2.0), theme::DIM, align);
    }
    if s.series.is_empty() {
        g.line(RECT { left: plot.left, right: plot.right, top: plot.top, bottom: plot.bottom }, g.f.small, &tr("No frame lines in this log."), theme::DIM, DT_CENTER);
        return;
    }
    let clip = g.clip(RECT { left: plot.left, top: plot.top - g.s(2), right: plot.right + 1, bottom: plot.bottom + g.s(1) });
    // Menus and loading: a band along the axis, where the windows were not play.
    let mut before = 0.0f32;
    for p in &s.series {
        if !p.play {
            let (a, c) = (at(before, 0.0).x, at(p.t, 0.0).x);
            g.fill(RECT { left: a, right: c.max(a + 1), top: plot.bottom - g.s(5), bottom: plot.bottom }, theme::BORDER);
        }
        before = p.t;
    }
    // Play: runs of play windows as lines.
    let mut run: Vec<POINT> = Vec::new();
    let mut flush = |run: &mut Vec<POINT>, g: &G| {
        if run.len() == 1 {
            let p = run[0];
            run.push(POINT { x: p.x + 1, ..p });
        }
        polyline(g, run, theme::ACCENT_TO, g.s(2));
        run.clear();
    };
    for p in &s.series {
        if p.play {
            run.push(at(p.t, p.fps));
        } else {
            flush(&mut run, g);
        }
    }
    flush(&mut run, g);
    g.unclip(clip);
    // The minimum and the maximum, marked.
    let plays: Vec<&sessions::Point> = s.series.iter().filter(|p| p.play).collect();
    if let (Some(lo), Some(hi)) = (plays.iter().min_by(|a, b| a.fps.total_cmp(&b.fps)), plays.iter().max_by(|a, b| a.fps.total_cmp(&b.fps))) {
        for (p, c, word) in [(hi, theme::NOW, format!("max {:.1}", s.max_fps.unwrap_or(f64::from(hi.fps)))), (lo, theme::LATER, format!("min {:.1}", s.min_fps.unwrap_or(f64::from(lo.fps))))] {
            let pt = at(p.t, p.fps);
            let d = g.s(4);
            g.fill(RECT { left: pt.x - d, right: pt.x + d + 1, top: pt.y - d, bottom: pt.y + d + 1 }, c);
            // The word goes to the side with the room, above or below the point.
            let w = g.s(86);
            let left = if pt.x + w + d > plot.right { pt.x - w - d - g.s(2) } else { pt.x + d + g.s(4) };
            let up = pt.y - g.s(20) > plot.top;
            let (t0, t1) = if up { (pt.y - g.s(20), pt.y - g.s(2)) } else { (pt.y + g.s(4), pt.y + g.s(22)) };
            g.line(RECT { left, right: left + w, top: t0, bottom: t1 }, g.f.small, &word, c, if left < pt.x { DT_RIGHT } else { 0 });
        }
    }
}

/// The frame-time percentiles as bars, with the 60 and 30 fps lines.
fn bars(g: &mut G, r: U, s: &Summary) {
    let b = g.r(r.x, r.y, r.w, r.h);
    g.round(b, 10, Some(theme::TITLE_BAND), Some(theme::BORDER));
    g.line(g.r(r.x + 14, r.y + 6, r.w - 28, 18), g.f.small, &tr("FRAME TIME").to_uppercase(), theme::ACCENT_FROM, 0);
    let rows = [("Median", s.median_ms), ("95th percentile", s.p95_ms), ("99th percentile", s.p99_ms)];
    let top = rows.iter().filter_map(|x| x.1).fold(0.0f64, f64::max) * 1.15;
    if top <= 0.0 {
        g.line(g.r(r.x + 14, r.y + 40, r.w - 28, 20), g.f.small, &tr("No play in this session."), theme::DIM, DT_END_ELLIPSIS);
        return;
    }
    let (x0, x1) = (r.x + 14, r.x + r.w - 14);
    let area = g.r(x0, r.y + 30, x1 - x0, r.h - 36);
    let n = rows.len() as i32;
    let slot = ((area.bottom - area.top) / n).max(1);
    for (i, (label, v)) in rows.iter().enumerate() {
        let y = area.top + slot * i as i32;
        g.line(RECT { left: area.left, right: area.right, top: y, bottom: y + g.s(18) }, g.f.small, &tr(label), theme::TEXT, 0);
        g.line(RECT { left: area.left, right: area.right, top: y, bottom: y + g.s(18) }, g.f.small, &ms(*v), theme::MARK, DT_RIGHT);
        let track = RECT { left: area.left, right: area.right, top: y + g.s(22), bottom: y + g.s(34) };
        g.round(track, 5, Some(theme::BACKGROUND), None);
        if let Some(v) = v {
            let full = (track.right - track.left) as f64;
            let w = ((full * (v / top)).round() as i32).clamp(g.s(6), track.right - track.left);
            g.grad_round(RECT { right: track.left + w, ..track }, 5, theme::ACCENT_FROM, theme::ACCENT_TO);
        }
    }
    // 60 fps and 30 fps, where they fall.
    for (limit, word) in [(1000.0 / 60.0, "60 fps"), (1000.0 / 30.0, "30 fps")] {
        if limit <= top {
            let x = area.left + ((area.right - area.left) as f64 * (limit / top)).round() as i32;
            g.fill(RECT { left: x, right: x + 1, top: area.top + g.s(18), bottom: area.bottom - g.s(6) }, theme::DIM);
            g.line(RECT { left: x - g.s(40), right: x + g.s(40), top: area.bottom - g.s(6), bottom: area.bottom + g.s(10) }, g.f.small, word, theme::DIM, DT_CENTER);
        }
    }
}

pub(super) fn page_sessions(g: &mut G, ui: &mut Ui) {
    let lay = layout();
    g.line(g.r(28, 66, 400, 36), g.f.title, "Sessions", theme::ACCENT_FROM, 0);
    let sel = ui.sess_sel.as_ref().and_then(|n| ui.sess.iter().position(|s| &s.summary.name == n)).or(if ui.sess.is_empty() { None } else { Some(0) });
    // The list: rows as the other lists, the launcher's own scrollbar.
    let area = g.r(lay.list.x, lay.list.y, lay.list.w, lay.list.h);
    let bar_w = wscroll::WIDTH;
    let max = (ui.sess.len() as i32 * ROW - lay.list.h).max(0);
    ui.sess_scroll = ui.sess_scroll.clamp(0, max);
    let rgn = g.clip(area);
    for (i, s) in ui.sess.iter().enumerate() {
        let y = lay.list.y + i as i32 * ROW - ui.sess_scroll;
        if y + ROW < lay.list.y || y > lay.list.y + lay.list.h {
            continue;
        }
        let r = g.r(lay.list.x, y, lay.list.w - bar_w - 4, ROW - 6);
        let on = sel == Some(i);
        let a = Action::SessRow(i);
        g.item(r, 8, if on { theme::SELECTED_BAND } else { theme::TITLE_BAND }, if g.hovered(a) { theme::ACCENT_FROM } else { theme::BORDER });
        if on {
            g.stripe(r);
        }
        let sm = &s.summary;
        let date = if sm.start > 0 { format!("{} UTC", sessions::date_text(sm.start)) } else { sm.name.clone() };
        let dur = sessions::duration_text(sm.duration);
        let dur_w = g.width(g.f.small, &dur) + 12;
        let (l1, l2) = ((r.top + g.s(6), r.top + g.s(32)), (r.top + g.s(32), r.bottom - g.s(4)));
        g.line(RECT { left: r.left + g.s(18), right: r.right - g.s(14) - g.s(dur_w), top: l1.0, bottom: l1.1 }, g.f.bold, &date, theme::MARK, DT_END_ELLIPSIS);
        g.line(RECT { left: r.left + g.s(18), right: r.right - g.s(14), top: l1.0, bottom: l1.1 }, g.f.small, &dur, theme::DIM, DT_RIGHT | DT_END_ELLIPSIS);
        let avg = avg_text(sm);
        let avg_w = g.width(g.f.small, &avg) + 16;
        g.line(RECT { left: r.left + g.s(18), right: r.left + g.s(18 + avg_w), top: l2.0, bottom: l2.1 }, g.f.small, &avg, theme::VALUE, 0);
        let (name, c) = match &s.profile {
            Some(n) => (n.clone(), theme::TEXT),
            None => (tr("profile not recorded"), theme::DIM),
        };
        g.line(RECT { left: r.left + g.s(18 + avg_w), right: r.right - g.s(14), top: l2.0, bottom: l2.1 }, g.f.small, &name, c, DT_RIGHT | DT_END_ELLIPSIS);
        g.hit(RECT { top: r.top.max(area.top), bottom: r.bottom.min(area.bottom), ..r }, a);
    }
    g.unclip(rgn);
    if ui.sess.is_empty() {
        let (title, hint) = if ui.sess_loading { ("Reading the logs\u{2026}", "") } else { ("No sessions yet", "Every run of the game writes a log in the logs folder; the sessions you play appear here.") };
        g.line(g.r(lay.list.x + 20, lay.list.y + 16, lay.list.w - 40, 26), g.f.bold, title, theme::MARK, 0);
        g.text(g.r(lay.list.x + 20, lay.list.y + 48, lay.list.w - 40, 70), hint, g.f.small, theme::DIM, DT_WORDBREAK);
    }
    let view = View { first: ui.sess_scroll.into(), shown: lay.list.h.into(), total: (lay.list.h + max).into(), line: ROW.into() };
    wscroll::main_bar(g, ui, g.r(lay.list.x + lay.list.w - bar_w, lay.list.y, bar_w, lay.list.h), view);
    if ui.sess_loading && !ui.sess.is_empty() {
        g.line(g.r(PANEL_X, 66, 400, 36), g.f.small, "Reading the logs\u{2026}", theme::DIM, 0);
    }

    // The panel.
    let p = lay.panel;
    g.round(g.r(p.x, p.y, p.w, p.h), 10, Some(theme::BACKGROUND), Some(theme::BORDER));
    let Some(i) = sel else {
        g.line(g.r(p.x + 24, p.y + 24, p.w - 48, 28), g.f.bold, &tr("Choose a session on the left."), theme::DIM, 0);
        return;
    };
    // The record of the profile, read once for the chosen session.
    let name = ui.sess[i].summary.name.clone();
    if ui.sess_rec.as_ref().is_none_or(|r| r.0 != name) {
        let dir = ui.paths.home.join("sessions");
        ui.sess_rec = Some((name.clone(), sessions::recorded_profile(&dir, &name)));
    }
    let s = ui.sess[i].summary.clone();
    let profile = ui.sess_rec.as_ref().and_then(|r| r.1.clone());
    let h = lay.header;
    let date = if s.start > 0 { format!("{} UTC", sessions::date_text(s.start)) } else { s.name.clone() };
    g.line(g.r(h.x, h.y, h.w, 28), g.f.bold, &format!("{date}  \u{b7}  {}", sessions::duration_text(s.duration)), theme::MARK, DT_END_ELLIPSIS);
    let who = match &profile {
        Some(pr) => format!("{}  {}", tr("Profile"), pr.name),
        None => tr("profile not recorded"),
    };
    g.line(g.r(h.x, h.y + 28, h.w / 2, 22), g.f.small, &who, if profile.is_some() { theme::VALUE } else { theme::FIXED }, DT_END_ELLIPSIS);
    let hw = if s.adapter.is_empty() { String::new() } else { s.adapter.clone() };
    g.line(g.r(h.x + h.w / 2, h.y + 28, h.w / 2, 22), g.f.small, &hw, theme::DIM, DT_RIGHT | DT_END_ELLIPSIS);
    let stats = [
        ("Average fps", num(s.avg_fps)),
        ("Minimum fps", num(s.min_fps)),
        ("Maximum fps", num(s.max_fps)),
        ("Time in play", if s.play > 0.0 { sessions::duration_text(s.play) } else { "-".to_owned() }),
        ("Median frame time", ms(s.median_ms)),
        ("99th percentile", ms(s.p99_ms)),
        ("Worst frame", ms(s.worst_ms)),
        ("Median draws per frame", s.draws_median.map_or("-".to_owned(), |d| format!("{d:.0}"))),
    ];
    for (r, (label, value)) in lay.stats.iter().zip(stats.iter()) {
        stat(g, *r, label, value);
    }
    graph(g, lay.graph, &s);
    bars(g, lay.bars, &s);
    for (r, c) in lay.cards.iter().zip(sessions::recap(profile.as_ref(), &s).iter()) {
        card(g, *r, c);
    }
    let have_log = ui.paths.logs().join(&s.name).is_file();
    let b = lay.buttons;
    g.button(g.r(b[0].x, b[0].y, b[0].w, b[0].h), "Open this session's log", Action::SessOpenLog, false, have_log);
    g.button(g.r(b[1].x, b[1].y, b[1].w, b[1].h), "Copy the summary", Action::SessCopy, false, true);
}

/// The row pressed: that session is the one shown.
pub(super) fn choose(ui: &mut Ui, i: usize) {
    if let Some(s) = ui.sess.get(i) {
        ui.sess_sel = Some(s.summary.name.clone());
    }
}

/// The chosen session as the page shows it.
fn chosen(ui: &Ui) -> Option<(Summary, Option<String>)> {
    let i = ui.sess_sel.as_ref().and_then(|n| ui.sess.iter().position(|s| &s.summary.name == n)).or(if ui.sess.is_empty() { None } else { Some(0) })?;
    Some((ui.sess[i].summary.clone(), ui.sess[i].profile.clone()))
}

/// Opens the log of the chosen session in Notepad.
pub(super) fn open_log(ui: &Ui) {
    if let Some((s, _)) = chosen(ui) {
        let path = ui.paths.logs().join(&s.name);
        if path.is_file() {
            let _ = std::process::Command::new("notepad.exe").arg(path).spawn();
        }
    }
}

/// The summary of the chosen session, as text for the clipboard.
pub(super) fn summary_text(ui: &Ui) -> Option<String> {
    chosen(ui).map(|(s, p)| sessions::summary_text(&s, p.as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_places_of_the_panel_fit_and_do_not_meet() {
        let l = layout();
        let mut all: Vec<(&str, U)> = vec![("header", l.header), ("graph", l.graph), ("bars", l.bars)];
        for (i, r) in l.stats.iter().enumerate() {
            all.push((["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7"][i], *r));
        }
        for (i, r) in l.cards.iter().enumerate() {
            all.push((["c0", "c1", "c2", "c3", "c4", "c5"][i], *r));
        }
        all.push(("b0", l.buttons[0]));
        all.push(("b1", l.buttons[1]));
        for (n, r) in &all {
            assert!(r.within(l.panel), "{n} {r:?} leaves the panel {:?}", l.panel);
        }
        for (i, (a, ra)) in all.iter().enumerate() {
            for (b, rb) in &all[i + 1..] {
                assert!(!ra.meets(*rb), "{a} {ra:?} meets {b} {rb:?}");
            }
        }
        assert!(l.graph.h >= 150, "the graph is {} tall", l.graph.h);
        assert!(!l.list.meets(l.panel) && l.list.y == l.panel.y);
        // The panel reaches the right and bottom margins the other pages keep.
        assert_eq!(l.panel.x + l.panel.w, W - 28);
        assert_eq!(l.panel.y + l.panel.h, H - FOOT - 12);
    }

    #[test]
    fn the_fps_axis_tops_are_round() {
        assert_eq!(axis_top(0.0), 30.0);
        assert_eq!(axis_top(31.0), 60.0);
        assert_eq!(axis_top(100.0), 120.0);
        assert_eq!(axis_top(500.0), 500.0);
    }
}
