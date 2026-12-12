// Publishes a release that tools/release.mjs built. Without --publish or --push-only it only checks and
// says what it would do. docs/making-a-release.md says the rest.
//
//   node tools/publish.mjs save-token            keeps the server token in a file (typed in, not shown)
//   node tools/publish.mjs "<short title>"       checks only
//   node tools/publish.mjs "<short title>" --push-only   pushes main
//   node tools/publish.mjs "<short title>" --publish     pushes main, makes the release and tag, uploads, reads it back
//   node tools/publish.mjs hints "<note>" --out <folder>              checks the pipeline-hints pre-release, sends nothing
//   node tools/publish.mjs hints "<note>" --out <folder> --publish    makes or updates it (see docs/making-a-release.md)
//   node tools/publish.mjs selfcheck                                  checks this script's own rules, no network
//
// Gitea lists a release's assets alphabetically, not in upload order, so the data zip is named VIgilante-data-<v>.zip (it must sort after
// VIgilante-<v>.zip). Upload order:  VIgilante-<v>.zip, its .sig, then VIgilante-data-<v>.zip. Installed
// launchers take the FIRST .zip of the latest release as the update (update.rs::parse_release).
//
// The token is read from VIGILANTE_GITEA_TOKEN or %USERPROFILE%\.vigilante-signing\gitea-token. It is sent
// in a header only and never printed.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { verifyData } from './datazip.mjs';

/** Problems with the order of a release's assets, as the API lists them; what an installed launcher would take. */
export function orderProblems(assets, zipName, dataName) {
  const zips = assets.filter((a) => a.browser_download_url.endsWith('.zip'));
  const problems = [];
  if (zips[0]?.name !== zipName) problems.push(`the first .zip of the release is ${zips[0]?.name}, not ${zipName}: launchers would take it as the update`);
  if (dataName && !zips.some((a) => a.name === dataName)) problems.push(`${dataName} is not on the release`);
  return problems;
}

import { forbidden, get, requireForChecks } from './env.mjs';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const api = 'https://git.gtahub.st/api/v1/repos/johnders/VIgilante';
const tokenFile = get('VIG_GITEA_TOKEN_FILE') || join(homedir(), '.vigilante-signing', 'gitea-token');
const remote = 'vigilante';

const stop = (why) => {
  console.error(`STOPPED: ${why}`);
  process.exit(1);
};
const sshKey = get('VIG_SSH_KEY_FILE') || join(homedir(), '.ssh', 'id_ed25519_gtahub');
const env = { ...process.env };
if (!env.GIT_SSH_COMMAND && existsSync(sshKey)) env.GIT_SSH_COMMAND = `ssh -i "${sshKey.replace(/\\/g, '/')}" -o IdentitiesOnly=yes`;
const git = (...args) => execFileSync('git', args, { cwd: repo, env, maxBuffer: 64 << 20 }).toString().trim();
const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

/** A line typed without being shown. */
function hidden(question) {
  if (!process.stdin.isTTY) stop('no terminal to type the token in: run this in a terminal');
  process.stdout.write(question);
  return new Promise((done) => {
    let typed = '';
    process.stdin.setRawMode(true);
    process.stdin.setEncoding('utf8');
    process.stdin.resume();
    const read = (chunk) => {
      for (const c of chunk) {
        if (c === '\r' || c === '\n') {
          process.stdin.setRawMode(false);
          process.stdin.pause();
          process.stdin.off('data', read);
          process.stdout.write('\n');
          return done(typed.trim());
        }
        if (c === '\u0003') process.exit(1);
        typed = c === '\b' || c === '\u007f' ? typed.slice(0, -1) : typed + c;
      }
    };
    process.stdin.on('data', read);
  });
}

