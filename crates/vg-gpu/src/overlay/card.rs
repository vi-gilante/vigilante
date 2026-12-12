//! What the v2 card shows ([`super::v2::Data`]) made from the panel's figures: the frame line, the honest readings
//! (`crate::readings`, with `VIGILANTE_READINGS=1`) and the memory by pool. Pure: the figures come in as
//! [`Inputs`], so the same code makes the card of a run and the card of the preview pictures.
//!
//! Where each row of the 3.0.1 panel went is in `docs/decisions/0001-overlay-v2.md`.

use super::v2::{Data, Gauge, Pair, PoolRow, Pools, Tint};
use crate::readings::{Pressure, Snapshot, Verdict};

/// The upscaler and its sizes (`Render 1920x1080 > Scale 2560x1440`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Upscale {
    pub name: &'static str,
    pub render: (u32, u32),
    pub output: (u32, u32),
}

/// Frame generation while it runs: the generator, the frames shown to each of the title's, the rate shown.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FrameGen {
    pub name: String,
    pub each: u32,
    pub shown: Option<f32>,
}

/// The pools of the card's memory: (name, bytes, colour), the layer's heaps' free space and the memory no pool names
/// are among them.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct PoolsIn {
    pub parts: Vec<(String, u64, [u8; 3])>,
    pub budget: u64,
    pub used: u64,
}

#[derive(Default)]
pub(crate) struct Inputs {
    pub level: u32,
    /// The last second's rate and frame time.
    pub rate: Option<(f32, f32)>,
    pub frame_gen: Option<FrameGen>,
    pub upscale: Option<Upscale>,
    pub times: Vec<f32>,
    pub spike_ms: f32,
    /// Average, 1% low, 0.1% low, longest of the last minute (frame times, ms).
    pub minute: [Option<f32>; 4],
    pub readings: Option<Snapshot>,
    /// Without the readings: the old queue-occupancy share, and what a frame copies (MB).
    pub queued: Option<(f32, f32)>,
    pub private_ram: u64,
    /// The card's memory: (budget, use, available, reserved) of its own, then the PC's shared.
    pub vram: Option<[[u64; 4]; 2]>,
    pub target: u64,
    pub pools: Option<PoolsIn>,
    /// Pipelines made and loaded, being made, waiting.
    pub pipelines: [u64; 3],
}

fn gb(b: u64) -> f64 {
    b as f64 / f64::from(1u32 << 30)
}

fn p(label: &str, value: impl Into<String>, tint: Tint) -> Pair {
    Pair::new(label, value, tint)
}

/// The thread's name as the panel says it: a thread with none is `thread <id>`, without where it began.
pub(crate) fn thread_name(name: &str) -> String {
    name.split(" @").next().unwrap_or(name).trim_start_matches("vg-").to_owned()
}

fn state_tint(pct: f32, high: f32, critical: f32) -> Tint {
    if pct >= critical {
        Tint::Red
    } else if pct >= high {
        Tint::Amber
    } else {
        Tint::Cyan
    }
}

fn verdict_tint(v: Verdict) -> Tint {
    match v {
        Verdict::GpuBound => Tint::Amber,
        Verdict::CpuBound => Tint::Pink,
        Verdict::PacingBound => Tint::Violet,
        Verdict::Mixed => Tint::Cyan,
        Verdict::NoData => Tint::Muted,
    }
}

