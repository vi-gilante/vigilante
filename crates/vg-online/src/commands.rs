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
    WeatherList,
    Stop,
    Say(String),
    Show(bool),
    /// Whether a player's shots hurt the other players.
    SetPvp(bool),
    /// Whether the server's game supplies the crowd and traffic everyone sees.
    SetCrowd(bool),
    Help,
}

pub const HELP: &[&str] = &[
    "/set time <HH:MM>                 the clock, for everyone and the server's own game",
    "/set weather <name>               a weather, for everyone; /weather list shows the names",
    "/weather list                     the weather names (also accepted: any full id such as am_rain_w)",
    "/set money <+n|-n> <playerID|all> change a player's cash by n",
    "/clients list                     who is connected: id, name, zone, place",
    "/zones                            the zones and where each one's stand-in player is",
    "/say <text>                       a line in everyone's corner",
    "/set pvp on|off                   friendly fire: whether the players' shots hurt each other (off at the start)",
    "/set crowd on|off                 the server's crowd and traffic are what everyone sees (on at the start)",
    "/show on|off                      the stand-in and the puppets visible, for a look",
    "/stop                             tell the players, then stop the server (its game closes)",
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

fn onoff(v: &str) -> Result<bool, String> {
    match v.to_lowercase().as_str() {
        "on" | "1" | "true" => Ok(true),
        "off" | "0" | "false" => Ok(false),
        _ => Err(format!("{v:?} is not on or off")),
    }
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
        ("set", ["weather", "list"]) => Ok(Command::WeatherList),
        ("set", ["weather", name]) => Ok(Command::SetWeather((*name).to_lowercase())),
        ("set", ["money", amount, who]) => {
            let delta: i64 = amount.parse().map_err(|_| format!("{amount:?} is not an amount (+1000, -500)"))?;
            let who = if who.eq_ignore_ascii_case("all") { Target::All } else { Target::One(who.parse().map_err(|_| format!("{who:?} is not a player id (see /clients list)"))?) };
            Ok(Command::SetMoney { who, delta })
        }
        ("set", ["pvp", v]) => onoff(v).map(Command::SetPvp),
        ("set", ["crowd", v]) => onoff(v).map(Command::SetCrowd),
        ("set", _) => Err("/set time <HH:MM> | /set weather <name> | /set money <+n|-n> <playerID|all> | /set pvp on|off | /set crowd on|off".into()),
        ("clients", ["list"]) | ("clients", []) => Ok(Command::ClientsList),
        ("zones", _) => Ok(Command::Zones),
        ("stop" | "quit" | "exit", _) => Ok(Command::Stop),
        ("weather", ["list"]) => Ok(Command::WeatherList),
        ("say", words) if !words.is_empty() => Ok(Command::Say(words.join(" "))),
        ("show", ["on"]) => Ok(Command::Show(true)),
        ("show", ["off"]) => Ok(Command::Show(false)),
        _ => Err(format!("unknown command {line:?}; /help lists them")),
    }
}

/// The game's weather types, from the list Kerosene carries: (id, label, group). Group 0 is the
/// main list, 1 the classic ones, the rest seasonal and mission variants.
fn weather_types() -> &'static [(String, String, u8)] {
    static TYPES: std::sync::OnceLock<Vec<(String, String, u8)>> = std::sync::OnceLock::new();
    TYPES.get_or_init(|| {
        include_str!("../../vg-kerosene/vendor/kerosene/src/weather_types.inc")
            .lines()
            .filter_map(|l| {
                let l = l.trim().strip_prefix("{\"")?;
                let (id, rest) = l.split_once("\", \"")?;
                let (label, group) = rest.split_once("\", ")?;
                Some((id.to_owned(), label.to_owned(), group.trim_end_matches("},").trim_end_matches(',').trim().parse().ok()?))
            })
            .collect()
    })
}

/// The name a weather is typed as: its id without the `am_` the server adds back.
fn weather_name(id: &str) -> &str {
    id.strip_prefix("am_").unwrap_or(id)
}

/// `/weather list`: the names that can be typed.
pub fn weather_list() -> Vec<String> {
    let mut out = vec!["weather names for /set weather <name> (the label is only for reading):".to_owned()];
    for (group, title) in [(0u8, "main"), (1, "classic")] {
        let items: Vec<String> =
            weather_types().iter().filter(|t| t.2 == group).map(|t| format!("{} ({})", weather_name(&t.0), t.1)).collect();
        out.push(format!("{title}:"));
        let mut line = String::from("  ");
        for item in items {
            if line.len() + item.len() > 110 {
                out.push(std::mem::replace(&mut line, String::from("  ")));
            }
            line.push_str(&item);
            line.push_str(", ");
        }
        out.push(line.trim_end_matches([' ', ',']).to_owned());
    }
    let others = weather_types().iter().filter(|t| t.2 >= 2).count();
    out.push(format!("{others} seasonal and mission variants are taken by their full id (am_fog_w, am_rain_sp, ...)."));
    out
}

