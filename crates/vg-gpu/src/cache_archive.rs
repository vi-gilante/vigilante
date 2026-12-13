//! The packed cache (`vg_pipeline::archive`): the switch, how the caches open their
//! archives, and the profile log's line for them.
//!
//! `VIGILANTE_CACHE_ARCHIVE=1`, off by default. On, the
//! translated shaders (`shader_cache`) and the pipeline blobs (`pipeline::blobs`) are kept
//! in archives under `<cache>/archive/` and the loose files under `<cache>/shaders` and
//! `<cache>/pipelines/blobs*` are neither read nor written. The old files are not imported.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use vg_pipeline::archive::{Archive, Gauges, Stats};

/// This build's launcher version: the tag its entries carry.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whether the caches are kept in archives (`VIGILANTE_CACHE_ARCHIVE`).
pub fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("VIGILANTE_CACHE_ARCHIVE").is_ok_and(|v| {
            let v = v.trim().to_ascii_lowercase();
            !(v.is_empty() || matches!(v.as_str(), "0" | "off" | "false" | "no"))
        })
    })
}

/// Opens the archive `name` in `dir`, or says why not (the cache is then not kept).
pub(crate) fn open(dir: &Path, name: &str) -> Option<Archive> {
    match Archive::open(dir, name, VERSION) {
        Ok(archive) => {
            let g = archive.gauges();
            tracing::info!(
                archive = name,
                version = VERSION,
                entries = g.entries,
                data_mb = format_args!("{:.1}", g.data_bytes as f64 / 1e6),
                index_mb = format_args!("{:.1}", g.index_bytes as f64 / 1e6),
                dead_mb = format_args!("{:.1}", g.garbage_bytes as f64 / 1e6),
                versions = g.versions,
                startup_ms = g.startup_ms,
                "cache archive: opened (VIGILANTE_CACHE_ARCHIVE): the loose cache files are not read or written"
            );
            Some(archive)
        }
        Err(e) => {
            tracing::warn!(archive = name, error = format_args!("{e:#}"), "cache archive: cannot be used, this cache is not kept this run");
            None
        }
    }
}

struct Open {
    label: &'static str,
    archive: &'static Archive,
    last: Stats,
}

static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());
static ANY: AtomicBool = AtomicBool::new(false);

/// Lists an open archive in the profile log's line.
pub(crate) fn register(label: &'static str, archive: &'static Archive) {
    OPEN.lock().unwrap_or_else(|e| e.into_inner()).push(Open { label, archive, last: archive.stats() });
    ANY.store(true, Relaxed);
}

/// Waits (at most `max_wait`) for the archives' writers to finish what is queued.
pub(crate) fn flush(max_wait: std::time::Duration) {
    if !ANY.load(Relaxed) {
        return;
    }
    for open in OPEN.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        open.archive.flush(max_wait);
    }
}

/// One figure of an interval, per frame of the same interval.
fn per_frame(n: u64, frames: f64) -> f64 {
    n as f64 / frames
}

/// The interval's line: each archive's counts since the last line, divided by the frames of
/// that same interval (`frames`), the raw counts beside them, and the sizes now.
pub(crate) fn report(frames: f64) {
    if !ANY.load(Relaxed) || frames <= 0.0 {
        return;
    }
    let mut parts = Vec::new();
    for open in OPEN.lock().unwrap_or_else(|e| e.into_inner()).iter_mut() {
        let now = open.archive.stats();
        let d = now.since(open.last);
        open.last = now;
        let g: Gauges = open.archive.gauges();
        let mb = |b: u64| b as f64 / 1e6;
        let ms = |us: u64| us as f64 / 1e3;
        parts.push(format!(
            "{label}: per frame hits {:.3} misses {:.3} (damaged {:.3}, untagged {:.3}) tags added {:.3}, read {:.4} MB in {:.4} ms, \
             wrote {:.3} entries {:.4} MB in {:.4} ms of writer time, lock wait {:.4} ms; raw this interval: {} hits, {} misses, \
             {} read bytes, {} entries written, {} write failures, {} lock timeouts; now: {} entries, data {:.1} MB, index {:.1} MB, \
             dead {:.1} MB, {} queued, {} versions, opened in {} ms, {} torn tails cut",
            per_frame(d.hits, frames),
            per_frame(d.misses, frames),
            per_frame(d.damaged, frames),
            per_frame(d.untagged, frames),
            per_frame(d.adopted, frames),
            mb(d.bytes_read) / frames,
            ms(d.read_us) / frames,
            per_frame(d.written, frames),
            mb(d.written_bytes) / frames,
            ms(d.write_us) / frames,
            ms(d.lock_wait_us) / frames,
            d.hits,
            d.misses,
            d.bytes_read,
            d.written,
            d.write_failed,
            d.lock_timeouts,
            g.entries,
            mb(g.data_bytes),
            mb(g.index_bytes),
            mb(g.garbage_bytes),
            g.queue_now,
            g.versions,
            g.startup_ms,
            now.torn_cut,
            label = open.label,
        ));
    }
    tracing::info!("cache archive, per frame of the last {frames:.0} frames (writer time is on its own thread, not a frame's): {}", parts.join(" | "));
}
