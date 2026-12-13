//! The server side: who is connected, where, in which zone, and the console that changes the
//! world for all of them. The game instance this runs in is the zone's observer: its own player
//! (hidden) is put where the zone is, so the game's crowd and traffic run around the players.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::commands::{self, Command, Target};
use crate::proto::{ToClient, ToServer};
use crate::zones::Zones;

/// What the server tells its own game: the stand-in, the puppets, the clock.
pub type GameSink = Box<dyn Fn(String) + Send + Sync>;

struct Client {
    id: u32,
    name: String,
    pos: Option<[f32; 4]>,
    /// What the game side said about the player (model, flags, ...), passed on as it came.
    state: String,
    tx: Sender<String>,
    /// The last round trip the client measured, in ms.
    rtt: u32,
    /// The other players this one has been told about.
    seen: HashSet<u32>,
    zone: Option<u32>,
}

#[derive(Default)]
struct World {
    time: Option<(u8, u8)>,
    weather: Option<String>,
    /// The weather the server's own game is moving to (its hash), and its clock (h, m, s): what the clients follow.
    wth: Option<u32>,
    clock: Option<(u32, u32, u32)>,
    clock_sent: Option<std::time::Instant>,
}

struct State {
    max: usize,
    clients: Vec<Client>,
    zones: Zones,
    world: World,
    /// The players that have a puppet in the server's game.
    puppets: HashSet<u32>,
    last_zones: String,
    /// Friendly fire: whether a player's shots hurt the other players.
    pvp: bool,
    /// Whether the server's game supplies the crowd and traffic.
    crowd: bool,
    /// The players of the zone the server's stand-in is in: the ones its crowd is sent to.
    stand_zone: Vec<u32>,
    /// Ticks so far: the players' pings go round every tenth.
    ticks: u32,
}

pub struct Server {
    state: Mutex<State>,
    game: GameSink,
    /// What stopping the server does (the process exits); nothing in the tests.
    stop: Box<dyn Fn() + Send + Sync>,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    Full,
}

