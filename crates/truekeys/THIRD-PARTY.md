# Third-party content

## TrueKeys (FiveNine/truekeys): MIT up to 0.3.0, GPL v3 from 0.3.2

The crates `truekeys`, `truekeys-controls` and `truekeys-host` are a port of upstream TrueKeys (now 0.4.2,
upstream commit a41c9bd). Up to 0.3.0 upstream is MIT (the `LICENSE` here); from 0.3.2 (commit c9ce138)
it is GNU GPL v3. The files taken from 0.3.2 and later are under the GPL v3, which is also VIgilante's own
license (see the repository `LICENSE`), so the whole is distributed under the GPL v3. The upstream copyright
notice ("the truekeys contributors") stays as it is.

## Kenney "Input Prompts" 1.5a: CC0 1.0

By Kenney (www.kenney.nl), public domain (Creative Commons Zero). License text:
`assets/kenney/License.txt`.

- `assets/kenney/`: controller button pictures (Xbox Series set) and the mouse scroll picture,
  used as they are.
- `assets/keycaps/`: the keyboard and mouse keycaps are Kenney's "Keyboard & Mouse" pictures with
  their see-through labels filled dark and their content scaled up 20%.

## DejaVu Sans Bold: Bitstream Vera / DejaVu license

The trigger pressure meter's letters (`crates/truekeys-controls/src/meter_font.rs`, made upstream by
`tools/build_meter_movie.py`, which is not part of this copy) are DejaVu Sans Bold outlines,
flattened to polygons. DejaVu fonts are free to use, change and pass on under the Bitstream Vera
Fonts license (with the DejaVu changes in the public domain); the font file itself is not
included. Arev / Bitstream Vera copyright (c) 2003 Bitstream, Inc.; DejaVu changes are in the
public domain. The meter's movie (`assets/meter/truekeys_meter.gfx`, 706 bytes) is TrueKeys' own
(MIT), taken as built by upstream 0.1.9.

## Our own drawings

The numpad keycaps (`Num0`–`Num9`, `NumAdd`, `NumSub`, `NumMul`, `NumDiv`, `NumDecimal`) and the
stick pictures in `assets/keycaps/sticks/` (built from the keycaps above) are part of this
project (MIT). The numpad labels are set in Noto Sans (SIL Open Font License 1.1); the font itself
is not included.
