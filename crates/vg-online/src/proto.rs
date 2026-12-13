//! The wire: one text line per message, over TCP. Nothing in it is the title's data; the layer
//! only carries who is where and the few world settings the server sets.
//!
//! ```text
//! client -> server   HELLO 2 <name>            POS <x> <y> <z> <heading> [state]        BYE
//!                    HIT <player> <amount>        HITENT <id> <amount>        PING <seq> <rtt ms>
//! server -> client   WELCOME <id> <max>        FULL        BAD
//!                    CMD <TIME h m | WEATHER name | WEATHERH hash | CLOCK h m s | MONEY delta | NOTICE text>
//!                    PEER <id> <x> <y> <z> <heading> [state]        GONE <id>
//!                    PONG <seq>        RTTS <id>,<ms>,<name> ...
//! ```

/// The version in HELLO.
pub const VERSION: u32 = 2;

/// The longest name a player gets.
const NAME_MAX: usize = 24;

/// The game commands a client takes from the server. Anything else is dropped.
const CLIENT_COMMANDS: [&str; 10] = ["TIME", "WEATHER", "MONEY", "NOTICE", "HURT", "ENT", "PVP", "CROWD", "WEATHERH", "CLOCK"];

/// A name without spaces or control characters, cut short; `player` when nothing is left.
pub fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).map(|c| if c.is_whitespace() { '_' } else { c }).take(NAME_MAX).collect();
    if name.is_empty() { "player".into() } else { name }
}

#[derive(Debug, PartialEq)]
pub enum ToServer {
    Hello { name: String },
    /// `state` is what the game side makes of the player (model, flags, speed, weapon, vehicle): words the
    /// layer carries and does not read.
    Pos { x: f32, y: f32, z: f32, h: f32, state: String },
    /// The player hit another player: the server decides whether it counts.
    Hit { victim: u32, amount: i32 },
    /// The player hit a figure of the server's crowd.
    HitEnt { id: u32, amount: i32 },
    /// A ping: answered at once with the same number; `rtt` is the last round trip the client measured (ms), which
    /// the server lists for the other players.
    Ping { seq: u32, rtt: u32 },
    Bye,
}

#[derive(Debug, PartialEq)]
pub enum ToClient {
    Welcome { id: u32, max: u32 },
    Full,
    Bad,
    Game(String),
    Peer { id: u32, x: f32, y: f32, z: f32, h: f32, state: String },
    Gone(u32),
    /// The answer to a ping.
    Pong(u32),
    /// Each player's last round trip: (id, name, ms).
    Rtts(Vec<(u32, String, u32)>),
}

