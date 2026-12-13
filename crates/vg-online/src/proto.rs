//! The wire: one text line per message, over TCP. Nothing in it is the title's data; the layer
//! only carries who is where and the few world settings the server sets.
//!
//! ```text
//! client -> server   HELLO 1 <name>            POS <x> <y> <z> <heading>        BYE
//! server -> client   WELCOME <id> <max>        FULL        BAD
//!                    CMD <TIME h m | WEATHER name | MONEY delta | NOTICE text>
//!                    PEER <id> <x> <y> <z> <heading>        GONE <id>
//! ```

/// The version in HELLO.
pub const VERSION: u32 = 1;

/// The longest name a player gets.
const NAME_MAX: usize = 24;

/// The game commands a client takes from the server. Anything else is dropped.
const CLIENT_COMMANDS: [&str; 4] = ["TIME", "WEATHER", "MONEY", "NOTICE"];

/// A name without spaces or control characters, cut short; `player` when nothing is left.
pub fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).map(|c| if c.is_whitespace() { '_' } else { c }).take(NAME_MAX).collect();
    if name.is_empty() { "player".into() } else { name }
}

#[derive(Debug, PartialEq)]
pub enum ToServer {
    Hello { name: String },
    Pos { x: f32, y: f32, z: f32, h: f32 },
    Bye,
}

#[derive(Debug, PartialEq)]
pub enum ToClient {
    Welcome { id: u32, max: u32 },
    Full,
    Bad,
    Game(String),
    Peer { id: u32, x: f32, y: f32, z: f32, h: f32 },
    Gone(u32),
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
                Some(ToServer::Pos { x, y, z, h })
            }
            "BYE" => Some(ToServer::Bye),
            _ => None,
        }
    }

    pub fn line(&self) -> String {
        match self {
            ToServer::Hello { name } => format!("HELLO {VERSION} {name}\n"),
            ToServer::Pos { x, y, z, h } => format!("POS {x:.2} {y:.2} {z:.2} {h:.1}\n"),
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
                Some(ToClient::Peer { id, x, y, z, h })
            }
            "GONE" => Some(ToClient::Gone(it.next()?.parse().ok()?)),
            _ => None,
        }
    }

    pub fn line(&self) -> String {
        match self {
            ToClient::Welcome { id, max } => format!("WELCOME {id} {max}\n"),
            ToClient::Full => "FULL\n".into(),
            ToClient::Bad => "BAD\n".into(),
            ToClient::Game(text) => format!("CMD {}\n", text.replace(['\n', '\r'], " ")),
            ToClient::Peer { id, x, y, z, h } => format!("PEER {id} {x:.2} {y:.2} {z:.2} {h:.1}\n"),
            ToClient::Gone(id) => format!("GONE {id}\n"),
        }
    }

    /// What the client's game does for this message, as a command line of the game script.
    pub fn for_game(&self) -> Option<String> {
        match self {
            ToClient::Game(text) => Some(text.clone()),
            ToClient::Peer { id, x, y, z, h } => Some(format!("PUPPET {id} {x} {y} {z} {h}")),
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
        for m in [ToServer::Hello { name: "ann".into() }, ToServer::Pos { x: 1.5, y: -2.0, z: 30.25, h: 90.0 }, ToServer::Bye] {
            assert_eq!(ToServer::parse(&m.line()), Some(m));
        }
        assert_eq!(ToServer::parse("HELLO 2 ann"), None);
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
            ToClient::Peer { id: 1, x: 1.0, y: 2.0, z: 3.0, h: 4.0 },
            ToClient::Gone(7),
        ] {
            assert_eq!(ToClient::parse(&m.line()), Some(m));
        }
    }

    #[test]
    fn a_client_takes_only_the_world_commands() {
        assert!(ToClient::parse("CMD WEATHER rain").is_some());
        assert!(ToClient::parse("CMD MONEY +1000").is_some());
        assert_eq!(ToClient::parse("CMD STANDIN 1 2 3 4"), None);
        assert_eq!(ToClient::parse("CMD"), None);
    }

    #[test]
    fn what_the_game_is_told() {
        assert_eq!(ToClient::Game("TIME 7 30".into()).for_game().as_deref(), Some("TIME 7 30"));
        assert_eq!(ToClient::Peer { id: 2, x: 1.0, y: 2.0, z: 3.0, h: 4.0 }.for_game().as_deref(), Some("PUPPET 2 1 2 3 4"));
        assert_eq!(ToClient::Gone(2).for_game().as_deref(), Some("DROP 2"));
        assert_eq!(ToClient::Full.for_game(), None);
    }

    #[test]
    fn a_message_cannot_smuggle_a_second_line() {
        assert_eq!(ToClient::Game("NOTICE a\nSTANDIN 1 2 3 4".into()).line(), "CMD NOTICE a STANDIN 1 2 3 4\n");
    }
}
