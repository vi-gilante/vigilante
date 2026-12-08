//! Which folder of replacement shaders a card uses. The launcher (what to download) and the game
//! (what to read) both ask here, so they agree.
//!
//! `shader-replace-nvidia` is for NVIDIA and Intel, `shader-replace-amd` for AMD. The one folder of
//! releases up to 2.2.0, `shader-replace`, still counts: for AMD when it holds [`AMD_MARK`], for the
//! other cards when it does not.

use std::path::{Path, PathBuf};

pub const NVIDIA: &str = "shader-replace-nvidia";
pub const AMD: &str = "shader-replace-amd";
pub const OLD: &str = "shader-replace";
/// Marks a `shader-replace` folder (of 2.2.0) as the AMD one.
pub const AMD_MARK: &str = "amd.txt";
/// Holds a package's revision, a number. A folder without it is revision 1.
pub const REVISION_FILE: &str = "revision.txt";

/// The oldest package revision this build accepts without offering a new download. Raise one when its
/// published zip changes, and put the same number in that zip's [`REVISION_FILE`].
pub const NVIDIA_REVISION: u32 = 2;
pub const AMD_REVISION: u32 = 1;

/// The folder a package for this card goes in.
pub fn name(amd: bool) -> &'static str {
    if amd { AMD } else { NVIDIA }
}

/// How good a folder is for a card, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum State {
    /// This card's, whole and new enough.
    Current,
    /// This card's and whole, but an older revision: usable, a new one can be downloaded.
    Outdated,
    /// Another card's, or with files missing: used only when there is nothing else.
    Unfit,
}

pub fn revision(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join(REVISION_FILE)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(1)
}

/// Whether a package folder is whole: every file its `manifest.txt` lists is there. A folder with no
/// manifest (the one of the full release package, or of a build tree) counts when it holds compiled shaders.
pub fn complete(dir: &Path) -> bool {
    match std::fs::read_to_string(dir.join("manifest.txt")) {
        Ok(list) => list.lines().map(str::trim).filter(|l| !l.is_empty()).all(|f| std::fs::metadata(dir.join(f)).is_ok_and(|m| m.len() > 0)),
        Err(_) => std::fs::read_dir(dir).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x == "dxil"))),
    }
}

fn state(dir: &Path, name: &str, amd: bool) -> State {
    let this_cards = if name == OLD { dir.join(AMD_MARK).is_file() == amd } else { name == self::name(amd) };
    if !this_cards || !complete(dir) {
        State::Unfit
    } else if revision(dir) < if amd { AMD_REVISION } else { NVIDIA_REVISION } {
        State::Outdated
    } else {
        State::Current
    }
}

/// The best folder for the card among those in `places`; of equally good ones, the first place's.
pub fn find(places: &[PathBuf], amd: bool) -> Option<(PathBuf, State)> {
    places
        .iter()
        .flat_map(|place| [name(amd), OLD, name(!amd)].map(|n| (place.join(n), n)))
        .filter(|(dir, _)| dir.is_dir())
        .map(|(dir, n)| {
            let state = state(&dir, n, amd);
            (dir, state)
        })
        .min_by_key(|(_, state)| *state)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package(dir: &Path) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("a.compute.dxil"), b"x").unwrap();
        std::fs::write(dir.join("manifest.txt"), b"a.compute.dxil\n").unwrap();
        std::fs::write(dir.join(REVISION_FILE), format!("{}\n", NVIDIA_REVISION.max(AMD_REVISION))).unwrap();
    }

    fn root(test: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("vig-folders-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    #[test]
    fn each_card_gets_its_own_folder() {
        let root = root("own");
        let places = [root.clone()];
        package(&root.join(NVIDIA));
        package(&root.join(AMD));
        assert_eq!(find(&places, false), Some((root.join(NVIDIA), State::Current)));
        assert_eq!(find(&places, true), Some((root.join(AMD), State::Current)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_old_folder_counts_for_the_card_it_was_made_for() {
        let root = root("old");
        let places = [root.clone()];
        package(&root.join(OLD));
        assert_eq!(find(&places, false), Some((root.join(OLD), State::Current)));
        assert_eq!(find(&places, true), Some((root.join(OLD), State::Unfit)));
        std::fs::write(root.join(OLD).join(AMD_MARK), b"AMD\n").unwrap();
        assert_eq!(find(&places, true), Some((root.join(OLD), State::Current)));
        assert_eq!(find(&places, false), Some((root.join(OLD), State::Unfit)));
        // After a change of card the new card's folder wins over the old one left behind.
        package(&root.join(NVIDIA));
        assert_eq!(find(&places, false), Some((root.join(NVIDIA), State::Current)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_whole_folder_further_off_beats_a_broken_one() {
        let root = root("broken");
        let (near, far) = (root.join("near"), root.join("far"));
        package(&near.join(NVIDIA));
        std::fs::remove_file(near.join(NVIDIA).join("a.compute.dxil")).unwrap();
        let places = [near.clone(), far.clone()];
        assert_eq!(find(&places, false), Some((near.join(NVIDIA), State::Unfit)));
        package(&far.join(OLD));
        assert_eq!(find(&places, false), Some((far.join(OLD), State::Current)));
        assert_eq!(find(&[root.join("none")], false), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The pack 2.2.1 installed has no revision file: still read by the game, and offered anew.
    #[test]
    fn the_2_2_1_nvidia_pack_is_outdated() {
        let root = root("2-2-1");
        package(&root.join(NVIDIA));
        std::fs::remove_file(root.join(NVIDIA).join(REVISION_FILE)).unwrap();
        assert_eq!(find(std::slice::from_ref(&root), false), Some((root.join(NVIDIA), State::Outdated)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_folder_without_a_revision_file_is_revision_one() {
        let root = root("rev");
        package(&root);
        std::fs::remove_file(root.join(REVISION_FILE)).unwrap();
        assert_eq!(revision(&root), 1);
        std::fs::write(root.join(REVISION_FILE), b"3\n").unwrap();
        assert_eq!(revision(&root), 3);
        let _ = std::fs::remove_dir_all(&root);
    }
}
