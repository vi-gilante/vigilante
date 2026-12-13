//! Server/Online (`VIGILANTE_ONLINE=server|client`): a game instance as the server of a zone, and
//! clients that join it. Off unless asked for. It is a layer of its own: it carries no game data
//! of the title and needs no menu. It rides on the script tick Kerosene's hook gives
//! (`vg-kerosene`, `shim/bridge.cpp`).
//!
//! The server instance is the master: its game's AI, traffic and crowd run around a hidden
//! stand-in player put where the players' zone is. Each client reports where its player is and
//! gets the world settings the server's console sets (time, weather, money).

pub mod commands;
mod client;
pub mod netgraph;
pub mod proto;
mod server;
pub mod zones;

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub const VARIABLE: &str = "VIGILANTE_ONLINE";

/// The port when none is given.
pub const DEFAULT_PORT: u16 = 7777;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Off,
    Server,
    Client,
}

#[derive(Debug, PartialEq)]
pub struct Settings {
    pub mode: Mode,
    /// Where the server listens, or the client connects.
    pub address: SocketAddr,
    pub max_players: usize,
    pub name: String,
    pub commands_file: Option<PathBuf>,
}

/// The settings from `get` (the environment). `Err` says what is wrong with one.
pub fn settings(get: impl Fn(&str) -> Option<String>, cores: usize) -> Result<Settings, String> {
    let var = |n: &str| get(n).map(|v| v.trim().to_owned()).filter(|v| !v.is_empty());
    let mode = match var(VARIABLE).as_deref().map(str::to_lowercase).as_deref() {
        None | Some("0" | "off") => Mode::Off,
        Some("server") => Mode::Server,
        Some("client") => Mode::Client,
        Some(other) => return Err(format!("{VARIABLE}={other:?} is not server or client")),
    };
    let port: u16 = match var("VIGILANTE_ONLINE_PORT") {
        None => DEFAULT_PORT,
        Some(p) => p.parse().ok().filter(|&p| p != 0).ok_or_else(|| format!("VIGILANTE_ONLINE_PORT={p:?} is not 1 to 65535"))?,
    };
    let address = match (mode, var("VIGILANTE_ONLINE_REMOTE")) {
        (Mode::Client, Some(r)) => r.parse().map_err(|_| format!("VIGILANTE_ONLINE_REMOTE={r:?} is not <ip>:<port> (an IP address, not a name)"))?,
        _ => {
            let ip = match var("VIGILANTE_ONLINE_IP") {
                None => IpAddr::V4(Ipv4Addr::LOCALHOST),
                Some(i) => i.parse().map_err(|_| format!("VIGILANTE_ONLINE_IP={i:?} is not an IP address"))?,
            };
            SocketAddr::new(ip, port)
        }
    };
    let max_players = var("VIGILANTE_ONLINE_MAX_PLAYERS").and_then(|v| v.parse::<usize>().ok()).filter(|&n| n > 0).unwrap_or((cores / 2).max(1));
    Ok(Settings {
        mode,
        address,
        max_players,
        name: proto::clean_name(&var("VIGILANTE_ONLINE_NAME").unwrap_or_default()),
        commands_file: var("VIGILANTE_ONLINE_COMMANDS").map(PathBuf::from),
    })
}

fn from_environment() -> Result<Settings, String> {
    settings(|n| std::env::var(n).ok(), std::thread::available_parallelism().map_or(2, |n| n.get()))
}

/// Whether Server/Online is asked for.
pub fn wanted() -> bool {
    from_environment().map_or(true, |s| s.mode != Mode::Off)
}

/// What the script inside the game gets from this layer: the commands waiting for it, and where
/// the local player is.
pub(crate) struct Game {
    role: i32,
    queue: Mutex<VecDeque<String>>,
    /// What the game side has for the layer, oldest first (capped).
    out: Mutex<VecDeque<String>>,
}

/// The commands kept for the game at most; the oldest go first.
const QUEUE_MAX: usize = 512;

impl Game {
    fn new(role: i32) -> Game {
        Game { role, queue: Mutex::new(VecDeque::new()), out: Mutex::new(VecDeque::new()) }
    }

    pub(crate) fn push(&self, line: String) {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= QUEUE_MAX {
            q.pop_front();
        }
        q.push_back(line);
    }

    /// The lines the game side gave since the last call.
    pub(crate) fn take_out(&self) -> Vec<String> {
        self.out.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect()
    }
}

impl vg_kerosene::online::Driver for Game {
    fn role(&self) -> i32 {
        self.role
    }

    fn poll(&self) -> Option<String> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
    }

    fn emit(&self, line: &str) {
        let mut q = self.out.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= QUEUE_MAX {
            q.pop_front();
        }
        q.push_back(line.to_owned());
    }
}

static GAME: OnceLock<Game> = OnceLock::new();

pub(crate) fn game() -> &'static Game {
    GAME.get_or_init(|| Game::new(0))
}

