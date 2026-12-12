//! The live frame stream (`VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME=1`, the launcher's
//! "Debug: live frame stream log"): one CSV line per presented frame, written as the
//! run goes and flushed several times a second, so a run can be watched while it is
//! played (`Get-Content -Wait frames-live.csv`) and every hitch read against what ran
//! around it. Off by default; nothing is opened or measured then.
//!
//! The file is `VIGILANTE_LIVE_FRAME_FILE`, else `frames-live.csv` beside the executable
//! (the launcher sets it to its `logs` folder), made new at each start. Columns:
//!
//! - `t_ms`: time since the first frame; `frame`: the frame's number.
//! - `interval_ms`: time since the frame before was presented; `slow`: 1 from 25 ms.
//! - `draws`: draws and dispatches of the frame.
//! - `making`: pipelines being made at the present; `compiles`: driver compiles running.
//! - `submit_ms`, `gpu_wait_ms`: the CPU preparing submissions and waiting for the GPU,
//!   `prep_ms`: title memory copies, `back_ms`: copy-back of shader-written ranges, all
//!   as this frame's share since the frame before (a second's reset can lose one).
//! - `free_mb`, `working_mb`, `private_mb`: the PC's free memory and the process's,
//!   sampled four times a second (`working` far under `private` means paged out).

use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// What one present adds to the line.
pub(crate) struct Frame {
    pub interval_us: u32,
    pub draws: u64,
    pub making: u64,
    /// Running totals the meter resets each second: submit, GPU wait, prepare, copy-back (µs).
    pub totals: [u64; 4],
}

struct Stream {
    out: std::io::BufWriter<std::fs::File>,
    started: Instant,
    flushed: Instant,
    number: u64,
    last: [u64; 4],
    sampled: Option<Instant>,
    memory: (u64, u64, u64),
    compiles: usize,
}

static STREAM: Mutex<Option<Stream>> = Mutex::new(None);
static OPENED: AtomicU64 = AtomicU64::new(0);

/// Whether the stream is asked for (the environment is read once).
pub(crate) fn wanted() -> bool {
    static ON: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| {
        std::env::var("VIGILANTE_DEBUG_LIVE_STREAM_LOG_FRAME").is_ok_and(|v| !matches!(v.trim(), "" | "0"))
    });
    *ON
}

fn open() -> Option<Stream> {
    let path = std::env::var_os("VIGILANTE_LIVE_FRAME_FILE")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("frames-live.csv"))))?;
    let file = std::fs::File::create(&path).ok()?;
    tracing::info!(file = %path.display(), "live frame stream: one line per frame is written to this file");
    let mut out = std::io::BufWriter::new(file);
    let _ = writeln!(
        out,
        "t_ms,frame,interval_ms,slow,draws,making,compiles,submit_ms,gpu_wait_ms,prep_ms,back_ms,free_mb,working_mb,private_mb"
    );
    let now = Instant::now();
    Some(Stream { out, started: now, flushed: now, number: 0, last: [0; 4], sampled: None, memory: (0, 0, 0), compiles: 0 })
}

/// Writes the line of a presented frame (nothing when the stream is off).
pub(crate) fn record(f: &Frame) {
    if !wanted() {
        return;
    }
    let mut guard = STREAM.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        if OPENED.fetch_add(1, Ordering::Relaxed) > 0 {
            return;
        }
        *guard = open();
    }
    let Some(s) = guard.as_mut() else { return };
    s.number += 1;
    if s.sampled.is_none_or(|t| t.elapsed() >= Duration::from_millis(250)) {
        s.sampled = Some(Instant::now());
        let (compiles, free, working, private) = crate::compilemem::live_sample();
        s.compiles = compiles;
        s.memory = (free, working, private);
    }
    // A counter the meter reset since the last frame starts again from 0.
    let mut share = |i: usize| {
        let now = f.totals[i];
        let d = if now >= s.last[i] { now - s.last[i] } else { now };
        s.last[i] = now;
        d as f64 / 1e3
    };
    let (submit, gpu, prep, back) = (share(0), share(1), share(2), share(3));
    let ms = f64::from(f.interval_us) / 1e3;
    let _ = writeln!(
        s.out,
        "{},{},{:.2},{},{},{},{},{:.2},{:.2},{:.2},{:.2},{},{},{}",
        s.started.elapsed().as_millis(),
        s.number,
        ms,
        u8::from(ms >= 25.0),
        f.draws,
        f.making,
        s.compiles,
        submit,
        gpu,
        prep,
        back,
        s.memory.0,
        s.memory.1,
        s.memory.2,
    );
    if s.flushed.elapsed() >= Duration::from_millis(200) || ms >= 25.0 {
        s.flushed = Instant::now();
        let _ = s.out.flush();
    }
}
