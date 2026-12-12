# 0002 Pipeline hints stay outside git; releases ship them in a data zip

Status: decided 2026-12-12 with the 3.1.0 release. Not yet used by the launcher.

## Decision

The pipeline hints file (`pipelines-<version>.hints`, about 1.5 MB, binary, header `LRPSHD01`) is **not tracked in git**.
`tools/release.mjs` takes it from `--hints <file>` or the environment variable `VIGILANTE_HINTS`, checks its header and size,
and packs it into `VIgilante-data-<version>.zip`. The maintainer keeps the current file on the release PC
(`hints\` in the release hub folder (outside any repository)), and the published `pipeline-hints.zip` of the `pipeline-hints` pre-release is the public copy.

Why not in git: each update is another 1.5 MB blob in every clone and in the GitHub mirror, a hints file is a recording
made by playing (it is data, not source), and `vig.mjs scan` already flags blobs over 1.5 MB. The file changes between exe
releases, which is exactly when no commit should be needed.

## What ships

- With every release: `VIgilante-data-<version>.zip` = `manifest.txt` (SHA-256 of each file), `hints\`, `shader-replace-fixes\`
  (from `target\shader-replace-fixes`, which `build.rs` fills). It is listed in `SHA256SUMS.txt`, uploaded after the exe zip and its
  `.sig`, and stays on Gitea (the GitHub mirror gets the exe zip and its `.sig` only).
- Between releases: the `pipeline-hints` pre-release with `pipeline-hints.zip` (`manifest.txt`, `hints\`), see
  `docs/making-a-release.md`.

## Why the order of assets matters

Installed launchers take the first `.zip` asset of `/releases/latest` as the update (`update.rs::parse_release`). The exe zip is
therefore always uploaded first, `tools/publish.mjs` reads the release back and stops if the first `.zip` is not the exe zip.
The data zip is not signed: the launcher does not fetch it yet. A signed, launcher-installed data zip is planned for 3.1.1 and
needs a domain-separated signature and a `VIgilante-data-` skip in `parse_release`.

## Consequences

A release can only be rebuilt with the hints file at hand; if it is lost, take `pipeline-hints.zip` from the pre-release.
