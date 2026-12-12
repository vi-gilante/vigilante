# Agent notes

Read `LOGBOOK.md` and `LOGBOOK/notes.md` first. Append to `LOGBOOK/notes.md` before ending a turn that changed something.

## Personal values: `.env`, never tracked text

- This PC's personal values (hub and run folders, build target folder, Windows user name, profile folder, machine name, email,
  where the key and token files are) live in a **git-ignored `.env`**: in the hub root, or in the repository root.
  Create it with `cp .env.example .env` (the hub root is fine too) and fill in the placeholders. Details: `docs/decisions/0003-local-env-for-personal-values.md`.
- **Forbidden in any tracked file, commit message, release note or PR text:** real drive paths of the hub or run folders, the
  user name, a folder under the user profile, the machine name, an email address. Write the key (`$VIG_HUB`, `<run dir>`) instead.
- Scripts read values through `tools/env.mjs`; never hard-code one. `node tools/env.mjs keys` lists which keys are set (names only).
- Never print the values or the file. Tokens and keys are never in `.env`, only their file locations.
- Checks (`tools/release.mjs`, `tools/publish.mjs`, the hub's `vig.mjs scan`) build their forbidden patterns from `.env`.

## Conventions

- LF line endings only. Commit messages from a file. Tests only for what changed plus close neighbours.
- New behaviour is an option, off by default.