fn gpu_gauge(i: &Inputs) -> Gauge {
    let mut g = Gauge { label: "GPU".into(), pct: None, band: None, tick: None, fill: Tint::Muted, medium: vec![], full: vec![] };
    match i.readings.as_ref() {
        Some(s) => match (&s.gpu, s.verdict) {
            (Some(n), Some(v)) => {
                g.pct = Some(n.busy_pct as f32);
                g.band = Some((n.busy_pct_min as f32, n.busy_pct_max as f32));
                g.fill = verdict_tint(v);
                g.medium.push(vec![
                    p("", v.word(), verdict_tint(v)),
                    p("low", format!("{:.0}%", n.busy_pct_min), Tint::Text),
                    p("high", format!("{:.0}%", n.busy_pct_max), Tint::Text),
                    p("busy", format!("{:.1} / {:.1} ms", n.busy_ms, n.frame_ms), Tint::Text),
                    p("idle", format!("{:.1} ms", n.gap_in_ms + n.gap_head_ms), Tint::Text),
                ]);
                g.full.push(vec![
                    p("worst 1%", format!("{:.1} ms", n.p99_frame_ms), Tint::Text),
                    p("busy in them", format!("{:.1} ms", n.p99_busy_ms), Tint::Text),
                ]);
                g.full.push(vec![
                    p("idle between lists", format!("{:.1} ms", n.gap_in_ms), Tint::Text),
                    p("at head", format!("{:.1} ms", n.gap_head_ms), Tint::Text),
                ]);
                g.full.push(vec![
                    p("gfx", format!("{:.1} ms", n.queue_ms[0]), Tint::Text),
                    p("compute", format!("{:.1} ms", n.queue_ms[1]), Tint::Text),
                    p("copy", "n.a.", Tint::Muted),
                ]);
                let mut last = vec![p("counted waits", format!("{:.1} ms", s.wait_ms), Tint::Text)];
                if !s.queued_pct.is_nan() {
                    last.push(p("queued", format!("{:.0}%", s.queued_pct), Tint::Muted));
                }
                if let Some((_, copied)) = i.queued {
                    last.push(p("copy", format!("{copied:.0} MB/frame"), Tint::Text));
                }
                g.full.push(last);
            }
            _ => g.medium.push(vec![p("", "no data yet", Tint::Muted)]),
        },
        None => {
            // Without the readings the only figure is the old one, which is not work: it is said so.
            g.label = "Queue".into();
            g.fill = Tint::Cyan;
            g.pct = i.queued.map(|q| q.0);
            let mut line = vec![p("", "queue occupancy, not work", Tint::Muted)];
            if let Some((_, copied)) = i.queued {
                line.push(p("copy", format!("{copied:.0} MB/frame"), Tint::Text));
            }
            g.medium.push(line);
        }
    }
    g
}

fn cpu_gauge(s: &Snapshot) -> Gauge {
    let c = &s.cpu;
    let mut g = Gauge {
        label: "CPU".into(),
        pct: Some(c.pct as f32),
        band: None,
        tick: None,
        fill: state_tint(c.pct as f32, 85.0, 95.0),
        medium: vec![],
        full: vec![],
    };
    let mut line = Vec::new();
    if s.verdict == Some(Verdict::CpuBound) {
        line.push(p("", "submit-bound", Tint::Pink));
    }
    line.push(p("cores", format!("{:.1}", c.cores), Tint::Text));
    line.push(p("system", format!("{:.0}%", c.system_pct), Tint::Text));
    if let Some((_, busiest)) = c.top.first() {
        line.push(p("busiest", format!("{busiest:.0}%"), if *busiest >= 90.0 { Tint::Amber } else { Tint::Text }));
    }
    g.medium.push(line);
    // The four busiest threads, two to a line.
    for two in c.top.iter().take(4).collect::<Vec<_>>().chunks(2) {
        g.full.push(
            two.iter()
                .map(|(n, share)| p(&thread_name(n), format!("{share:.0}%"), if *share >= 90.0 { Tint::Amber } else { Tint::Text }))
                .collect(),
        );
    }
    g.full.push(vec![p("submit waits", format!("{:.1} ms", s.wait_ms), Tint::Text)]);
    g
}

