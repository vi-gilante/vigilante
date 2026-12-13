//! A local test server link, opt-in and off by default: the connection plumbing only. What the two sides say to each other
//! once connected is the server's own design and is not here; the layer carries no game data.
//!
//! Server side (an instance started with `VIGILANTE_HEADLESS=1`): with `VIGILANTE_SERVER_PORT` set it listens on
//! `VIGILANTE_SERVER_IP` (default `127.0.0.1`) and `PORT`, for at most `VIGILANTE_SERVER_MAX_PLAYERS` players (default:
//! one player for every two cores the process may use, at least one). A client says `VGHELLO 1`; the server answers
//! `VGOK <slot> <max>` or `VGFULL`, then keeps the connection until the client closes it.
//!
//! Client side (a normal, rendering instance): with `VIGILANTE_REMOTE_SERVER=<ip>:<port>` (or `VIGILANTE_SERVER_IP` and
//! `VIGILANTE_SERVER_PORT`) a thread connects, retrying every second, and the overlay shows "Waiting to connect to server"
//! with moving dots at the top (as the pipelines' progress is shown) until the server has answered `VGOK`; it comes back
//! when the connection is lost, and says "Server is full" when it answers `VGFULL`. The title is not held.
//!
//! [`zones`] is the rule for merging players' zones: players closer than a distance share one zone (chained).

use std::io::{BufRead, BufReader, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// `ip:port` with an IP literal (IPv6 as `[::1]:7777`), the port 1 to 65535.
pub(crate) fn parse_endpoint(text: &str) -> Result<SocketAddr, String> {
    let addr: SocketAddr = text.trim().parse().map_err(|_| format!("{text:?} is not <ip>:<port> (an IP address, not a name)"))?;
    if addr.port() == 0 {
        return Err("the port must be 1 to 65535".into());
    }
    Ok(addr)
}

/// The address the server listens on: `None` when no port is set. The IP defaults to loopback.
pub(crate) fn listen_address(ip: Option<&str>, port: Option<&str>) -> Result<Option<SocketAddr>, String> {
    let Some(port) = port.map(str::trim).filter(|p| !p.is_empty()) else {
        return Ok(None);
    };
    let port: u16 = port.parse().ok().filter(|&p| p != 0).ok_or_else(|| format!("VIGILANTE_SERVER_PORT={port:?} is not 1 to 65535"))?;
    let ip = match ip.map(str::trim).filter(|i| !i.is_empty()) {
        None => IpAddr::V4(Ipv4Addr::LOCALHOST),
        Some(i) => i.parse().map_err(|_| format!("VIGILANTE_SERVER_IP={i:?} is not an IP address"))?,
    };
    Ok(Some(SocketAddr::new(ip, port)))
}

/// What a client connects to: `VIGILANTE_REMOTE_SERVER` first, else the server IP and port together.
pub(crate) fn client_target(remote: Option<&str>, ip: Option<&str>, port: Option<&str>) -> Result<Option<SocketAddr>, String> {
    if let Some(r) = remote.map(str::trim).filter(|r| !r.is_empty()) {
        return parse_endpoint(r).map(Some);
    }
    listen_address(ip, port)
}

/// The players a server takes: `VIGILANTE_SERVER_MAX_PLAYERS` if it is a number above 0, else one for every two cores
/// (at least one).
pub(crate) fn max_players(env: Option<&str>, cores: usize) -> usize {
    env.and_then(|v| v.trim().parse::<usize>().ok()).filter(|&n| n > 0).unwrap_or((cores / 2).max(1))
}

/// The dots of the waiting line: none, one, two, three, and round again, one step each half second.
pub(crate) fn dots(step: u64) -> &'static str {
    ["", ".", "..", "..."][(step % 4) as usize]
}

/// Players' zones: indices of the positions (x, y, z) grouped so that two players closer than `distance` are in one
/// group, also through a third (chained). Groups in order of their first member.
pub fn zones(positions: &[[f32; 3]], distance: f32) -> Vec<Vec<usize>> {
    let n = positions.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut i: usize) -> usize {
        while p[i] != i {
            p[i] = p[p[i]];
            i = p[i];
        }
        i
    }
    for i in 0..n {
        for j in i + 1..n {
            let d: f32 = (0..3).map(|k| (positions[i][k] - positions[j][k]).powi(2)).sum::<f32>();
            if d < distance * distance {
                let (a, b) = (find(&mut parent, i), find(&mut parent, j));
                if a != b {
                    parent[b.max(a)] = b.min(a);
                }
            }
        }
    }
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    for i in 0..n {
        let r = find(&mut parent, i);
        match roots.iter().position(|&x| x == r) {
            Some(g) => groups[g].push(i),
            None => {
                roots.push(r);
                groups.push(vec![i]);
            }
        }
    }
    groups
}