fn lock(m: &Mutex<State>) -> std::sync::MutexGuard<'_, State> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Server {
    pub fn new(max: usize, game: GameSink) -> Server {
        Server {
            state: Mutex::new(State {
                max,
                clients: Vec::new(),
                zones: Zones::default(),
                world: World::default(),
                puppets: HashSet::new(),
                last_zones: String::new(),
                pvp: false,
                crowd: true,
                stand_zone: Vec::new(),
                ticks: 0,
            }),
            game,
            stop: Box::new(|| {}),
        }
    }

    /// What `/stop` does once the players are told.
    pub fn with_stop(mut self, stop: Box<dyn Fn() + Send + Sync>) -> Server {
        self.stop = stop;
        self
    }

    /// A player joins: the lowest free id, the welcome and the world as it stands.
    pub fn join(&self, name: &str, tx: Sender<String>) -> Result<u32, Refused> {
        let mut s = lock(&self.state);
        let id = (0..s.max as u32).find(|i| s.clients.iter().all(|c| c.id != *i)).ok_or(Refused::Full)?;
        let _ = tx.send(ToClient::Welcome { id, max: s.max as u32 }.line());
        if let Some((h, m)) = s.world.time {
            let _ = tx.send(ToClient::Game(format!("TIME {h} {m}")).line());
        }
        if let Some(w) = &s.world.weather {
            let _ = tx.send(ToClient::Game(format!("WEATHER {w}")).line());
        }
        if let Some(h) = s.world.wth {
            let _ = tx.send(ToClient::Game(format!("WEATHERH {h:x}")).line());
        }
        if let Some((h, m, sec)) = s.world.clock {
            let _ = tx.send(ToClient::Game(format!("CLOCK {h} {m} {sec}")).line());
        }
        if s.pvp {
            let _ = tx.send(ToClient::Game("PVP 1".into()).line());
        }
        if !s.crowd {
            let _ = tx.send(ToClient::Game("CROWD 0".into()).line());
        }
        s.clients.push(Client { id, name: name.to_owned(), pos: None, state: String::new(), tx, rtt: 0, seen: HashSet::new(), zone: None });
        s.clients.sort_by_key(|c| c.id);
        tracing::info!("online: player {id} ({name}) joined, {} of {}", s.clients.len(), s.max);
        Ok(id)
    }

    pub fn leave(&self, id: u32) {
        let mut s = lock(&self.state);
        let Some(at) = s.clients.iter().position(|c| c.id == id) else { return };
        let gone = s.clients.remove(at);
        for c in &mut s.clients {
            if c.seen.remove(&id) {
                let _ = c.tx.send(ToClient::Gone(id).line());
            }
        }
        if s.puppets.remove(&id) {
            (self.game)(format!("DROP {id}"));
        }
        tracing::info!("online: player {id} ({}) left, {} of {}", gone.name, s.clients.len(), s.max);
    }

    pub fn position(&self, id: u32, pos: [f32; 4]) {
        self.state(id, pos, String::new());
    }

    /// A player's place and what its game says it is doing.
    pub fn state(&self, id: u32, pos: [f32; 4], state: String) {
        if let Some(c) = lock(&self.state).clients.iter_mut().find(|c| c.id == id) {
            c.pos = Some(pos);
            c.state = state;
        }
    }

    /// A client's ping: answered at once, and its round trip kept for the list the players get.
    pub fn ping(&self, id: u32, seq: u32, rtt: u32) {
        if let Some(c) = lock(&self.state).clients.iter_mut().find(|c| c.id == id) {
            c.rtt = rtt;
            let _ = c.tx.send(ToClient::Pong(seq).line());
        }
    }

    /// A player hit another player. It counts when friendly fire is on and both are in one zone; the victim's
    /// own game then takes the damage (a player is its own authority over its health).
    pub fn hit(&self, from: u32, victim: u32, amount: i32) {
        let s = lock(&self.state);
        if !s.pvp || from == victim || !(1..=2000).contains(&amount) {
            return;
        }
        let zone_of = |id: u32| s.clients.iter().find(|c| c.id == id).and_then(|c| c.zone);
        if zone_of(from).is_none() || zone_of(from) != zone_of(victim) {
            return;
        }
        if let Some(v) = s.clients.iter().find(|c| c.id == victim) {
            let _ = v.tx.send(ToClient::Game(format!("HURT {from} {amount}")).line());
        }
    }

    /// A player hit a figure of the crowd: the server's game, which owns it, takes the damage.
    pub fn hit_crowd(&self, id: u32, amount: i32) {
        if (1..=2000).contains(&amount) {
            (self.game)(format!("HITENT {id} {amount}"));
        }
    }

    /// A line the server's own game gave: its crowd, sent to the players of the zone it watches.
    pub fn game_line(&self, line: &str) {
        // The server's game is the world's clock and weather: what it reports, the clients follow.
        if let Some(rest) = line.strip_prefix("WTH ") {
            if let Ok(h) = u32::from_str_radix(rest.trim(), 16) {
                let mut s = lock(&self.state);
                if s.world.wth != Some(h) {
                    s.world.wth = Some(h);
                    tracing::info!("online: the server's weather is now {h:08x}");
                    Self::broadcast(&s, &ToClient::Game(format!("WEATHERH {h:x}")));
                }
            }
            return;
        }
        if let Some(rest) = line.strip_prefix("CLK ") {
            let v: Vec<u32> = rest.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            if let [h, m, sec] = v[..] {
                if h < 24 && m < 60 && sec < 60 {
                    let mut s = lock(&self.state);
                    s.world.clock = Some((h, m, sec));
                    // Once a second: a clock that is a second old is a few game seconds off, which the clients' slack allows.
                    if s.world.clock_sent.is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1)) {
                        s.world.clock_sent = Some(std::time::Instant::now());
                        Self::broadcast(&s, &ToClient::Game(format!("CLOCK {h} {m} {sec}")));
                    }
                }
            }
            return;
        }
        if !line.starts_with("ENT ") {
            return;
        }
        let s = lock(&self.state);
        let msg = ToClient::Game(line.to_owned()).line();
        for c in s.clients.iter().filter(|c| s.stand_zone.contains(&c.id)) {
            let _ = c.tx.send(msg.clone());
        }
    }

    /// One step: the zones, who sees whom, and the server's game (stand-in and puppets).
    pub fn tick(&self) {
        let mut s = lock(&self.state);
        let players: Vec<(u32, [f32; 3])> = s.clients.iter().filter_map(|c| c.pos.map(|p| (c.id, [p[0], p[1], p[2]]))).collect();
        let zones = s.zones.update(&players);
        let summary = zones.iter().map(|z| format!("{}:{:?}", z.id, z.members)).collect::<Vec<_>>().join(" ");
        if summary != s.last_zones {
            tracing::info!("online: zones now: {}", if summary.is_empty() { "none" } else { &summary });
            s.last_zones = summary;
        }
        for c in &mut s.clients {
            c.zone = zones.iter().find(|z| z.members.contains(&c.id)).map(|z| z.id);
        }
        // Each player is told about the others of its zone, and when one leaves its view.
        let places: Vec<(u32, Option<u32>, Option<[f32; 4]>, String)> = s.clients.iter().map(|c| (c.id, c.zone, c.pos, c.state.clone())).collect();
        for c in &mut s.clients {
            let mut visible = HashSet::new();
            for (id, zone, pos, state) in &places {
                if *id != c.id && c.zone.is_some() && *zone == c.zone {
                    if let Some(p) = pos {
                        visible.insert(*id);
                        let _ = c.tx.send(ToClient::Peer { id: *id, x: p[0], y: p[1], z: p[2], h: p[3], state: state.clone() }.line());
                    }
                }
            }
            for gone in c.seen.difference(&visible).copied().collect::<Vec<_>>() {
                let _ = c.tx.send(ToClient::Gone(gone).line());
            }
            c.seen = visible;
        }
        // The server's own game: the stand-in in the biggest zone, a puppet for each of its players.
        let mut now = HashSet::new();
        s.stand_zone = zones.first().map(|z| z.members.clone()).unwrap_or_default();
        if let Some(z) = zones.first() {
            (self.game)(format!("STANDIN {} {} {} 0", z.anchor[0], z.anchor[1], z.anchor[2]));
            for id in &z.members {
                if let Some((p, st)) = s.clients.iter().find(|c| c.id == *id).and_then(|c| c.pos.map(|p| (p, c.state.clone()))) {
                    (self.game)(format!("PUPPET {id} {} {} {} {} {st}", p[0], p[1], p[2], p[3]).trim_end().to_owned());
                    now.insert(*id);
                }
            }
        }
        for gone in s.puppets.difference(&now).copied().collect::<Vec<_>>() {
            (self.game)(format!("DROP {gone}"));
        }
        s.puppets = now;
        // Every second: each player's last ping, to every player (and to the net graph of a server with a window).
        s.ticks = s.ticks.wrapping_add(1);
        if s.ticks % 10 == 0 {
            let list: Vec<(u32, String, u32)> = s.clients.iter().map(|c| (c.id, c.name.clone(), c.rtt)).collect();
            let msg = ToClient::Rtts(list.clone()).line();
            for c in &s.clients {
                let _ = c.tx.send(msg.clone());
            }
            crate::netgraph::set_peers(list);
        }
    }

    fn broadcast(s: &State, msg: &ToClient) -> usize {
        s.clients.iter().filter(|c| c.tx.send(msg.line()).is_ok()).count()
    }

    /// A line typed at the console: what it did, as lines to show.
    pub fn command(&self, line: &str) -> Vec<String> {
        let cmd = match commands::parse(line) {
            Ok(c) => c,
            Err(why) => return vec![format!("! {why}")],
        };
        let mut s = lock(&self.state);
        match cmd {
            Command::Help => commands::HELP.iter().map(|l| (*l).to_owned()).collect(),
            Command::SetTime(h, m) => {
                s.world.time = Some((h, m));
                let n = Self::broadcast(&s, &ToClient::Game(format!("TIME {h} {m}")));
                (self.game)(format!("TIME {h} {m}"));
                vec![format!("time set to {h:02}:{m:02} for {n} player(s) and the server's game")]
            }
            Command::SetWeather(w) => {
                s.world.weather = Some(w.clone());
                let n = Self::broadcast(&s, &ToClient::Game(format!("WEATHER {w}")));
                (self.game)(format!("WEATHER {w}"));
                vec![format!("weather {w} sent to {n} player(s) and the server's game (each game logs it if it has no such weather)")]
            }
            Command::SetMoney { who, delta } => {
                let msg = ToClient::Game(format!("MONEY {delta}"));
                match who {
                    Target::All => {
                        let n = Self::broadcast(&s, &msg);
                        vec![format!("money {delta:+} sent to {n} player(s)")]
                    }
                    Target::One(id) => match s.clients.iter().find(|c| c.id == id) {
                        Some(c) => {
                            let _ = c.tx.send(msg.line());
                            vec![format!("money {delta:+} sent to player {id} ({})", c.name)]
                        }
                        None => vec![format!("! no player {id} (/clients list)")],
                    },
                }
            }
            Command::ClientsList => {
                let mut out = vec![format!("clients: {} of {}", s.clients.len(), s.max)];
                for c in &s.clients {
                    let at = c.pos.map_or("no position yet".to_owned(), |p| format!("at {:.1} {:.1} {:.1}", p[0], p[1], p[2]));
                    let zone = c.zone.map_or("-".to_owned(), |z| z.to_string());
                    out.push(format!("  id {}  {}  zone {zone}  {at}", c.id, c.name));
                }
                out
            }
            Command::Zones => {
                if s.last_zones.is_empty() {
                    vec!["no zones (no player has reported a position)".into()]
                } else {
                    vec![format!("zones: {} (the first is the one the server's stand-in player is in)", s.last_zones)]
                }
            }
            Command::SetPvp(on) => {
                s.pvp = on;
                let n = Self::broadcast(&s, &ToClient::Game(format!("PVP {}", u8::from(on))));
                vec![format!("friendly fire {} for {n} player(s)", if on { "on: the players' shots hurt each other" } else { "off" })]
            }
            Command::SetCrowd(on) => {
                s.crowd = on;
                let n = Self::broadcast(&s, &ToClient::Game(format!("CROWD {}", u8::from(on))));
                (self.game)(format!("CROWD {}", u8::from(on)));
                vec![format!("the server's crowd and traffic {} for {n} player(s)", if on { "on" } else { "off (each game runs its own)" })]
            }
            Command::WeatherList => commands::weather_list(),
            Command::Stop => {
                let n = Self::broadcast(&s, &ToClient::Game("NOTICE The server is stopping".into()));
                (self.stop)();
                vec![format!("stopping: told {n} player(s)")]
            }
            Command::Say(text) => {
                let n = Self::broadcast(&s, &ToClient::Game(format!("NOTICE {text}")));
                vec![format!("said to {n} player(s)")]
            }
            Command::Show(on) => {
                (self.game)(format!("SHOW {}", u8::from(on)));
                vec![format!("stand-in and puppets {}", if on { "visible" } else { "hidden" })]
            }
        }
    }
}

