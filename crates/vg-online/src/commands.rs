//! The server's console: what is typed in its launcher (or on its standard input) and what it
//! means. A leading slash is optional.

#[derive(Debug, PartialEq)]
pub enum Target {
    One(u32),
    All,
}

#[derive(Debug, PartialEq)]
pub enum Command {
    SetTime(u8, u8),
    SetWeather(String),
    SetMoney { who: Target, delta: i64 },
    ClientsList,
    Zones,
    Say(String),
    Show(bool),
    Help,
}

pub const HELP: &[&str] = &[
    "/set time <HH:MM>                 the clock, for everyone and the server's own game",
    "/set weather <name>               a weather (rain, clear, am_sunny, ...), for everyone",
    "/set money <+n|-n> <playerID|all> change a player's cash by n",
    "/clients list                     who is connected: id, name, zone, place",
    "/zones                            the zones and where each one's stand-in player is",
    "/say <text>                       a line in everyone's corner",
    "/show on|off                      the stand-in and the puppets visible, for a look",
];

fn time(text: &str) -> Result<(u8, u8), String> {
    let (h, m) = match text.split_once(':') {
        Some((h, m)) => (h, m),
        None => (text, "0"),
    };
    let (h, m): (u8, u8) = (h.parse().map_err(|_| format!("{text:?} is not a time (HH:MM)"))?, m.parse().map_err(|_| format!("{text:?} is not a time (HH:MM)"))?);
    if h > 23 || m > 59 {
        return Err(format!("{text:?} is not a time (00:00 to 23:59)"));
    }
    Ok((h, m))
}

pub fn parse(line: &str) -> Result<Command, String> {
    let line = line.trim().trim_start_matches('/');
    let mut it = line.split_whitespace();
    let word = it.next().ok_or("empty")?.to_lowercase();
    let rest: Vec<&str> = it.collect();
    match (word.as_str(), rest.as_slice()) {
        ("help" | "?", _) => Ok(Command::Help),
        ("set", ["time", t]) => time(t).map(|(h, m)| Command::SetTime(h, m)),
        ("set", ["time", h, m]) => time(&format!("{h}:{m}")).map(|(h, m)| Command::SetTime(h, m)),
        ("set", ["weather", name]) => Ok(Command::SetWeather((*name).to_lowercase())),
        ("set", ["money", amount, who]) => {
            let delta: i64 = amount.parse().map_err(|_| format!("{amount:?} is not an amount (+1000, -500)"))?;
            let who = if who.eq_ignore_ascii_case("all") { Target::All } else { Target::One(who.parse().map_err(|_| format!("{who:?} is not a player id (see /clients list)"))?) };
            Ok(Command::SetMoney { who, delta })
        }
        ("set", _) => Err("/set time <HH:MM> | /set weather <name> | /set money <+n|-n> <playerID|all>".into()),
        ("clients", ["list"]) | ("clients", []) => Ok(Command::ClientsList),
        ("zones", _) => Ok(Command::Zones),
        ("say", words) if !words.is_empty() => Ok(Command::Say(words.join(" "))),
        ("show", ["on"]) => Ok(Command::Show(true)),
        ("show", ["off"]) => Ok(Command::Show(false)),
        _ => Err(format!("unknown command {line:?}; /help lists them")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_commands_of_the_first_try() {
        assert_eq!(parse("/set time 12:00"), Ok(Command::SetTime(12, 0)));
        assert_eq!(parse("set time 7:05"), Ok(Command::SetTime(7, 5)));
        assert_eq!(parse("/set time 18"), Ok(Command::SetTime(18, 0)));
        assert_eq!(parse("/set time 18 45"), Ok(Command::SetTime(18, 45)));
        assert_eq!(parse("/set weather Rain"), Ok(Command::SetWeather("rain".into())));
        assert_eq!(parse("/set money +1000 3"), Ok(Command::SetMoney { who: Target::One(3), delta: 1000 }));
        assert_eq!(parse("/set money -50 ALL"), Ok(Command::SetMoney { who: Target::All, delta: -50 }));
        assert_eq!(parse("/clients list"), Ok(Command::ClientsList));
        assert_eq!(parse("/say hello there"), Ok(Command::Say("hello there".into())));
        assert_eq!(parse("/show on"), Ok(Command::Show(true)));
        assert_eq!(parse("/help"), Ok(Command::Help));
    }

    #[test]
    fn mistakes_say_what_was_expected() {
        assert!(parse("/set time 25:00").unwrap_err().contains("not a time"));
        assert!(parse("/set time noon").is_err());
        assert!(parse("/set money lots 1").unwrap_err().contains("not an amount"));
        assert!(parse("/set money +5 bob").unwrap_err().contains("player id"));
        assert!(parse("/set").unwrap_err().contains("/set time"));
        assert!(parse("/say").is_err());
        assert!(parse("/fly").unwrap_err().contains("/help"));
        assert!(parse("   ").is_err());
    }
}
