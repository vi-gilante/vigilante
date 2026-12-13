//! The kit's stories: every component in every state, drawn through the game's own layout and raster code
//! (`Pen` and `raster`, the classic panel's `raster`), so the pictures of `docs/ui-kit/` are the real thing.
//!
//! `VIGILANTE_UIKIT_DIR=<dir> cargo test -p vg-gpu uikit_stories` writes `<dir>/overlay/<id>.png` (plain, uncompressed
//! PNG; `node tools/ui-kit.mjs` compresses them into `docs/ui-kit/img/overlay/`), `<dir>/overlay/stories.json` (what
//! each picture shows) and `<dir>/overlay/tokens.json` (every token). Without the variable the test still draws every
//! story and checks that nothing overflows.

use super::classic;
use super::pen::{FIGURE_GAP, PERCENT_GAP};
use super::raster::{Sheet, raster};
use super::tokens::{self, Tint, WIDTH, role};
use super::{Pair, Pen};
use crate::overlay::card::{build, sample, tests::png};
use crate::overlay::v2::{self, Data, Loader};
use crate::overlay::{Panel, Tone};

/// What a story's picture is made of.
enum Art {
    Sheet(Sheet),
    Classic { panel: Panel, menu: bool },
}

struct Story {
    /// File name without extension, `<component>-<state>`.
    id: String,
    /// The component's name, as the docs' headings have it (`Meter row`).
    component: &'static str,
    state: &'static str,
    art: Art,
}

fn story(component: &'static str, state: &'static str, art: Art) -> Story {
    let slug = |s: &str| s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>();
    Story { id: format!("{}-{}", slug(component), slug(state)), component, state, art }
}

/// A card of the standard width with what `body` draws in it: it gets the pen and the top of the content, and
/// returns where its content ends (the card closes a margin below).
fn demo(component: &'static str, state: &'static str, body: impl FnOnce(&mut Pen, f32) -> f32) -> Story {
    let mut pen = Pen::card(WIDTH);
    let end = body(&mut pen, tokens::TOP);
    story(component, state, Art::Sheet(pen.close(end)))
}

/// The compact card around a header's `figures`.
fn compact(component: &'static str, state: &'static str, figures: Vec<super::Seg>, gap: f32) -> Story {
    let mut pen = Pen::card(Pen::compact_width(&figures, gap));
    pen.header(&figures, gap, None);
    story(component, state, Art::Sheet(pen.finish_compact()))
}

fn pair(l: &str, v: &str, t: Tint) -> Pair {
    Pair::new(l, v, t)
}

fn ladder(n: usize, base: f32, spike_at: &[usize]) -> Vec<f32> {
    (0..n).map(|k| if spike_at.contains(&k) { base * 2.6 } else { base + ((k * 7) % 11) as f32 * 0.45 }).collect()
}