/// Answers one connection: the hello, then positions until it ends.
fn peer(stream: TcpStream, server: Arc<Server>) {
    let who = stream.peer_addr().map_or_else(|_| "?".into(), |a| a.to_string());
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut reader = BufReader::new(&stream);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut out = &stream;
    let Some(ToServer::Hello { name }) = ToServer::parse(&line) else {
        let _ = out.write_all(ToClient::Bad.line().as_bytes());
        tracing::info!("online: {who} sent something else than this layer's hello");
        return;
    };
    let (tx, rx) = channel::<String>();
    let id = match server.join(&name, tx) {
        Ok(id) => id,
        Err(Refused::Full) => {
            let _ = out.write_all(ToClient::Full.line().as_bytes());
            tracing::info!("online: {who} refused: the server is full");
            return;
        }
    };
    // A client pings every half second from a thread of its own: twenty seconds of nothing is a dead link, which
    // frees the place for the same player to come back.
    let _ = stream.set_read_timeout(Some(Duration::from_secs(20)));
    if let Ok(mut writer) = stream.try_clone() {
        let _ = std::thread::Builder::new().name("vg-online-send".into()).spawn(move || {
            for text in rx {
                if writer.write_all(text.as_bytes()).is_err() {
                    break;
                }
            }
        });
    }
    line.clear();
    while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
        match ToServer::parse(&line) {
            Some(ToServer::Pos { x, y, z, h, state }) => server.state(id, [x, y, z, h], state),
            Some(ToServer::Ping { seq, rtt }) => server.ping(id, seq, rtt),
            Some(ToServer::Hit { victim, amount }) => server.hit(id, victim, amount),
            Some(ToServer::HitEnt { id: ent, amount }) => server.hit_crowd(ent, amount),
            Some(ToServer::Bye) => break,
            _ => {}
        }
        line.clear();
    }
    server.leave(id);
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// Accepts connections on `listener`, forever, each on its own thread.
pub fn accept(listener: TcpListener, server: Arc<Server>) {
    for stream in listener.incoming().flatten() {
        let server = Arc::clone(&server);
        let _ = std::thread::Builder::new().name("vg-online-peer".into()).spawn(move || peer(stream, server));
    }
}