fn ram_gauge(i: &Inputs) -> Gauge {
    let mut g = Gauge { label: "RAM".into(), pct: None, band: None, tick: None, fill: Tint::Cyan, medium: vec![], full: vec![] };
    match i.readings.as_ref() {
        Some(s) if s.ram.total > 0 => {
            let r = &s.ram;
            let free = r.avail as f32 / r.total as f32 * 100.0;
            g.pct = Some(100.0 - free);
            g.fill = if free < 10.0 {
                Tint::Red
            } else if free < 20.0 {
                Tint::Amber
            } else {
                Tint::Cyan
            };
            g.medium.push(vec![
                p("commit", format!("{:.1} / {:.1} GB", gb(r.commit), gb(r.commit_limit)), Tint::Text),
                p("hard faults", format!("{:.0} /s", r.hard_s), if r.hard_s >= 50.0 { Tint::Amber } else { Tint::Text }),
            ]);
            g.full.push(vec![
                p("free", format!("{:.1} GB", gb(r.avail)), Tint::Text),
                p("working set", format!("{:.1} GB", gb(r.working_set)), Tint::Text),
            ]);
            g.full.push(vec![
                p("private", format!("{:.1} GB", gb(r.private)), Tint::Text),
                p("layer, PC", format!("{:.1} GB", gb(r.pools_pc)), Tint::Text),
                p("faults", format!("{:.0} /s", r.faults_s), Tint::Text),
            ]);
        }
        _ => g.medium.push(vec![p("process", format!("{:.1} GB", gb(i.private_ram)), Tint::Text)]),
    }
    g
}

fn vram_gauge(i: &Inputs) -> Option<Gauge> {
    let v = i.vram?;
    let (budget, used) = (v[0][0], v[0][1]);
    let pct = if budget > 0 { 100.0 * used as f32 / budget as f32 } else { 0.0 };
    let (level, why, growth) = match i.readings.as_ref().and_then(|s| s.vram.as_ref()) {
        Some(n) => (n.level.unwrap_or(Pressure::Ok), n.why, n.growth),
        None => {
            // Without the readings: the usage rule only (the shared memory's growth is tracked by them).
            let level = if pct >= 92.0 {
                Pressure::Critical
            } else if pct >= 80.0 {
                Pressure::High
            } else {
                Pressure::Ok
            };
            (level, if level == Pressure::Ok { 0 } else { crate::readings::WHY_USAGE }, 0)
        }
    };
    let tint = match level {
        Pressure::Ok => Tint::Green,
        Pressure::High => Tint::Amber,
        Pressure::Critical => Tint::Red,
    };
    let mut g = Gauge {
        label: "VRAM".into(),
        pct: Some(pct),
        band: None,
        tick: Some(80.0),
        fill: match level {
            Pressure::Ok => Tint::Cyan,
            Pressure::High => Tint::Amber,
            Pressure::Critical => Tint::Red,
        },
        medium: vec![],
        full: vec![],
    };
    g.medium.push(vec![
        p("", crate::readings::pressure_text(level, why, f64::from(pct), growth), tint),
        p("used", format!("{:.1} / {:.1} GB", gb(used), gb(budget)), Tint::Text),
        p("shared", format!("{:.1} GB", gb(v[1][1])), if growth >= crate::readings::NONLOCAL_GROWTH { Tint::Red } else { Tint::Text }),
    ]);
    g.full.push(vec![
        p("gate 80%", format!("{:.1} GB", gb(budget / 10 * 8)), Tint::Text),
        p("shared budget", format!("{:.1} GB", gb(v[1][0])), Tint::Text),
    ]);
    let mut more = vec![p("target", format!("{:.1} GB", gb(i.target)), Tint::Text)];
    if let Some(n) = i.readings.as_ref().and_then(|s| s.vram.as_ref()) {
        more.push(p("streamed", format!("{:.1} GB", gb(n.streamed)), Tint::Text));
        more.push(p("trimmed", format!("{} over {}", n.trimmed, n.over_target), Tint::Text));
    }
    g.full.push(more);
    Some(g)
}