/// Puts Server/Online in, before the title runs: the script tick, the script, and the listener or
/// the connection. Whether it is on; every reason it is not goes to the log.
///
/// # Safety
/// `base` is the title's mapped image and no title code runs yet.
pub unsafe fn install(base: usize) -> bool {
    let s = match from_environment() {
        Ok(s) => s,
        Err(why) => {
            tracing::warn!("online is off: {why}");
            return false;
        }
    };
    if s.mode == Mode::Off {
        return false;
    }
    // SAFETY: by contract.
    if !unsafe { vg_kerosene::hook(base) } {
        tracing::warn!("online is off: the game's script tick could not be placed");
        return false;
    }
    let role = if s.mode == Mode::Server { 2 } else { 1 };
    if GAME.set(Game::new(role)).is_err() || !vg_kerosene::online::set_driver(game()) {
        tracing::warn!("online is off: it was started twice");
        return false;
    }
    // SAFETY: the hook is in and no title code runs yet.
    unsafe { vg_kerosene::register_online() };
    match s.mode {
        Mode::Server => server::run(s.address, s.max_players, Box::new(|line| game().push(line)), s.commands_file),
        Mode::Client => client::run(s.address, s.name),
        Mode::Off => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |n| pairs.iter().find(|(k, _)| *k == n).map(|(_, v)| (*v).to_owned())
    }

    #[test]
    fn off_by_default() {
        assert_eq!(settings(env(&[]), 16).unwrap().mode, Mode::Off);
        assert_eq!(settings(env(&[("VIGILANTE_ONLINE", "0")]), 16).unwrap().mode, Mode::Off);
    }

    #[test]
    fn a_server_listens_on_the_port_and_one_player_per_two_cores() {
        let s = settings(env(&[("VIGILANTE_ONLINE", "server")]), 16).unwrap();
        assert_eq!((s.mode, s.address.to_string(), s.max_players), (Mode::Server, "127.0.0.1:7777".into(), 8));
        let s = settings(env(&[("VIGILANTE_ONLINE", "SERVER"), ("VIGILANTE_ONLINE_IP", "0.0.0.0"), ("VIGILANTE_ONLINE_PORT", "9000"), ("VIGILANTE_ONLINE_MAX_PLAYERS", "3")]), 16).unwrap();
        assert_eq!((s.address.to_string(), s.max_players), ("0.0.0.0:9000".into(), 3));
        assert_eq!(settings(env(&[("VIGILANTE_ONLINE", "server")]), 1).unwrap().max_players, 1);
    }

    #[test]
    fn a_client_takes_the_remote_address_before_ip_and_port() {
        let s = settings(env(&[("VIGILANTE_ONLINE", "client"), ("VIGILANTE_ONLINE_REMOTE", "10.0.0.5:7000"), ("VIGILANTE_ONLINE_PORT", "1"), ("VIGILANTE_ONLINE_NAME", "Ann Lee")]), 16).unwrap();
        assert_eq!((s.mode, s.address.to_string(), s.name.as_str()), (Mode::Client, "10.0.0.5:7000".into(), "Ann_Lee"));
        let s = settings(env(&[("VIGILANTE_ONLINE", "client"), ("VIGILANTE_ONLINE_IP", "10.0.0.6"), ("VIGILANTE_ONLINE_PORT", "7001")]), 16).unwrap();
        assert_eq!(s.address.to_string(), "10.0.0.6:7001");
    }

    #[test]
    fn mistakes_say_which_variable() {
        assert!(settings(env(&[("VIGILANTE_ONLINE", "host")]), 16).unwrap_err().contains("server or client"));
        assert!(settings(env(&[("VIGILANTE_ONLINE", "server"), ("VIGILANTE_ONLINE_PORT", "0")]), 16).unwrap_err().contains("PORT"));
        assert!(settings(env(&[("VIGILANTE_ONLINE", "client"), ("VIGILANTE_ONLINE_REMOTE", "example.com:1")]), 16).unwrap_err().contains("REMOTE"));
        assert!(settings(env(&[("VIGILANTE_ONLINE", "server"), ("VIGILANTE_ONLINE_IP", "nope")]), 16).unwrap_err().contains("IP"));
    }

    #[test]
    fn the_game_side_lines_are_taken_in_order() {
        let g = Game::new(1);
        vg_kerosene::online::Driver::emit(&g, "POS 1 2 3 4");
        vg_kerosene::online::Driver::emit(&g, "HIT 1 5");
        assert_eq!(g.take_out(), ["POS 1 2 3 4", "HIT 1 5"]);
        assert!(g.take_out().is_empty());
    }

    #[test]
    fn the_game_queue_keeps_the_newest() {
        let g = Game::new(2);
        for i in 0..QUEUE_MAX + 5 {
            g.push(format!("TIME {i} 0"));
        }
        let first = vg_kerosene::online::Driver::poll(&g).unwrap();
        assert_eq!(first, "TIME 5 0");
    }
}
