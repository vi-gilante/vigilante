# Controls, Mouse & Keyboard, DualSense & Trainer Guide

---

## 1. Mouse & Keyboard (`VIGILANTE_CONTROLS=auto|mnk|pad`)

**Which file binds the keys.** The default mouse and keyboard reads `bindings.ini` beside `vigilante.exe`; F1 > Keys writes it, and the changes work at once (the key pictures on screen change at the next start). It binds the pad's controls: `I` `K` `J` `L` look, `E` and the right arrow are D-pad right, `C` and the middle button are right stick click. That file is the only place its keys are read from. An older `bindings.ini` is brought up to date once, at the first start: keys set in `controls.ini` are copied in where `bindings.ini` had its defaults, and the old file is kept as `bindings.ini.before-2.1.1`. After a key change, **Restart** at the end of F1 > Keys updates the pictures. The mouse settings of F1 > Controls (sensitivity, invert, wheel, keyboard driving) stay in `controls.ini`. The table and the `controls.ini` key lines below describe the older mouse and keyboard (`VIGILANTE_KBM_EXPERIMENTAL=0`).

Stock `larp` only supported keyboard-as-gamepad buttons with no mouse input. Our **Enhanced Fork (v2+)** adds Raw Input (`WM_INPUT`) mouse camera look, mouse triggers, scroll-wheel cycling, PC keyboard key-cap prompts, and customizable `controls.ini` keybinds.

### Capturing & Releasing the Mouse
- In `auto`, an active physical controller takes priority. Keyboard/mouse mapping returns after the last active pad has been idle for 300 ms, or immediately when it disconnects. `mnk` keeps the configured bindings available regardless of past controller input.
- While captured, a sampled short button/trigger press remains available to the next current pad reading for up to 100 ms. This does not change key bindings, extend mouse movement or generate repeated presses.
- **Capture mouse:** Wait for startup shader compilation to finish, then **left-click inside the game window** (when no controller is active, or anytime when `VIGILANTE_CONTROLS=mnk`).
- **Release mouse:** Press **`F1`** (opens the settings overlay) or **`Alt+Tab`** out of the window.

### Default PC Keyboard & Mouse Bindings

