//! One tracing setup for every binary.
//!
//! Filter with `VIGILANTE_LOG` (falls back to `RUST_LOG`), e.g.
//! `VIGILANTE_LOG=vg_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `VIGILANTE_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `VIGILANTE_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `vg`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,vg=debug"
} else {
    "info"
};

/// A filter written for the old crate names (`larp_gpu=debug`, `larp=trace`) still works: the crates are
/// `vg_*` now, and a profile or a habit that names `larp_*` would otherwise silently match nothing.
fn legacy_targets(filter: &str) -> String {
    let mut out = String::with_capacity(filter.len());
    let mut rest = filter;
    while let Some(at) = rest.find("larp") {
        let (before, after) = rest.split_at(at);
        out.push_str(before);
        let boundary = before.chars().next_back().is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        let tail = &after[4..];
        if boundary && (tail.is_empty() || tail.starts_with('_') || tail.starts_with('=') || tail.starts_with(',')) {
            out.push_str("vg");
        } else {
            out.push_str("larp");
        }
        rest = tail;
    }
    out.push_str(rest);
    out
}

pub fn init() {
    let filter = std::env::var("VIGILANTE_LOG")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|v| EnvFilter::try_new(legacy_targets(&v)).ok())
        .unwrap_or_else(|| EnvFilter::new(DEFAULT));
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(std::io::stderr),
        )
        // The profile file (`start_profile_file`): the same lines, without colour, written only
        // once the file is open.
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_ansi(false)
                .with_writer(|| ProfileSink),
        )
        .try_init();
}

/// The open profile file, if any.
static PROFILE: std::sync::Mutex<Option<std::fs::File>> = std::sync::Mutex::new(None);

/// What the profile layer writes to: the profile file while there is one, nothing before.
struct ProfileSink;

impl std::io::Write for ProfileSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match PROFILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            Some(file) => file.write(buf),
            None => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match PROFILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
            Some(file) => file.flush(),
            None => Ok(()),
        }
    }
}

/// Starts the profile file for a run of the title: every log line (the frame line with its fps
/// and the milliseconds of preparing, copying and GPU time, the card's time by what ran, the
/// pipeline, memory and compile reports) goes to `vigilante-profile-<UTC date and time>.log` in the
/// `logs` folder (`VIGILANTE_LOGS_DIR`, which the launcher sets to the VIgilante home's `logs`; else
/// `logs` beside the running binary; made on first use), so it can be sent as it is. The card's time by what ran
/// (`VIGILANTE_CARD_TIMES`) costs frame time (timestamps on every list, every Sleep call of the title
/// wrapped), so it is switched on only by `VIGILANTE_PROFILE_LOG=full` or by setting `VIGILANTE_CARD_TIMES`
/// itself. Returns the file's path.
///
/// `VIGILANTE_PROFILE_LOG=0` turns it off, `full` adds the card's time by what ran. If the binary's folder cannot be written the file is made
/// in the current folder instead. Call once, before the title starts, from a single thread.
pub fn start_profile_file() -> Option<std::path::PathBuf> {
    if std::env::var("VIGILANTE_PROFILE_LOG").is_ok_and(|v| v.trim() == "0") {
        return None;
    }
    // The launcher names the log itself (`VIGILANTE_PROFILE_LOG_NAME`) so the record of the profile it
    // started with is kept under the same name; anything but a plain log name is ignored.
    let name = std::env::var("VIGILANTE_PROFILE_LOG_NAME").ok().filter(|n| is_log_name(n)).unwrap_or_else(|| format!("vigilante-profile-{}.log", utc_stamp(std::time::SystemTime::now())));
    let exe_dir = std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf));
    let wanted = std::env::var_os("VIGILANTE_LOGS_DIR").filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    let (path, file) = profile_dirs(wanted, exe_dir, std::env::current_dir().ok())
        .into_iter()
        .map(|dir| dir.join(&name))
        .find_map(|path| {
            // The `logs` folder is made on first use; a folder that cannot be made is passed over.
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            std::fs::File::create(&path).ok().map(|file| (path, file))
        })?;
    if std::env::var_os("VIGILANTE_CARD_TIMES").is_none() && std::env::var("VIGILANTE_PROFILE_LOG").is_ok_and(|v| v.trim().eq_ignore_ascii_case("full")) {
        // SAFETY: called once at the start of a run, before the title's threads exist.
        unsafe { std::env::set_var("VIGILANTE_CARD_TIMES", "1") };
    }
    *PROFILE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(file);
    tracing::info!(
        file = %path.display(),
        build = env!("CARGO_PKG_VERSION"),
        card_times = std::env::var("VIGILANTE_CARD_TIMES").unwrap_or_default(),
        "profile: this run's log is written to the file (VIGILANTE_PROFILE_LOG=0 turns it off)"
    );
    Some(path)
}