async function saveToken() {
  const token = await hidden('Gitea token (not shown): ');
  if (!/^[0-9a-f]{40}$/i.test(token)) stop('that is not a Gitea token (40 hexadecimal characters); nothing saved');
  mkdirSync(dirname(tokenFile), { recursive: true });
  writeFileSync(tokenFile, `${token}\n`, { mode: 0o600 });
  console.log(`saved in ${tokenFile}`);
}

const token = () => process.env.VIGILANTE_GITEA_TOKEN?.trim() || (existsSync(tokenFile) ? readFileSync(tokenFile, 'utf8').trim() : '');

async function call(path, options = {}) {
  const t = token();
  const headers = { ...(options.headers || {}), ...(t ? { Authorization: `token ${t}` } : {}) };
  const reply = await fetch(`${api}${path}`, { ...options, headers });
  if (reply.status === 404 && !options.method) return null;
  if (!reply.ok) stop(`${options.method || 'GET'} ${path}: HTTP ${reply.status}`);
  return reply.status === 204 ? null : reply.json();
}

const wait = (seconds) => new Promise((done) => setTimeout(done, seconds * 1000));
// A release made before the server has read a new tag is dated 1970, so it never counts as the latest.
const dated = (release) => Date.parse(release.created_at) > Date.parse('2020-01-01');

function selfcheck() {
  const a = (name) => ({ name, browser_download_url: `https://x/${name}` });
  const bad = [];
  const expect = (what, got, want) => got === want || bad.push(`${what}: ${got} (wanted ${want})`);
  expect('exe zip first', orderProblems([a('V-1.zip'), a('V-1.zip.sig'), a('V-1-data.zip')], 'V-1.zip', 'V-1-data.zip').length, 0);
  expect('data zip before the exe zip', orderProblems([a('V-1-data.zip'), a('V-1.zip'), a('V-1.zip.sig')], 'V-1.zip', 'V-1-data.zip').length, 1);
  expect('a .sig first is not a zip', orderProblems([a('V-1.zip.sig'), a('V-1.zip'), a('V-1-data.zip')], 'V-1.zip', 'V-1-data.zip').length, 0);
  expect('data zip missing', orderProblems([a('V-1.zip'), a('V-1.zip.sig')], 'V-1.zip', 'V-1-data.zip').length, 1);
  expect('no assets', orderProblems([], 'V-1.zip', 'V-1-data.zip').length, 2);
  if (bad.length) stop(`selfcheck: ${bad.join('; ')}`);
  console.log('publish selfcheck passed: the exe zip must be the first .zip of the release, the data zip must be listed after it');
}

