//! The track record of play sessions: one summary per `vigilante-profile-<UTC>.log` of the logs
//! folder, read once (streaming, a line at a time, never the whole file) and kept in
//! `sessions\index.json` by file name, size and modified time, so opening the SESSIONS page is
//! instant and only a new or changed log is read again.
//!
//! Only the windows "in play" count for the numbers (over [`PLAY_DRAWS`] draws a frame; menus and
//! loading are not play). A window is the 5 s the frame line and the percentile line before it
//! report. The frame-time figures of a session are made from the windows: the median is the
//! frame-weighted median of the windows' medians, the 95th and 99th percentiles and the typical
//! frame are frame-weighted means of the windows' own, the worst frame is the longest of all.
//!
//! No window code here, so it is tested. A launch also writes `sessions\<log name>.profile.ini`,
//! the profile as it was at that start, so editing a profile later does not rewrite history.

use std::collections::BTreeMap;
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};

/// A window is in play when its frames drew more than this many calls on average.
pub const PLAY_DRAWS: f64 = 1000.0;
/// The most points of the fps graph kept for a session (neighbours are merged beyond it).
pub const SERIES_MAX: usize = 600;
/// The longest line read (a longer one is skipped, so a damaged file cannot take the memory).
const LINE_MAX: usize = 64 * 1024;
const PREFIX: &str = "vigilante-profile-";
const INDEX_VERSION: u32 = 2;

/// One point of the graph: seconds since the log's first line, fps, draws a frame, and whether it was play.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub t: f32,
    pub fps: f32,
    pub draws: f32,
    pub play: bool,
}

/// What one log says, whatever the profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub name: String,
    /// Unix seconds of the log's name (its start, UTC).
    pub start: i64,
    /// The first and the last line's time apart, seconds.
    pub duration: f64,
    /// Seconds in play (the windows over [`PLAY_DRAWS`] draws a frame).
    pub play: f64,
    pub frames: u64,
    pub avg_fps: Option<f64>,
    pub min_fps: Option<f64>,
    pub max_fps: Option<f64>,
    pub median_ms: Option<f64>,
    pub p95_ms: Option<f64>,
    pub p99_ms: Option<f64>,
    pub worst_ms: Option<f64>,
    pub draws_median: Option<f64>,
    pub build: String,
    pub width: u32,
    pub height: u32,
    pub upscaler: String,
    pub card_budget_mb: u32,
    pub adapter: String,
    pub truekeys: bool,
    pub series: Vec<Point>,
}

/// The unix time of "YYYYMMDD-HHMMSS" (UTC).
pub fn stamp_secs(stamp: &str) -> Option<i64> {
    let b = stamp.as_bytes();
    if b.len() != 15 || b[8] != b'-' || !b.iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit()) {
        return None;
    }
    let n = |a: usize, z: usize| stamp[a..z].parse::<i64>().ok();
    Some(days_from_civil(n(0, 4)?, n(4, 6)?, n(6, 8)?) * 86_400 + n(9, 11)? * 3600 + n(11, 13)? * 60 + n(13, 15)?)
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date and time of unix seconds, "2026-12-09 17:15" (UTC).
pub fn date_text(secs: i64) -> String {
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}", rest / 3600, rest % 3600 / 60)
}

/// "1 h 05 min", "12 min 30 s", "45 s".
pub fn duration_text(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 3600 {
        format!("{} h {:02} min", s / 3600, s % 3600 / 60)
    } else if s >= 60 {
        format!("{} min {:02} s", s / 60, s % 60)
    } else {
        format!("{s} s")
    }
}

/// The unix seconds of a log line's time, "2026-12-09T17:15:25.139889Z".
fn line_time(line: &str) -> Option<f64> {
    let b = line.as_bytes();
    if b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |a: usize, z: usize| line.get(a..z)?.parse::<i64>().ok();
    let whole = days_from_civil(n(0, 4)?, n(5, 7)?, n(8, 10)?) * 86_400 + n(11, 13)? * 3600 + n(14, 16)? * 60 + n(17, 19)?;
    let frac = if b[19] == b'.' {
        let end = line[20..].find(|c: char| !c.is_ascii_digit()).map_or(line.len(), |i| 20 + i);
        line[19..end].parse::<f64>().unwrap_or(0.0)
    } else {
        0.0
    };
    Some(whole as f64 + frac)
}

/// The number right before `key` in `line`, "... 60.0 fps, ..." with key " fps,".
fn number_before(line: &str, key: &str) -> Option<f64> {
    let end = line.find(key)?;
    let start = line[..end].rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    line[start..end].parse().ok()
}

/// The number after `key`.
fn number_after(line: &str, key: &str) -> Option<f64> {
    let rest = &line[line.find(key)? + key.len()..];
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// The text of `key="..."` or `key=word`.
fn value_of<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = &line[line.find(key)? + key.len()..];
    if let Some(q) = rest.strip_prefix('"') {
        return q.split('"').next();
    }
    rest.split(' ').next().filter(|s| !s.is_empty())
}

/// The percentile line's numbers: frames, median, 95th, 99th, longest (ms).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Times {
    frames: f64,
    median: f64,
    p95: f64,
    p99: f64,
    longest: f64,
}

fn times_line(line: &str) -> Option<Times> {
    line.contains("times between presents over ").then_some(())?;
    Some(Times {
        frames: number_after(line, "presents over ")?,
        median: number_after(line, "median ")?,
        p95: number_after(line, "95th percentile ")?,
        p99: number_after(line, "99th ")?,
        longest: number_after(line, "longest ")?,
    })
}