/// The card's memory by pool, largest first, the pools under 64 MB together.
fn pools(i: &Inputs) -> Option<Pools> {
    const ROW_LEAST: u64 = 64 << 20;
    const OTHER: [u8; 3] = [136, 140, 150];
    let inp = i.pools.as_ref()?;
    let mut parts = inp.parts.clone();
    parts.sort_by_key(|p| std::cmp::Reverse(p.1));
    let whole = inp.budget.max(inp.used).max(parts.iter().map(|p| p.1).sum()).max(1);
    let stack: Vec<(u64, [u8; 3])> = parts.iter().map(|p| (p.1, p.2)).collect();
    let small: u64 = parts.iter().filter(|p| p.1 < ROW_LEAST).map(|p| p.1).sum();
    let mut rows: Vec<PoolRow> =
        parts.iter().filter(|p| p.1 >= ROW_LEAST).map(|p| PoolRow { name: p.0.clone(), bytes: p.1, rgb: p.2 }).collect();
    if small > 0 {
        rows.push(PoolRow { name: "smaller pools".into(), bytes: small, rgb: OTHER });
    }
    let [made, making, waiting] = i.pipelines;
    let _ = (making, waiting);
    Some(Pools { parts: stack, whole, budget: inp.budget, rows, pipelines: with_commas(made) })
}

