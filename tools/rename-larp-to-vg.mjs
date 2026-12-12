#!/usr/bin/env node
// Renames the workspace's crates away from the larp name: larp-<x> -> vg-<x> (directories, packages,
// dependency entries), larp_<x> -> vg_<x> (Rust paths, log targets, filters), apps/larp -> apps/vigilante
// (the app package `larp` -> `vigilante`; the binary was already `vigilante`).
//
// Repeatable: run it on any branch (own checkout, repo root as the argument) before merging the rename.
// It is idempotent: a second run finds nothing to do.
//
//   node tools/rename-larp-to-vg.mjs [repo-root] [--dry-run]        step 1: crates and paths
//   node tools/rename-larp-to-vg.mjs [repo-root] --env [--dry-run]  step 2: LARP_X -> VIGILANTE_X
//   node tools/rename-larp-to-vg.mjs [repo-root] --names [--dry-run] step 3: larp_x symbols, larp-x thread/temp names, Larp* classes
//
// What it does NOT touch (on purpose, see docs/decisions/vg-rename.md): LARP_* env var names, functions
// and C symbols that happen to start with larp_ (larp_kero_*, larp_track_*, ...), file names and thread names
// such as larp-pipelines-N / larp-image-*.dll / larp-profile-*.log, window class names, user data folders,
// the legacy larp.exe name, upstream URLs, credits and the history (docs/release-notes, LOGBOOK).
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const args = process.argv.slice(2);
const dry = args.includes('--dry-run');
// --env: the second step, after the crates are renamed: the LARP_X environment variable names become VIGILANTE_X.
const envMode = args.includes('--env');
// --names: the third step: what is left in code that is ours and no outside program or old install depends on:
// larp_x identifiers and symbols, larp-x thread and temp names, Larp<Capital> window classes.
const namesMode = args.includes('--names');
// --prose: the fourth step: the word larp in comments and docs that means our own old app becomes VIgilante / vigilante <command>.
// Lines that credit or compare with another project, name old install paths or the larp.exe name are left.
const proseMode = args.includes('--prose');
const root = path.resolve(args.find(a => !a.startsWith('--')) || '.');

const CRATES = ['core', 'formats', 'game', 'gpu', 'hle', 'kerosene', 'loader', 'pe', 'pipeline', 'shader', 'tracy'];
const alt = CRATES.join('|');
const NEW_APP = 'vigilante';

const git = (...a) => execFileSync('git', ['-c', 'safe.directory=*', ...a], { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28 });

// 1. Directories.
const moves = [];
for (const c of CRATES) moves.push([`crates/larp-${c}`, `crates/vg-${c}`]);
moves.push(['apps/larp', `apps/${NEW_APP}`]);
for (const [from, to] of envMode || namesMode || proseMode ? [] : moves) {
  if (!fs.existsSync(path.join(root, from))) continue;
  console.log(`${dry ? 'would move' : 'move'} ${from} -> ${to}`);
  if (!dry) git('mv', from, to);
}

