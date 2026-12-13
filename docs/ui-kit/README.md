# UI kit

One look per surface, defined once. A style changes in one place (a token or a kit component) and every screen follows.

| Surface | Code (the source of truth) | Doc | Generated |
| --- | --- | --- | --- |
| In-game overlay (F3 card, loading card, classic monospace panel, banners) | `crates/vg-gpu/src/overlay/kit/` (`tokens.rs`, `pen.rs`, `raster.rs`, `classic.rs`) | [overlay.md](overlay.md) | [gallery](gallery-overlay.md), [tokens](tokens-overlay.md) |
| Launcher window (Win32 / GDI) | `apps/vigilante/src/launcher/theme.rs`, `win_kit.rs` | [launcher.md](launcher.md) | [gallery](gallery-launcher.md), [tokens](tokens-launcher.md) |

Not covered (other surfaces, see the TODOs in the two pages): the in-game settings menu (`vg-hle`, `settings/look.rs`) and the headless-server
net panel and server-link banners, whose callers live on another branch.

## Rules (also in `AGENTS.md`)

- Use kit components and tokens; never write a colour, a font size or a raw shape call in a screen file.
- Two tests enforce it, with an allowlist that needs a reason per line: `cargo test -p vg-gpu overlay::kit::lint` and
  `cargo test -p vigilante --bin vigilante kit_lint`.
- To change a look: change the kit, run the generator, look at the changed pictures, commit all of it together.
- A missing element is added to the kit first, with a story and a section in the surface's page.

## Regenerating

```powershell
node tools/ui-kit.mjs            # run both story tests, rewrite docs/ui-kit/ (img, tokens-*.md, gallery-*.md)
node tools/ui-kit.mjs --check    # fail if docs/ui-kit/ is stale or a component has no heading in overlay.md / launcher.md
node tools/ui-kit.mjs --from <dir>   # skip cargo; use an earlier VIGILANTE_UIKIT_DIR output
```

The stories are Rust tests (`uikit_stories` in vg-gpu, `kit_stories` in vigilante). They run single-threaded because the launcher painting
shares process state. Needs `cargo` and Node; set `CARGO_TARGET_DIR` first if your build folder is elsewhere.

## What is real and what is approximate

- **Overlay pictures are real**: the game's own layout code (`v2::layout`, the `Pen` components) and its CPU raster, shown at 2x on a flat backdrop.
  In game the card is composited over the title with its own opacity, so the backdrop is the only difference.
- **Launcher pictures are real**: the launcher's own GDI/GDI+ painting into a bitmap, at 100 % and 200 % (`-2x`). Whole pages (`page-*`) are
  painted from the test fixtures (an example profile and readings), not from this PC.
- Hover and focus states are drawn by passing the state the real code takes; they are not screenshots of a pointer.
- Fonts: the launcher uses Windows fonts (Segoe UI family) and the overlay embeds Inter and a wordmark face, so the pictures need Windows to
  regenerate.
