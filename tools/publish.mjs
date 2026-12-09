// Publishes a release that tools/release.mjs built. Without --publish or --push-only it only checks and
// says what it would do. docs/making-a-release.md says the rest.
//
//   node tools/publish.mjs save-token            keeps the server token in a file (typed in, not shown)
//   node tools/publish.mjs "<short title>"       checks only
//   node tools/publish.mjs "<short title>" --push-only   pushes main
//   node tools/publish.mjs "<short title>" --publish     pushes main, makes the release and tag, uploads, reads it back
//
// The token is read from VIGILANTE_GITEA_TOKEN or %USERPROFILE%\.vigilante-signing\gitea-token. It is sent
// in a header only and never printed.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const api = 'https://git.gtahub.st/api/v1/repos/johnders/VIgilante';
const tokenFile = join(homedir(), '.vigilante-signing', 'gitea-token');
const remote = 'vigilante';

const stop = (why) => {
  console.error(`STOPPED: ${why}`);
  process.exit(1);
};
const sshKey = join(homedir(), '.ssh', 'id_ed25519_gtahub');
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

async function main() {
  const args = process.argv.slice(2);
  if (args[0] === 'save-token') return saveToken();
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
  const assets = [zipName, `${zipName}.sig`];

  if (git('status', '--porcelain', '--untracked-files=no')) stop('uncommitted changes');
  for (const name of [...assets, 'vigilante.exe', 'SHA256SUMS.txt', 'RELEASE-NOTES.md']) {
    if (!existsSync(join(out, name))) stop(`no ${name} in ${out}: run node tools/release.mjs`);
  }
  const sums = readFileSync(join(out, 'SHA256SUMS.txt'), 'utf8');
  for (const name of [zipName, 'vigilante.exe']) {
    if (!sums.includes(`${sha256(readFileSync(join(out, name)))}  ${name}`)) stop(`${name} is not the one in SHA256SUMS.txt`);
  }
  const tar = join(process.env.SystemRoot, 'System32', 'tar.exe');
  const listed = execFileSync(tar, ['-tf', zipName], { cwd: out }).toString().split(/\r?\n/).filter(Boolean);
  if (listed.join() !== 'vigilante.exe') stop(`the zip holds ${listed.join(', ')}`);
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
  const user = userInfo().username.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  if (new RegExp(`(Users|home)[\\\\/]+${user}(?![A-Za-z0-9])`, 'i').test(added)) stop('a path of this PC is in the new commits');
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
  git('fetch', '-q', '--force', remote, `refs/tags/${tag}:refs/tags/${tag}`);
  if (git('rev-parse', `${tag}^{commit}`) !== commit) stop(`${tag} is not at ${commit.slice(0, 8)}`);
  console.log(`${tag} is at ${commit.slice(0, 8)}`);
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