// ----- The slots -----

/// The server's players: a slot is taken from the lowest free one.
pub(crate) struct Slots {
    used: Vec<bool>,
}

impl Slots {
    pub(crate) fn new(max: usize) -> Slots {
        Slots { used: vec![false; max] }
    }
    pub(crate) fn take(&mut self) -> Option<usize> {
        let i = self.used.iter().position(|u| !u)?;
        self.used[i] = true;
        Some(i)
    }
    pub(crate) fn free(&mut self, slot: usize) {
        if let Some(u) = self.used.get_mut(slot) {
            *u = false;
        }
    }
    pub(crate) fn count(&self) -> usize {
        self.used.iter().filter(|&&u| u).count()
    }
}

/// What the server answers to a client's first line.
pub(crate) fn answer(line: &str, slots: &mut Slots, max: usize) -> (String, Option<usize>) {
    if line.trim() != "VGHELLO 1" {
        return ("VGBAD\n".into(), None);
    }
    match slots.take() {
        Some(slot) => (format!("VGOK {slot} {max}\n"), Some(slot)),
        None => ("VGFULL\n".into(), None),
    }
}

/// What a client makes of the server's answer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Ok { slot: usize, max: usize },
    Full,
    Bad,
}

pub(crate) fn parse_reply(line: &str) -> Reply {
    let mut it = line.split_whitespace();
    match (it.next(), it.next().and_then(|s| s.parse().ok()), it.next().and_then(|s| s.parse().ok())) {
        (Some("VGOK"), Some(slot), Some(max)) => Reply::Ok { slot, max },
        (Some("VGFULL"), None, None) => Reply::Full,
        _ => Reply::Bad,
    }
}

// ----- State shown in the log line -----

static PLAYERS: AtomicU32 = AtomicU32::new(0);
static MAX: AtomicU32 = AtomicU32::new(0);
static CONNECTED: AtomicBool = AtomicBool::new(false);

/// "players 2/4" for a server, `None` when this instance is no server.
pub fn players_text() -> Option<String> {
    let max = MAX.load(Ordering::Relaxed);
    (max > 0).then(|| format!("players {}/{max}", PLAYERS.load(Ordering::Relaxed)))
}

/// Whether the client is connected to its server.
pub fn connected() -> bool {
    CONNECTED.load(Ordering::Relaxed)
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

/// Starts what the environment asks for, once, at start: the listener in a headless instance with a port, the client
/// thread in an instance with a remote server. Nothing at all when neither is set.
pub fn start() {
    static ONCE: OnceLock<()> = OnceLock::new();
    if ONCE.set(()).is_err() {
        return;
    }
    if crate::headless::enabled() {
        match listen_address(var("VIGILANTE_SERVER_IP").as_deref(), var("VIGILANTE_SERVER_PORT").as_deref()) {
            Ok(Some(addr)) => {
                let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
                let max = max_players(var("VIGILANTE_SERVER_MAX_PLAYERS").as_deref(), cores);
                serve(addr, max);
            }
            Ok(None) => {}
            Err(why) => tracing::warn!("server: {why}; no listener"),
        }
    } else {
        match client_target(
            var("VIGILANTE_REMOTE_SERVER").as_deref(),
            var("VIGILANTE_SERVER_IP").as_deref(),
            var("VIGILANTE_SERVER_PORT").as_deref(),
        ) {
            Ok(Some(addr)) if var("VIGILANTE_REMOTE_SERVER").is_some() || var("VIGILANTE_SERVER_PORT").is_some() => connect(addr),
            Ok(_) => {}
            Err(why) => tracing::warn!("server: {why}; no connection made"),
        }
    }
}

fn serve(addr: SocketAddr, max: usize) {
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("server: cannot listen on {addr}: {e}");
            return;
        }
    };
    MAX.store(max as u32, Ordering::Relaxed);
    tracing::info!("server: listening on {addr}, at most {max} players (one for every two cores by default)");
    eprintln!("server: listening on {addr}, at most {max} players");
    static SLOTS: OnceLock<Mutex<Slots>> = OnceLock::new();
    let slots = SLOTS.get_or_init(|| Mutex::new(Slots::new(max)));
    let _ = std::thread::Builder::new().name("vg-server-accept".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let _ = std::thread::Builder::new().name("vg-server-peer".into()).spawn(move || peer(stream, slots, max));
        }
    });
}