/// One 5 s window as the log gives it.
#[derive(Clone, Copy, Debug)]
struct Window {
    t: f64,
    fps: f64,
    draws: f64,
    times: Option<Times>,
}

/// Reads one line (up to [`LINE_MAX`] bytes kept; the rest of a longer one is dropped) into `buf`.
/// False at the end of the input.
fn read_line_capped(r: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<bool> {
    buf.clear();
    let mut any = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(any);
        }
        any = true;
        let (take, done) = match chunk.iter().position(|&c| c == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        let room = LINE_MAX.saturating_sub(buf.len());
        buf.extend_from_slice(&chunk[..take.min(room)]);
        r.consume(take);
        if done {
            return Ok(true);
        }
    }
}

/// The summary of the log read from `input`, named `name`.
pub fn summarize(name: &str, input: impl Read) -> Summary {
    let mut r = std::io::BufReader::with_capacity(64 * 1024, input);
    let mut s = Summary { name: name.to_owned(), start: name.strip_prefix(PREFIX).and_then(|n| n.strip_suffix(".log")).and_then(stamp_secs).unwrap_or(0), ..Summary::default() };
    let (mut first, mut last) = (None::<f64>, 0.0f64);
    let mut pending: Option<Times> = None;
    let mut windows: Vec<Window> = Vec::new();
    let mut previous = None::<f64>;
    let mut buf = Vec::new();
    while let Ok(true) = read_line_capped(&mut r, &mut buf) {
        // Lines of interest are all ASCII-led; a quick test keeps the others from being decoded.
        let interesting = [&b"fps, "[..], b"times between presents", b"profile: ", b"custom resolution", b"upscaler: ", b"card memory: budget", b"adapter", b"TrueKeys: on"].iter().any(|k| buf.windows(k.len()).any(|w| w == *k));
        let stamp = std::str::from_utf8(buf.get(..27).unwrap_or(&buf)).ok().and_then(line_time);
        if let Some(t) = stamp {
            first.get_or_insert(t);
            last = last.max(t);
        }
        if !interesting {
            continue;
        }
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim_end();
        let Some(t) = stamp else { continue };
        if let Some(times) = times_line(line) {
            pending = Some(times);
        } else if line.contains(" fps, ") && line.contains(" ms/frame") && line.contains(" draws/frame") {
            if let (Some(fps), Some(draws)) = (number_before(line, " fps, "), number_before(line, " draws/frame")) {
                windows.push(Window { t, fps, draws, times: pending.take() });
                previous = Some(t);
            }
        } else if line.contains("profile: this run's log") && s.build.is_empty() {
            s.build = value_of(line, "build=").unwrap_or("").to_owned();
        } else if line.contains("custom resolution") && s.width == 0 {
            s.width = number_after(line, "width=").unwrap_or(0.0) as u32;
            s.height = number_after(line, "height=").unwrap_or(0.0) as u32;
        } else if line.contains("upscaler: ") && s.upscaler.is_empty() {
            s.upscaler = value_of(line, "upscaler=").unwrap_or("").to_owned();
        } else if line.contains("card memory: budget") && s.card_budget_mb == 0 {
            s.card_budget_mb = number_after(line, "budget ").unwrap_or(0.0) as u32;
        } else if line.contains("host device: selected") && s.adapter.is_empty() {
            s.adapter = adapter_name(line);
        } else if line.contains("TrueKeys: on") {
            s.truekeys = true;
        }
    }
    let _ = previous;
    let begin = first.unwrap_or(0.0);
    s.duration = (last - begin).max(0.0);
    aggregate(&mut s, &windows, begin);
    s
}

/// The adapter's name in "... adapter=NVIDIA GeForce RTX 4070 vendor=0x10de".
fn adapter_name(line: &str) -> String {
    let Some(at) = line.find("adapter=") else { return String::new() };
    let rest = &line[at + 8..];
    rest.find(" vendor=").map_or(rest, |e| &rest[..e]).trim().to_owned()
}

fn weighted_median(mut v: Vec<(f64, f64)>) -> Option<f64> {
    v.retain(|x| x.1 > 0.0 && x.0.is_finite());
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = v.iter().map(|x| x.1).sum();
    let mut seen = 0.0;
    v.iter().find_map(|&(x, w)| {
        seen += w;
        (seen * 2.0 >= total).then_some(x)
    })
}

fn weighted_mean(v: &[(f64, f64)]) -> Option<f64> {
    let total: f64 = v.iter().map(|x| x.1).sum();
    (total > 0.0).then(|| v.iter().map(|&(x, w)| x * w).sum::<f64>() / total)
}