fn stories() -> Vec<Story> {
    let mut v: Vec<Story> = Vec::new();

    // Card.
    v.push(demo("Card", "frame", |pen, y| y + pen.hint(y, "Plum body, 1.5 px gradient border")));
    v.push(compact("Card", "compact", vec![role::BIG_NUMBER.seg("32"), role::UNIT.seg("fps"), role::SECOND_NUMBER.seg("31.5"), role::UNIT.seg("ms")], FIGURE_GAP));

    // Header: wordmark, version, big numbers with unit labels.
    let header = |state: &'static str, figures: Vec<super::Seg>, gap: f32| compact("Header", state, figures, gap);
    v.push(header("fps and ms", vec![role::BIG_NUMBER.seg("23"), role::UNIT.seg("fps"), role::SECOND_NUMBER.seg("43.0"), role::UNIT.seg("ms")], FIGURE_GAP));
    v.push(header("frame generation", vec![role::BIG_NUMBER.seg("23"), role::GENERATED.seg("(46)"), role::UNIT.seg("fps"), role::SECOND_NUMBER.seg("43.0"), role::UNIT.seg("ms")], FIGURE_GAP));
    v.push(header("widest numbers", vec![role::BIG_NUMBER.seg("999"), role::GENERATED.seg("(999)"), role::UNIT.seg("fps"), role::SECOND_NUMBER.seg("999.9"), role::UNIT.seg("ms")], FIGURE_GAP));
    v.push(header("no reading", vec![role::BIG_EMPTY.seg("-")], FIGURE_GAP));
    v.push(header("percent", vec![role::BIG_NUMBER.seg("14"), role::BIG_UNIT.seg("%")], PERCENT_GAP));

    // Rule.
    v.push(demo("Rule", "under the header", |pen, _| {
        let figures = [role::BIG_NUMBER.seg("60"), role::UNIT.seg("fps")];
        pen.header(&figures, FIGURE_GAP, None);
        pen.divider()
    }));

    // Label-value rows.
    v.push(demo("Label-value rows", "one line", |pen, y| {
        let right = pen.right();
        y + pen.flow(tokens::PAD, right, y, &[pair("", "DLSS", Tint::Cyan), pair("Render", "1920x1080", Tint::Text), pair("> Scale", "2560x1440", Tint::Text)])
    }));
    v.push(demo("Label-value rows", "wrapped by whole pairs", |pen, y| {
        let right = pen.right();
        y + pen.flow(tokens::PAD, right, y, &[
            pair("", "GPU-bound", Tint::Amber),
            pair("low", "90%", Tint::Text),
            pair("high", "98%", Tint::Text),
            pair("busy", "41.2 / 43.0 ms", Tint::Text),
            pair("idle", "1.7 ms", Tint::Text),
        ])
    }));
    v.push(demo("Label-value rows", "status tints", |pen, y| {
        let right = pen.right();
        let tints = [("good", Tint::Green), ("fine", Tint::Cyan), ("note", Tint::Violet), ("caution", Tint::Amber), ("spike", Tint::Pink), ("critical", Tint::Red)];
        let pairs: Vec<Pair> = tints.iter().map(|(l, t)| pair(l, "42", *t)).collect();
        y + pen.flow(tokens::PAD, right, y, &pairs)
    }));
    v.push(demo("Label-value rows", "a pair too wide: smaller, never split", |pen, y| {
        let right = pen.right();
        y + pen.flow(tokens::PAD, right, y, &[pair("commit", "40.9 / 43.8 GB and a long tail of words", Tint::Text)])
    }));

    // Bar chart.
    v.push(demo("Bar chart", "steady", |pen, y| y + pen.bar_chart(y, &ladder(60, 16.0, &[]), 30.0)));
    v.push(demo("Bar chart", "with spikes", |pen, y| y + pen.bar_chart(y, &ladder(60, 38.0, &[20, 41]), 60.0)));

    // Stat tiles.
    let names = ["Avg", "1% low", "0.1% low", "Longest"];
    v.push(demo("Stat tiles", "readings", move |pen, y| y + pen.stat_tiles(y, names, [Some(51.5), Some(52.6), Some(98.2), Some(118.0)])));
    v.push(demo("Stat tiles", "no readings yet", move |pen, y| y + pen.stat_tiles(y, names, [None; 4])));
    v.push(demo("Stat tiles", "widest numbers", move |pen, y| y + pen.stat_tiles(y, names, [Some(1.0), Some(999.9), Some(999.9), Some(1000.0)])));

    // Meter row.
    let detail = vec![pair("", "GPU-bound", Tint::Amber), pair("low", "90%", Tint::Text), pair("high", "98%", Tint::Text)];
    v.push(demo("Meter row", "cyan fill", |pen, y| y + pen.meter(y, "CPU", Some(54.0), None, None, Tint::Cyan, &[])));
    v.push(demo("Meter row", "amber with band", |pen, y| y + pen.meter(y, "GPU", Some(96.0), Some((90.0, 98.0)), None, Tint::Amber, &[])));
    v.push(demo("Meter row", "red with marker", |pen, y| y + pen.meter(y, "VRAM", Some(85.0), None, Some(82.0), Tint::Red, &[])));
    v.push(demo("Meter row", "no reading", |pen, y| y + pen.meter(y, "RAM", None, None, None, Tint::Muted, &[])));
    v.push(demo("Meter row", "with detail lines", |pen, y| y + pen.meter(y, "GPU", Some(96.0), Some((90.0, 98.0)), None, Tint::Amber, &[&detail])));

    // Stacked bar and legend rows.
    let mb = |m: u64| m << 20;
    let rows: Vec<(String, String, [u8; 3])> = vec![
        ("streamed textures".into(), v2::format_bytes(mb(3_900)), tokens::POOL_STREAMED),
        ("texture objects".into(), v2::format_bytes(mb(1_700)), tokens::POOL_TEXTURES),
        ("title memory copies".into(), v2::format_bytes(mb(960)), tokens::POOL_COPIES),
        ("geometry pieces".into(), v2::format_bytes(mb(620)), tokens::POOL_GEOMETRY),
        ("smaller pools".into(), v2::format_bytes(mb(300)), tokens::POOL_OTHER),
    ];
    let parts = [(mb(3_900), tokens::POOL_STREAMED), (mb(1_700), tokens::POOL_TEXTURES), (mb(960), tokens::POOL_COPIES), (mb(620), tokens::POOL_GEOMETRY), (mb(300), tokens::POOL_OTHER)];
    v.push(demo("Stacked bar", "pools with budget marker", move |pen, y| {
        y + pen.pools(y, "VRAM by pool", &pair("pipelines", "3,412", Tint::Cyan), &parts, mb(8_800), mb(8_000), &rows)
    }));

    // Progress bar.
    let notes = (Some(("Elapsed".to_owned(), "0:19".to_owned())), Some(("Remaining".to_owned(), "~1:55".to_owned())));
    for (state, pct, notes_on) in [("empty", 0u32, false), ("filling with times", 14, true), ("three quarters", 75, true), ("full", 100, true)] {
        let n = notes.clone();
        v.push(demo("Progress bar", state, move |pen, _| {
            let figures = [role::BIG_NUMBER.seg(pct.to_string()), role::BIG_UNIT.seg("%")];
            let widest = [role::BIG_NUMBER.seg("100"), role::BIG_UNIT.seg("%")];
            let base = pen.header(&figures, PERCENT_GAP, Some(&widest));
            let line = pen.progress_title(base, "Loading cached pipelines", "13,558 / 94,659");
            let bar = pen.progress_bar(line, pct as f32 / 100.0);
            pen.progress_notes(bar, if notes_on { n.0.as_ref() } else { None }, if notes_on { n.1.as_ref() } else { None }) - 10.0
        }));
    }

    // Caption.
    v.push(demo("Caption", "hint line", |pen, y| y + pen.hint(y, "Point at a row to read what it does")));

    // Badge.
    v.push(demo("Badge", "states", |pen, y| {
        let mut x = tokens::PAD;
        for (s, t) in [("OK", Tint::Green), ("LOW", Tint::Amber), ("FULL", Tint::Red), ("NEW", Tint::Pink), ("DLSS", Tint::Cyan), ("INFO", Tint::Violet)] {
            x += pen.badge(x, y + 14.0, s, t) + 8.0;
        }
        y + 22.0
    }));

    // The whole cards.
    for level in 0..=3u32 {
        let state = ["level 0, rate and time only", "level 1, simple", "level 2, medium", "level 3, full"][level as usize];
        v.push(story("F3 card", state, Art::Sheet(v2::layout(&build(&sample(level))))));
    }
    v.push(story("F3 card", "level 0 small", Art::Sheet(v2::layout(&Data { level: 0, fps: Some(32.0), ms: 31.5, ..Default::default() }))));
    let load = |pct: u32, with_times: bool| {
        let l = Loader {
            title: "Loading cached pipelines".into(),
            count: "13,558 / 94,659".into(),
            pct,
            fraction: pct as f32 / 100.0,
            elapsed: with_times.then(|| ("Elapsed".into(), "0:19".into())),
            remaining: with_times.then(|| ("Remaining".into(), "~1:55".into())),
        };
        Art::Sheet(v2::layout(&Data { loader: Some(l), ..Default::default() }))
    };
    v.push(story("Loading card", "14 percent", load(14, true)));
    v.push(story("Loading card", "first seconds", load(0, false)));

    // Classic monospace panel.
    let cols = 30u16;
    let link = classic::mono_panel(
        cols,
        vec![
            classic::headline(cols, "0", "ms ping", Some(("rttd 0.2".into(), Tone::Value))),
            classic::bars((0..28).map(|k| (((k * 37) % 200 + 30) as u8, if k % 9 == 4 { Tone::Fixed } else { Tone::Value })).collect()),
            classic::line(cols, "rtt / rttd", "0 / 0.2 ms", Tone::Value),
            classic::line(cols, "loss", "0%", Tone::Value),
            classic::line(cols, "down / up", "0.1 kB/s / 0.0 kB/s", Tone::Value),
            classic::line(cols, "crowd", "0 /s", Tone::Value),
        ],
    );
    let net = v2::Net {
        ping: Some(34.0),
        graph: ladder(48, 22.0, &[12, 31]).into_iter().map(|x| x * 2.0).collect(),
        rows: vec![
            pair("rtt / rttd", "34 / 4.2 ms", Tint::Cyan),
            pair("loss", "0%", Tint::Green),
            pair("down / up", "12.4 kB/s / 3.1 kB/s", Tint::Cyan),
            pair("crowd", "18 /s", Tint::Cyan),
        ],
    };
    v.push(story("Net card", "readings", Art::Sheet(v2::layout_net(&net))));
    let bad = v2::Net { ping: Some(190.0), rows: vec![pair("rtt / rttd", "190 / 41.0 ms", Tint::Red), pair("loss", "4%", Tint::Amber), pair("down / up", "1.2 kB/s / 0.4 kB/s", Tint::Cyan), pair("crowd", "0 /s", Tint::Cyan)], graph: ladder(48, 80.0, &[20, 40]), ..net.clone() };
    v.push(story("Net card", "bad connection", Art::Sheet(v2::layout_net(&bad))));
    v.push(story("Net card", "no reading", Art::Sheet(v2::layout_net(&v2::Net { ping: None, graph: Vec::new(), rows: Vec::new() }))));
    v.push(story("Mono panel", "net panel", Art::Classic { panel: link, menu: false }));
    let ping_cols = 24u16;
    let pings = classic::mono_panel(
        ping_cols,
        [(12.0f32, "Alex #1 (you)"), (88.0, "Sam #2"), (190.0, "Robin #3")].iter().map(|(ms, n)| classic::line(ping_cols, n, format!("{ms:.0} ms"), classic::ping_tone(*ms))).collect(),
    );
    v.push(story("Mono panel", "ping tones", Art::Classic { panel: pings, menu: false }));
    v.push(story("Banner", "waiting", Art::Classic { panel: classic::banner("Waiting to connect to server", classic::dots(2)), menu: false }));
    v.push(story("Banner", "notice", Art::Classic { panel: classic::banner("Server is full", ""), menu: false }));
    v
}