/// The state words of a line: only plain characters, a few of them, cut short.
pub fn clean_state(it: impl Iterator<Item = impl AsRef<str>>) -> String {
    let words: Vec<String> = it
        .take(12)
        .map(|w| w.as_ref().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_')).take(20).collect::<String>())
        .filter(|w| !w.is_empty())
        .collect();
    words.join(" ")
}

fn numbers<const N: usize>(it: &mut std::str::SplitWhitespace<'_>) -> Option<[f32; N]> {
    let mut out = [0f32; N];
    for slot in &mut out {
        let v: f32 = it.next()?.parse().ok()?;
        if !v.is_finite() {
            return None;
        }
        *slot = v;
    }
    Some(out)
}

impl ToServer {
    pub fn parse(line: &str) -> Option<ToServer> {
        let mut it = line.split_whitespace();
        match it.next()? {
            "HELLO" => {
                (it.next()?.parse::<u32>().ok()? == VERSION).then(|| ToServer::Hello { name: clean_name(&it.collect::<Vec<_>>().join(" ")) })
            }
            "POS" => {
                let [x, y, z, h] = numbers::<4>(&mut it)?;
                Some(ToServer::Pos { x, y, z, h, state: clean_state(it) })
            }
            "HIT" => Some(ToServer::Hit { victim: it.next()?.parse().ok()?, amount: it.next()?.parse().ok()? }),
            "HITENT" => Some(ToServer::HitEnt { id: it.next()?.parse().ok()?, amount: it.next()?.parse().ok()? }),
            "PING" => Some(ToServer::Ping { seq: it.next()?.parse().ok()?, rtt: it.next().and_then(|v| v.parse().ok()).unwrap_or(0).min(9999) }),
            "BYE" => Some(ToServer::Bye),
            _ => None,
        }
    }

    pub fn line(&self) -> String {
        match self {
            ToServer::Hello { name } => format!("HELLO {VERSION} {name}\n"),
            ToServer::Pos { x, y, z, h, state } => format!("POS {x:.2} {y:.2} {z:.2} {h:.3} {state}\n").replace(" \n", "\n"),
            ToServer::Hit { victim, amount } => format!("HIT {victim} {amount}\n"),
            ToServer::HitEnt { id, amount } => format!("HITENT {id} {amount}\n"),
            ToServer::Ping { seq, rtt } => format!("PING {seq} {rtt}\n"),
            ToServer::Bye => "BYE\n".into(),
        }
    }
}

impl ToClient {
    pub fn parse(line: &str) -> Option<ToClient> {
        let line = line.trim();
        let (head, rest) = line.split_once(' ').unwrap_or((line, ""));
        let mut it = rest.split_whitespace();
        match head {
            "WELCOME" => Some(ToClient::Welcome { id: it.next()?.parse().ok()?, max: it.next()?.parse().ok()? }),
            "FULL" => Some(ToClient::Full),
            "BAD" => Some(ToClient::Bad),
            "CMD" => {
                let word = rest.split_whitespace().next()?;
                CLIENT_COMMANDS.contains(&word).then(|| ToClient::Game(rest.trim().to_owned()))
            }
            "PEER" => {
                let id = it.next()?.parse().ok()?;
                let [x, y, z, h] = numbers::<4>(&mut it)?;
                Some(ToClient::Peer { id, x, y, z, h, state: clean_state(it) })
            }
            "GONE" => Some(ToClient::Gone(it.next()?.parse().ok()?)),
            "PONG" => Some(ToClient::Pong(it.next()?.parse().ok()?)),
            "RTTS" => Some(ToClient::Rtts(
                rest.split_whitespace()
                    .filter_map(|w| {
                        let mut p = w.splitn(3, ',');
                        Some((p.next()?.parse().ok()?, p.next()?.parse::<u32>().ok()?, p.next()?.to_owned()))
                    })
                    .map(|(id, ms, name)| (id, clean_name(&name), ms.min(9999)))
                    .collect(),
            )),
            _ => None,
        }
    }

    pub fn line(&self) -> String {
        match self {
            ToClient::Welcome { id, max } => format!("WELCOME {id} {max}\n"),
            ToClient::Full => "FULL\n".into(),
            ToClient::Bad => "BAD\n".into(),
            ToClient::Game(text) => format!("CMD {}\n", text.replace(['\n', '\r'], " ")),
            ToClient::Peer { id, x, y, z, h, state } => format!("PEER {id} {x:.2} {y:.2} {z:.2} {h:.3} {state}\n").replace(" \n", "\n"),
            ToClient::Gone(id) => format!("GONE {id}\n"),
            ToClient::Pong(seq) => format!("PONG {seq}\n"),
            ToClient::Rtts(list) => {
                let words: Vec<String> = list.iter().map(|(id, name, ms)| format!("{id},{ms},{name}")).collect();
                format!("RTTS {}\n", words.join(" ")).replace(" \n", "\n")
            }
        }
    }

    /// What the client's game does for this message, as a command line of the game script.
    pub fn for_game(&self) -> Option<String> {
        match self {
            ToClient::Game(text) => Some(text.clone()),
            ToClient::Peer { id, x, y, z, h, state } => Some(format!("PUPPET {id} {x} {y} {z} {h} {state}").trim_end().to_owned()),
            ToClient::Gone(id) => Some(format!("DROP {id}")),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_made_safe() {
        assert_eq!(clean_name("  Jo hn\t"), "__Jo_hn");
        assert_eq!(clean_name(""), "player");
        assert_eq!(clean_name(&"x".repeat(80)).len(), NAME_MAX);
        assert_eq!(clean_name("a\u{7}b"), "ab");
    }

    #[test]
    fn client_messages_go_round() {
        for m in [ToServer::Hello { name: "ann".into() }, ToServer::Pos { x: 1.5, y: -2.0, z: 30.25, h: 90.0, state: "1a2b 3 4.5".into() }, ToServer::Pos { x: 0.0, y: 0.0, z: 0.0, h: 0.0, state: String::new() }, ToServer::Hit { victim: 2, amount: 30 }, ToServer::HitEnt { id: 9, amount: 5 }, ToServer::Ping { seq: 4, rtt: 37 }, ToServer::Bye] {
            assert_eq!(ToServer::parse(&m.line()), Some(m));
        }
        assert_eq!(ToServer::parse("HELLO 1 ann"), None);
        assert_eq!(ToServer::parse("POS 1 2 3 4 a;b c\u{7}d").map(|m| m.line()), Some("POS 1.00 2.00 3.00 4.000 ab cd\n".into()));
        assert_eq!(ToServer::parse("POS 1 2 3"), None);
        assert_eq!(ToServer::parse("POS 1 2 3 nan"), None);
        assert_eq!(ToServer::parse("FLY"), None);
    }

    #[test]
    fn server_messages_go_round() {
        for m in [
            ToClient::Welcome { id: 3, max: 8 },
            ToClient::Full,
            ToClient::Bad,
            ToClient::Game("TIME 12 0".into()),
            ToClient::Peer { id: 1, x: 1.0, y: 2.0, z: 3.0, h: 4.0, state: "ff 1".into() },
            ToClient::Gone(7),
            ToClient::Pong(12),
            ToClient::Rtts(vec![(0, "ann".into(), 31), (2, "bob".into(), 120)]),
            ToClient::Rtts(Vec::new()),
        ] {
            assert_eq!(ToClient::parse(&m.line()), Some(m));
        }
    }

    #[test]
    fn a_client_takes_only_the_world_commands() {
        assert!(ToClient::parse("CMD WEATHER rain").is_some());
        assert!(ToClient::parse("CMD MONEY +1000").is_some());
        assert!(ToClient::parse("CMD HURT 1 20").is_some());
        assert!(ToClient::parse("CMD ENT p 5 ff 1 2 3 0 0 0").is_some());
        assert_eq!(ToClient::parse("CMD STANDIN 1 2 3 4"), None);
        assert_eq!(ToClient::parse("CMD"), None);
    }

    #[test]
    fn what_the_game_is_told() {
        assert_eq!(ToClient::Game("TIME 7 30".into()).for_game().as_deref(), Some("TIME 7 30"));
        assert_eq!(ToClient::Peer { id: 2, x: 1.0, y: 2.0, z: 3.0, h: 4.0, state: "ff 1".into() }.for_game().as_deref(), Some("PUPPET 2 1 2 3 4 ff 1"));
        assert_eq!(ToClient::Gone(2).for_game().as_deref(), Some("DROP 2"));
        assert_eq!(ToClient::Full.for_game(), None);
    }

    #[test]
    fn a_message_cannot_smuggle_a_second_line() {
        assert_eq!(ToClient::Game("NOTICE a\nSTANDIN 1 2 3 4".into()).line(), "CMD NOTICE a STANDIN 1 2 3 4\n");
    }
}
