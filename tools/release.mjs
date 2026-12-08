// Builds, checks, packs and signs a release. Publishes nothing. docs/making-a-release.md says the rest.
//
//   node tools/release.mjs [--out D:\VIgilante-release]    the release of the version in Cargo.toml
//   node tools/release.mjs check <exe>                     only the checks on a built program
import { execFileSync } from 'node:child_process';
import { createHash, createPrivateKey, sign } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, renameSync, statSync, writeFileSync } from 'node:fs';
import { homedir, hostname, userInfo } from 'node:os';
import { dirname, join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const home = homedir();
const cargoHome = process.env.CARGO_HOME || join(home, '.cargo');
const rustupHome = process.env.RUSTUP_HOME || join(home, '.rustup');
const targetDir = join(repo, 'target', 'dist');

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
/** A path as a pattern that takes either slash. */
const anySlash = (p) => escape(p).replace(/\\\\|\//g, '[\\\\/]+');

/** What must not be in the program: whose PC and folders built it. Worked out here, so none of it is in the repository. */
function personal() {
  const user = userInfo().username;
  const machine = hostname();
  const emails = new Set();
  try {
    for (const line of execFileSync('git', ['config', '--get-all', 'user.email'], { cwd: repo }).toString().split('\n')) {
      if (line.includes('@') && !line.endsWith('.local')) emails.add(line.trim());
    }
  } catch { /* none set */ }
  for (const extra of (process.env.VIGILANTE_PRIVATE || '').split(';')) if (extra) emails.add(extra);
  const found = [
    ['a user folder path', /[A-Za-z]:[\\/]+Users[\\/]+[^\\/\0"<>|*?%$]{1,40}[\\/]/i],
    ['the user name in a path', new RegExp(`(Users|home)[\\\\/]+${escape(user)}(?![A-Za-z0-9])|[\\\\/]${escape(user)}[\\\\/]`, 'i')],
    ['the home folder', new RegExp(anySlash(home), 'i')],
    ['the source folder', new RegExp(anySlash(repo), 'i')],
    ['the cargo folder', new RegExp(anySlash(cargoHome), 'i')],
    ['a symbol file with its folder', /[A-Za-z]:[\\/][^\0"<>|*?]{0,200}\.pdb/i],
    ['the machine name', new RegExp(`\\\\\\\\${escape(machine)}[\\\\/]|${escape(machine)}\\\\${escape(user)}`, 'i')],
  ];
  if (machine.length >= 8) found.push(['the machine name', new RegExp(`(?<![A-Za-z0-9])${escape(machine)}(?![A-Za-z0-9])`, 'i')]);
  for (const email of emails) found.push(['an email address', new RegExp(escape(email), 'i')]);
  return found;
}

/** Problems with the program at `path`; empty when it may be released. */
function check(path) {
  const bytes = readFileSync(path);
  const views = [bytes.toString('latin1'), bytes.toString('utf16le'), bytes.subarray(1).toString('utf16le')];
  const problems = [];
  for (const [what, pattern] of personal()) {
    const all = new RegExp(pattern.source, pattern.flags + 'g');
    const count = views.reduce((n, view) => n + (view.match(all)?.length ?? 0), 0);
    if (count) problems.push(`${what}: ${count} times`);
  }
  const wide = views[1] + views[2];
  if (!wide.includes('VIgilante project') || !wide.includes('ProductVersion')) problems.push('no version information');
  if (!views[0].includes('requestedExecutionLevel')) problems.push('no manifest');
  return problems;
}

function must(path) {
  const problems = check(path);
  if (problems.length) {
    console.error(`NOT releasable: ${path}\n  ${problems.join('\n  ')}`);
    process.exit(1);
  }
  console.log(`checked: no user, folder, machine or email in ${path}; version information and manifest present`);
}

const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');

function release(outRoot) {
  if (execFileSync('tasklist', ['/FI', 'IMAGENAME eq vigilante.exe', '/NH']).toString().toLowerCase().includes('vigilante.exe')) {
    throw new Error('vigilante.exe is running: close the game and the launcher first (a build spoils a play test)');
  }
  const version = /^\[workspace\.package\][^[]*?^version\s*=\s*"([^"]+)"/ms.exec(readFileSync(join(repo, 'Cargo.toml'), 'utf8'))?.[1];
  if (!version) throw new Error('no version in Cargo.toml');
  const tag = `v${version}`;
  const keyPath = process.env.VIGILANTE_SIGNING_KEY || join(home, '.vigilante-signing', 'release-key.pem');
  if (!existsSync(keyPath)) throw new Error(`no signing key at ${keyPath}: restore the backup (a new key would be refused by every installed copy)`);

  // The folders of this PC are rewritten in what the compilers put into the program. Later rules win.
  const remap = [[home, 'home'], [rustupHome, 'rustup'], [cargoHome, 'cargo'], [repo, 'vigilante']];
  const trim = [cargoHome, repo].map((p) => `/d1trimfile:${p}\\`).join(' ');
  const env = {
    ...process.env,
    CARGO_TARGET_DIR: targetDir,
    // Setting this replaces .cargo/config.toml's rustflags, so the static runtime is named here too.
    CARGO_ENCODED_RUSTFLAGS: ['-Ctarget-feature=+crt-static', ...remap.map(([from, to]) => `--remap-path-prefix=${from}=${to}`)].join('\x1f'),
    CFLAGS: trim,
    CXXFLAGS: trim,
  };
  execFileSync('cargo', ['build', '--release', '-p', 'larp'], { cwd: repo, env, stdio: 'inherit' });
  const built = join(targetDir, 'release', 'vigilante.exe');
  must(built);

  const out = join(outRoot, version);
  if (existsSync(out)) {
    // An earlier build of this version is kept.
    const kept = `${out}.before-${new Date().toISOString().replace(/[:.]/g, '-')}`;
    renameSync(out, kept);
    console.log(`the earlier build is now ${kept}`);
  }
  mkdirSync(out, { recursive: true });
  const exe = join(out, 'vigilante.exe');
  copyFileSync(built, exe);
  copyFileSync(join(targetDir, 'release', 'vigilante.pdb'), join(out, 'vigilante.pdb'));

  const zipName = `VIgilante-${version}.zip`;
  const zip = join(out, zipName);
  const tar = join(process.env.SystemRoot, 'System32', 'tar.exe');
  execFileSync(tar, ['-a', '-cf', zipName, 'vigilante.exe'], { cwd: out });
  const listed = execFileSync(tar, ['-tf', zipName], { cwd: out }).toString().split(/\r?\n/).filter(Boolean);
  if (listed.join() !== 'vigilante.exe') throw new Error(`the zip holds ${listed.join(', ')}`);

  // The signature covers the version and the zip's SHA-256 (apps/larp/src/launcher/signature.rs).
  const message = Buffer.from(`vigilante-update\n${tag}\n${sha256(zip)}\n`);
  const signature = sign('sha256', message, { key: createPrivateKey(readFileSync(keyPath)), dsaEncoding: 'ieee-p1363' });
  writeFileSync(`${zip}.sig`, `${signature.toString('hex')}\n`);
  // Checked by the program's own code with its own built-in key.
  execFileSync('cargo', ['test', '-q', '-p', 'larp', 'the_release_on_disk_is_signed', '--', '--ignored'], {
    cwd: repo,
    env: { ...process.env, VIGILANTE_VERIFY_ZIP: zip, VIGILANTE_VERIFY_TAG: tag },
    stdio: 'inherit',
  });

  // The replacement shaders for AMD cards, published on their own pre-release tagged shader-replace-amd.
  const amd = join(out, 'shader-replace-amd');
  cpSync(join(repo, 'target', 'shader-replace'), amd, { recursive: true, filter: (p) => !p.endsWith('.part') });
  writeFileSync(join(amd, 'amd.txt'), `Replacement shaders for AMD cards, built with VIgilante ${version}.\n`);
  const folders = readFileSync(join(repo, 'crates', 'larp-core', 'src', 'shader_folders.rs'), 'utf8');
  const revision = /AMD_REVISION: u32 = (\d+);/.exec(folders)?.[1];
  if (!revision) throw new Error('no AMD_REVISION in shader_folders.rs');
  writeFileSync(join(amd, 'revision.txt'), `${revision}\n`);
  const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));
  const files = walk(amd).map((p) => relative(amd, p).replace(/\\/g, '/')).filter((p) => p !== 'manifest.txt').sort();
  writeFileSync(join(amd, 'manifest.txt'), `${files.join('\n')}\n`);
  execFileSync(tar, ['-a', '-cf', join('..', 'shader-replace-amd.zip'), ...readdirSync(amd)], { cwd: amd });

  const sums = `${sha256(zip)}  ${zipName}\n${sha256(exe)}  vigilante.exe\n`;
  writeFileSync(join(out, 'SHA256SUMS.txt'), sums);
  const notes = join(repo, 'docs', 'release-notes', `${version}.md`);
  if (!existsSync(notes)) throw new Error(`write ${notes} first`);
  writeFileSync(join(out, 'RELEASE-NOTES.md'), `${readFileSync(notes, 'utf8').trimEnd()}\n\n## SHA-256\n\n\`\`\`\n${sums}\`\`\`\n`);
  console.log(`\nready in ${out}\n  to publish: ${zipName} and ${zipName}.sig, with RELEASE-NOTES.md as the text\n${sums}`);
}

const args = process.argv.slice(2);
if (args[0] === 'check') {
  must(resolve(args[1]));
} else {
  const at = args.indexOf('--out');
  release(at >= 0 ? resolve(args[at + 1]) : 'D:\\VIgilante-release');
}