| Action | Default Key / Mouse Button | Xbox Equivalent |
|---|---|---|
| **Move / Steer** | `W` `A` `S` `D` | Left Stick |
| **Camera Look / Aim** | **Mouse Movement** *(or `I` `J` `K` `L`)* | Right Stick |
| **Shoot / Accelerate (Gas)** | **Left Mouse Button** *(or `X`)* | Right Trigger (`RT`) |
| **Aim / Brake / Reverse** | **Right Mouse Button** *(or `Z`)* | Left Trigger (`LT`) |
| **Sprint** | `Left Shift` | `A` |
| **Confirm / Accept** | `Enter` | `A` |
| **Jump / Handbrake** | `Space` | `X` |
| **Reload / Cancel / Back** | `R` / `Backspace` | `B` |
| **Enter / Exit Vehicle** | `F` | `Y` |
| **Interact / Context** | `E` | D-Pad Right |
| **Weapon Wheel** | `Tab` / **Mouse Side Button 4** | Left Bumper (`LB`) |
| **Take Cover** | `Q` / **Mouse Side Button 5** | Right Bumper (`RB`) |
| **Cycle Weapons / D-Pad Left-Right** | **Mouse Scroll Wheel** | D-Pad Left / Right |
| **Crouch / Stealth** | `Left Ctrl` | Left Stick Click (`L3`) |
| **Look Behind** | `C` / **Middle Mouse Click** | Right Stick Click (`R3`) |
| **Phone / D-Pad** | `1` `2` `3` `4` *(or Arrow Keys)* | D-Pad Up / Down / Left / Right |
| **Camera Mode / View** | `V` | View / Select |
| **Pause / Map** | `Esc` / `P` / `M` | Menu / Start |
| **VIgilante Settings Menu** | **`F1`** | — |
| **VIgilante label** (the bare name above the performance overlay, off by default: the overlay's card carries the name) | **`F2`** (shows or hides it; the choice is kept. Also in the F1 menu; `VIGILANTE_WORDMARK=1` starts with it) | — |
| **VIgilante Performance Overlay** (on from the start, at its first step: name, version, frame rate and time; `VIGILANTE_PERF_OVERLAY=0` or the F1 menu starts without it) | **`F3`** (steps through the card: frame rate and time, then 1 > 2 > 3 (fps; graph, lows and basic stats; everything), then hidden, then the first step again. `VIGILANTE_PERF_LEVEL=1-3` sets the level shown at start) | — |
| **Borderless Window Toggle** | **`Alt + Enter`** | — |

### Optional Vehicle Controls (off by default)
- **Keyboard driving** (`keyboard_driving = 1` in `controls.ini`, or `VIGILANTE_KEYBOARD_DRIVING=1`): in the driver's seat (not aircraft), `W` / `S` are gas / brake, `Shift` / `Ctrl` lean, and the right / left mouse buttons are `LB` / `RB`.
- **No vehicle camera auto-center** (`vehicle_auto_center = 0`, or `VIGILANTE_VEHICLE_AUTO_CENTER=0`): in a vehicle the camera stays where you left it.

Both need build 1.0.2.1 (checked at start) and change nothing when left off.

### Customizing Keybinds & Sensitivity (`controls.ini`)
`controls.ini` is **optional** (defaults work automatically without creating it). To customize bindings or sensitivity:
1. Copy [`docs/controls.example.ini`](controls.example.ini) into your main **`Larp\`** folder and rename it to **`controls.ini`** (next to `options.ini`).
2. Edit any key or sensitivity value and restart the game.

**Mouse buttons, wheel, several keys and look keys** (ported from Darner's `bindings.ini`): any control takes a comma-separated list, and `Mouse1`–`Mouse5`, `WheelUp` and `WheelDown` are keys like any other, e.g. `dpad_left = LEFT, WheelUp`, `rt = Mouse1`. `lookup`, `lookdown`, `lookleft` and `lookright` push the right stick from the keyboard (default `I` `J` `K` `L`). With `bindings_only = 1` (or `VIGILANTE_BINDINGS_ONLY=1`; off by default) the file replaces the built-in keys instead of adding to them: the hard-wired mouse buttons, wheel, `1`–`4` and `I J K L` then do nothing unless the file binds them. See [`controls.example.ini`](controls.example.ini).

### Showing PC Key-Cap Button Prompts In-Game
With `VIGILANTE_PROMPTS=auto` (the default) key caps are chosen at start when `VIGILANTE_CONTROLS=mnk` is set or no controller is connected. To force them anyway (for example with a pad plugged in), set in `Larp\bin\launch.ps1`:
```powershell
$env:VIGILANTE_PROMPTS = 'keys'
```

---

### TrueKeys mod (MODS tab, off by default)

[TrueKeys](https://github.com/FiveNine/truekeys) (MIT, the truekeys contributors) is built into
`vigilante.exe`. It drives the game's own control actions from the keyboard and mouse, per state
(on foot, each vehicle kind, passenger, menus), instead of making a controller out of them. Switch
it on per profile on the launcher's **MODS** tab (`VIGILANTE_TRUEKEYS=1`). Build 1.0.2.1 only; on
any other build it stays off and says so in the log.

While it is on, TrueKeys wins:

- `controls.ini` and `bindings.ini` do not apply. Only Enter, Backspace, Y and the arrows still press
  controller buttons, for the start-up screens that listen to a controller only;
- VIgilante's mouse look, map mouse and keyboard driving are not installed;
- its key caps replace VIgilante's button prompts (switch "Key-cap prompts" off to keep the
  prompts; VIgilante's own key caps stay off then, as they show other keys);
- a real controller keeps working (`host_pad = keep` in `truekeys.ini`);
- F1 (VIgilante's menu) and F7 (first person) work as before; keys and mouse reach only the menu
  while it is open.

Click into the window to hand it the mouse. Shift+F10 switches TrueKeys off and on in the game;
off, VIgilante's keyboard comes back (the mouse look hooks do not, until the next start without the
mod). Bindings and the finer settings are in `truekeys.ini` beside `vigilante.exe`, written on first
use and re-read when saved.

Unlike upstream, VIgilante's copy writes no log of its own and records nothing about keys or the
mouse: the run log, key learning, action trace and the F7 / F8 dump and recording tools are left
out. The only file it writes is `truekeys.ini`. The run log gets a few status lines (hooks placed,
the game running TrueKeys' step, keyboard seen, controls read), never which key.

#### A prompt that does nothing (TrueKeys, `VIGILANTE_TRUEKEYS_LOG_UNBOUND=1`)

Some context prompts (a "PULL" with no key cap beside it) ask for a game action that no key in
`truekeys.ini` drives. With `VIGILANTE_TRUEKEYS_LOG_UNBOUND=1` (off by default) the run log names it:
`TrueKeys: action read but not bound: <NAME> (state foot) [prompt]`, once a minute per action, and a
summary when the game ends. `[prompt]` / `[prompt icon]` is a button prompt whose action or button
picture no key stands for; `[hold/history read]` is an action the game read through its hold rows.
Stand at the prompt for ten seconds, then look at the names: bind one of them (or the pad button that
sends it) to a key in `truekeys.ini`. The game polls nearly every action every frame, so a plain
"read" says nothing; only the two sightings above are logged. Only action names are written, never keys.

#### Keyboard layout (TrueKeys, `VIGILANTE_TRUEKEYS_LAYOUT`)

`truekeys.ini` names keys as an English (US) keyboard has them, and the game's keyboard table is
indexed by *virtual key*, which follows what your layout prints. On a French AZERTY keyboard the key
in the place of `W` prints `Z`, so `W` in the ini was a key at the bottom left and the walking keys
were not under the fingers. **Keyboard layout** on the MODS tab (TrueKeys, saved per profile) fixes
that:

| Choice | Value | What it does |
| --- | --- | --- |
| English (QWERTY) | unset, `en` | **The default, and exactly what TrueKeys did before.** Nothing is changed. |
| French (AZERTY), Belgian (AZERTY) | `fr`, `be` | The keys printed **Z Q S D** walk (the places of W A S D); the printed **A** and **W** are cover and radar (the places of Q and Z); E, R, F, C, V, X stay. Key caps show what your keys print (forward shows Z). |
| German, Swiss (QWERTZ), Spanish, Italian, Portuguese, British, Nordic, US International | `de` `ch` `es` `it` `pt` `uk` `nordic` `usi` | Windows gives these layouts the same virtual keys for every key TrueKeys binds, so WASD and the rest are where they are on an English keyboard and the caps show what the ini names. They are choices for completeness, tested to bind every key once, and for "Detect"; they change nothing in play today. |
| Detect from Windows | `auto` | Reads the layout Windows has when the game starts (its input language) and uses the one above that fits; a language with no table here, and Canadian French, get English. |

Details:

- The keys that are read **by their place** are the left hand's Q W E R, A S D F, Z X C V places, but
  only where the layout puts a different letter there (AZERTY: A/Q and Z/W). Every other key is
  read as printed, so mnemonic keys keep their letter: M is the key printed M, and `Comma` and
  `Period` of the ini are the keys printed that way (on AZERTY `Period` is the `;` key, the key
  Windows calls OEM period).
- Digits: the top-row keys are the same virtual keys on every layout, so the weapon slots
  `1` to `9` are the same keys. On AZERTY they print `& é " ' ( - è _ ç` unshifted, but the game's
  key caps only have pictures for the digits, so a prompt shows `1`. The place is right; the
  picture says the digit. The same holds for a key with no picture (accented letters, `§`, `ñ`).
- What you write in `truekeys.ini` is still the English name of the place: `W` there is "the key
  where an English keyboard has W" (with AZERTY chosen, the key printed Z). Pick a layout that
  matches the one Windows has: the table tells the keys apart by Windows' virtual keys, so an
  AZERTY choice on a Windows set to English would read the wrong keys. Use *Detect from Windows*
  if you switch layouts.
- The layout is read at start; changing Windows' input language while playing does not follow.
- Text entry: VIgilante gives the game no typed characters (only scan codes and virtual keys), so
  names and search boxes are not helped or harmed by a layout; this is unchanged.
- AltGr (Right Alt) also reports Left Ctrl on layouts that have it (everything but English and
  British), which can crouch (`LCtrl`) when AltGr is pressed. Not changed.
- The tables are `crates/truekeys/data/layouts/<id>.tsv`, read from Windows by
  `tools/keyboard-layouts/dump.ps1` and written by `gen.mjs`. A layout is added by adding a table
  and a line in `crates/truekeys/src/layouts.rs`; the tests check that every key the default
  `truekeys.ini` binds can be pressed on it and no two keys give the game the same key.

#### Ported from TrueKeys 0.1.7 to 0.1.9 (what changed for players)

The built-in copy follows upstream TrueKeys 0.1.9 (MIT): the same keys, with VIgilante's keyboard
layouts on top (the key names below are the English-keyboard places; on AZERTY the walking keys and
the key printed `W` for Z move with the layout as described above, nothing else does).

- **World map** (0.1.7): W A S D, drag and wheel reach the map again on PCs where two Windows clocks
  drift apart. Our 0.1.6 port had the same mix-up in two places (`worldmap::camera_fetched`, which
  stamped when the map was seen, and the rev prompt note); both now use one clock.
- **Vehicle camera** (0.1.8, behaviour change): in a vehicle the camera **stays where you look**; it
  no longer swings back behind the vehicle. `[mouse] vehicle_auto_center = off | on | auto` in
  `truekeys.ini` (`on` is the game's own, `auto` holds it for 1.5 s after the last mouse move).
- **Vehicles** (0.1.8, behaviour change): **horn on G** (it was E); hold **E** to lock on to a person
  from a vehicle, then left click greets and right click taunts. Helicopter and plane pitch and
  roll are on the numpad only (the arrows keep their D-pad jobs).
- **On foot** (0.1.8): **H** answers "no": the wardrobe's "get dressed", the taunt while locked on
  (right mouse held). G still greets. On-screen W A S D prompts (moving an object, inspecting, the
  control lift) now work; a keypad (doors, safes) is on W A S D, Space presses the digit.
- **Rest moves to Backspace** (0.1.9, behaviour change): crouching on Ctrl no longer starts the timed
  rest prompt. Backspace is also the menu's "back" key; in the game world it only rests.
- **Trigger pressure meter** (0.1.9, new): tap **Alt** (left) to open the meter, move the mouse
  up and down to set 0 to 100% (up = more), tap Alt again or open a menu to close it. While it is
  open the camera stays still and the level shows on screen. It scales the throttle of a vehicle
  (revving, slow driving, a rev prompt's ring) and the analog value of the actions in
  `pressure_actions` (the gym's lift reads `SCRIPT_LT` / `SCRIPT_RT`; lifting is both mouse
  buttons). At 0% the triggers count as let go, so raising the meter again is a new press. The old
  "W held + wheel" throttle steps are gone from the default file (a file of your own that has them
  keeps them); the level now stays where you leave it. `pressure_key` empty switches the meter off.
- **Settings with the mouse** (0.1.9): click the `<` `>` arrows (held: repeats), drag the 1-10
  bars, drag or press the scrollbar strip. **Binoculars and scopes zoom with the wheel** while
  aiming (#22).

- **Pool** (upstream 0.2.2 / 0.3.0, `pool_aim = on` in the shipped file, off without the key): at a pool table WASD place the cue ball, the mouse sets the point the cue hits (E held), the camera stays put and A / D turn the shot. Found by what the game reads, so it is **not played here**; the log has `POOL ...` lines when it engages. `pool_aim = off` leaves the table as before.
- **Phone with the mouse** (0.1.10): `phone_navigation_sensitivity` in `[mouse]`, 0 (off) by default.

How an existing `truekeys.ini` is treated: the file is only written when it is missing. A file that
is **exactly** an earlier shipped default (`crates/truekeys/config/previous/`, compared without line
endings and trailing blanks) is replaced by the new default the next time the game reads it. A file
you changed is **never** touched; its keys keep working as before, and a setting it does not have
falls back to the old behaviour, not to the new one: no meter (no `pressure_key`), the game's own
vehicle camera (no `vehicle_auto_center`). The log says when a file predates these defaults. To get
the new bindings into an edited file, delete it (keep a copy) and a fresh one is written, or copy
the lines you want from the new default.

Port level: TrueKeys 0.4.2 (upstream a41c9bd), from VIgilante 3.0.2. New in it, off here unless said otherwise: `[mouse] confine_cursor` (cursor kept in the window; off, upstream on), `vodka` (switches VODKA's own keyboard mode off; off). On by default as in upstream: the radio rail, fishing, meditation, lockpick, phone calls, shop / picker / ATM hints, cable and scope mini-games, `pool_aim` (our option, on in the shipped file). The Linux host (PengVIn, native mouse, F13-F19 filter), the allocator / write-watch / F11-F8 dump tools and the native-host module are not ported; `host::native` is a stub that says "not native".

Left out of the port (upstream parts that need what this copy does without): the run log's extra
lines, key learning, action trace, memory scans and the F7 / F8 dump tools; the installer's own ini
merge (replaced by the whole-file rule above); the two new key cap pictures of 0.1.8 / 0.1.9
(Left + Right arrows for the phone photos' "next", both mouse buttons for the gym's lift: they need
upstream's picture builder, so those prompts show the plain pictures as before); and upstream's
removal of Shift+F10 (the host depends on it, so it stays).

### Launcher language

The launcher speaks English, French, Spanish, German and Russian. The **Language** dropdown on the PLAY page (after
Check for updates) picks one or **Auto**, kept in `profiles/language.txt`. Auto uses the Windows display
language when it is one of these, else English. `VIGILANTE_LAUNCHER_LANG=fr` (or `en`, `es`, `de`, `ru`, `it`, `ko`, `ja`, `ar`, `fa`, `he`,
`auto`) in the environment of `vigilante.exe` overrides both. Tables: `apps/vigilante/src/launcher/lang/<code>.tsv`
(English text, tab, translation; made by `tools/launcher-lang.mjs`). A text with no entry shows in English. Texts with a name or a number in them ("Target: {} · {}") are
translated by their pieces. Covered: the page names, the PLAY, PROFILES, SETTINGS (labels), MODS, SAVES,
SETUP pages, the file dialogs and the common messages. Not translated: the long descriptions of the
ADVANCED page's environment variables, the longest confirmation dialogs and error details.

### Kerosene mod (MODS tab, off by default)

A story-mode menu (player, weapons, spawners, wardrobe, freecam, teleports, world, weather) from
[ACDevkit/Kerosene](https://github.com/ACDevkit/Kerosene), built into `vigilante.exe` and drawn as the
performance panel is, top right. Game build 1.0.2.1, offline only. `VIGILANTE_KEROSENE=1` or the MODS tab.

| Key | Does |
| --- | --- |
| F9, or RB + d-pad left | open and close the menu |
| arrows (or Num 8 / 2 / 4 / 6), Enter, Backspace; d-pad, A, B | move, select, back |
| F11 | noclip |
| F12 | ghost camera |

While the menu is open the keyboard, the d-pad, A and B do not reach the game. Its settings, bookmarks
and lists are in the `kerosene` folder beside the program. Keep a backup of your saves.

Left out of the original: addons, the Visuals page (ESP, crosshair, radar, map blips), the speedometer,
on-screen markers, and its own themes. Do not also put `Kerosene.asi` in the `mods\` folder: it would
run twice.

Licences: Kerosene is MIT (c) 2026 ACDevkit and the Kerosene contributors; its script hook part is from
[ViceHook](https://github.com/0x000NULL/vicehook), MIT (c) 2026 Ethan Aldrich. Native names are from
ScriptHook VI's NativeDB (CC BY 4.0) and place positions from GTA VI Landmarks Data (CC BY 4.0,
gtadb.org). Body Shape follows the Modmee Character Editor, built on the research of KLVS and Z-ROX.
The full notices are in `crates/vg-kerosene/vendor/`.

## 2. PlayStation DualSense / DualSense Edge / DualShock 4

Enhanced `larp.exe` includes **native HID support** over **both USB and Bluetooth** — no third-party remappers needed!

1. **Close DS4Windows and Steam completely** before launching! Both tools intercept or create virtual Xbox controllers that conflict with native HID polling.
2. Connect your DualSense or DualShock 4 via USB or Bluetooth and launch `series-s.cmd` or `series-x.cmd`.
3. **PlayStation Prompts** (`Cross`, `Circle`, `Square`, `Triangle`, `L1`–`R2`, `Touchpad`) activate **automatically** when `VIGILANTE_PROMPTS=auto` detects a PlayStation controller.
4. **Adaptive Triggers** (`VIGILANTE_DS_TRIGGERS=1`) are enabled by default in `launch.ps1`.
5. **Optional Customization** (in `Larp\bin\launch.ps1`):
   - `$env:VIGILANTE_DS_LIGHTBAR = 'FF0080'` (hex RGB color, or `'off'` to turn off the LED bar)
   - `$env:VIGILANTE_DS_TRIGGER_RUMBLE = '1'` (mirrors game rumble motors onto adaptive triggers)
   - `$env:VIGILANTE_PROMPTS = 'xbox'` (if you prefer Xbox ABXY icons on a PlayStation pad)

---

## 3. Native `mods\` Loader & Trainers (WorldSmith / Z-ROX / Kerosene)

Enhanced `larp.exe` loads `.dll` and `.asi` mods natively at startup — no `xinput1_4.dll` proxy needed:

1. Create a **`mods`** folder inside your `Larp\` folder (`Larp\mods\`).
2. Drop your trainer `.dll` or `.asi` (e.g., `worldsmith.dll`) into `Larp\mods\`.
3. **Z-ROX Controller Hold (`VIGILANTE_TRAINER=1`):** When `VIGILANTE_TRAINER=1` is set, `larp.exe` maps the shared Z-ROX memory page (`0x5A52_4F58_0000`) so navigating the Z-ROX menu on a gamepad pauses D-Pad / A / B / LB / RB inputs in-game automatically.
4. Set `$env:VIGILANTE_NO_MODS = '1'` if you want to temporarily boot with all mods disabled.