/// The story composited over a flat backdrop with a margin: RGB bytes.
fn compose(art: &Art, ui: f32) -> (u32, u32, Vec<u8>) {
    const BACKDROP: [u8; 3] = [30, 31, 38];
    const MARGIN: u32 = 20;
    let (w, h, px): (u32, u32, Vec<[u8; 4]>) = match art {
        Art::Sheet(sheet) => raster(sheet, ui, 0.92),
        Art::Classic { panel, menu } => {
            let (w, h, rgb) = crate::overlay::preview(panel, *menu, ui);
            (w, h, rgb.into_iter().map(|p| [p[0], p[1], p[2], 255]).collect())
        }
    };
    let (bw, bh) = (w + 2 * MARGIN, h + 2 * MARGIN);
    let mut out = vec![0u8; (bw * bh * 3) as usize];
    for chunk in out.chunks_exact_mut(3) {
        chunk.copy_from_slice(&BACKDROP);
    }
    for y in 0..h {
        for x in 0..w {
            let s = px[(y * w + x) as usize];
            let at = (((y + MARGIN) * bw + x + MARGIN) * 3) as usize;
            let a = f32::from(s[3]) / 255.0;
            for n in 0..3 {
                out[at + n] = (f32::from(s[n]) * a + f32::from(out[at + n]) * (1.0 - a)).round() as u8;
            }
        }
    }
    (bw, bh, out)
}