// The pipeline-hints pre-release: a pre-release (launchers never take it for an app update) holding pipeline-hints.zip,
// re-uploaded only when the hints change. Built by `node tools/release.mjs hints`.
async function hintsRelease(args) {
  const publish = args.includes('--publish');
  const at = args.indexOf('--out');
  const outRoot = at >= 0 ? resolve(args[at + 1]) : process.env.VIGILANTE_RELEASE_OUT ? resolve(process.env.VIGILANTE_RELEASE_OUT) : stop('give --out <folder> (the one node tools/release.mjs hints used)');
  const note = args.find((x, i) => !x.startsWith('--') && args[i - 1] !== '--out');
  if (!note) stop('give a short note, e.g. node tools/publish.mjs hints "pipelines recorded on 2026-12-12" --out <folder>');
  const tag = 'pipeline-hints';
  const zipPath = join(outRoot, 'pipeline-hints', 'pipeline-hints.zip');
  if (!existsSync(zipPath)) stop(`no ${zipPath}: run node tools/release.mjs hints --out ${outRoot} --hints <file>`);
  const problems = verifyData(zipPath, ['hints']);
  if (problems.length) stop(`pipeline-hints.zip: ${problems.join('; ')}`);
  const bytes = readFileSync(zipPath);
  const hash = sha256(bytes);

  let release = await call(`/releases/tags/${tag}`);
  const old = release?.assets?.find((x) => x.name === 'pipeline-hints.zip');
  let same = false;
  if (old) same = sha256(Buffer.from(await (await fetch(old.browser_download_url)).arrayBuffer())) === hash;
  const plan = !release ? 'make the pre-release and upload pipeline-hints.zip' : !old ? 'upload pipeline-hints.zip to the existing pre-release' : same ? 'nothing: the published zip is byte-identical' : 'REPLACE the published pipeline-hints.zip (delete the old asset, upload the new one)';
  console.log(`\n${tag} (pre-release) "Pipeline hints: ${note}"\n  pipeline-hints.zip ${bytes.length} bytes, sha256 ${hash}\n  would: ${plan}`);
  if (release && release.prerelease === false) stop(`${tag} exists but is not a pre-release: launchers could take it as an update`);
  if (!publish) return console.log('checks passed; nothing sent (add --publish)');
  if (same) return console.log('unchanged, nothing sent');
  if (!token()) stop(`no token: run node tools/publish.mjs save-token once (it writes ${tokenFile})`);

  const body = `${note}\n\nBuilt ${new Date().toISOString().slice(0, 10)}. SHA-256 of pipeline-hints.zip: ${hash}\n\nThe launcher does not download these yet (planned for 3.1.1). Unzip pipeline-hints.zip beside vigilante.exe so that hints\\ sits next to it; the first start imports new hints once. This is a pre-release, so launchers never offer it as an app update.\n`;
  if (!release) {
    release = await call('/releases', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ tag_name: tag, target_commitish: 'main', name: `Pipeline hints: ${note}`, body, prerelease: true, draft: false }),
    });
    if (!release.prerelease) stop('the server did not make a pre-release');
  } else {
    release = await call(`/releases/${release.id}`, {
      method: 'PATCH',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ name: `Pipeline hints: ${note}`, body, prerelease: true }),
    });
  }
  if (old) {
    await call(`/releases/${release.id}/assets/${old.id}`, { method: 'DELETE' });
    console.log('removed the old pipeline-hints.zip');
  }
  const form = new FormData();
  form.append('attachment', new Blob([bytes]), 'pipeline-hints.zip');
  await call(`/releases/${release.id}/assets?name=pipeline-hints.zip`, { method: 'POST', body: form });
  console.log('uploaded pipeline-hints.zip');

  // Downloads redirect to a mirror keyed by asset id and name: look again a minute later, without the token.
  for (let tries = 0; tries < 5; tries++) {
    await wait(tries ? 30 : 60);
    const seen = await (await fetch(`${api}/releases/tags/${tag}`)).json();
    const asset = seen.assets?.find((x) => x.name === 'pipeline-hints.zip');
    const got = asset ? sha256(Buffer.from(await (await fetch(asset.browser_download_url)).arrayBuffer())) : '';
    if (got === hash) {
      const latest = await (await fetch(`${api}/releases/latest`)).json();
      if (latest.tag_name === tag) stop(`${tag} is listed as the latest release: launchers would take it`);
      console.log(`public download check: same bytes (${asset.browser_download_url}); the latest release is still ${latest.tag_name}`);
      return console.log(`released: https://git.gtahub.st/johnders/VIgilante/releases/tag/${tag}`);
    }
  }
  stop('the public download of pipeline-hints.zip does not match after 5 looks');
}