fn aggregate(s: &mut Summary, windows: &[Window], begin: f64) {
    let mut previous = begin;
    let (mut frames, mut seconds) = (0.0, 0.0);
    let (mut meds, mut p95s, mut p99s, mut draws) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut series = Vec::with_capacity(windows.len());
    for w in windows {
        let play = w.draws > PLAY_DRAWS;
        let n = w.times.map_or_else(|| (w.fps * (w.t - previous).clamp(0.0, 10.0)).max(0.0), |t| t.frames);
        series.push(Point { t: (w.t - begin) as f32, fps: w.fps as f32, draws: w.draws as f32, play });
        previous = w.t;
        if !play || w.fps <= 0.0 {
            continue;
        }
        frames += n;
        seconds += n / w.fps;
        s.min_fps = Some(s.min_fps.map_or(w.fps, |m| m.min(w.fps)));
        s.max_fps = Some(s.max_fps.map_or(w.fps, |m| m.max(w.fps)));
        draws.push((w.draws, 1.0));
        if let Some(t) = w.times {
            meds.push((t.median, n));
            p95s.push((t.p95, n));
            p99s.push((t.p99, n));
            s.worst_ms = Some(s.worst_ms.map_or(t.longest, |m| m.max(t.longest)));
        }
    }
    s.frames = frames.round() as u64;
    s.play = seconds;
    s.avg_fps = (seconds > 0.0).then(|| frames / seconds);
    s.median_ms = weighted_median(meds);
    s.p95_ms = weighted_mean(&p95s);
    s.p99_ms = weighted_mean(&p99s);
    s.draws_median = weighted_median(draws);
    s.series = thin(series, SERIES_MAX);
}

/// At most `max` points: neighbours merged (fps and draws averaged; a merged point is play when any of
/// its parts was).
fn thin(points: Vec<Point>, max: usize) -> Vec<Point> {
    if points.len() <= max {
        return points;
    }
    let per = points.len().div_ceil(max);
    points
        .chunks(per)
        .map(|c| {
            let n = c.len() as f32;
            Point { t: c[c.len() - 1].t, fps: c.iter().map(|p| p.fps).sum::<f32>() / n, draws: c.iter().map(|p| p.draws).sum::<f32>() / n, play: c.iter().any(|p| p.play) }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// A small JSON, for the index (the launcher has no JSON library, and the index is its own file).

#[derive(Clone, Debug, PartialEq)]
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(BTreeMap<String, Json>),
}

impl Json {
    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => {
                if n.fract() == 0.0 && n.abs() < 9e15 {
                    out.push_str(&format!("{}", *n as i64));
                } else {
                    out.push_str(&format!("{n:.2}"));
                }
            }
            Json::Str(s) => {
                out.push('"');
                for c in s.chars() {
                    match c {
                        '"' => out.push_str("\\\""),
                        '\\' => out.push_str("\\\\"),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                        c => out.push(c),
                    }
                }
                out.push('"');
            }
            Json::Arr(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    v.write(out);
                }
                out.push(']');
            }
            Json::Obj(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    Json::Str(k.clone()).write(out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }

    fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { b: text.as_bytes(), i: 0 };
        let v = p.value(0)?;
        p.ws();
        (p.i == p.b.len()).then_some(v)
    }

    fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(o) => o.get(key),
            _ => None,
        }
    }
    fn num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn text(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.b.get(self.i).is_some_and(u8::is_ascii_whitespace) {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) -> Option<()> {
        self.ws();
        (self.b.get(self.i) == Some(&c)).then(|| self.i += 1)
    }
    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > 16 {
            return None;
        }
        self.ws();
        match *self.b.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut o = BTreeMap::new();
                if self.eat(b'}').is_some() {
                    return Some(Json::Obj(o));
                }
                loop {
                    self.ws();
                    let Json::Str(k) = self.string()? else { return None };
                    self.eat(b':')?;
                    o.insert(k, self.value(depth + 1)?);
                    if self.eat(b',').is_none() {
                        self.eat(b'}')?;
                        return Some(Json::Obj(o));
                    }
                }
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                if self.eat(b']').is_some() {
                    return Some(Json::Arr(a));
                }
                loop {
                    a.push(self.value(depth + 1)?);
                    if self.eat(b',').is_none() {
                        self.eat(b']')?;
                        return Some(Json::Arr(a));
                    }
                }
            }
            b'"' => self.string(),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'n' => self.word("null", Json::Null),
            _ => {
                let start = self.i;
                while self.b.get(self.i).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.' | b'e' | b'E')) {
                    self.i += 1;
                }
                std::str::from_utf8(&self.b[start..self.i]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }
    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.b[self.i..].starts_with(w.as_bytes()).then(|| {
            self.i += w.len();
            v
        })
    }
    fn string(&mut self) -> Option<Json> {
        if self.b.get(self.i) != Some(&b'"') {
            return None;
        }
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = *self.b.get(self.i)?;
            self.i += 1;
            match c {
                b'"' => return Some(Json::Str(String::from_utf8(out).ok()?)),
                b'\\' => {
                    let e = *self.b.get(self.i)?;
                    self.i += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let hex = std::str::from_utf8(self.b.get(self.i..self.i + 4)?).ok()?;
                            self.i += 4;
                            let ch = char::from_u32(u32::from_str_radix(hex, 16).ok()?)?;
                            let mut tmp = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut tmp).as_bytes());
                        }
                        other => out.push(other),
                    }
                }
                c => out.push(c),
            }
        }
    }
}

fn opt(v: Option<f64>) -> Json {
    v.map_or(Json::Null, Json::Num)
}