fn json_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[test]
fn uikit_stories() {
    let all = stories();
    assert!(all.len() >= 38, "{} stories", all.len());
    let mut ids = std::collections::BTreeSet::new();
    for s in &all {
        assert!(ids.insert(s.id.clone()), "two stories are called {}", s.id);
        if let Art::Sheet(sheet) = &s.art {
            assert!(sheet.overflow.is_empty(), "{}: {:?}", s.id, sheet.overflow);
        }
    }
    let Ok(dir) = std::env::var("VIGILANTE_UIKIT_DIR") else { return };
    let out = std::path::Path::new(&dir).join("overlay");
    std::fs::create_dir_all(&out).unwrap();
    let mut list = Vec::new();
    for s in &all {
        let (w, h, rgb) = compose(&s.art, 2.0);
        std::fs::write(out.join(format!("{}.png", s.id)), png(w, h, &rgb)).unwrap();
        list.push(format!("  {{\"id\": {}, \"component\": {}, \"state\": {}, \"width\": {w}, \"height\": {h}}}", json_str(&s.id), json_str(s.component), json_str(s.state)));
    }
    std::fs::write(out.join("stories.json"), format!("[\n{}\n]\n", list.join(",\n"))).unwrap();
    let toks: Vec<String> = tokens::table()
        .iter()
        .map(|t| format!("  {{\"group\": {}, \"name\": {}, \"value\": {}, \"unit\": {}, \"about\": {}}}", json_str(t.group), json_str(t.name), json_str(&t.value), json_str(t.unit), json_str(t.about)))
        .collect();
    std::fs::write(out.join("tokens.json"), format!("[\n{}\n]\n", toks.join(",\n"))).unwrap();
}
