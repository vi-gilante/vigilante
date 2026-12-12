# 0003 Personal values live in a git-ignored `.env`, never in tracked files

Status: decided 2026-12-12 after the 3.1.0 GitHub mirror scan.

## Problem

The 3.1.0 scan (`vig.mjs scan`) flagged "personal drive paths" in the logbook, in docs and in tools: mentions of the maintainer's
release hub and run folders. They are in git history, which is not rewritten (published commits are never amended), so
they stay there. The cause was that the tools and the notes named real folders, the user name and an email directly.

## Decision

- Every personal value of the maintainer's PC (hub and run folders, build target folder, profile folder, Windows user name,
  machine name, email, where the signing key and token files are) is kept in one **git-ignored `.env`**. It is never committed, never
  printed, never pasted into notes, reports or commit messages.
- Tracked text names the **key** (`$VIG_HUB`, `$VIG_RUN_DIR`, `<run dir>`), never the value.
- `tools/env.mjs` is the one loader. Lookup order: process variable, then `VIG_ENV_FILE`, then `.env` in the repository root, then
  `.env` in each folder above it (the hub root, for a worktree under the hub). Missing keys stop the tool with a message that names the key.
- `.env.example` (tracked) lists every key with a placeholder.
- The personal-string checks (`release.mjs` on the exe, `publish.mjs` on new commits, the hub's `vig.mjs scan` on blobs and commits of
  every ref, history included) **build their forbidden patterns from the `.env` values**. No forbidden string is written in a tracked
  file. With the keys missing they refuse to run, rather than run blind.
- Tokens and keys are not `.env` values. Only the *location* of their files is (`VIG_GITEA_TOKEN_FILE`, ...), because a location is a
  personal path too.

## Where the file lives

The hub root, one file for every worktree: worktrees sit under the hub, so the upward lookup finds it, and the hub root is not a git
repository, so nothing can stage it. A repository-root `.env` is also read first (a fresh clone with no hub); `/.env` is in
`.gitignore` for that case. The file is not under any tracked path.

## Consequences

- History keeps its old hits; the scan reports them as `history`, the tip must report none.
- The Rust sources use made-up fixture paths only (`C:/Users/x`, `C:/Larp`); they are not personal and are left alone.
- The hub copy of `env.mjs` must be kept in step with `tools/env.mjs` (copy it when it changes).
- New value needed by a tool: add the key to `KEYS` in `tools/env.mjs` and to `.env.example`.