fn summary_json(s: &Summary) -> Json {
    let mut o = BTreeMap::new();
    let mut put = |k: &str, v: Json| {
        o.insert(k.to_owned(), v);
    };
    put("start", Json::Num(s.start as f64));
    put("duration", Json::Num(s.duration));
    put("play", Json::Num(s.play));
    put("frames", Json::Num(s.frames as f64));
    put("avg", opt(s.avg_fps));
    put("min", opt(s.min_fps));
    put("max", opt(s.max_fps));
    put("median", opt(s.median_ms));
    put("p95", opt(s.p95_ms));
    put("p99", opt(s.p99_ms));
    put("worst", opt(s.worst_ms));
    put("draws", opt(s.draws_median));
    put("build", Json::Str(s.build.clone()));
    put("w", Json::Num(f64::from(s.width)));
    put("h", Json::Num(f64::from(s.height)));
    put("upscaler", Json::Str(s.upscaler.clone()));
    put("card_mb", Json::Num(f64::from(s.card_budget_mb)));
    put("adapter", Json::Str(s.adapter.clone()));
    put("truekeys", Json::Bool(s.truekeys));
    put(
        "series",
        Json::Arr(s.series.iter().map(|p| Json::Arr(vec![Json::Num(f64::from(p.t)), Json::Num(f64::from(p.fps)), Json::Num(f64::from(p.draws)), Json::Num(f64::from(u8::from(p.play)))])).collect()),
    );
    Json::Obj(o)
}

fn summary_from(name: &str, j: &Json) -> Option<Summary> {
    let n = |k: &str| j.get(k).and_then(Json::num);
    let t = |k: &str| j.get(k).and_then(Json::text).unwrap_or("").to_owned();
    let series = match j.get("series")? {
        Json::Arr(a) => a
            .iter()
            .filter_map(|p| match p {
                Json::Arr(v) if v.len() == 4 => Some(Point { t: v[0].num()? as f32, fps: v[1].num()? as f32, draws: v[2].num()? as f32, play: v[3].num()? > 0.5 }),
                _ => None,
            })
            .collect(),
        _ => return None,
    };
    Some(Summary {
        name: name.to_owned(),
        start: n("start")? as i64,
        duration: n("duration")?,
        play: n("play")?,
        frames: n("frames")? as u64,
        avg_fps: n("avg"),
        min_fps: n("min"),
        max_fps: n("max"),
        median_ms: n("median"),
        p95_ms: n("p95"),
        p99_ms: n("p99"),
        worst_ms: n("worst"),
        draws_median: n("draws"),
        build: t("build"),
        width: n("w")? as u32,
        height: n("h")? as u32,
        upscaler: t("upscaler"),
        card_budget_mb: n("card_mb")? as u32,
        adapter: t("adapter"),
        truekeys: matches!(j.get("truekeys"), Some(Json::Bool(true))),
        series,
    })
}

// ---------------------------------------------------------------------------------------------
// The index and the scan.

/// What identifies a log's state: a log is read again when either changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub size: u64,
    pub mtime: i64,
}

/// The kept summaries by log file name.
#[derive(Default)]
pub struct Index {
    pub entries: BTreeMap<String, (Key, Summary)>,
    pub changed: bool,
}

impl Index {
    pub fn load(path: &Path) -> Index {
        let mut idx = Index::default();
        let Some(Json::Obj(top)) = std::fs::read_to_string(path).ok().and_then(|t| Json::parse(&t)) else { return idx };
        if top.get("version").and_then(Json::num) != Some(f64::from(INDEX_VERSION)) {
            idx.changed = true;
            return idx;
        }
        if let Some(Json::Obj(logs)) = top.get("logs") {
            for (name, e) in logs {
                let key = match (e.get("size").and_then(Json::num), e.get("mtime").and_then(Json::num)) {
                    (Some(size), Some(mtime)) => Key { size: size as u64, mtime: mtime as i64 },
                    _ => continue,
                };
                if let Some(s) = e.get("summary").and_then(|j| summary_from(name, j)) {
                    idx.entries.insert(name.clone(), (key, s));
                }
            }
        }
        idx
    }

    pub fn save(&mut self, path: &Path) -> std::io::Result<()> {
        let mut logs = BTreeMap::new();
        for (name, (key, s)) in &self.entries {
            let mut e = BTreeMap::new();
            e.insert("size".to_owned(), Json::Num(key.size as f64));
            e.insert("mtime".to_owned(), Json::Num(key.mtime as f64));
            e.insert("summary".to_owned(), summary_json(s));
            logs.insert(name.clone(), Json::Obj(e));
        }
        let mut top = BTreeMap::new();
        top.insert("version".to_owned(), Json::Num(f64::from(INDEX_VERSION)));
        top.insert("logs".to_owned(), Json::Obj(logs));
        let mut text = String::new();
        Json::Obj(top).write(&mut text);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        // Written beside, then put in place: a half-written index is never read.
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, path)?;
        self.changed = false;
        Ok(())
    }

    /// Whether `name` with this key is kept as it is.
    pub fn fresh(&self, name: &str, key: Key) -> bool {
        self.entries.get(name).is_some_and(|(k, _)| *k == key)
    }
}

/// A session of the list: the summary, and the name of the profile used when the launcher recorded it.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub summary: Summary,
    pub profile: Option<String>,
}

/// The logs of `logs` (`vigilante-profile-*.log`) with their keys.
pub fn list_logs(logs: &Path) -> Vec<(String, Key)> {
    let Ok(dir) = std::fs::read_dir(logs) else { return Vec::new() };
    let mut out: Vec<(String, Key)> = dir
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !(name.starts_with(PREFIX) && name.ends_with(".log")) {
                return None;
            }
            let meta = e.metadata().ok()?;
            let mtime = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            Some((name, Key { size: meta.len(), mtime }))
        })
        .collect();
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// The path of the record of the profile of a session.
pub fn record_path(sessions: &Path, log_name: &str) -> PathBuf {
    sessions.join(format!("{log_name}.profile.ini"))
}

