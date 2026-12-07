# VIgilante 2.1.1-amd-test: how to test

**This build has never run on an AMD card.** Its AMD fixes come from
[iceboerg00/larp-amd](https://github.com/iceboerg00/larp-amd) (GPL-3.0) and were put into
VIgilante without an AMD card to try them on. Expect crashes, and send the logs when you get one.
It is not a release and is not signed.

Needed: an RX 6000, 7000 or 9000 card (RX 5000 and older lack mesh shaders), a recent AMD driver,
and Windows' page file left on "System managed".

## Set up

1. Unpack into a **new, empty folder**. Do not put it over another VIgilante.
   Keep `shader-replace\` and `profiles\` beside `vigilante.exe`: this build needs its own shaders.
2. Start `vigilante.exe`. The version must read **v2.1.1-amd-test**. It does not update itself.
3. SETUP page: pick your game folder, then install **AMD FidelityFX (FSR)** and the
   **Direct3D 12 Agility runtime**. Do not install DLSS. "Replacement shaders" is refused on purpose.
4. Make a copy of your saves first if you load existing ones.

The first start translates every shader and takes long (10 to 30 minutes). Let it finish.

## Test, in this order

Stop at the first one that fails and send the logs. Keep the in-game frame generation **off**
for steps 1 to 4.

| Step | Profile | What to do |
|---|---|---|
| 1 | AMD Test 1 - Safe 1080p | Reach the world. Walk and drive 10 minutes, day and night. |
| 2 | same | Play the first cutscene, take damage, start a fight with the police, enter the gun shop. |
| 3 | AMD Test 2 - FSR 1440p | Same route. Open the F10 menu: the upscaler line must say FSR answers. |
| 4 | AMD Test 3 - Smooth 1440p | 30 minutes. Watch for crashes during loading and for missing hair or sky. |
| 5 | AMD Test 2, optional | Turn on FSR frame generation and note flicker, black frames or stutter. |

On a card with 8 to 10 GB, use step 1's profile for everything and change only the upscaler.

## Freezes (the picture stops for a moment)

If the game runs but freezes, run **AMD Test 4 - Stalls 1080p** with frame generation off. Play
10 minutes, quit, then run it a second time for 10 minutes (what the first run drew is made at
the next start). Send the logs of both. Keep `vigilante.pdb` beside `vigilante.exe`: the freeze
lines need it for names. Say if objects appear late, or hair or sky look wrong.

## What to look for

- Does it start, and does it get past the shader and pipeline loading?
- A crash or "device removed" (0x887A0005, 0x887A0006): when, and doing what?
- Black screen, or black or missing lighting and shadows.
- Water, faces, hair, glass, sunlight: green, blocky, flickering or missing.
- Frame rate (F3) at the same spot in steps 1 and 3.

## If it crashes: one change at a time

Add one variable on the profile (ADVANCED page), try again, and say which one you set.

| Symptom | Try |
|---|---|
| Crash while pipelines are made (`amdxc64.dll`) | `VIGILANTE_HOST_MAX_WAVE=32`, then `VIGILANTE_PRELOAD_THREADS=4` |
| Device removed in the world | `VIGILANTE_HOST_MAX_WAVE=32` |
| Black picture or no shadows | `VIGILANTE_VIEW_HEAP=wide` |
| Crash in cutscenes or when damaged | `VIGILANTE_HEAP_NONUNIFORM=on` |
| Crash on an RX 7000 at the gun shop or a fight | `VIGILANTE_AMD_LEAVE_OUT=on` |

## Send back

After each crash or odd result, **before starting again** (the next start overwrites `play.log`):

1. Run this in the folder of `vigilante.exe`, and send the zip it makes (look at it first):

   ```powershell
   .\vigilante.exe zip-logs
   ```

2. If no zip is made, send `logs\play.log`, `logs\play.log.err` and the newest
   `logs\vigilante-profile-*.log`.
3. Say: card, driver version, CPU, RAM, the profile, what you changed, the step, and what you saw.
   Screenshots help for picture faults.

The log must hold a line starting `AMD TEST BUILD: AMD card`. If it does not, the game ran on
another card (on a laptop, set `vigilante.exe` to High performance in Windows' graphics settings,
or set `VIGILANTE_GPU=amd`).