fn with_commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (k, c) in s.chars().enumerate() {
        if k > 0 && (s.len() - k) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

pub(crate) fn build(i: &Inputs) -> Data {
    let mut d = Data { level: i.level.clamp(1, 3), ..Default::default() };
    if let Some((fps, ms)) = i.rate {
        d.fps = Some(fps);
        d.ms = ms;
    }
    d.generated = i.frame_gen.as_ref().and_then(|f| f.shown);
    if let Some(u) = &i.upscale {
        d.scaling.push(vec![
            p("", u.name, Tint::Cyan),
            p("Render", format!("{}x{}", u.render.0, u.render.1), Tint::Text),
            p("> Scale", format!("{}x{}", u.output.0, u.output.1), Tint::Text),
        ]);
    }
    if let Some(f) = &i.frame_gen {
        let mut line = vec![p("Frame generation", format!("{} x{}", f.name, f.each + 1), Tint::Green)];
        if let Some(s) = f.shown {
            line.push(p("shown", format!("{s:.0} fps"), Tint::Text));
        }
        d.scaling.push(line);
    }
    d.graph = i.times.clone();
    d.spike_ms = i.spike_ms;
    d.cells = i.minute;
    d.gauges.push(gpu_gauge(i));
    if let Some(s) = i.readings.as_ref() {
        d.gauges.push(cpu_gauge(s));
    }
    d.gauges.push(ram_gauge(i));
    if let Some(g) = vram_gauge(i) {
        d.gauges.push(g);
    }
    if i.readings.is_none() {
        d.hint = Some("GPU and CPU readings: set VIGILANTE_READINGS=1".into());
    }
    d.pools = pools(i);
    let [made, making, waiting] = i.pipelines;
    let mut footer = Vec::new();
    // The pipelines count stands in the pools' header at the full level; below the bars before.
    if i.level < 3 || d.pools.is_none() {
        footer.push(vec![p("pipelines", with_commas(made), Tint::Cyan)]);
    }
    if waiting > 0 {
        let queued = waiting.saturating_sub(making);
        footer.push(vec![p("compiling", format!("{making} active, {queued} queued"), Tint::Amber)]);
    }
    d.footer = footer;
    d
}

/// A pool's name for the card: the translated one if Inter has all its letters, else the English one.
pub(crate) fn ascii_name(translated: &str, english: &str) -> String {
    if super::text::covers(translated) { translated.to_owned() } else { english.to_owned() }
}

/// Fixed numbers of a run at a heavy spot, for the tests and the preview pictures.
#[cfg(test)]
pub(crate) fn sample(level: u32) -> Inputs {
    use crate::readings::{CpuNow, GpuNow, RamNow, VramNow};
    let mb = |m: u64| m << 20;
    let mut times: Vec<f32> = (0..60).map(|k| 40.0 + ((k * 7) % 11) as f32).collect();
    times[20] = 96.0;
    times[41] = 118.5;
    let snap = Snapshot {
        gpu: Some(GpuNow {
            frames: 23,
            window_ms: 1000.0,
            frame_ms: 43.0,
            busy_ms: 41.2,
            busy_pct: 95.8,
            busy_pct_min: 90.0,
            busy_pct_max: 98.0,
            p99_frame_ms: 45.7,
            p99_busy_ms: 44.1,
            queue_ms: [38.1, 3.1],
            gap_in_ms: 1.7,
            gap_head_ms: 0.0,
            ..Default::default()
        }),
        verdict: Some(Verdict::GpuBound),
        cpu: CpuNow {
            cores: 6.5,
            pct: 54.0,
            system_pct: 30.0,
            logical: 12,
            top: vec![
                ("Submit".into(), 52.0),
                ("Recorder 1".into(), 31.0),
                ("Title render".into(), 22.0),
                ("thread 18420".into(), 9.0),
            ],
        },
        ram: RamNow {
            working_set: mb(12_288),
            private: mb(11_468),
            total: mb(44_851),
            avail: mb(6_656),
            commit: mb(41_880),
            commit_limit: mb(44_851),
            faults_s: 1520.0,
            hard_s: 74.0,
            pools_pc: mb(1_400),
        },
        vram: Some(VramNow {
            local: [mb(10_342), mb(8_806), 0, 0],
            nonlocal: [mb(15_900), mb(1_229), 0, 0],
            target: mb(9_600),
            gate: mb(8_273),
            growth: mb(120),
            level: Some(Pressure::Critical),
            why: crate::readings::WHY_NONLOCAL,
            streamed: mb(6_200),
            over_target: 5,
            trimmed: 3,
            ..Default::default()
        }),
        queued_pct: 83.0,
        work_ms: 20.0,
        wait_ms: 4.2,
    };
    let pool = |n: &str, m: u64, c: [u8; 3]| (n.to_owned(), mb(m), c);
    Inputs {
        level,
        rate: Some((23.0, 43.0)),
        frame_gen: Some(FrameGen { name: "DLSS".into(), each: 1, shown: Some(46.0) }),
        upscale: Some(Upscale { name: "DLSS", render: (1920, 1080), output: (2560, 1440) }),
        times,
        spike_ms: 63.0,
        minute: [Some(51.5), Some(52.6), Some(98.2), Some(118.5)],
        readings: Some(snap),
        queued: Some((83.0, 12.0)),
        private_ram: mb(11_468),
        vram: Some([[mb(10_342), mb(8_806), 0, 0], [mb(15_900), mb(1_229), 0, 0]]),
        target: mb(9_600),
        pools: Some(PoolsIn {
            parts: vec![
                pool("streamed textures", 3_900, [86, 156, 255]),
                pool("texture objects", 1_700, [255, 146, 72]),
                pool("title memory copies", 960, [96, 206, 124]),
                pool("geometry pieces", 620, [184, 124, 255]),
                pool("named by no pool", 420, [84, 92, 110]),
                pool("heaps' free space", 340, [112, 132, 162]),
                pool("ray tracing", 210, [255, 98, 124]),
                pool("fed graphics heap", 180, [236, 206, 76]),
                pool("Bind scratch, tables", 158, [80, 214, 214]),
                pool("sharpening", 30, [140, 232, 176]),
            ],
            budget: mb(10_342),
            used: mb(8_806),
        }),
        pipelines: [3412, 3, 15],
    }
}

#[cfg(test)]
mod tests {
    use super::super::v2::{self, Prim, WIDTH};
    use super::*;

    #[test]
    fn every_level_fits_the_card_width_with_the_worst_case_numbers() {
        for level in 1..=3 {
            let sheet = v2::layout(&build(&sample(level)));
            assert!(sheet.overflow.is_empty(), "level {level}: {:?}", sheet.overflow);
            for p in &sheet.prims {
                if let Prim::Text { x, size, weight, s, .. } = p {
                    let end = x + super::super::text::measure(s, *size, *weight);
                    assert!(end <= WIDTH - v2::PAD + 0.5 && *x >= v2::PAD - 0.5, "level {level}: {s:?} spans {x}..{end}");
                }
            }
        }
    }

    #[test]
    fn the_longest_strings_fit_their_lines() {
        // Pool rows at full width: name at the left, value at the right, 8 px apart at least.
        let mut i = sample(3);
        if let Some(p) = i.pools.as_mut() {
            p.parts.push(("Bind scratch, tables".into(), 158 << 20, [80, 214, 214]));
        }
        let sheet = v2::layout(&build(&i));
        assert!(sheet.overflow.is_empty(), "{:?}", sheet.overflow);
        let texts: Vec<String> = sheet.prims.iter().filter_map(|p| if let Prim::Text { s, .. } = p { Some(s.clone()) } else { None }).collect();
        assert!(texts.iter().any(|t| t == "158 MB"));
        assert!(texts.iter().any(|t| t == "40.9 / 43.8 GB"), "commit pair: {texts:?}");
    }

    #[test]
    fn no_pair_is_split_over_lines_on_any_level() {
        for level in 1..=3 {
            let sheet = v2::layout(&build(&sample(level)));
            let mut base: std::collections::HashMap<u32, f32> = Default::default();
            for p in &sheet.prims {
                if let Prim::Text { y, group, .. } = p {
                    let b = *base.entry(*group).or_insert(*y);
                    assert_eq!(b, *y, "level {level}: group {group} is on two lines");
                }
            }
        }
    }

    #[test]
    fn levels_add_rows_and_never_take_them_away() {
        let heights: Vec<f32> = (1..=3).map(|l| v2::layout(&build(&sample(l))).height).collect();
        assert!(heights[0] < heights[1] && heights[1] < heights[2], "{heights:?}");
    }

    #[test]
    fn the_verdict_the_scaling_and_frame_generation_are_on_the_card() {
        let d = build(&sample(2));
        let all: Vec<&Pair> = d.gauges.iter().flat_map(|g| g.medium.iter().flatten()).chain(d.scaling.iter().flatten()).collect();
        assert!(all.iter().any(|p| p.value == "GPU-bound"));
        assert!(all.iter().any(|p| p.label == "Render" && p.value == "1920x1080"));
        assert!(all.iter().any(|p| p.label == "> Scale" && p.value == "2560x1440"));
        assert!(all.iter().any(|p| p.label == "Frame generation" && p.value == "DLSS x2"));
        assert_eq!(d.generated, Some(46.0));
    }

    #[test]
    fn a_critical_pressure_below_the_usage_threshold_says_why() {
        let d = build(&sample(2));
        let vram = d.gauges.iter().find(|g| g.label == "VRAM").unwrap();
        assert_eq!(vram.medium[0][0].value, "Critical: shared +120 MB/10 s");
        use crate::readings::{WHY_BUDGET_DROP, WHY_NONLOCAL, WHY_USAGE, pressure_text};
        assert_eq!(pressure_text(Pressure::Ok, 0, 40.0, 0), "OK");
        assert_eq!(pressure_text(Pressure::High, WHY_USAGE, 86.0, 0), "High: used 86% >= 80%");
        assert_eq!(pressure_text(Pressure::Critical, WHY_USAGE, 93.0, 0), "Critical: used 93% >= 92%");
        assert_eq!(pressure_text(Pressure::Critical, WHY_BUDGET_DROP, 86.0, 0), "Critical: budget lowered by the system");
        assert_eq!(
            pressure_text(Pressure::Critical, WHY_USAGE | WHY_NONLOCAL, 93.0, 200 << 20),
            "Critical: used 93% >= 92%, shared +200 MB/10 s"
        );
    }

    #[test]
    fn thread_names_are_the_role_or_thread_id() {
        assert_eq!(thread_name("Submit"), "Submit");
        assert_eq!(thread_name("thread 1234 @game.exe+0x10"), "thread 1234");
        assert_eq!(thread_name("vg-land"), "land");
    }

    #[test]
    fn without_the_readings_the_card_still_has_ram_vram_and_says_how_to_get_the_rest() {
        let mut i = sample(2);
        i.readings = None;
        let d = build(&i);
        assert!(d.gauges.iter().all(|g| g.label != "CPU"));
        assert!(d.gauges.iter().any(|g| g.label == "Queue"));
        assert!(d.hint.as_deref().is_some_and(|h| h.contains("VIGILANTE_READINGS=1")));
        assert!(v2::layout(&d).overflow.is_empty());
    }

    /// The three levels as pictures to look at (the preview of the test build):
    /// `VIGILANTE_PREVIEW_DIR=<dir> cargo test -p vg-gpu overlay_v2_preview -- --ignored`.
    #[test]
    #[ignore = "writes preview files"]
    fn overlay_v2_preview() {
        let Ok(dir) = std::env::var("VIGILANTE_PREVIEW_DIR") else { return };
        std::fs::create_dir_all(&dir).unwrap();
        for level in 1..=3u32 {
            let sheet = v2::layout(&build(&sample(level)));
            for (name, ui, alpha) in [("", 1.6f32, 0.8f32)] {
                let (w, h, px) = v2::raster(&sheet, ui, alpha);
                // Over a stand-in for the game's picture, so that the see-through shows.
                let (bw, bh) = (w + 60, h + 60);
                let mut out = vec![0u8; (bw * bh * 3) as usize];
                for y in 0..bh {
                    for x in 0..bw {
                        let g = 70 + ((x / 24 + y / 24) % 2) * 26 + y * 40 / bh;
                        let at = ((y * bw + x) * 3) as usize;
                        out[at..at + 3].copy_from_slice(&[(g * 8 / 10) as u8, (g * 9 / 10) as u8, g as u8]);
                    }
                }
                for y in 0..h {
                    for x in 0..w {
                        let s = px[(y * w + x) as usize];
                        let at = (((y + 30) * bw + x + 30) * 3) as usize;
                        let a = f32::from(s[3]) / 255.0;
                        for n in 0..3 {
                            out[at + n] = (f32::from(s[n]) * a + f32::from(out[at + n]) * (1.0 - a)).round() as u8;
                        }
                    }
                }
                std::fs::write(format!("{dir}/level{level}{name}.png"), png(bw, bh, &out)).unwrap();
            }
        }
    }

    /// A PNG of RGB bytes (stored deflate blocks: no compression, no dependency).
    fn png(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
        fn crc(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in data {
                c ^= u32::from(b);
                for _ in 0..8 {
                    c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
                }
            }
            !c
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
            out.extend((body.len() as u32).to_be_bytes());
            let mut c = kind.to_vec();
            c.extend(body);
            out.extend(&c);
            out.extend(crc(&c).to_be_bytes());
        }
        let mut raw = Vec::new();
        for y in 0..h as usize {
            raw.push(0);
            raw.extend(&rgb[y * w as usize * 3..(y + 1) * w as usize * 3]);
        }
        let mut z = vec![0x78, 0x01];
        for (n, block) in raw.chunks(65_535).enumerate() {
            let last = (n + 1) * 65_535 >= raw.len();
            z.push(u8::from(last));
            z.extend((block.len() as u16).to_le_bytes());
            z.extend((!(block.len() as u16)).to_le_bytes());
            z.extend(block);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + u32::from(x)) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend(((b << 16) | a).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut head = Vec::new();
        head.extend(w.to_be_bytes());
        head.extend(h.to_be_bytes());
        head.extend([8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &head);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}