async function main() {
  const args = process.argv.slice(2);
  if (args[0] === 'save-token') return saveToken();
  if (args[0] === 'selfcheck') return selfcheck();
  if (args[0] === 'hints') return hintsRelease(args.slice(1));
  const publish = args.includes('--publish');
  const push = publish || args.includes('--push-only');
  const at = args.indexOf('--out');
  const outRoot = at >= 0 ? resolve(args[at + 1]) : process.env.VIGILANTE_RELEASE_OUT ? resolve(process.env.VIGILANTE_RELEASE_OUT) : stop('give --out <release folder> or set VIGILANTE_RELEASE_OUT');
  const title = args.find((a, i) => !a.startsWith('--') && args[i - 1] !== '--out');
  if (!title) stop('give a short title, e.g. node tools/publish.mjs "water squares fixed"');

  const version = /^\[workspace\.package\][^[]*?^version\s*=\s*"([^"]+)"/ms.exec(readFileSync(join(repo, 'Cargo.toml'), 'utf8'))?.[1];
  const tag = `v${version}`;
  const out = join(outRoot, version);
  const zipName = `VIgilante-${version}.zip`;
  const dataName = `VIgilante-data-${version}.zip`;
  // This order is the upload order: the exe zip first, its .sig, then the data zip.
  const assets = [zipName, `${zipName}.sig`, dataName];

  if (git('status', '--porcelain', '--untracked-files=no')) stop('uncommitted changes');
  for (const name of [...assets, 'vigilante.exe', 'SHA256SUMS.txt', 'RELEASE-NOTES.md']) {
    if (!existsSync(join(out, name))) stop(`no ${name} in ${out}: run node tools/release.mjs`);
  }
  const sums = readFileSync(join(out, 'SHA256SUMS.txt'), 'utf8');
  for (const name of [zipName, 'vigilante.exe', dataName]) {
    if (!sums.includes(`${sha256(readFileSync(join(out, name)))}  ${name}`)) stop(`${name} is not the one in SHA256SUMS.txt`);
  }
  const tar = join(process.env.SystemRoot, 'System32', 'tar.exe');
  // The exe zip holds vigilante.exe only; the data zip is checked on its own terms.
  const listed = execFileSync(tar, ['-tf', zipName], { cwd: out }).toString().split(/\r?\n/).filter(Boolean);
  if (listed.join() !== 'vigilante.exe') stop(`the zip holds ${listed.join(', ')}`);
  const dataProblems = verifyData(join(out, dataName));
  if (dataProblems.length) stop(`${dataName}: ${dataProblems.join('; ')}`);
  execFileSync(process.execPath, [join(repo, 'tools', 'release.mjs'), 'check', join(out, 'vigilante.exe')], { stdio: 'inherit' });
  const sourced = Number(git('log', '-1', '--format=%ct', '--', 'apps', 'crates', 'locales', 'Cargo.toml', 'Cargo.lock'));
  if (statSync(join(out, 'vigilante.exe')).mtimeMs / 1000 < sourced) stop('the program is older than the last source commit: build again');
  const notes = readFileSync(join(out, 'RELEASE-NOTES.md'), 'utf8');
  const written = readFileSync(join(repo, 'docs', 'release-notes', `${version}.md`), 'utf8').trimEnd();
  if (!notes.startsWith(written)) stop('RELEASE-NOTES.md is not the notes now in docs: build again');

  git('fetch', '-q', remote, 'main');
  const head = git('rev-parse', 'HEAD');
  const main_ = git('rev-parse', 'FETCH_HEAD');
  try {
    git('merge-base', '--is-ancestor', main_, head);
  } catch {
    stop(`main on the server (${main_.slice(0, 8)}) is not part of this branch: merge it first`);
  }
  const added = git('log', '-p', '--format=%an <%ae>%n%B', `${main_}..${head}`).split('\n').filter((l) => !l.startsWith('-')).join('\n');
  requireForChecks();
  const leaked = forbidden().filter(([, pattern]) => pattern.test(added)).map(([what]) => what);
  if (leaked.length) stop(`personal values of this PC are in the new commits (${[...new Set(leaked)].join(', ')}): see docs/decisions/0003-local-env-for-personal-values.md`);
  const tagged = git('ls-remote', remote, `refs/tags/${tag}`).split(/\s/)[0];
  if (tagged && tagged !== head) {
    // Later commits may follow a tag (tooling, docs), as long as they are not part of the program.
    try {
      git('diff', '--quiet', tagged, head, '--', 'apps', 'crates', 'locales', 'Cargo.toml', 'Cargo.lock');
    } catch {
      stop(`${tag} is already on the server with other source`);
    }
  }

  console.log(`\n${tag} "VIgilante ${version}: ${title}"\n  commit ${head.slice(0, 8)} (main on the server: ${main_.slice(0, 8)}, ${git('rev-list', '--count', `${main_}..${head}`)} new)\n  files ${assets.join(', ')}`);
  if (!push) return console.log('checks passed; nothing sent (add --publish)');
  if (publish && !token()) stop(`no token: run node tools/publish.mjs save-token once (it writes ${tokenFile})`);

  if (main_ !== head) git('push', '-q', remote, `${head}:refs/heads/main`);
  console.log(`pushed: main is at ${head.slice(0, 8)}`);
  if (!publish) return console.log('no release made (add --publish)');

  // The server makes the tag itself, with the release: a release for a tag pushed beforehand is dated 1970
  // here, never counts as the latest, and launchers see no update.
  const commit = tagged || head;
  let release = await call(`/releases/tags/${tag}`);
  if (release && !dated(release)) {
    await call(`/releases/${release.id}`, { method: 'DELETE' });
    release = null;
  }
  if (!release) {
    if (git('ls-remote', remote, `refs/tags/${tag}`)) git('push', '-q', remote, `:refs/tags/${tag}`);
    await wait(10);
    release = await call('/releases', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ tag_name: tag, target_commitish: commit, name: `VIgilante ${version}: ${title}`, body: notes }),
    });
  }
  if (!dated(release)) stop('the server dated the release 1970');
  if (release.body !== notes) {
    // The text of an existing release follows RELEASE-NOTES.md (a re-run after a fix).
    release = await call(`/releases/${release.id}`, { method: 'PATCH', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ body: notes }) });
    console.log('release text updated');
  }
  git('fetch', '-q', '--force', remote, `refs/tags/${tag}:refs/tags/${tag}`);
  if (git('rev-parse', `${tag}^{commit}`) !== commit) stop(`${tag} is not at ${commit.slice(0, 8)}`);
  console.log(`${tag} is at ${commit.slice(0, 8)}`);
  if (release.assets?.some((a) => a.name === dataName) && !release.assets.some((a) => a.name === zipName)) {
    stop(`${dataName} is on the release before ${zipName}: launchers would take it as the update; fix the release by hand first`);
  }
  for (const name of assets) {
    if (release.assets?.some((a) => a.name === name)) continue;
    const form = new FormData();
    form.append('attachment', new Blob([readFileSync(join(out, name))]), name);
    await call(`/releases/${release.id}/assets?name=${encodeURIComponent(name)}`, { method: 'POST', body: form });
    console.log(`uploaded ${name}`);
  }

  // What users get, read back without the token.
  const seen = await (await fetch(`${api}/releases/latest`)).json();
  if (seen.tag_name !== tag) stop(`the latest release reads ${seen.tag_name}, not ${tag}`);
  console.log(`assets as listed: ${seen.assets.map((a) => a.name).join(', ')}`);
  const order = orderProblems(seen.assets, zipName, dataName);
  if (order.length) stop(order.join('; '));
  console.log(`the first .zip of the release is ${zipName} (what launchers take as the update); ${dataName} follows`);
  for (const name of assets) {
    const asset = seen.assets.find((a) => a.name === name);
    if (!asset) stop(`${name} is not on the release`);
    const got = Buffer.from(await (await fetch(asset.browser_download_url)).arrayBuffer());
    if (sha256(got) !== sha256(readFileSync(join(out, name)))) stop(`${name} downloads different bytes`);
    console.log(`read back ${name}: same bytes`);
  }
  console.log(`released: https://git.gtahub.st/johnders/VIgilante/releases/tag/${tag}`);
}

await main();
