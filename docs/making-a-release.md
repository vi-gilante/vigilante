# Making a release (maintainer)

1. Set the version in `Cargo.toml`, write `docs/release-notes/<version>.md`, commit.
2. `node tools/release.mjs`. It builds with this PC's folders rewritten, **stops if the program holds a user
   name, a folder of this PC, its name or an email**, packs `vigilante.exe` alone into the zip, signs it,
   checks the signature with the key built into the program, and writes `RELEASE-NOTES.md` with the SHA-256
   values into `D:\VIgilante-release\<version>`, with `shader-replace-amd.zip` (the replacement shaders for AMD cards). It publishes nothing.
3. Test that build.
4. Publish a release tagged `v<version>` with **both** `VIgilante-<version>.zip` and
   `VIgilante-<version>.zip.sig`, and `RELEASE-NOTES.md` as its text. Without the `.sig`, launchers
   from 2.1.1 on refuse the update.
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
