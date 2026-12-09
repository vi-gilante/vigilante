# Next release: MFG Unlocker download (notes to fold into the release notes)

**Never played, never run with a real download in the game.** The download and its checks are tested on files in a
scratch folder (and the pinned release was fetched once and hashed there); the DLL itself has not been run by
anyone on this build.

## What changed

- **SETUP page, new last row: MFG Unlocker (third-party).** A **Download** button fetches MFG Unlocker **v1.7.3** by
  dashdogy (https://github.com/dashdogy/MFG-Unlocker, MIT licence; its DLL also embeds XeSS frame generation data from
  Intel's XeSS SDK, which is Intel's work under Intel's licence terms, not MIT). Nothing is shipped with VIgilante and
  nothing is downloaded until you press the button and answer the question in the launcher's own box.
- **Checked before it is used.** The address is pinned to the v1.7.3 release asset. The zip must be 5,365,303 bytes
  with SHA-256 `004a22747fd00aa0ea906b5d9a6f2f7ef35578631b7f3849da73cba811cd1222`, and the DLL in it 15,880,704 bytes
  with `ae31d1d40ad47c017e7a61c94b40ee828475ebc544bf4a84711c70b7fa46db7c`. A cut-short or changed file is refused,
  with a box saying so, and nothing is installed.
- **Where it goes:** `%LOCALAPPDATA%\VIgilante\mfg\winmm.dll` (no administrator rights; one of the places the loader
  already searched). In the package layout the places searched first are `bin\mfg` (beside `vigilante.exe`) and
  `Larp\mfg` (one folder up). A different `winmm.dll` already in the per-user folder is only replaced after a
  question, and kept as `winmm.dll.old-<number>`; one in a place searched first is named and left alone.
- **The option tells the truth.** *Frame-generation unlocker* (`VIGILANTE_MFG_UNLOCKER`, still **off by default**)
  now says that it loads a third-party DLL, is only needed where DLSS frame generation is otherwise hidden (RTX 20 and
  30 series, some 40-series setups), is not needed where the game already lists it, and has not been tested with
  VIgilante. Turning it on with no file shows an offer to download it and a line on the row; before, the run only
  logged a warning (the warning now names the launcher's SETUP page).
- The unchanged defaults: no profile value changes, nothing is turned on, "Install missing components" and the question
  at LAUNCH never include it. Texts are in French, Spanish, German and Russian (the launcher has no pt-BR table).
- The credit is in the README's Credits & License section.

## Not tested

- Not played; the game was not run. The DLL was never run or loaded by anyone on this build, so whether v1.7.3 loads
  correctly **under the name `winmm.dll` through VIgilante's loader** (upstream says to rename it `winmm.dll` or
  `version.dll` for a game to load it by name; VODKA loads it by path as `MFGUnlocker.dll`) is unproven, as is any
  gain from it. The user's RTX 4070 lists DLSS frame generation already, so no benefit is claimed for it.
- The real window was not driven (no click on Download, no answer in the boxes): the pages were painted into bitmaps at
  100% and 150% in English and French, and the hash, install and plan logic ran as unit tests. The live download of
  the real release is an ignored test (`live_mfg_download`), run once by hand only if wanted.
- Stability, fidelity and performance of the game with the unlocker on: **not measured**.