/// What `migrate_old_logs` did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Migrated {
    /// Files moved into the logs folder under their new name.
    pub moved: usize,
    /// Files left where they are: the new name was taken, or the file could not be moved (open).
    pub left: usize,
}

/// The name a log of the old `larp-` naming has now (`vigilante-` instead), or none for a file that
/// is not such a log (`larp-<something>.log`, the logs of every earlier version).
pub fn new_log_name(old: &str) -> Option<String> {
    let rest = old.strip_prefix("larp-")?;
    (rest.len() > ".log".len() && rest.ends_with(".log")).then(|| format!("vigilante-{rest}"))
}

/// Moves the `larp-*.log` files that lie directly in `from` into `logs` as `vigilante-*.log`. A move,
/// never a copy or a delete: a file whose new name exists in `logs`, or that cannot be renamed
/// (still open), stays and is counted in `left`. Nothing is ever overwritten. Run again, it finds
/// nothing more to move. `logs` is made only when there is something to move.
pub fn migrate_old_logs(from: &std::path::Path, logs: &std::path::Path) -> Migrated {
    let mut done = Migrated::default();
    let Ok(entries) = std::fs::read_dir(from) else { return done };
    let mut old: Vec<(std::path::PathBuf, String)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| new_log_name(&e.file_name().to_string_lossy()).map(|new| (e.path(), new)))
        .collect();
    old.sort();
    for (path, new) in old {
        let target = logs.join(&new);
        if target.exists() || std::fs::create_dir_all(logs).is_err() || std::fs::rename(&path, &target).is_err() {
            done.left += 1;
        } else {
            done.moved += 1;
        }
    }
    done
}

/// The folders a profile file is tried in, in order: the folder named by `VIGILANTE_LOGS_DIR`; the `logs`
/// folder beside the binary; the binary's own folder and the current folder's `logs`, if neither
/// of those can be made or written.
fn profile_dirs(wanted: Option<std::path::PathBuf>, exe_dir: Option<std::path::PathBuf>, cwd: Option<std::path::PathBuf>) -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    dirs.extend(wanted);
    dirs.extend(exe_dir.iter().map(|d| d.join("logs")));
    dirs.extend(exe_dir);
    dirs.extend(cwd.iter().map(|d| d.join("logs")));
    dirs.extend(cwd);
    dirs
}

/// `YYYYMMDD-HHMMSS` in UTC.
/// A name the launcher may give the profile log: `vigilante-profile-`, digits and dashes, `.log`.
fn is_log_name(n: &str) -> bool {
    n.strip_prefix("vigilante-profile-")
        .and_then(|r| r.strip_suffix(".log"))
        .is_some_and(|stamp| !stamp.is_empty() && stamp.len() <= 24 && stamp.bytes().all(|b| b.is_ascii_digit() || b == b'-'))
}