fn peer(stream: TcpStream, slots: &'static Mutex<Slots>, max: usize) {
    let who = stream.peer_addr().map_or_else(|_| "?".into(), |a| a.to_string());
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let (reply, slot) = answer(&line, &mut slots.lock().unwrap_or_else(|e| e.into_inner()), max);
    let mut out = &stream;
    if out.write_all(reply.as_bytes()).is_err() {
        if let Some(s) = slot {
            slots.lock().unwrap_or_else(|e| e.into_inner()).free(s);
        }
        return;
    }
    let Some(slot) = slot else {
        tracing::info!("server: {who} refused ({})", reply.trim());
        return;
    };
    PLAYERS.store(slots.lock().unwrap_or_else(|e| e.into_inner()).count() as u32, Ordering::Relaxed);
    tracing::info!("server: {who} joined as player {slot}");
    // The game's own traffic is not here: the link is kept until the client closes it.
    let _ = stream.set_read_timeout(None);
    let mut sink = [0u8; 512];
    let mut r = &stream;
    while std::io::Read::read(&mut r, &mut sink).is_ok_and(|n| n > 0) {}
    let mut s = slots.lock().unwrap_or_else(|e| e.into_inner());
    s.free(slot);
    PLAYERS.store(s.count() as u32, Ordering::Relaxed);
    tracing::info!("server: player {slot} ({who}) left");
}

/// The line shown while there is no connection, with `step`'s dots; `full` says the server answered it has no room.
fn waiting_panel(step: u64, full: bool) -> crate::overlay::Panel {
    use crate::overlay::{Band, Panel, Row, Span, Tone};
    let title = vg_core::i18n::text(if full { "overlay.server_full" } else { "overlay.waiting_server" });
    let title_w = vg_core::i18n::display_width(&title) as u16;
    // Room for the three dots, so the panel does not change width as they move.
    let columns = title_w + 1 + 3 + 4;
    Panel {
        columns,
        rows: vec![Row {
            band: Band::Plain,
            spans: vec![
                Span { column: 0, text: title.into(), tone: Tone::Text },
                Span { column: title_w + 1, text: dots(step).into(), tone: Tone::Value },
            ],
        }],
    }
}