/// What can come next after the complete words `before`.
fn options(before: &[&str]) -> Vec<String> {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    match before {
        [] => s(&["set", "clients", "zones", "say", "show", "weather", "stop", "help"]),
        ["set"] => s(&["time", "weather", "money", "pvp", "crowd"]),
        ["set", "pvp"] | ["set", "crowd"] => s(&["on", "off"]),
        ["set", "time"] => s(&["0:00", "6:00", "12:00", "18:00", "22:00"]),
        ["set", "weather"] => {
            let mut seen = std::collections::HashSet::new();
            weather_types().iter().filter(|t| t.2 <= 1).map(|t| weather_name(&t.0).to_owned()).filter(|n| seen.insert(n.clone())).collect()
        }
        ["set", "money"] => s(&["+1000", "+100", "-100", "-1000"]),
        ["set", "money", _] => s(&["all"]),
        ["clients"] => s(&["list"]),
        ["weather"] => s(&["list"]),
        ["show"] => s(&["on", "off"]),
        _ => Vec::new(),
    }
}

/// The lines `text` can grow into at its last word, the leading slash kept as typed.
pub fn candidates(text: &str) -> Vec<String> {
    let slash = text.starts_with('/');
    let body = text.trim_start().trim_start_matches('/');
    let ends_open = body.ends_with(char::is_whitespace) || body.is_empty();
    let mut words: Vec<&str> = body.split_whitespace().collect();
    let partial = if ends_open { String::new() } else { words.pop().unwrap_or("").to_lowercase() };
    let head = words.iter().map(|w| w.to_lowercase()).collect::<Vec<_>>();
    let head_refs: Vec<&str> = head.iter().map(String::as_str).collect();
    let prefix = format!("{}{}", if slash { "/" } else { "" }, head.iter().map(|w| format!("{w} ")).collect::<String>());
    options(&head_refs).into_iter().filter(|o| o.to_lowercase().starts_with(&partial)).map(|o| format!("{prefix}{o}")).collect()
}

/// What Tab does to `text`: the longest start the candidates share (and a space when there is
/// only one); none when there is nothing to add.
pub fn complete(text: &str) -> Option<String> {
    let c = candidates(text);
    let first = c.first()?;
    let mut common = first.clone();
    for other in &c[1..] {
        let n = common.chars().zip(other.chars()).take_while(|(a, b)| a == b).count();
        common = common.chars().take(n).collect();
    }
    if c.len() == 1 {
        common.push(' ');
    }
    (common.len() > text.len() || (c.len() == 1 && common != text)).then_some(common)
}

/// The line under the box: what Tab would offer, or whether Enter would send a good command.
pub fn hint(text: &str) -> String {
    if text.trim().is_empty() {
        return "Tab completes  \u{b7}  /help lists the commands  \u{b7}  /weather list shows the weather names".into();
    }
    let c = candidates(text);
    if !c.is_empty() && !(c.len() == 1 && c[0].trim_end() == text.trim_end()) {
        let words = text.trim_start_matches('/').split_whitespace().count();
        let open = text.ends_with(char::is_whitespace);
        let skip = if open { words } else { words.saturating_sub(1) };
        let shown: Vec<String> =
            c.iter().take(8).map(|l| l.trim_start_matches('/').split_whitespace().skip(skip).collect::<Vec<_>>().join(" ")).collect();
        return format!("Tab: {}{}", shown.join("  "), if c.len() > 8 { "  \u{2026}" } else { "" });
    }
    match parse(text) {
        Ok(_) => "Enter sends it".into(),
        Err(why) => why,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weather_names_are_read_from_the_list() {
        assert!(weather_types().len() > 100);
        let names = options(&["set", "weather"]);
        assert!(names.contains(&"rain".to_owned()) && names.contains(&"clear".to_owned()) && names.contains(&"fog".to_owned()));
        assert!(weather_list().iter().any(|l| l.contains("rain (Rain)")));
        assert_eq!(parse("/weather list"), Ok(Command::WeatherList));
        assert_eq!(parse("/set weather list"), Ok(Command::WeatherList));
    }

    #[test]
    fn candidates_follow_the_words_typed() {
        assert_eq!(candidates("/s"), ["/set", "/say", "/show", "/stop"]);
        assert_eq!(candidates("/set "), ["/set time", "/set weather", "/set money", "/set pvp", "/set crowd"]);
        assert_eq!(candidates("set we"), ["set weather"]);
        assert_eq!(candidates("/set money +5 "), ["/set money +5 all"]);
        assert_eq!(candidates("/set weather thunder"), ["/set weather thunder", "/set weather thunder_lightning", "/set weather thunder_storm", "/set weather thunderstorm"]);
        assert!(candidates("/set time 12:00 now").is_empty());
    }

    #[test]
    fn tab_extends_to_what_is_shared() {
        assert_eq!(complete("/se").as_deref(), Some("/set "));
        assert_eq!(complete("/set weather thu").as_deref(), Some("/set weather thunder"));
        assert_eq!(complete("/set weather thunder_s").as_deref(), Some("/set weather thunder_storm "));
        assert_eq!(complete("/set "), None.or(Some("/set ".to_owned())).filter(|_| false));
        assert_eq!(complete("/zzz"), None);
    }

    #[test]
    fn the_hint_lists_options_or_says_what_is_wrong() {
        assert!(hint("").contains("Tab completes"));
        assert_eq!(hint("/set "), "Tab: time  weather  money  pvp  crowd");
        assert_eq!(hint("/se"), "Tab: set");
        assert_eq!(parse("/stop"), Ok(Command::Stop));
        assert_eq!(hint("/set time 25:00"), "\"25:00\" is not a time (00:00 to 23:59)");
        assert_eq!(hint("/clients list"), "Enter sends it");
        assert_eq!(hint("/set money +5 3"), "Enter sends it");
    }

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
