# Making a release (maintainer)

Publishing needs the owner's own word, each time.

1. Branch `release/<version>` from what is to ship. Set the version in `Cargo.toml`
   (`cargo update --workspace --offline` for the lock file), write `docs/release-notes/<version>.md` (say what
   has not been played), update the README's tested status, install link and version list, commit.
2. `cargo test -p larp -p larp-core -p larp-game -p larp-gpu -p larp-hle -p truekeys -p truekeys-controls`.
   A failure counts unless the released version fails the same way.
3. `node tools/release.mjs`. It builds with this PC's folders rewritten,
   **stops if the program holds a user name, a folder of this PC, its name or an email**, packs `vigilante.exe`
   alone into the zip, signs it, checks the signature with the key built into the program, and writes
   `RELEASE-NOTES.md` with the SHA-256 values into `<release folder>\<version>` (`--out`, or the `VIGILANTE_RELEASE_OUT` environment variable), with
   `shader-replace-amd.zip` (the replacement shaders for AMD cards). It publishes nothing.
4. `node tools/publish.mjs "<short title>"` checks the package and the branch and sends nothing. With
   `--publish` it pushes `main` (fast-forward only), makes the release and its tag `v<version>` (do not push the tag
   yourself: such a release is dated 1970 by the server and launchers do not see it) with
   `VIgilante-<version>.zip` and `.sig` (without the `.sig`, launchers from 2.1.1 on refuse the update), and
   downloads both again to compare. It needs a Gitea token: `node tools/publish.mjs save-token`, once.
5. The replacement shaders are two **pre-releases** (pre-releases, so launchers never take them for a new
   version): `shader-replace-nvidia` (NVIDIA and Intel) and `shader-replace-amd`, each with a zip of its own
   name. When a zip changes, raise `NVIDIA_REVISION` or `AMD_REVISION` in
   `crates/larp-core/src/shader_folders.rs` and put that number in the zip's `revision.txt` (the script does
   it for AMD): launchers then offer the new download. The old `shader-replace` release stays, for
   launchers up to 2.2.0.

Keep `vigilante.pdb` of each release: it matches that program only.

## The signing key

Releases are signed with `%USERPROFILE%\.vigilante-signing\release-key.pem` (`VIGILANTE_SIGNING_KEY` to keep
it elsewhere). It is never in the repository or on the release server. **Back it up offline.** If it is lost,
installed launchers refuse every later update and users have to download by hand once, from a build that
carries a new key. If it is stolen, make a new one (`node tools/new-signing-key.mjs` after moving the old
file away), list only the new public key in `apps/larp/src/launcher/signature.rs`, and publish that build.