fn utc_stamp(at: std::time::SystemTime) -> String {
    let secs = at.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}{month:02}{day:02}-{:02}{:02}{:02}", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::{is_log_name, legacy_targets, migrate_old_logs, new_log_name, profile_dirs, utc_stamp, Migrated};

    #[test]
    fn a_filter_with_the_old_crate_names_is_read_with_the_new_ones() {
        assert_eq!(legacy_targets("larp_gpu=debug,info"), "vg_gpu=debug,info");
        assert_eq!(legacy_targets("larp=trace"), "vg=trace");
        assert_eq!(legacy_targets("info,larp_loader=trace,larp_hle::x=warn"), "info,vg_loader=trace,vg_hle::x=warn");
        assert_eq!(legacy_targets("vg_gpu=debug,info"), "vg_gpu=debug,info");
        assert_eq!(legacy_targets("xlarp_gpu=debug"), "xlarp_gpu=debug");
        assert_eq!(legacy_targets("info"), "info");
    }

    #[test]
    fn only_a_plain_profile_log_name_is_taken_from_the_launcher() {
        assert!(is_log_name("vigilante-profile-20261209-171514.log"));
        for bad in ["", "vigilante-profile-.log", "..\\x.log", "vigilante-profile-1/2.log", "other-20261209.log", "vigilante-profile-2026.txt", "vigilante-profile-12345678901234567890123456.log"] {
            assert!(!is_log_name(bad), "{bad}");
        }
    }

    #[test]
    fn old_log_names_become_vigilante_names() {
        assert_eq!(new_log_name("larp-profile-20261206-014551.log").as_deref(), Some("vigilante-profile-20261206-014551.log"));
        assert_eq!(new_log_name("larp-x.log").as_deref(), Some("vigilante-x.log"));
        assert_eq!(new_log_name("larp-.log"), None);
        assert_eq!(new_log_name("larp-logs-1.zip"), None);
        assert_eq!(new_log_name("vigilante-profile-1.log"), None);
        assert_eq!(new_log_name("play.log"), None);
        assert_eq!(new_log_name("larp.exe"), None);
    }

    #[test]
    fn old_logs_are_moved_once_and_never_overwritten() {
        let root = std::env::temp_dir().join(format!("vigilante-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, logs) = (root.join("home"), root.join("home").join("logs"));
        std::fs::create_dir_all(&from).unwrap();
        for (name, text) in [("larp-profile-1.log", "one"), ("larp-profile-2.log", "two"), ("larp-logs-9.zip", "z"), ("larp.exe", "x"), ("play.log", "p")] {
            std::fs::write(from.join(name), text).unwrap();
        }
        // The logs folder does not exist yet and is made; one new name is already taken.
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("vigilante-profile-2.log"), "kept").unwrap();
        assert_eq!(migrate_old_logs(&from, &logs), Migrated { moved: 1, left: 1 });
        assert_eq!(std::fs::read_to_string(logs.join("vigilante-profile-1.log")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(logs.join("vigilante-profile-2.log")).unwrap(), "kept");
        // The one that was not moved is still where it was, with its text; the others are untouched.
        assert_eq!(std::fs::read_to_string(from.join("larp-profile-2.log")).unwrap(), "two");
        assert!(!from.join("larp-profile-1.log").exists());
        for name in ["larp-logs-9.zip", "larp.exe", "play.log"] {
            assert!(from.join(name).exists(), "{name}");
        }
        // Again: the same file is left, nothing else to move, nothing overwritten.
        assert_eq!(migrate_old_logs(&from, &logs), Migrated { moved: 0, left: 1 });
        assert_eq!(std::fs::read_to_string(logs.join("vigilante-profile-2.log")).unwrap(), "kept");
        // A folder with nothing to move does not make the logs folder.
        let (empty, never) = (root.join("empty"), root.join("empty").join("logs"));
        std::fs::create_dir_all(&empty).unwrap();
        assert_eq!(migrate_old_logs(&empty, &never), Migrated::default());
        assert!(!never.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn the_profile_file_goes_to_a_logs_folder_first() {
        let p = |s: &str| Some(PathBuf::from(s));
        let dirs = profile_dirs(p("H/logs"), p("B"), p("C"));
        assert_eq!(dirs, [PathBuf::from("H/logs"), PathBuf::from("B").join("logs"), PathBuf::from("B"), PathBuf::from("C").join("logs"), PathBuf::from("C")]);
        let dirs = profile_dirs(None, p("B"), None);
        assert_eq!(dirs, [PathBuf::from("B").join("logs"), PathBuf::from("B")]);
        assert!(profile_dirs(None, None, None).is_empty());
    }

    #[test]
    fn the_stamp_is_the_utc_date_and_time() {
        assert_eq!(utc_stamp(UNIX_EPOCH), "19700101-000000");
        assert_eq!(utc_stamp(UNIX_EPOCH + Duration::from_secs(951_782_400 + 3_723)), "20000229-010203");
        assert_eq!(utc_stamp(UNIX_EPOCH + Duration::from_secs(1_767_225_599)), "20251231-235959");
    }
}
