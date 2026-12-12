//! `vigilante shaders migrate ...`: the command line of [`crate::archive_migrate`].

use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};

use crate::archive_migrate::{self as mig, Checks, Kind, Options};

#[derive(Args)]
pub struct Common {
    /// The cache folder (default: `VIGILANTE_CACHE_DIR`, else the usual one).
    #[arg(long, value_name = "DIR")]
    pub cache: Option<PathBuf>,
    /// The folder the archives are in or go to (default: `<cache>/archive`).
    #[arg(long, value_name = "DIR")]
    pub out: Option<PathBuf>,
    /// Do it. Without this, say what would be done and write nothing.
    #[arg(long)]
    pub apply: bool,
    /// The (default) dry run, spelled out.
    #[arg(long, conflicts_with = "apply")]
    pub dry_run: bool,
    /// Worker threads (default: up to 8).
    #[arg(long)]
    pub jobs: Option<usize>,
    /// Go on although another vigilante.exe is running.
    #[arg(long)]
    pub even_if_running: bool,
    /// Read back every entry written (default: every 32nd, plus the index of all).
    #[arg(long)]
    pub verify_all: bool,
}

#[derive(Subcommand)]
pub enum MigrateAction {
    /// Build ONE archive per loose store (the shaders, each folder of pipeline blobs) from the cache's
    /// loose files. The loose files are only read, never changed or deleted. Dry run unless `--apply`.
    Create {
        #[command(flatten)]
        common: Common,
        /// The version the new entries are tagged with (default: this build's). Loose files carry no
        /// version: their names hash it, so a file of an older build cannot be told from one of this.
        #[arg(long, value_name = "VERSION")]
        tag: Option<String>,
        /// Only loose files last written on or after this date (YYYY-MM-DD): the way to leave out
        /// what older builds made.
        #[arg(long, value_name = "DATE")]
        modified_since: Option<String>,
        /// Only `shaders` or only `blobs`.
        #[arg(long, value_name = "KIND")]
        only: Option<String>,
        /// At most this many entries per archive (to try the tool on a part of a cache).
        #[arg(long)]
        limit: Option<u64>,
    },
    /// Add the entries of an existing archive (from an older build, or another machine) to this cache's
    /// archive of the same name, skipping what is there. Takes only entries tagged with an accepted
    /// version (this build's unless `--from-version` says more). Dry run unless `--apply`.
    Import {
        /// The archive: a folder holding it, or its `.vad` / `.vai` file.
        source: PathBuf,
        #[command(flatten)]
        common: Common,
        /// The archive's name when the folder holds several.
        #[arg(long)]
        name: Option<String>,
        /// Versions whose entries to take (repeat for more). Default: this build's.
        #[arg(long = "from-version", value_name = "VERSION")]
        from_version: Vec<String>,
        /// Take every entry whatever its tags (the key still has to fit a build to be served).
        #[arg(long)]
        any_version: bool,
        /// The version this build is (default: this build's).
        #[arg(long, value_name = "VERSION")]
        tag: Option<String>,
    },
    /// Read every entry of an archive and check it. Exit code 1 if anything is damaged.
    Verify {
        /// Archives: folders holding one, or `.vad` / `.vai` files.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        #[arg(long)]
        name: Option<String>,
    },
    /// What an archive holds (from its index; no payload is read).
    List {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
    },
}

static CANCEL: AtomicBool = AtomicBool::new(false);

/// Ctrl-C and closing the console stop the work at the next entry; what is written stays and a new run resumes.
fn on_interrupt() {
    #[cfg(windows)]
    {
        unsafe extern "system" fn handler(_: u32) -> i32 {
            CANCEL.store(true, Relaxed);
            1
        }
        // SAFETY: registers a handler that only stores to an atomic.
        unsafe { windows_sys::Win32::System::Console::SetConsoleCtrlHandler(Some(handler), 1) };
    }
}

fn say(line: &str) {
    println!("{line}");
    let _ = std::io::stdout().flush();
    if !line.starts_with("migrating ") && !line.starts_with("verifying ") {
        tracing::info!("migrate: {line}");
    }
}

fn paths(common: &Common) -> Result<(PathBuf, PathBuf)> {
    let cache = match &common.cache {
        Some(c) => c.clone(),
        None => vg_core::Config::load()?.cache_dir,
    };
    let out = common.out.clone().unwrap_or_else(|| cache.join(mig::ARCHIVE_DIR));
    Ok((cache, out))
}

