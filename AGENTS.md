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

## UI kit (overlay and launcher): one look, in one place

The look of every surface is a kit with a documented gallery: `docs/ui-kit/README.md` (index), `overlay.md`, `launcher.md`, the generated
`gallery-*.md` and `tokens-*.md`. Read the page of the surface you touch before you draw anything.

- **Use the kit.** Overlay: `crates/vg-gpu/src/overlay/kit/` (`tokens.rs`, `Pen` components in `pen.rs`, `classic.rs` for the monospace panel).
  Launcher: `apps/vigilante/src/launcher/theme.rs` (colours, radii, `FONTS`) and `win_kit.rs` (`G::panel`, `primary_button`, `switch`, ...).
- **Never hard-code or restyle locally.** No `(r, g, b)` colour, hex colour, font face / size, weight, or raw `round` / `grad_round` / `item` / `stripe`
  call in a screen file. Two tests enforce it: `overlay::kit::lint` (vg-gpu) and `launcher::window::kit_lint` (vigilante). Their allowlists
  (`overlay/kit/lint-allow.txt`, `launcher/kit-lint-allow.txt`) need a reason per line, and a line that no longer matches fails: the lists only shrink.
- **To change a look, change the kit.** Edit the token or the component, run `node tools/ui-kit.mjs`, look at the changed pictures in
  `docs/ui-kit/img/`, and commit code, pictures and the story text in the same commit. `node tools/ui-kit.mjs --check` fails when they drift.
- **A missing element goes into the kit first**: add the component (with a story in `kit/stories.rs` or `win_kit_stories.rs` and a section in
  the surface's `.md`: purpose, API, states, do / don't), then use it. Do not draw it once in a screen "for now".
- **A new look is an option, off by default**; the kit's rendering of existing screens must not change unless the commit says so.
- **PR checklist:** [ ] no new literal outside the kit (lint passes, no new allowlist line without a reason) [ ] new or changed component has a story and
  a doc section [ ] `node tools/ui-kit.mjs --check` is clean, changed pictures looked at [ ] visible changes listed in the commit message.