fn connect(addr: SocketAddr) {
    tracing::info!("server: this instance connects to {addr} (waiting line at the top until it has answered)");
    let _ = std::thread::Builder::new().name("vg-client-link".into()).spawn(move || {
        let mut step = 0u64;
        let mut full = false;
        loop {
            crate::overlay::show_at_top(waiting_panel(step, full));
            if let Ok(stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(500)) {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
                let mut out = &stream;
                let mut line = String::new();
                if out.write_all(b"VGHELLO 1\n").is_ok() && BufReader::new(&stream).read_line(&mut line).is_ok() {
                    match parse_reply(&line) {
                        Reply::Ok { slot, max } => {
                            full = false;
                            CONNECTED.store(true, Ordering::Relaxed);
                            crate::overlay::hide_top();
                            tracing::info!("server: connected to {addr} as player {slot} of {max}");
                            let _ = stream.set_read_timeout(None);
                            let mut sink = [0u8; 512];
                            let mut r = &stream;
                            while std::io::Read::read(&mut r, &mut sink).is_ok_and(|n| n > 0) {}
                            CONNECTED.store(false, Ordering::Relaxed);
                            tracing::warn!("server: the connection to {addr} was lost; waiting to connect again");
                        }
                        Reply::Full => {
                            if !full {
                                tracing::warn!("server: {addr} is full");
                            }
                            full = true;
                        }
                        Reply::Bad => tracing::warn!("server: {addr} answered something else than this layer's hello: {:?}", line.trim()),
                    }
                }
            }
            // About a second between tries, the dots stepping every half second.
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(500));
                step += 1;
                crate::overlay::show_at_top(waiting_panel(step, full));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints() {
        assert_eq!(parse_endpoint("127.0.0.1:7777").unwrap().port(), 7777);
        assert!(parse_endpoint("[::1]:80").is_ok());
        assert!(parse_endpoint("example.com:80").is_err());
        assert!(parse_endpoint("127.0.0.1").is_err());
        assert!(parse_endpoint("127.0.0.1:0").is_err());
    }

    #[test]
    fn listen_and_client_addresses() {
        assert_eq!(listen_address(None, None), Ok(None));
        assert_eq!(listen_address(Some("10.0.0.5"), Some("")), Ok(None));
        assert_eq!(listen_address(None, Some("7777")).unwrap().unwrap().to_string(), "127.0.0.1:7777");
        assert_eq!(listen_address(Some("0.0.0.0"), Some("7777")).unwrap().unwrap().to_string(), "0.0.0.0:7777");
        assert!(listen_address(None, Some("99999")).is_err());
        assert!(listen_address(Some("nope"), Some("1")).is_err());
        // The remote variable wins over the pair.
        assert_eq!(client_target(Some("10.0.0.9:5000"), Some("1.1.1.1"), Some("1")).unwrap().unwrap().to_string(), "10.0.0.9:5000");
        assert_eq!(client_target(None, Some("1.1.1.1"), Some("1")).unwrap().unwrap().to_string(), "1.1.1.1:1");
        assert_eq!(client_target(None, None, None), Ok(None));
        assert!(client_target(Some("bad"), None, None).is_err());
    }

    #[test]
    fn one_player_for_every_two_cores() {
        assert_eq!(max_players(None, 16), 8);
        assert_eq!(max_players(None, 3), 1);
        assert_eq!(max_players(None, 1), 1);
        assert_eq!(max_players(Some("5"), 16), 5);
        assert_eq!(max_players(Some("0"), 16), 8);
        assert_eq!(max_players(Some("many"), 16), 8);
    }

    #[test]
    fn the_dots_go_round() {
        let all: Vec<_> = (0..5).map(dots).collect();
        assert_eq!(all, ["", ".", "..", "...", ""]);
    }

    #[test]
    fn players_close_together_share_a_zone() {
        let p = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [500.0, 0.0, 0.0], [18.0, 0.0, 0.0]];
        // 0-1 are 10 apart, 1-3 are 8 apart: chained into one zone; 2 is alone.
        assert_eq!(zones(&p, 12.0), vec![vec![0, 1, 3], vec![2]]);
        assert_eq!(zones(&p, 5.0), vec![vec![0], vec![1], vec![2], vec![3]]);
        assert_eq!(zones(&[], 5.0), Vec::<Vec<usize>>::new());
    }

    #[test]
    fn slots_and_answers() {
        let mut s = Slots::new(2);
        assert_eq!(answer("VGHELLO 1\n", &mut s, 2), ("VGOK 0 2\n".to_string(), Some(0)));
        assert_eq!(answer("VGHELLO 1", &mut s, 2), ("VGOK 1 2\n".to_string(), Some(1)));
        assert_eq!(answer("VGHELLO 1", &mut s, 2), ("VGFULL\n".to_string(), None));
        assert_eq!(answer("GET /", &mut s, 2), ("VGBAD\n".to_string(), None));
        s.free(0);
        assert_eq!(s.count(), 1);
        assert_eq!(answer("VGHELLO 1", &mut s, 2).1, Some(0));
    }

    #[test]
    fn replies() {
        assert_eq!(parse_reply("VGOK 3 8\n"), Reply::Ok { slot: 3, max: 8 });
        assert_eq!(parse_reply("VGFULL\n"), Reply::Full);
        assert_eq!(parse_reply("hello"), Reply::Bad);
        assert_eq!(parse_reply(""), Reply::Bad);
    }

    /// A client and a server over a loopback socket: one in, a second refused as full, the slot freed when it leaves.
    #[test]
    fn a_client_joins_and_a_second_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        static SLOTS: OnceLock<Mutex<Slots>> = OnceLock::new();
        let slots = SLOTS.get_or_init(|| Mutex::new(Slots::new(1)));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || peer(stream, slots, 1));
            }
        });
        let hello = |addr| {
            let s = TcpStream::connect(addr).unwrap();
            (&s).write_all(b"VGHELLO 1\n").unwrap();
            let mut line = String::new();
            BufReader::new(&s).read_line(&mut line).unwrap();
            (s, parse_reply(&line))
        };
        let (first, r1) = hello(addr);
        assert_eq!(r1, Reply::Ok { slot: 0, max: 1 });
        let (_second, r2) = hello(addr);
        assert_eq!(r2, Reply::Full);
        drop(first);
        // The slot comes back once the server sees the close.
        for _ in 0..50 {
            if slots.lock().unwrap().count() == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(slots.lock().unwrap().count(), 0);
    }
}
