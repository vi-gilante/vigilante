// Builds the AMD test package: unsigned, publishes nothing. The build environment is release.mjs's,
// so nothing about the build PC is in the program; its own `check` is run on the result.
//
//   node tools/amd-test-package.mjs <empty output folder>
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const out = resolve(process.argv[2] ?? '');
if (!process.argv[2]) throw new Error('name the output folder');
if (existsSync(out) && readdirSync(out).length) throw new Error(`${out} is not empty`);

const home = homedir();
const cargoHome = process.env.CARGO_HOME || join(home, '.cargo');
const rustupHome = process.env.RUSTUP_HOME || join(home, '.rustup');
const targetDir = join(repo, 'target', 'dist');
const remap = [[home, 'home'], [rustupHome, 'rustup'], [cargoHome, 'cargo'], [repo, 'vigilante']];
const trim = [cargoHome, repo].map((p) => `/d1trimfile:${p}\\`).join(' ');
const env = {
  ...process.env,
  CARGO_TARGET_DIR: targetDir,
  CARGO_ENCODED_RUSTFLAGS: remap.map(([from, to]) => `--remap-path-prefix=${from}=${to}`).join('\x1f'),
  CFLAGS: trim,
  CXXFLAGS: trim,
};
execFileSync('cargo', ['build', '--release', '-p', 'larp'], { cwd: repo, env, stdio: 'inherit' });
const built = join(targetDir, 'release', 'vigilante.exe');
execFileSync('node', [join(repo, 'tools', 'release.mjs'), 'check', built], { cwd: repo, stdio: 'inherit' });

mkdirSync(out, { recursive: true });
copyFileSync(built, join(out, 'vigilante.exe'));
copyFileSync(join(targetDir, 'release', 'vigilante.pdb'), join(out, 'vigilante.pdb'));
copyFileSync(join(repo, 'docs', 'amd-test', 'TESTING.md'), join(out, 'TESTING.md'));
copyFileSync(join(repo, 'LICENSE'), join(out, 'LICENSE'));
cpSync(join(repo, 'docs', 'amd-test', 'profiles'), join(out, 'profiles'), { recursive: true });

// The replacement shaders as the build compiled them, with the list of their files.
const shaders = join(out, 'shader-replace');
cpSync(join(repo, 'target', 'shader-replace'), shaders, { recursive: true, filter: (p) => !p.endsWith('.part') });
const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));
const listed = walk(shaders).map((p) => relative(shaders, p).replace(/\\/g, '/')).sort();
writeFileSync(join(shaders, 'manifest.txt'), `${listed.join('\n')}\n`);

const sums = ['vigilante.exe', 'vigilante.pdb']
  .map((n) => `${createHash('sha256').update(readFileSync(join(out, n))).digest('hex')}  ${n}\n`)
  .join('');
writeFileSync(join(out, 'SHA256SUMS.txt'), sums);
console.log(`\nready in ${out}: ${listed.length} replacement shader files\n${sums}`);