/// The name of the profile in a session's record, if there is one.
pub fn recorded_profile(sessions: &Path, log_name: &str) -> Option<crate::launcher::profile::Profile> {
    let text = std::fs::read_to_string(record_path(sessions, log_name)).ok()?;
    Some(crate::launcher::profile::Profile::from_text(&text, "(recorded)"))
}

/// Reads what is new or changed, newest first, and calls `each` with every session as it is ready
/// (kept ones at once). Saves the index when anything was read, and drops entries whose log is gone.
/// The folder's contents are listed first, so a log that appears meanwhile is for the next time.
pub fn scan(logs: &Path, sessions: &Path, mut each: impl FnMut(Session)) {
    let index_path = sessions.join("index.json");
    let mut index = Index::load(&index_path);
    let found = list_logs(logs);
    let names: std::collections::HashSet<&str> = found.iter().map(|f| f.0.as_str()).collect();
    let before = index.entries.len();
    index.entries.retain(|k, _| names.contains(k.as_str()));
    index.changed |= index.entries.len() != before;
    for (name, key) in &found {
        if !index.fresh(name, *key) {
            let Ok(file) = std::fs::File::open(logs.join(name)) else { continue };
            let summary = summarize(name, file);
            index.entries.insert(name.clone(), (*key, summary));
            index.changed = true;
        }
        let summary = index.entries[name].1.clone();
        let profile = recorded_profile(sessions, name).map(|p| p.name);
        each(Session { summary, profile });
    }
    if index.changed {
        let _ = index.save(&index_path);
    }
}

/// The log name the launcher gives the game for a start at `now` (unix seconds, UTC).
pub fn log_name_at(now: i64) -> String {
    format!("{PREFIX}{}.log", stamp_of(now))
}

/// "YYYYMMDD-HHMMSS" of unix seconds.
pub fn stamp_of(secs: i64) -> String {
    let t = date_text(secs);
    let (day, hm) = t.split_once(' ').unwrap_or(("", ""));
    format!("{}-{}{:02}", day.replace('-', ""), hm.replace(':', ""), secs.rem_euclid(60))
}

/// Writes the record of the profile a start uses: the profile as it is (a derived one with its
/// base's values laid under it), and the version of VIgilante that started it. Errors are returned
/// and may be ignored: a start does not wait for its record.
pub fn write_record(sessions: &Path, log_name: &str, profile: &crate::launcher::profile::Profile, version: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(sessions)?;
    let text = format!("; VIgilante {version}: the profile as it was when this session started.\n{}", profile.flat_text());
    std::fs::write(record_path(sessions, log_name), text)
}

/// What the session's own log says when its profile is not recorded: "2560x1440 · DLSS".
pub fn from_log_text(s: &Summary) -> String {
    let mut parts = Vec::new();
    if s.width > 0 {
        parts.push(format!("{}x{}", s.width, s.height));
    }
    if !s.upscaler.is_empty() {
        parts.push(s.upscaler.clone());
    }
    parts.join(" \u{b7} ")
}

/// The text copied by "Copy the summary" (English; it is for pasting).
pub fn summary_text(s: &Summary, profile: Option<&str>) -> String {
    let f = |v: Option<f64>, unit: &str| v.map_or("-".to_owned(), |x| format!("{x:.1}{unit}"));
    let mut t = format!("VIgilante session {} UTC, {}, profile: {}\n", date_text(s.start), duration_text(s.duration), profile.unwrap_or("not recorded"));
    t += &format!("In play {}: average {} fps, minimum {}, maximum {}\n", duration_text(s.play), f(s.avg_fps, ""), f(s.min_fps, ""), f(s.max_fps, ""));
    t += &format!("Frame time: median {}, 95th percentile {}, 99th {}, worst {}; draws per frame (median) {}\n", f(s.median_ms, " ms"), f(s.p95_ms, " ms"), f(s.p99_ms, " ms"), f(s.worst_ms, " ms"), f(s.draws_median, ""));
    if !s.build.is_empty() {
        t += &format!("Build {}; {}; {}\n", s.build, s.adapter, from_log_text(s));
    }
    t
}

// ---------------------------------------------------------------------------------------------
// The recap of the profile a session used.

/// One card of the recap: its label, its value and the line under it (English; the page translates).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
}

/// Whether an environment value switches an option on.
fn env_on(v: &str) -> bool {
    !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "false" | "no")
}

/// A key of the profile in whichever of its three places it lives.
fn pick<'a>(p: &'a crate::launcher::profile::Profile, key: &str) -> Option<&'a str> {
    p.settings.get(key).or_else(|| p.menu.get(key)).or_else(|| p.controls.get(key)).map(String::as_str).filter(|v| !v.is_empty())
}

