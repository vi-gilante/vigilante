//! Where the user's files live: each from its environment variable, else
//! the default.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::policy::ensure_outside_repo;

#[derive(Debug, Default, Clone)]
pub struct Config {
    /// The user's dump of the title (`LARP_GAME_DIR`).
    pub game_dir: Option<PathBuf>,
    /// Root for all derived data (`LARP_CACHE_DIR`). Always outside the
    /// repository.
    pub cache_dir: PathBuf,
    /// What titles write and must keep, persistent local storage
    /// (`LARP_DATA_DIR`). Never inside the cache, which may be deleted at
    /// any time.
    pub data_dir: PathBuf,
}

impl Config {
    /// Loads configuration from the environment.
    pub fn load() -> Result<Self> {
        let env_path = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        let cache_dir = env_path("LARP_CACHE_DIR").map_or_else(|| default_dir("cache"), Ok)?;
        let data_dir = env_path("LARP_DATA_DIR").map_or_else(|| default_dir("data"), Ok)?;
        Ok(Config { game_dir: env_path("LARP_GAME_DIR"), cache_dir, data_dir })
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

/// `%LOCALAPPDATA%/VIgilante/<name>` (elsewhere the XDG or home cache). Before 2.0.0 it was `.../larp/<name>`:
/// that folder is moved to the new one the first time, and used as it is if it cannot be moved.
fn default_dir(name: &str) -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CACHE_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .context("cannot determine a user directory; set LARP_CACHE_DIR and LARP_DATA_DIR")?;
    Ok(settle_legacy_dir(&base.join("VIgilante").join(name), &base.join("larp").join(name)))
}

/// `new`, once `old` (the folder of a version before 2.0.0) has been moved to it: only when `old` is
/// there and `new` is not, by a rename (same volume, nothing copied, nothing deleted). If the move fails
/// (the folder is in use, no rights) `old` is returned and used as it is, and the next start tries again.
/// Whichever process asks first moves it; the other finds `new`.
pub fn settle_legacy_dir(new: &Path, old: &Path) -> PathBuf {
    if new.exists() || !old.is_dir() {
        return new.to_path_buf();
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