// 2. Text.
const tracked = git('ls-files', '-z', '--cached', '--others', '--exclude-standard').split('\0').filter(Boolean);
const skipPath = p =>
  p === 'LICENSE' ||
  p.startsWith('docs/release-notes/') ||
  p.startsWith('LOGBOOK/') ||
  p.startsWith('shaders/replace/') || // shader sources: the packs are made from them and never rebuilt, even a comment would change them
  p === 'tools/rename-larp-to-vg.mjs' ||
  // Step 2 leaves the files that deal with both spellings (migration, compat) to be edited by hand.
  (envMode && (p.endsWith('/envnames.rs') || p.endsWith('launcher/profile.rs') || p.endsWith('launcher/win_advanced.rs'))) ||
  (!namesMode && /(^|\/)vendor\//.test(p));

// The two shader macros of shaders/replace/view_heap_layout.hlsli are not variables: the packs are made from that file.
const envRules = [
  [/(?<![A-Za-z0-9_])LARP_(?!VIEW_HEAP_SIZE|VIEW_HEAP_LAYOUT_INCLUDED)(?=[A-Z0-9])/g, 'VIGILANTE_'],
];
const stepRules = [
  // C++/Rust mangled names of a crate: the digits before the name are its length.
  [new RegExp(`(_ZN)(\\d+)larp_(${alt})(?![A-Za-z_])`, 'g'), (m, z, n, c) => `${z}${+n - 2}vg_${c}`],
  [new RegExp(`(?<![A-Za-z0-9_])larp-(${alt})(?![A-Za-z0-9_-])`, 'g'), 'vg-$1'],
  [new RegExp(`(?<![A-Za-z0-9_])larp_(${alt})(?![A-Za-z0-9_])`, 'g'), 'vg_$1'],
  [/(?<![A-Za-z0-9_])apps([\\/]+)larp(?![A-Za-z0-9_.-])/g, `apps$1${NEW_APP}`],
  [/(-p |--package[ =])larp(?![A-Za-z0-9_.-])/g, `$1${NEW_APP}`],
  // The package name of the app (Cargo.toml and the lock file).
  [/^name = "larp"$/gm, `name = "${NEW_APP}"`],
  // The default log filter's prefix: every target starting `larp` was a crate of ours; now `vg`.
  [/"info,larp=debug"/g, '"info,vg=debug"'],
  [/every target starting `larp`/g, 'every target starting `vg`'],
];

// Kept on purpose: cache and old-log file names that existing installs hold (larp-image-*.dll, larp-profile-*.log,
// larp-logs-N.zip, larp-x.log), the upstream project (larp-amd), release asset names (larp-vX.Y.Z), .larp-root.
const namesRules = [
  [/(?<![A-Za-z0-9_])larp_(?=[a-z0-9])/g, 'vg_'],
  [/(?<![A-Za-z0-9_.-])larp-(?!image|profile|logs|amd|support|v[A-Za-z0-9]|x\.log|\.log)(?=[a-z])/g, 'vg-'],
  [/(?<![A-Za-z0-9_])Larp(?=(Launcher|Prompt|Popup|Prewarm|UpdateBox|Msg|Files)\b|[A-Za-z]*Test)/g, 'Vigilante'],
];
const vendorRules = [namesRules[0]];
const CREDIT = /GIMZZY|gamingwithhomie|codeberg|larp-amd|larp-support|[Dd]arner|VIctory|Victory|DropItLikeItsHot|vodka|Vect\b|veccnf|ACDevkit|Kerosene|GPL|licen[cs]e|credit|ported|fork|upstream|larp\.exe|[\\/.]larp|larp[\\/]|larp-|larp_/;
const proseRules = [
  [/(?<=`)larp(?=[` '])/g, 'vigilante'],
  [/(?<=--bin )larp\b/g, 'vigilante'],
  [/(?<![A-Za-z0-9_.\\\/"'-])larp (?=(run|shaders|launcher|translate|census|inspect|zip-logs|convert|mods?)\b)/g, 'vigilante '],
  [/(?<![A-Za-z0-9_.\\\/"'-])larp(?![A-Za-z0-9_\-\\\/])(?!\.[a-z])/g, 'VIgilante'],
];
const rules = envMode ? envRules : namesMode ? namesRules : proseMode ? proseRules : stepRules;
let changedFiles = 0, hits = 0;
for (const p of tracked) {
  if (skipPath(p)) continue;
  const full = path.join(root, p);
  let buf;
  try { buf = fs.readFileSync(full); } catch { continue; }
  if (buf.subarray(0, 8000).includes(0)) continue;
  const text = buf.toString('utf8');
  if (!/larp/i.test(text)) continue;
  // Lines that talk about both spellings on purpose (the compat code, its tests, its notes) are left as written.
  const both = /parse_added\(|legacy_targets\(|old crate names|older `LARP_X`|old LARP_X/;
  let out = text.split('\n').map(line => {
    if (both.test(line) || (proseMode && CREDIT.test(line))) return line;
    for (const [re, rep] of namesMode && /(^|\/)vendor\//.test(p) ? vendorRules : rules) {
      hits += [...line.matchAll(re)].length;
      line = line.replace(re, rep);
    }
    return line;
  }).join('\n');
  if (out !== text) {
    changedFiles++;
    if (!dry) fs.writeFileSync(full, out);
  }
}
console.log(`${dry ? 'would change' : 'changed'} ${changedFiles} files, ${hits} replacements`);

// 3. What is left: every remaining larp token, grouped (read it: all of it is deliberate).
const left = new Map();
for (const p of tracked) {
  if (skipPath(p)) continue;
  let text;
  try { text = fs.readFileSync(path.join(root, p)); } catch { continue; }
  if (text.subarray(0, 8000).includes(0)) continue;
  for (const m of text.toString('utf8').matchAll(/[A-Za-z0-9_.-]*larp[A-Za-z0-9_.-]*/gi)) left.set(m[0], (left.get(m[0]) || 0) + 1);
}
const crateLeft = [...left].filter(([k]) => new RegExp(`^(larp[-_](${alt})\\b)|^apps/larp$`).test(k));
console.log(`remaining larp tokens: ${left.size} kinds; crate-shaped ones: ${crateLeft.length}`);
for (const [k, n] of crateLeft) console.log(`  still crate-shaped: ${k} x${n}`);
