# Making a release (maintainer)

## This PC's values: `.env`

The tools read personal values (hub, run and build-target folders, user name, machine name, email, where the key and token
files are) from a git-ignored `.env`, never from tracked files. Once per machine: copy `.env.example` to `.env` in the hub
root (or the repository root) and fill it in; `node tools/env.mjs keys` shows which keys are set (names only, never values).
Lookup order and keys: `tools/env.mjs`; reasons: `docs/decisions/0003-local-env-for-personal-values.md`.
`release.mjs`, `publish.mjs` and the hub's `vig.mjs scan` build the strings they refuse from those values, and stop when the keys are
missing. Tokens and keys are not in `.env`, only their file locations. Never write a real path, the user name or an email in a
tracked file, a commit message or release notes: write `$VIG_HUB`, `<run dir>` and so on.

Publishing needs the owner's own word, each time.

1. Branch `release/<version>` from what is to ship. Set the version in `Cargo.toml`
   (`cargo update --workspace --offline` for the lock file), write `docs/release-notes/<version>.md` (say what
   has not been played), update the README's tested status, install link and version list, commit.
2. `cargo test -p vigilante -p vg-core -p vg-game -p vg-gpu -p vg-hle -p truekeys -p truekeys-controls`.
   A failure counts unless the released version fails the same way.
3. `node tools/release.mjs --out <release folder> --hints <hints file>`. It builds with this PC's folders rewritten,
   **stops if the program holds a user name, a folder of this PC, its name or an email**, packs `vigilante.exe`
   alone into the zip, signs it, checks the signature with the key built into the program, and writes
   `RELEASE-NOTES.md` with the SHA-256 values into `<release folder>\<version>` (`--out`, or the `VIGILANTE_RELEASE_OUT` environment variable), with
   `shader-replace-amd.zip` (the replacement shaders for AMD cards) and `VIgilante-data-<version>.zip` (see below). It publishes nothing.
   `--reuse-build <folder>` takes the exe, pdb, zip and `.sig` of an earlier build of the same source (a played candidate) instead of
   building, after the same checks, so the exe that was played is the one that ships.
4. `node tools/publish.mjs "<short title>"` checks the package and the branch and sends nothing. With
   `--publish` it pushes `main` (fast-forward only), makes the release and its tag `v<version>` (do not push the tag
   yourself: such a release is dated 1970 by the server and launchers do not see it) with
   `VIgilante-<version>.zip`, its `.sig` (without it launchers from 2.1.1 on refuse the update) and then
   `VIgilante-data-<version>.zip`, in that order, and downloads all three again to compare. It stops if the first `.zip` of the latest
   release is not the exe zip: installed launchers take that one as the update. It needs a Gitea token: `node tools/publish.mjs save-token`, once.
5. The replacement shaders are two **pre-releases** (pre-releases, so launchers never take them for a new
   version): `shader-replace-nvidia` (NVIDIA and Intel) and `shader-replace-amd`, each with a zip of its own
   name. When a zip changes, raise `NVIDIA_REVISION` or `AMD_REVISION` in
   `crates/vg-core/src/shader_folders.rs` and put that number in the zip's `revision.txt` (the script does
   it for AMD): launchers then offer the new download. The old `shader-replace` release stays, for
   launchers up to 2.2.0.

Keep `vigilante.pdb` of each release: it matches that program only.

## The data zip and updating the hints between releases

**The launcher does not download any of this yet (planned for 3.1.1).** Users copy the zip's contents beside `vigilante.exe`.

Gitea lists assets alphabetically, not in upload order: that is why the data zip is `VIgilante-data-<version>.zip`, which sorts after the exe zip
(`VIgilante-<version>-data.zip` sorted first and would have been taken as the update).

`VIgilante-data-<version>.zip` holds `manifest.txt` (SHA-256 of every file), `hints\pipelines-<version>.hints` and
`shader-replace-fixes\local-shadow\...` (needed by `VIGILANTE_LOCAL_SHADOW_FIX=1`, which is off by default). Unzipped beside
`vigilante.exe` it gives `hints\` and `shader-replace-fixes\` there. It is attached to the release after the exe zip and its `.sig`,
is in `SHA256SUMS.txt`, is not signed, and is not mirrored to GitHub. The hints file is not in git
(`docs/decisions/0002-hints-outside-git.md`): give it with `--hints <file>` or `VIGILANTE_HINTS`; the current one is kept at
`hints\` in the release hub folder (outside any repository).

**New hints between exe releases** (no new exe, no commit). They go on the pre-release tagged `pipeline-hints` (a pre-release, so
launchers never take it for an app update), re-uploaded only when the hints change:

1. Record or collect the new hints file (`LRPSHD01` header). Keep it in `hints\` in the release hub folder (outside any repository) under a name that says what it is.
2. `node tools/release.mjs hints --out <folder> --hints <file>` makes `<folder>\pipeline-hints\pipeline-hints.zip`
   (`manifest.txt` and `hints\<file>`), checked against its manifest.
3. `node tools/publish.mjs hints "<what changed>" --out <folder>` checks and says what it would do: make the pre-release,
   upload the zip, replace the published zip, or nothing (byte-identical). Nothing is sent without `--publish`.
4. With the owner's word: the same command with `--publish`. It uploads, then looks again a minute later (downloads redirect to a
   mirror keyed by asset id and name) and compares the public download with the local zip, and checks that the latest release is still
   the app's.
5. Users: download `pipeline-hints.zip` from https://git.gtahub.st/johnders/VIgilante/releases/tag/pipeline-hints, unzip it beside
   `vigilante.exe`. The next start imports hints it has not seen before.

`node tools/publish.mjs selfcheck` and `node tools/datazip.mjs selfcheck` check these scripts' own rules without a network.

## The signing key

Releases are signed with the key file named by `VIG_RELEASE_KEY_FILE` in `.env` (by default `release-key.pem` in the
`.vigilante-signing` folder of the user profile; `VIGILANTE_SIGNING_KEY` overrides both). It is never in the repository or on the release server. **Back it up offline.** If it is lost,
installed launchers refuse every later update and users have to download by hand once, from a build that
carries a new key. If it is stolen, make a new one (`node tools/new-signing-key.mjs` after moving the old
file away), list only the new public key in `apps/vigilante/src/launcher/signature.rs`, and publish that build.