/// Shows what a console line did, in the log and on the standard output.
pub fn handle_line(server: &Server, line: &str) {
    if line.trim().is_empty() {
        return;
    }
    for out in server.command(line) {
        // "< " marks a reply: the launcher's log filter files it under Commands (its own echo of what was typed starts "> ").
        println!("< {out}");
        tracing::info!("online: {out}");
    }
}

/// Starts the listener, the tick and the two console inputs (standard input, and the commands
/// file the launcher's box appends to).
pub fn run(addr: SocketAddr, max: usize, game: GameSink, commands_file: Option<std::path::PathBuf>) {
    let listener = match TcpListener::bind(addr) {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("online: cannot listen on {addr}: {e}");
            return;
        }
    };
    let server = Arc::new(Server::new(max, game).with_stop(Box::new(|| {
        // Let the notice and the console line out, then end the process: the players see the connection close.
        let _ = std::thread::Builder::new().name("vg-online-stop".into()).spawn(|| {
            std::thread::sleep(Duration::from_millis(700));
            println!("online: server stopped");
            std::process::exit(0);
        });
    })));
    crate::netgraph::start(false);
    tracing::info!("online: server listening on {addr}, at most {max} players; type /help");
    println!("online: server listening on {addr}, at most {max} players; type /help");
    let s = Arc::clone(&server);
    let _ = std::thread::Builder::new().name("vg-online-accept".into()).spawn(move || accept(listener, s));
    let s = Arc::clone(&server);
    let _ = std::thread::Builder::new().name("vg-online-tick".into()).spawn(move || {
        let mut n = 0u32;
        loop {
            std::thread::sleep(Duration::from_millis(50));
            for line in crate::game().take_out() {
                s.game_line(&line);
            }
            n += 1;
            if n % 2 == 0 {
                s.tick();
            }
        }
    });
    let s = Arc::clone(&server);
    let _ = std::thread::Builder::new().name("vg-online-stdin".into()).spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            handle_line(&s, &line);
        }
    });
    if let Some(path) = commands_file {
        let _ = std::thread::Builder::new().name("vg-online-commands".into()).spawn(move || follow_file(&path, &server));
    }
}