/// The cards of a session's recap, from its recorded profile, else from what its own log says.
/// `profile` is the record (`None`: not recorded).
pub fn recap(profile: Option<&crate::launcher::profile::Profile>, s: &Summary) -> Vec<Card> {
    let mb = |v: Option<&str>| v.map_or_else(|| "default".to_owned(), |v| if v.bytes().all(|b| b.is_ascii_digit()) { format!("{v} MB") } else { v.to_owned() });
    let Some(p) = profile else {
        let shown = from_log_text(s);
        return vec![
            Card { label: "Profile", value: "profile not recorded".to_owned(), sub: "what the log says is shown".to_owned() },
            Card { label: "Display & upscaling", value: if s.width > 0 { format!("{}x{}", s.width, s.height) } else { "-".to_owned() }, sub: if s.upscaler.is_empty() { shown } else { format!("Upscaler: {}", s.upscaler) } },
            Card { label: "Shader & pipeline", value: if s.build.is_empty() { "-".to_owned() } else { format!("Build {}", s.build) }, sub: s.adapter.clone() },
            Card { label: "Memory", value: "-".to_owned(), sub: if s.card_budget_mb > 0 { format!("Card {} MB", s.card_budget_mb) } else { String::new() } },
            Card { label: "Options on", value: "-".to_owned(), sub: String::new() },
            Card { label: "Mods", value: if s.truekeys { "TrueKeys".to_owned() } else { "None".to_owned() }, sub: String::new() },
        ];
    };
    let custom = p.settings.len() + p.menu.len() + p.controls.len();
    let res = pick(p, "resolution").unwrap_or("title default");
    let fps = pick(p, "frame_rate").map_or("default fps".to_owned(), |f| format!("{f} fps"));
    let up = pick(p, "upscaler").unwrap_or("default");
    let mode = pick(p, "upscaler_mode").map_or(String::new(), |m| format!(" \u{b7} {m}"));
    let prewarm = p.menu.get("prewarm").is_some_and(|v| v == "1");
    let mods: Vec<&str> = super::modlist::MODS.iter().filter(|m| p.env.get(m.env).is_some_and(|v| env_on(v))).map(|m| m.name).collect();
    // The options that were on, but not the mods' own switches and settings (the Mods card has those).
    let options: Vec<&str> = p
        .env
        .iter()
        .filter(|(k, v)| larp_core::envnames::is_ours(k) && env_on(v) && !super::modlist::MODS.iter().any(|m| k.starts_with(m.env)))
        .map(|(k, _)| k.as_str())
        .collect();
    vec![
        Card { label: "Profile", value: p.name.clone(), sub: format!("{custom} custom option{}", if custom == 1 { "" } else { "s" }) },
        Card { label: "Display & upscaling", value: format!("{res} \u{b7} {fps}"), sub: format!("Upscaler: {up}{mode}") },
        Card { label: "Shader & pipeline", value: if prewarm { "Pre-warm on" } else { "Pre-warm off" }.to_owned(), sub: if s.build.is_empty() { String::new() } else { format!("Build {}", s.build) } },
        Card { label: "Memory", value: format!("Streaming {}", mb(pick(p, "stream_budget"))), sub: format!("Card {}", mb(pick(p, "card_budget"))) },
        Card { label: "Options on", value: if options.is_empty() { "None".to_owned() } else { options.len().to_string() }, sub: options.join(", ") },
        Card { label: "Mods", value: if mods.is_empty() { "None".to_owned() } else { mods.join(", ") }, sub: String::new() },
    ]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A few lines as a run writes them (made by hand; real logs hold paths and are not committed).
    const LOG: &str = "\
2026-12-09T17:15:14.698475Z  INFO larp_core::logging: profile: this run's log is written to the file (LARP_PROFILE_LOG=0 turns it off) file=X build=\"2.2.5\" card_times=\"\"
2026-12-09T17:15:14.937567Z  INFO larp_gpu::host: host device: selected high-performance adapter adapter=NVIDIA GeForce RTX 4070 vendor=0x10de
2026-12-09T17:15:15.565755Z  INFO larp_gpu::cardmem: card memory: budget 10240 MB (--card-budget); the lower of it and the system's holds
2026-12-09T17:15:15.598866Z  INFO vigilante::hooks: hook: UI memory pool patched for custom resolution width=2560 height=1440 pool_mb=94
2026-12-09T17:15:19.079136Z  INFO larp_hle::modules::gameinput::truekeys_mod: TrueKeys: on (keyboard)
2026-12-09T17:15:22.296443Z  INFO larp_gpu::dlss: upscaler: the title made its FidelityFX context upscaler=\"DLSS\" flags=0x29
2026-12-09T17:15:25.139678Z  INFO larp_gpu::host: times between presents over 264 frames: shortest 0.8 ms, median 16.7, 95th percentile 17.9, 99th 61.8, longest 258.4; change from one to the next: median 0.4 ms
2026-12-09T17:15:25.139889Z  INFO larp_gpu::host: 60.0 fps, 16.7 ms/frame (0.1 ms preparing), 1 draws/frame; dropped per frame: 0
2026-12-09T17:15:30.506483Z  INFO larp_gpu::host: times between presents over 300 frames: shortest 6.3 ms, median 20.0, 95th percentile 25.0, 99th 30.0, longest 90.0; change from one to the next: median 0.2 ms
2026-12-09T17:15:30.506506Z  INFO larp_gpu::host: 50.0 fps, 20.0 ms/frame (1.0 ms preparing), 7744 draws/frame; dropped per frame: 0
2026-12-09T17:15:35.589495Z  INFO larp_gpu::host: times between presents over 100 frames: shortest 15.6 ms, median 10.0, 95th percentile 12.0, 99th 14.0, longest 17.3; change from one to the next: median 0.3 ms
2026-12-09T17:15:35.589512Z  INFO larp_gpu::host: 100.0 fps, 10.0 ms/frame (0.1 ms preparing), 5000 draws/frame; dropped per frame: 0
2026-12-09T17:15:40.000000Z  INFO larp_gpu::host: slow frame: 258 ms between presents (preparing submissions 9.2 ms)
";

    pub(super) fn summary_dump(s: &Summary) -> String {
        format!("{}
{} points, {} play windows", summary_text(s, None), s.series.len(), s.series.iter().filter(|p| p.play).count())
    }

    fn log() -> Summary {
        summarize("vigilante-profile-20261209-171514.log", LOG.as_bytes())
    }

    #[test]
    fn only_the_windows_in_play_count() {
        let s = log();
        // The 1-draw window (menu) is left out: 300 frames at 50 fps and 100 at 100 fps.
        assert_eq!(s.frames, 400);
        assert!((s.play - 7.0).abs() < 1e-9, "{}", s.play);
        assert!((s.avg_fps.unwrap() - 400.0 / 7.0).abs() < 1e-9);
        assert_eq!((s.min_fps, s.max_fps), (Some(50.0), Some(100.0)));
        assert_eq!(s.worst_ms, Some(90.0));
        // Weighted median of 20 ms (300 frames) and 10 ms (100): the 20.
        assert_eq!(s.median_ms, Some(20.0));
        assert!((s.p99_ms.unwrap() - (30.0 * 300.0 + 14.0 * 100.0) / 400.0).abs() < 1e-9);
        assert_eq!(s.draws_median, Some(5000.0));
    }

    #[test]
    fn the_log_says_what_it_ran_with() {
        let s = log();
        assert_eq!((s.build.as_str(), s.width, s.height, s.upscaler.as_str(), s.card_budget_mb), ("2.2.5", 2560, 1440, "DLSS", 10240));
        assert_eq!(s.adapter, "NVIDIA GeForce RTX 4070");
        assert!(s.truekeys);
        assert_eq!(s.start, stamp_secs("20261209-171514").unwrap());
        assert!((s.duration - 25.3).abs() < 0.01, "{}", s.duration);
        assert_eq!(from_log_text(&s), "2560x1440 \u{b7} DLSS");
        assert_eq!(s.series.len(), 3);
        assert!(!s.series[0].play && s.series[1].play);
    }

    #[test]
    fn an_empty_or_menu_only_log_has_no_numbers_and_does_not_fail() {
        let s = summarize("vigilante-profile-20261209-000000.log", &b""[..]);
        assert!(s.avg_fps.is_none() && s.frames == 0 && s.series.is_empty());
        let menus = "2026-12-09T17:15:25.139889Z  INFO larp_gpu::host: 60.0 fps, 16.7 ms/frame (0.1 ms preparing), 14 draws/frame; x\n";
        let s = summarize("vigilante-profile-20261209-000000.log", menus.as_bytes());
        assert!(s.avg_fps.is_none());
        assert_eq!(s.series.len(), 1);
    }

    #[test]
    fn a_window_without_its_percentile_line_is_counted_by_its_time() {
        let t = "\
2026-12-09T17:00:00.000000Z  INFO start
2026-12-09T17:00:05.000000Z  INFO larp_gpu::host: 40.0 fps, 25.0 ms/frame (x), 3000 draws/frame; y
";
        let s = summarize("vigilante-profile-20261209-170000.log", t.as_bytes());
        assert_eq!(s.frames, 200);
        assert_eq!(s.avg_fps, Some(40.0));
        assert!(s.median_ms.is_none());
    }

    #[test]
    fn a_huge_line_and_invalid_bytes_are_survived() {
        let mut bytes = vec![b'x'; LINE_MAX * 3];
        bytes.push(b'\n');
        bytes.extend_from_slice(b"\xff\xfe not utf-8\n");
        bytes.extend_from_slice(LOG.as_bytes());
        let s = summarize("vigilante-profile-20261209-171514.log", &bytes[..]);
        assert_eq!(s.frames, 400);
    }

    #[test]
    fn many_windows_are_thinned_to_the_graph_limit() {
        let points: Vec<Point> = (0..2000).map(|i| Point { t: i as f32, fps: 60.0, draws: 5000.0, play: i % 7 == 0 }).collect();
        let t = thin(points, SERIES_MAX);
        assert!(t.len() <= SERIES_MAX && t.len() > SERIES_MAX / 2);
        assert!(t.iter().any(|p| p.play) && t.iter().any(|p| !p.play));
        assert!((t.last().unwrap().t - 1999.0).abs() < 1.0);
    }

    #[test]
    fn json_round_trips_the_summary() {
        let s = log();
        let mut out = String::new();
        summary_json(&s).write(&mut out);
        let back = summary_from(&s.name, &Json::parse(&out).unwrap()).unwrap();
        assert_eq!(back.avg_fps.map(|v| (v * 100.0).round()), s.avg_fps.map(|v| (v * 100.0).round()));
        assert_eq!((back.width, back.height, back.upscaler, back.adapter, back.truekeys), (2560, 1440, "DLSS".to_owned(), s.adapter.clone(), true));
        assert_eq!(back.series.len(), 3);
        assert_eq!(Json::parse("{\"a\": \"q\\\"\\n\\u00e9\", \"b\": [1, 2.5, null, true]}").unwrap().get("a").unwrap().text(), Some("q\"\n\u{e9}"));
        assert!(Json::parse("{\"a\": ").is_none() && Json::parse("[1,2] x").is_none());
    }

    #[test]
    fn the_cache_key_decides_what_is_read_again() {
        let dir = std::env::temp_dir().join(format!("vig-sessions-{}", std::process::id()));
        let (logs, sessions) = (dir.join("logs"), dir.join("sessions"));
        std::fs::create_dir_all(&logs).unwrap();
        let name = "vigilante-profile-20261209-171514.log";
        std::fs::write(logs.join(name), LOG).unwrap();
        std::fs::write(logs.join("other.log"), "no").unwrap();
        let mut got = Vec::new();
        scan(&logs, &sessions, |s| got.push(s));
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].profile, None);
        let mut idx = Index::load(&sessions.join("index.json"));
        let key = list_logs(&logs)[0].1;
        assert!(idx.fresh(name, key));
        assert!(!idx.fresh(name, Key { size: key.size + 1, ..key }));
        assert!(!idx.fresh(name, Key { mtime: key.mtime + 1, ..key }));
        // A damaged index is read as empty, and the scan makes a good one.
        std::fs::write(sessions.join("index.json"), "{ not json").unwrap();
        assert!(Index::load(&sessions.join("index.json")).entries.is_empty());
        let mut again = 0;
        scan(&logs, &sessions, |_| again += 1);
        assert_eq!(again, 1);
        assert!(Index::load(&sessions.join("index.json")).fresh(name, key));
        // A log that is gone leaves the index.
        std::fs::remove_file(logs.join(name)).unwrap();
        scan(&logs, &sessions, |_| panic!("no log"));
        idx = Index::load(&sessions.join("index.json"));
        assert!(idx.entries.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_profile_record_is_kept_apart_and_found_again() {
        let dir = std::env::temp_dir().join(format!("vig-sessions-rec-{}", std::process::id()));
        let mut p = crate::launcher::profile::Profile::new("T91 scoped");
        p.settings.insert("resolution".to_owned(), "2560x1440".to_owned());
        p.env.insert("VIGILANTE_SCOPED_COPY_BARRIER".to_owned(), "1".to_owned());
        let name = log_name_at(stamp_secs("20261209-171514").unwrap());
        assert_eq!(name, "vigilante-profile-20261209-171514.log");
        write_record(&dir, &name, &p, "2.2.6").unwrap();
        let text = std::fs::read_to_string(record_path(&dir, &name)).unwrap();
        assert!(text.starts_with("; VIgilante 2.2.6"));
        let back = recorded_profile(&dir, &name).unwrap();
        assert_eq!(back.settings.get("resolution").map(String::as_str), Some("2560x1440"));
        assert_eq!(back.env.get("VIGILANTE_SCOPED_COPY_BARRIER").map(String::as_str), Some("1"));
        assert!(recorded_profile(&dir, "vigilante-profile-20000101-000000.log").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_recap_reads_the_record_or_the_log() {
        let s = log();
        let none = recap(None, &s);
        assert_eq!(none[0].value, "profile not recorded");
        assert_eq!(none[1].value, "2560x1440");
        assert_eq!(none[1].sub, "Upscaler: DLSS");
        let mut p = crate::launcher::profile::Profile::new("T91");
        p.settings.insert("resolution".to_owned(), "2560x1440".to_owned());
        p.settings.insert("frame_rate".to_owned(), "40".to_owned());
        p.settings.insert("upscaler".to_owned(), "dlss".to_owned());
        p.menu.insert("stream_budget".to_owned(), "4000".to_owned());
        p.menu.insert("prewarm".to_owned(), "1".to_owned());
        p.env.insert("VIGILANTE_SCOPED_COPY_BARRIER".to_owned(), "1".to_owned());
        p.env.insert("VIGILANTE_BARRIER_DEDUP".to_owned(), "0".to_owned());
        p.env.insert("VIGILANTE_TRUEKEYS".to_owned(), "1".to_owned());
        p.env.insert("VIGILANTE_TRUEKEYS_SENS".to_owned(), "2".to_owned());
        let c = recap(Some(&p), &s);
        assert_eq!((c[0].value.as_str(), c[0].sub.as_str()), ("T91", "5 custom options"));
        assert_eq!((c[1].value.as_str(), c[1].sub.as_str()), ("2560x1440 · 40 fps", "Upscaler: dlss"));
        assert_eq!(c[2].value, "Pre-warm on");
        assert_eq!((c[3].value.as_str(), c[3].sub.as_str()), ("Streaming 4000 MB", "Card default"));
        assert_eq!((c[4].value.as_str(), c[4].sub.as_str()), ("1", "VIGILANTE_SCOPED_COPY_BARRIER"));
        assert_eq!(c[5].value, "TrueKeys");
    }

    #[test]
    fn dates_and_durations_read_well() {
        let t = stamp_secs("20261209-171514").unwrap();
        assert_eq!(date_text(t), "2026-12-09 17:15");
        assert_eq!(stamp_of(t), "20261209-171514");
        assert_eq!(duration_text(45.0), "45 s");
        assert_eq!(duration_text(750.0), "12 min 30 s");
        assert_eq!(duration_text(3900.0), "1 h 05 min");
        assert!(stamp_secs("2026-12-09").is_none());
    }
}

/// Reads the log named by `VIGILANTE_TEST_LOG` and prints its summary (run by hand; real logs are never committed).
#[test]
#[ignore]
fn summary_of_a_real_log() {
    let path = std::env::var("VIGILANTE_TEST_LOG").expect("set VIGILANTE_TEST_LOG");
    let name = std::path::Path::new(&path).file_name().unwrap().to_string_lossy().into_owned();
    let s = summarize(&name, std::fs::File::open(&path).unwrap());
    println!("{}", tests::summary_dump(&s));
}
