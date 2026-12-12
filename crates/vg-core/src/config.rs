//! Where the user's files live: each from its environment variable, else
//! the default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`VIGILANTE_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`VIGILANTE_CACHE_DIR`). Always outside the
    /// repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep, persistent local storage
    /// (`VIGILANTE_DATA_DIR`). Never inside the cache, which may be deleted at
    /// any time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let env_path = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let cache_dir = env_path("VIGILANTE_CACHE_DIR").map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path("VIGILANTE_DATA_DIR").map_or_else(|| default_dir("data"), Ok)?;
        Ok(Config { game_dir: env_path("VIGILANTE_GAME_DIR"), cache_dir, data_dir })
    }

    /// Returns `<cache>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn cache_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.cache_dir, sub)
    }

    /// Returns `<data>/<sub>`, creating it, after checking that it is outside the source tree.
    pub fn data_subdir(&self, sub: &str) -> Result<PathBuf> {
        subdir(&self.data_dir, sub)
    }
}

fn subdir(root: &Path, sub: &str) -> Result<PathBuf> {
    let dir = root.join(sub);
    ensure_outside_repo(&dir)?;
    std::fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
    Ok(dir)
}

/// The folder the program lives in, for what it keeps: the folder of the exe, or the one above it when the
/// exe is in a folder called `bin` (the package's layout: `VIgilante\bin\vigilante.exe`, `VIgilante\cache`).
pub fn home_of(exe_dir: &Path) -> PathBuf {
    let in_bin = exe_dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"));
    match exe_dir.parent() {
        Some(parent) if in_bin => parent.to_path_buf(),
        _ => exe_dir.to_path_buf(),
    }
}

/// `<home>/<name>`, beside the program (see [`home_of`]): where the cache and the data go when nothing
/// says otherwise, so a folder that holds the program holds its files too. Before 2.0.0 they were in
/// `%LOCALAPPDATA%\larp\<name>`, then `...\VIgilante\<name>`: such a folder is moved here once (a rename: same
/// drive, nothing copied or deleted) and used where it is when it cannot be moved. Where the program's
/// folder cannot be used (inside the source tree, not writable) it is `%LOCALAPPDATA%\VIgilante\<name>`.
fn default_dir(name: &str) -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("cannot determine a user directory; set VIGILANTE_CACHE_DIR and VIGILANTE_DATA_DIR")?;
    let local = base.join("VIgilante").join(name);
    let older = [local.clone(), base.join("larp").join(name)];
    if let Some(home) = std::env::current_exe().ok().and_then(|e| e.parent().map(home_of)) {
        let beside = home.join(name);
        if ensure_outside_repo(&beside).is_ok() && (beside.is_dir() || std::fs::create_dir_all(&beside).is_ok()) {
            return Ok(settle_legacy_dirs(&beside, &older));
        }
    }
    Ok(settle_legacy_dirs(&local, &older[1..]))
}

/// [`settle_legacy_dir`] over several old folders, the first that is there.
pub fn settle_legacy_dirs(new: &Path, olds: &[PathBuf]) -> PathBuf {
    for old in olds {
        if old.is_dir() && dir_is_empty(new) {
            return settle_legacy_dir(new, old);
        }
    }
    new.to_path_buf()
}

fn dir_is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut d| d.next().is_none()) || !dir.exists()
}

/// `new`, once `old` (the folder of a version before 2.0.0) has been moved to it: only when `old` is
/// there and `new` is not, by a rename (same volume, nothing copied, nothing deleted). If the move fails
/// (the folder is in use, no rights) `old` is returned and used as it is, and the next start tries again.
/// Whichever process asks first moves it; the other finds `new`.
pub fn settle_legacy_dir(new: &Path, old: &Path) -> PathBuf {
    if !old.is_dir() || (new.exists() && !dir_is_empty(new)) {
        return new.to_path_buf();
    }
    // An empty folder made a moment ago to test the place: the move replaces it.
    if new.is_dir() {
        let _ = std::fs::remove_dir(new);
    }
    if let Some(parent) = new.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return old.to_path_buf();
    }
    match std::fs::rename(old, new) {
        Ok(()) => {
            tracing::info!(from = %old.display(), to = %new.display(), "moved the folder to its new name");
            new.to_path_buf()
        }
        // Another process moved it between the check and the rename.
        Err(_) if new.exists() => new.to_path_buf(),
        Err(e) => {
            tracing::warn!(from = %old.display(), error = %e, "could not move the folder to its new name; using it as it is");
            old.to_path_buf()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("larp-config-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_home_is_the_folder_above_bin_else_the_exe_folder() {
        assert_eq!(home_of(Path::new("C:/Games/VIgilante/bin")), PathBuf::from("C:/Games/VIgilante"));
        assert_eq!(home_of(Path::new("C:/Games/VIgilante/BIN")), PathBuf::from("C:/Games/VIgilante"));
        assert_eq!(home_of(Path::new("C:/Tools/vigilante")), PathBuf::from("C:/Tools/vigilante"));
    }

    #[test]
    fn an_empty_new_folder_does_not_stop_the_move_and_the_first_old_folder_that_is_there_wins() {
        let root = temp("empty");
        let (new, a, b) = (root.join("home").join("cache"), root.join("VIgilante").join("cache"), root.join("larp").join("cache"));
        std::fs::create_dir_all(&new).unwrap();
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("x"), b"a").unwrap();
        std::fs::write(b.join("y"), b"b").unwrap();
        assert_eq!(settle_legacy_dirs(&new, &[a.clone(), b.clone()]), new);
        assert!(new.join("x").is_file() && !a.exists() && b.join("y").is_file());
        // Now the new folder has something in it: nothing more moves.
        assert_eq!(settle_legacy_dirs(&new, &[b.clone()]), new);
        assert!(b.join("y").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_old_folder_moves_once_with_its_contents() {
        let root = temp("move");
        let (old, new) = (root.join("larp").join("cache"), root.join("VIgilante").join("cache"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("shaders.bin"), b"x").unwrap();
        assert_eq!(settle_legacy_dir(&new, &old), new);
        assert_eq!(std::fs::read(new.join("shaders.bin")).unwrap(), b"x");
        assert!(!old.exists());
        // Again: nothing to move, the new one is used.
        assert_eq!(settle_legacy_dir(&new, &old), new);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_existing_new_folder_is_never_touched_and_nothing_old_means_new() {
        let root = temp("keep");
        let (old, new) = (root.join("larp").join("data"), root.join("VIgilante").join("data"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(old.join("a"), b"old").unwrap();
        std::fs::write(new.join("b"), b"new").unwrap();
        assert_eq!(settle_legacy_dir(&new, &old), new);
        assert!(old.join("a").is_file() && new.join("b").is_file() && !new.join("a").exists());
        let none = root.join("none");
        assert_eq!(settle_legacy_dir(&none.join("new"), &none.join("old")), none.join("new"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