/// Runs each line the launcher appends to `path`, from the end it had at the start.
fn follow_file(path: &std::path::Path, server: &Server) {
    use std::io::{Read, Seek, SeekFrom};
    let _ = std::fs::write(path, b"");
    let mut offset = 0u64;
    let mut pending = String::new();
    loop {
        std::thread::sleep(Duration::from_millis(250));
        let Ok(mut f) = std::fs::File::open(path) else { continue };
        let len = f.metadata().map_or(0, |m| m.len());
        if len < offset {
            offset = 0;
        }
        if len == offset || f.seek(SeekFrom::Start(offset)).is_err() {
            continue;
        }
        let mut text = String::new();
        if f.take(len - offset).read_to_string(&mut text).is_err() {
            continue;
        }
        offset = len;
        pending.push_str(&text);
        while let Some(end) = pending.find('\n') {
            let line: String = pending.drain(..=end).collect();
            handle_line(server, line.trim());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    type Log = Arc<Mutex<Vec<String>>>;

    fn server(max: usize) -> (Server, Log) {
        let log: Log = Arc::default();
        let l = Arc::clone(&log);
        (Server::new(max, Box::new(move |c| l.lock().unwrap().push(c))), log)
    }

    fn joined(s: &Server, name: &str) -> (u32, Receiver<String>) {
        let (tx, rx) = channel();
        (s.join(name, tx).unwrap(), rx)
    }

    fn lines(rx: &Receiver<String>) -> Vec<String> {
        rx.try_iter().map(|l| l.trim().to_owned()).collect()
    }

    #[test]
    fn the_lowest_free_id_and_a_full_server() {
        let (s, _) = server(2);
        let (a, _ra) = joined(&s, "ann");
        let (b, _rb) = joined(&s, "bob");
        assert_eq!((a, b), (0, 1));
        assert_eq!(s.join("cy", channel().0), Err(Refused::Full));
        s.leave(0);
        assert_eq!(joined(&s, "cy").0, 0);
    }

    #[test]
    fn a_joiner_gets_the_welcome_and_the_world_as_set() {
        let (s, _) = server(4);
        s.command("/set time 21:30");
        s.command("/set weather rain");
        let (_, rx) = joined(&s, "ann");
        assert_eq!(lines(&rx), ["WELCOME 0 4", "CMD TIME 21 30", "CMD WEATHER rain"]);
    }

    #[test]
    fn the_console_reaches_the_clients_and_the_servers_game() {
        let (s, game) = server(4);
        let (_, a) = joined(&s, "ann");
        let (_, b) = joined(&s, "bob");
        lines(&a);
        lines(&b);
        assert!(s.command("/set time 12:00")[0].contains("2 player"));
        assert_eq!(lines(&a), ["CMD TIME 12 0"]);
        assert_eq!(lines(&b), ["CMD TIME 12 0"]);
        s.command("/set weather clear");
        assert_eq!(lines(&a), ["CMD WEATHER clear"]);
        assert_eq!(lines(&b), ["CMD WEATHER clear"]);
        s.command("/set money +1000 1");
        assert!(lines(&a).is_empty());
        assert_eq!(lines(&b), ["CMD MONEY 1000"]);
        assert!(s.command("/set money +5 9")[0].starts_with("! no player 9"));
        s.command("/say hi");
        assert_eq!(lines(&a), ["CMD NOTICE hi"]);
        assert_eq!(*game.lock().unwrap(), ["TIME 12 0", "WEATHER clear"]);
    }

    #[test]
    fn the_servers_weather_and_clock_reach_the_players_and_a_joiner() {
        let (s, _log) = server(4);
        let (_, a) = joined(&s, "ann");
        lines(&a);
        s.game_line("WTH 1a2b3c");
        s.game_line("WTH 1a2b3c");
        s.game_line("CLK 12 30 5");
        s.game_line("CLK 12 30 6");
        // the weather once (a change), the clock once (a second has not passed)
        assert_eq!(lines(&a), ["CMD WEATHERH 1a2b3c", "CMD CLOCK 12 30 5"]);
        s.game_line("CLK 25 0 0");
        s.game_line("WTH zz");
        assert!(lines(&a).is_empty());
        let (_, b) = joined(&s, "bob");
        let got = lines(&b);
        assert!(got.contains(&"CMD WEATHERH 1a2b3c".to_owned()) && got.contains(&"CMD CLOCK 12 30 6".to_owned()), "{got:?}");
    }

    #[test]
    fn hits_count_only_with_friendly_fire_on_and_in_one_zone() {
        let (s, _) = server(4);
        let (_, a) = joined(&s, "ann");
        let (_, b) = joined(&s, "bob");
        s.position(0, [0.0, 0.0, 0.0, 0.0]);
        s.position(1, [10.0, 0.0, 0.0, 0.0]);
        s.tick();
        lines(&a);
        lines(&b);
        s.hit(0, 1, 30);
        assert!(lines(&b).is_empty(), "friendly fire is off at the start");
        s.command("/set pvp on");
        assert_eq!(lines(&a), ["CMD PVP 1"]);
        assert_eq!(lines(&b), ["CMD PVP 1"]);
        s.hit(0, 1, 30);
        assert_eq!(lines(&b), ["CMD HURT 0 30"]);
        assert!(lines(&a).is_empty());
        s.hit(0, 0, 30);
        s.hit(0, 1, 0);
        s.hit(0, 1, 99999);
        assert!(lines(&b).is_empty());
        s.position(1, [9000.0, 0.0, 0.0, 0.0]);
        s.tick();
        lines(&b);
        s.hit(0, 1, 30);
        assert!(lines(&b).is_empty(), "players in other zones cannot hit each other");
        let (_, late) = joined(&s, "cy");
        assert_eq!(lines(&late), ["WELCOME 2 4", "CMD PVP 1"]);
    }

    #[test]
    fn the_crowd_goes_to_the_stand_in_zone_and_hits_on_it_to_the_servers_game() {
        let (s, game) = server(4);
        let (_, a) = joined(&s, "ann");
        let (_, far) = joined(&s, "far");
        s.position(0, [0.0, 0.0, 0.0, 0.0]);
        s.position(1, [9000.0, 0.0, 0.0, 0.0]);
        s.tick();
        lines(&a);
        lines(&far);
        s.game_line("ENT p 7 ff 1 2 3 0 0 0");
        s.game_line("SOMETHING else");
        assert_eq!(lines(&a), ["CMD ENT p 7 ff 1 2 3 0 0 0"]);
        assert!(lines(&far).is_empty(), "the crowd is for the zone the stand-in watches");
        s.hit_crowd(7, 25);
        s.hit_crowd(7, -3);
        assert!(game.lock().unwrap().contains(&"HITENT 7 25".to_owned()));
        assert!(!game.lock().unwrap().iter().any(|l| l.contains("-3")));
        s.command("/set crowd off");
        assert_eq!(lines(&a), ["CMD CROWD 0"]);
        assert!(game.lock().unwrap().contains(&"CROWD 0".to_owned()));
    }

    #[test]
    fn the_state_a_player_reports_reaches_the_others_and_the_servers_game() {
        let (s, game) = server(4);
        let (_, a) = joined(&s, "ann");
        let (_, b) = joined(&s, "bob");
        s.state(0, [0.0, 0.0, 0.0, 1.5], "1a2b 4 3.5".into());
        s.state(1, [5.0, 0.0, 0.0, 0.0], String::new());
        s.tick();
        assert!(lines(&b).contains(&"PEER 0 0.00 0.00 0.00 1.500 1a2b 4 3.5".to_owned()));
        assert!(lines(&a).contains(&"PEER 1 5.00 0.00 0.00 0.000".to_owned()));
        assert!(game.lock().unwrap().contains(&"PUPPET 0 0 0 0 1.5 1a2b 4 3.5".to_owned()));
    }

    #[test]
    fn clients_list_shows_ids_names_zones_and_places() {
        let (s, _) = server(4);
        let (_, _ra) = joined(&s, "ann");
        let (_, _rb) = joined(&s, "bob");
        s.position(1, [10.0, 20.0, 30.0, 0.0]);
        s.tick();
        let out = s.command("/clients list");
        assert_eq!(out[0], "clients: 2 of 4");
        assert_eq!(out[1], "  id 0  ann  zone -  no position yet");
        assert_eq!(out[2], "  id 1  bob  zone 1  at 10.0 20.0 30.0");
    }

    #[test]
    fn players_in_one_zone_see_each_other_and_the_stand_in_follows() {
        let (s, game) = server(4);
        let (_, a) = joined(&s, "ann");
        let (_, b) = joined(&s, "bob");
        let (_, c) = joined(&s, "cy");
        s.position(0, [0.0, 0.0, 0.0, 0.0]);
        s.position(1, [40.0, 0.0, 0.0, 90.0]);
        s.position(2, [5000.0, 0.0, 0.0, 0.0]);
        for rx in [&a, &b, &c] {
            lines(rx);
        }
        s.tick();
        assert_eq!(lines(&a), ["PEER 1 40.00 0.00 0.00 90.000"]);
        assert_eq!(lines(&b), ["PEER 0 0.00 0.00 0.00 0.000"]);
        assert!(lines(&c).is_empty(), "far away: sees nobody");
        let g = game.lock().unwrap().clone();
        assert_eq!(g[0], "STANDIN 20 0 0 0");
        assert!(g.contains(&"PUPPET 0 0 0 0 0".to_owned()) && g.contains(&"PUPPET 1 40 0 0 90".to_owned()));
        assert!(!g.iter().any(|l| l.starts_with("PUPPET 2")));
        // Bob walks away: ann is told, and bob's puppet is dropped.
        s.position(1, [9000.0, 0.0, 0.0, 0.0]);
        s.tick();
        assert_eq!(lines(&a), ["GONE 1"]);
        assert!(game.lock().unwrap().contains(&"DROP 1".to_owned()));
        // Leaving tells the others who saw it.
        s.position(1, [30.0, 0.0, 0.0, 0.0]);
        s.tick();
        lines(&a);
        s.leave(1);
        assert_eq!(lines(&a), ["GONE 1"]);
    }

    #[test]
    fn a_real_connection_joins_gets_commands_and_leaves() {
        let (s, _) = server(1);
        let s = Arc::new(s);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sv = Arc::clone(&s);
        std::thread::spawn(move || accept(listener, sv));
        let stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        (&stream).write_all(ToServer::Hello { name: "ann".into() }.line().as_bytes()).unwrap();
        let mut r = BufReader::new(&stream);
        let mut line = String::new();
        r.read_line(&mut line).unwrap();
        assert_eq!(ToClient::parse(&line), Some(ToClient::Welcome { id: 0, max: 1 }));
        (&stream).write_all(ToServer::Pos { x: 1.0, y: 2.0, z: 3.0, h: 4.0, state: String::new() }.line().as_bytes()).unwrap();
        // A second player finds the server full.
        let other = TcpStream::connect(addr).unwrap();
        other.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        (&other).write_all(ToServer::Hello { name: "bob".into() }.line().as_bytes()).unwrap();
        let mut full = String::new();
        BufReader::new(&other).read_line(&mut full).unwrap();
        assert_eq!(ToClient::parse(&full), Some(ToClient::Full));
        // The position arrives, and a console command comes back.
        for _ in 0..50 {
            if s.command("/clients list")[1].contains("at 1.0 2.0 3.0") {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(s.command("/clients list")[1].contains("at 1.0 2.0 3.0"));
        s.command("/set time 6:15");
        line.clear();
        r.read_line(&mut line).unwrap();
        assert_eq!(ToClient::parse(&line), Some(ToClient::Game("TIME 6 15".into())));
        (&stream).write_all(ToServer::Bye.line().as_bytes()).unwrap();
        for _ in 0..50 {
            if s.command("/clients list")[0] == "clients: 0 of 1" {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(s.command("/clients list")[0], "clients: 0 of 1");
    }

    #[test]
    fn stop_tells_the_players_then_runs_the_stop() {
        let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = Arc::clone(&stopped);
        let s = Server::new(2, Box::new(|_| {})).with_stop(Box::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst)));
        let (_, rx) = joined(&s, "ann");
        lines(&rx);
        assert_eq!(s.command("/stop"), ["stopping: told 1 player(s)"]);
        assert_eq!(lines(&rx), ["CMD NOTICE The server is stopping"]);
        assert!(stopped.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[test]
    fn a_bad_hello_is_answered_and_closed() {
        let (s, _) = server(1);
        let s = Arc::new(s);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || accept(listener, s));
        let stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        (&stream).write_all(b"GET / HTTP/1.1\n").unwrap();
        let mut line = String::new();
        BufReader::new(&stream).read_line(&mut line).unwrap();
        assert_eq!(ToClient::parse(&line), Some(ToClient::Bad));
    }
}
