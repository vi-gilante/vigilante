//! The net graph: the link's ping (round trip), how much it varies (rttd, the smoothed deviation, as TCP keeps it),
//! lost answers, the bytes each way, the crowd figures a second and each player's ping, in the top right corner
//! ([`vg_gpu::overlay::show_side`]) in the look of the performance panel. F2 goes round: off, ping, the graph with the
//! basic figures, everything with the players, off again. Off at the start (`VIGILANTE_NETGRAPH=1..3` starts it at a
//! level). F2 is the VIgilante label's key outside Server/Online and stays so there.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use vg_gpu::overlay::{Band, Panel, Row, Span, Tone};

const COLUMNS: u16 = 30;
/// Round trips kept for the graph: a bar each, the newest at the right.
const GRAPH: usize = COLUMNS as usize * 4;
/// Answers kept for the loss figure.
const LOSS_WINDOW: usize = 100;

/// 0 off, 1 the ping, 2 and the graph and basic figures, 3 and the players.
static LEVEL: AtomicU32 = AtomicU32::new(0);
static BYTES_IN: AtomicU64 = AtomicU64::new(0);
static BYTES_OUT: AtomicU64 = AtomicU64::new(0);
static ENTRIES: AtomicU64 = AtomicU64::new(0);
static SELF_ID: AtomicU32 = AtomicU32::new(u32::MAX);

#[derive(Default)]
struct Link {
    connected: bool,
    /// Round trips in ms, oldest first; NaN is an answer that did not come.
    samples: VecDeque<f32>,
    srtt: f32,
    rttd: f32,
    last: f32,
    /// true for an answered ping, over the last [`LOSS_WINDOW`].
    answered: VecDeque<bool>,
}

static LINK: Mutex<Link> = Mutex::new(Link { connected: false, samples: VecDeque::new(), srtt: 0.0, rttd: 0.0, last: 0.0, answered: VecDeque::new() });
static PEERS: Mutex<Vec<(u32, String, u32)>> = Mutex::new(Vec::new());

fn link() -> std::sync::MutexGuard<'static, Link> {
    LINK.lock().unwrap_or_else(|e| e.into_inner())
}

/// A ping was answered after `ms`.
pub(crate) fn pong(ms: f32) {
    let mut l = link();
    if l.samples.len() >= GRAPH {
        l.samples.pop_front();
    }
    l.samples.push_back(ms);
    if l.srtt == 0.0 {
        l.srtt = ms;
        l.rttd = ms / 2.0;
    } else {
        // As TCP keeps them: the deviation first, from the smoothed round trip before this one.
        l.rttd = 0.75 * l.rttd + 0.25 * (l.srtt - ms).abs();
        l.srtt = 0.875 * l.srtt + 0.125 * ms;
    }
    l.last = ms;
    if l.answered.len() >= LOSS_WINDOW {
        l.answered.pop_front();
    }
    l.answered.push_back(true);
}

/// A ping got no answer in time.
pub(crate) fn ping_lost() {
    let mut l = link();
    if l.samples.len() >= GRAPH {
        l.samples.pop_front();
    }
    l.samples.push_back(f32::NAN);
    if l.answered.len() >= LOSS_WINDOW {
        l.answered.pop_front();
    }
    l.answered.push_back(false);
}

/// The last round trip in ms, for the server's list of the players' pings.
pub(crate) fn last_rtt() -> u32 {
    link().last.round().clamp(0.0, 9999.0) as u32
}