fn options(common: &Common, out: PathBuf, tag: Option<String>) -> Options {
    let mut o = Options::new(out);
    o.apply = common.apply;
    o.even_if_running = common.even_if_running;
    o.verify_all = common.verify_all;
    if let Some(j) = common.jobs {
        o.jobs = j.clamp(1, 64);
    }
    if let Some(t) = tag {
        o.tag = t;
    }
    o
}

fn print_summary(r: &mig::Report) {
    for g in &r.groups {
        let skipped = g.skips.total();
        say(&format!(
            "  {:<44} offered {:>8} ({:>9})  already {:>8}  {} {:>8} ({:>9})  retagged {}  skipped {}  {}",
            g.name,
            g.offered,
            mig::human_bytes(g.offered_bytes),
            g.already,
            if r.dry_run { "would add" } else { "added" },
            g.migrated,
            mig::human_bytes(g.migrated_bytes),
            g.retagged,
            skipped,
            g.outcome
        ));
    }
    let (offered, migrated, already, skipped) = r.totals();
    say(&format!(
        "summary: {} {offered} entries offered, {already} already there, {migrated} {}, {skipped} skipped, in {}{}",
        if r.dry_run { "dry run:" } else { "done:" },
        if r.dry_run { "to add" } else { "added" },
        mig::human_secs(r.seconds),
        if r.cancelled { " (STOPPED: run again to continue)" } else { "" }
    ));
    say(&format!("result offered={offered} added={migrated} already={already} skipped={skipped}"));
    if r.dry_run {
        if r.estimate_migrate_s > 0.0 {
            say(&format!("estimate: migrating takes about {}", mig::human_secs(r.estimate_migrate_s)));
        }
        if r.estimate_rebuild_s > 0.0 {
            say(&format!(
                "estimate: translating and compiling the same again takes the order of {} (assumed rates, not measured on this PC)",
                mig::human_secs(r.estimate_rebuild_s)
            ));
        }
        for n in &r.notes {
            say(&format!("note: {n}"));
        }
        say("nothing was written (dry run). Add --apply to do it.");
    }
}

pub fn run(action: MigrateAction) -> Result<()> {
    on_interrupt();
    match action {
        MigrateAction::Create { common, tag, modified_since, only, limit } => {
            let (cache, out) = paths(&common)?;
            let mut o = options(&common, out, tag);
            o.limit = limit;
            o.modified_since = match modified_since {
                Some(d) => Some(mig::parse_date(&d).with_context(|| format!("--modified-since wants YYYY-MM-DD, not {d:?}"))?),
                None => None,
            };
            o.only = match only.as_deref() {
                None => None,
                Some("shaders") => Some(Kind::Shaders),
                Some("blobs") => Some(Kind::Blobs),
                Some(other) => bail!("--only is shaders or blobs, not {other:?}"),
            };
            let report = mig::create(&cache, &o, &Checks::real(), &CANCEL, &mut say)?;
            print_summary(&report);
            Ok(())
        }
        MigrateAction::Import { source, common, name, from_version, any_version, tag } => {
            let (_, out) = paths(&common)?;
            let o = options(&common, out, tag);
            let report = mig::import(&source, name.as_deref(), &from_version, any_version, &o, &CANCEL, &mut say)?;
            print_summary(&report);
            Ok(())
        }
        MigrateAction::Verify { paths, name } => {
            let mut bad = false;
            for p in &paths {
                let v = mig::verify(p, name.as_deref(), &CANCEL, &mut say)?;
                say(&format!(
                    "{}: {} entries, {} checked ({}), {} damaged{}{}",
                    p.display(),
                    v.entries,
                    v.checked,
                    mig::human_bytes(v.bytes),
                    v.damaged,
                    if v.torn_index_bytes + v.torn_data_bytes > 0 { format!(", torn tail ({} index, {} data bytes: the next writer cuts it)", v.torn_index_bytes, v.torn_data_bytes) } else { String::new() },
                    if v.stopped { ", STOPPED" } else { "" }
                ));
                bad |= !v.ok();
            }
            if bad {
                bail!("verification failed: see the lines above");
            }
            say("summary: all entries read back whole");
            Ok(())
        }
        MigrateAction::List { path, name } => {
            for line in mig::describe(&path, name.as_deref())? {
                say(&line);
            }
            Ok(())
        }
    }
}