pub(crate) fn connected(on: bool) {
    let mut l = link();
    l.connected = on;
    if !on {
        l.samples.clear();
        l.answered.clear();
        l.srtt = 0.0;
        l.rttd = 0.0;
        l.last = 0.0;
        SELF_ID.store(u32::MAX, Ordering::Relaxed);
        PEERS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

pub(crate) fn set_self(id: u32) {
    SELF_ID.store(id, Ordering::Relaxed);
}

pub(crate) fn set_peers(list: Vec<(u32, String, u32)>) {
    *PEERS.lock().unwrap_or_else(|e| e.into_inner()) = list;
}

pub(crate) fn bytes_in(n: usize) {
    BYTES_IN.fetch_add(n as u64, Ordering::Relaxed);
}

pub(crate) fn bytes_out(n: usize) {
    BYTES_OUT.fetch_add(n as u64, Ordering::Relaxed);
}

pub(crate) fn entry() {
    ENTRIES.fetch_add(1, Ordering::Relaxed);
}

/// F2: off, 1, 2, 3, off.
pub fn cycle() {
    let next = match LEVEL.load(Ordering::Relaxed) {
        0 => 1,
        1 => 2,
        2 => 3,
        _ => 0,
    };
    LEVEL.store(next, Ordering::Relaxed);
}

/// Takes F2 for the net graph and starts its panel. `client`: this instance has a ping of its own to show.
pub(crate) fn start(client: bool) {
    if let Some(l) = std::env::var("VIGILANTE_NETGRAPH").ok().and_then(|v| v.trim().parse::<u32>().ok()) {
        LEVEL.store(l.min(3), Ordering::Relaxed);
    }
    vg_gpu::overlay::set_net_key(cycle);
    let _ = std::thread::Builder::new().name("vg-online-netgraph".into()).spawn(move || {
        let mut shown = false;
        let mut at = Instant::now();
        let (mut last_in, mut last_out, mut last_ent) = (0u64, 0u64, 0u64);
        loop {
            std::thread::sleep(Duration::from_millis(250));
            let level = LEVEL.load(Ordering::Relaxed);
            if level == 0 {
                if shown {
                    vg_gpu::overlay::hide_side();
                    shown = false;
                }
                continue;
            }
            let secs = at.elapsed().as_secs_f32().max(0.05);
            at = Instant::now();
            let (i, o, e) = (BYTES_IN.load(Ordering::Relaxed), BYTES_OUT.load(Ordering::Relaxed), ENTRIES.load(Ordering::Relaxed));
            // Smoothed over a few looks, so that the figures can be read.
            let rate = |now: u64, then: &mut u64| {
                let r = now.saturating_sub(*then) as f32 / secs;
                *then = now;
                r
            };
            let rates = Rates { down: rate(i, &mut last_in), up: rate(o, &mut last_out), entries: rate(e, &mut last_ent) };
            vg_gpu::overlay::show_side(build(level, client, &rates));
            shown = true;
        }
    });
}

struct Rates {
    down: f32,
    up: f32,
    entries: f32,
}

fn span(column: u16, text: impl Into<String>, tone: Tone) -> Span {
    Span { column, text: text.into(), tone }
}

fn right(text: impl Into<String>, tone: Tone) -> Span {
    let text = text.into();
    span(COLUMNS.saturating_sub(vg_core::i18n::display_width(&text) as u16), text, tone)
}

fn line(label: &str, value: impl Into<String>, tone: Tone) -> Row {
    Row { band: Band::Plain, spans: vec![span(0, label, Tone::Dim), right(value, tone)] }
}

fn ping_tone(ms: f32) -> Tone {
    if ms <= 60.0 {
        Tone::Value
    } else if ms <= 120.0 {
        Tone::Rgb([236, 206, 76])
    } else {
        Tone::Fixed
    }
}

fn rate(bytes: f32) -> String {
    if bytes >= 1024.0 * 1024.0 { format!("{:.1} MB/s", bytes / 1048576.0) } else { format!("{:.1} kB/s", bytes / 1024.0) }
}

fn build(level: u32, client: bool, rates: &Rates) -> Panel {
    let l = link();
    let mut rows = Vec::new();
    if client {
        if l.connected && l.srtt > 0.0 {
            let big = format!("{:.0}", l.srtt);
            let after = (big.chars().count() * 2 + 1) as u16;
            rows.push(Row {
                band: Band::Head,
                spans: vec![span(0, big, Tone::Heading), span(after, "ms ping", Tone::Dim), right(format!("rttd {:.1}", l.rttd), ping_tone(l.srtt))],
            });
        } else {
            let text = if l.connected { "measuring" } else { "no server" };
            rows.push(Row { band: Band::Head, spans: vec![span(0, "-", Tone::Dim), span(3, text, Tone::Dim)] });
        }
    } else {
        let n = PEERS.lock().unwrap_or_else(|e| e.into_inner()).len();
        rows.push(Row { band: Band::Head, spans: vec![span(0, n.to_string(), Tone::Heading), span((n.to_string().len() * 2 + 1) as u16, "players", Tone::Dim)] });
    }
    if level >= 2 && client {
        let top = l.samples.iter().copied().filter(|v| v.is_finite()).fold(100.0f32, f32::max);
        let bars = l.samples.iter().map(|&ms| if ms.is_finite() { (((ms / top) * 255.0).clamp(2.0, 255.0) as u8, ping_tone(ms)) } else { (255, Tone::Fixed) }).collect();
        rows.push(Row { band: Band::Bars(bars), spans: Vec::new() });
        let loss = if l.answered.is_empty() { 0.0 } else { 100.0 * l.answered.iter().filter(|a| !**a).count() as f32 / l.answered.len() as f32 };
        rows.push(line("rtt / rttd", format!("{:.0} / {:.1} ms", l.last, l.rttd), Tone::Value));
        rows.push(line("loss", format!("{loss:.0}%"), if loss > 0.5 { Tone::Fixed } else { Tone::Value }));
        rows.push(line("down / up", format!("{} / {}", rate(rates.down), rate(rates.up)), Tone::Value));
        rows.push(line("crowd", format!("{:.0} /s", rates.entries), Tone::Value));
    }
    if level >= 3 || !client {
        let me = SELF_ID.load(Ordering::Relaxed);
        for (id, name, ms) in PEERS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let label = if *id == me { format!("{name} #{id} (you)") } else { format!("{name} #{id}") };
            rows.push(line(&label, format!("{ms} ms"), ping_tone(*ms as f32)));
        }
    }
    Panel { columns: COLUMNS, rows }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The figures are the process's: one test at a time.
    static ONE: Mutex<()> = Mutex::new(());

    #[test]
    fn the_deviation_follows_a_steady_link_down_and_a_jumpy_one_up() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        connected(false);
        for _ in 0..40 {
            pong(30.0);
        }
        let steady = link().rttd;
        for i in 0..40 {
            pong(if i % 2 == 0 { 20.0 } else { 90.0 });
        }
        let jumpy = link().rttd;
        assert!(steady < 1.0, "{steady}");
        assert!(jumpy > 10.0, "{jumpy}");
        assert_eq!(link().samples.len(), 80);
        connected(false);
    }

    #[test]
    fn a_lost_answer_counts_in_the_loss_and_is_a_bar() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        connected(false);
        pong(20.0);
        ping_lost();
        let l = link();
        assert_eq!(l.answered.iter().filter(|a| !**a).count(), 1);
        assert!(l.samples.back().is_some_and(|s| s.is_nan()));
    }

    #[test]
    fn the_levels_go_round_with_an_off_state() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        LEVEL.store(0, Ordering::Relaxed);
        let seen: Vec<u32> = (0..4).map(|_| {
            cycle();
            LEVEL.load(Ordering::Relaxed)
        }).collect();
        assert_eq!(seen, [1, 2, 3, 0]);
    }

    #[test]
    fn the_panel_for_each_level_has_its_rows() {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        connected(false);
        connected(true);
        pong(40.0);
        set_peers(vec![(0, "ann".into(), 40), (1, "bob".into(), 55)]);
        set_self(0);
        let r = Rates { down: 2048.0, up: 512.0, entries: 30.0 };
        let rows = |level, client| build(level, client, &r).rows.len();
        assert_eq!(rows(1, true), 1);
        assert_eq!(rows(2, true), 6);
        assert_eq!(rows(3, true), 8);
        assert_eq!(rows(1, false), 3);
        connected(false);
    }
}
