// Packs and checks the data zips: hints and shader-replace-fixes, with a manifest that lists every file's SHA-256.
// Used by release.mjs (VIgilante-<version>-data.zip) and publish.mjs (VIgilante-<version>-data.zip, and
// pipeline-hints.zip for the pipeline-hints pre-release). Nothing here publishes anything.
//
//   node tools/datazip.mjs selfcheck      packs and checks a made-up fixture, and checks that bad zips are refused
//   node tools/datazip.mjs verify <zip>   checks a data zip (hints and fixes allowed) and prints what it holds
//
// Layout, unpacked beside vigilante.exe:  manifest.txt, hints\<name>.hints, shader-replace-fixes\<set>\...
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const HINTS_MAGIC = 'LRPSHD01';
const tarExe = () => join(process.env.SystemRoot || 'C:\\Windows', 'System32', 'tar.exe');
export const sha256 = (path) => createHash('sha256').update(readFileSync(path)).digest('hex');
const walk = (dir) => readdirSync(dir).flatMap((n) => (statSync(join(dir, n)).isDirectory() ? walk(join(dir, n)) : [join(dir, n)]));

/** Why a hints file may not be shipped; null when it may be. */
export function hintsProblem(path) {
  if (!existsSync(path)) return `no hints file at ${path}`;
  if (!path.toLowerCase().endsWith('.hints')) return `${path} does not end in .hints`;
  const bytes = readFileSync(path);
  if (bytes.length < 1024) return `${path} is only ${bytes.length} bytes`;
  if (bytes.subarray(0, 8).toString('latin1') !== HINTS_MAGIC) return `${path} does not start with ${HINTS_MAGIC}`;
  return null;
}

/**
 * Stages `hints` (files) and `fixes` (a folder, optional) under <out>/<stageName>, writes manifest.txt and packs
 * <out>/<zipName>. Returns the zip's path. The stage folder is this function's own and is replaced.
 */
export function packData({ out, stageName, zipName, hints, fixes }) {
  for (const h of hints) {
    const why = hintsProblem(h);
    if (why) throw new Error(why);
  }
  if (!hints.length) throw new Error('no hints file given');
  const stage = join(out, stageName);
  rmSync(stage, { recursive: true, force: true });
  mkdirSync(join(stage, 'hints'), { recursive: true });
  for (const h of hints) cpSync(h, join(stage, 'hints', h.split(/[\\/]/).pop()));
  if (fixes) {
    if (!existsSync(fixes)) throw new Error(`no fixes folder at ${fixes} (a build fills it)`);
    cpSync(fixes, join(stage, 'shader-replace-fixes'), { recursive: true, filter: (p) => !p.endsWith('.part') });
  }
  const files = walk(stage).map((p) => relative(stage, p).replace(/\\/g, '/')).sort();
  writeFileSync(join(stage, 'manifest.txt'), `${files.map((f) => `${sha256(join(stage, f))}  ${f}`).join('\n')}\n`);
  const zip = join(out, zipName);
  rmSync(zip, { force: true });
  execFileSync(tarExe(), ['-a', '-cf', join('..', zipName), ...readdirSync(stage)], { cwd: stage });
  return zip;
}

/** Problems with a data zip; empty when it is as packed. `tops` are the top-level names allowed besides manifest.txt. */
export function verifyData(zip, tops = ['hints', 'shader-replace-fixes']) {
  const problems = [];
  const listed = execFileSync(tarExe(), ['-tf', zip]).toString().split(/\r?\n/).filter(Boolean);
  for (const entry of listed) {
    const e = entry.replace(/\\/g, '/');
    if (e.startsWith('/') || /^[A-Za-z]:/.test(e) || e.split('/').includes('..')) problems.push(`unsafe path ${entry}`);
    else if (e !== 'manifest.txt' && !tops.includes(e.split('/')[0])) problems.push(`${entry} is not manifest.txt or under ${tops.join(', ')}`);
  }
  if (problems.length) return problems;
  const dir = mkdtempSync(join(tmpdir(), 'vigilante-datazip-'));
  try {
    execFileSync(tarExe(), ['-xf', zip, '-C', dir]);
    if (!existsSync(join(dir, 'manifest.txt'))) return ['no manifest.txt'];
    const listedFiles = new Map();
    for (const line of readFileSync(join(dir, 'manifest.txt'), 'utf8').split('\n').filter(Boolean)) {
      const m = /^([0-9a-f]{64})  (.+)$/.exec(line);
      if (!m) problems.push(`bad manifest line: ${line}`);
      else listedFiles.set(m[2], m[1]);
    }
    const present = walk(dir).map((p) => relative(dir, p).replace(/\\/g, '/')).filter((p) => p !== 'manifest.txt');
    for (const f of present) {
      if (!listedFiles.has(f)) problems.push(`${f} is in the zip but not in manifest.txt`);
      else if (sha256(join(dir, f)) !== listedFiles.get(f)) problems.push(`${f} differs from manifest.txt`);
    }
    for (const f of listedFiles.keys()) if (!present.includes(f)) problems.push(`${f} is in manifest.txt but not in the zip`);
    const hints = present.filter((f) => f.startsWith('hints/'));
    if (!hints.length) problems.push('no hints file');
    for (const f of hints) {
      const why = hintsProblem(join(dir, f));
      if (why) problems.push(why.replace(dir, ''));
    }
    return problems;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function selfcheck() {
  const dir = mkdtempSync(join(tmpdir(), 'vigilante-datazip-check-'));
  const fail = (m) => { console.error(`SELFCHECK FAILED: ${m}`); process.exitCode = 1; };
  try {
    const hints = join(dir, 'pipelines-0.0.0.hints');
    writeFileSync(hints, Buffer.concat([Buffer.from(HINTS_MAGIC), Buffer.alloc(2048, 7)]));
    const fixes = join(dir, 'fx', 'local-shadow');
    mkdirSync(join(fixes, 'heap-2097152'), { recursive: true });
    writeFileSync(join(fixes, 'aa.compute.dxil'), 'one');
    writeFileSync(join(fixes, 'heap-2097152', 'aa.compute.dxil'), 'two');
    const good = packData({ out: dir, stageName: 'stage', zipName: 'good.zip', hints: [hints], fixes: join(dir, 'fx') });
    const p = verifyData(good);
    p.length ? fail(`a good zip was refused: ${p.join('; ')}`) : console.log('ok: packed and verified a data zip with hints and fixes');
    const only = packData({ out: dir, stageName: 'stage2', zipName: 'hints-only.zip', hints: [hints] });
    const q = verifyData(only, ['hints']);
    q.length ? fail(`hints-only zip refused: ${q.join('; ')}`) : console.log('ok: packed and verified a hints-only zip');
    if (!verifyData(good, ['hints']).length) fail('fixes in a hints-only zip were not refused'); else console.log('ok: fixes in a hints-only zip are refused');
    // A zip with a file the manifest does not list, and one with a changed file.
    const stage = join(dir, 'stage');
    writeFileSync(join(stage, 'hints', 'stray.hints'), Buffer.concat([Buffer.from(HINTS_MAGIC), Buffer.alloc(2048, 1)]));
    execFileSync(tarExe(), ['-a', '-cf', join('..', 'stray.zip'), ...readdirSync(stage)], { cwd: stage });
    if (!verifyData(join(dir, 'stray.zip')).some((x) => x.includes('not in manifest.txt'))) fail('a file missing from the manifest was not found'); else console.log('ok: a file missing from the manifest is refused');
    writeFileSync(join(stage, 'hints', 'pipelines-0.0.0.hints'), Buffer.concat([Buffer.from(HINTS_MAGIC), Buffer.alloc(2048, 9)]));
    rmSync(join(stage, 'hints', 'stray.hints'));
    execFileSync(tarExe(), ['-a', '-cf', join('..', 'changed.zip'), ...readdirSync(stage)], { cwd: stage });
    if (!verifyData(join(dir, 'changed.zip')).some((x) => x.includes('differs from manifest.txt'))) fail('a changed file was not found'); else console.log('ok: a changed file is refused');
    writeFileSync(join(dir, 'bad.hints'), 'not a hints file'.repeat(200));
    try { packData({ out: dir, stageName: 's3', zipName: 'bad.zip', hints: [join(dir, 'bad.hints')] }); fail('a file without the header was packed'); } catch { console.log('ok: a hints file without the LRPSHD01 header is refused'); }
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  if (!process.exitCode) console.log('datazip selfcheck passed');
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [cmd, arg] = process.argv.slice(2);
  if (cmd === 'selfcheck') selfcheck();
  else if (cmd === 'verify' && arg) {
    const p = verifyData(resolve(arg));
    if (p.length) { console.error(`NOT a good data zip:\n  ${p.join('\n  ')}`); process.exit(1); }
    console.log(`good data zip: ${execFileSync(tarExe(), ['-tf', resolve(arg)]).toString().split(/\r?\n/).filter((x) => x && !x.endsWith('/')).join(', ')}`);
  } else console.log(readFileSync(fileURLToPath(import.meta.url), 'utf8').split('\n').slice(0, 9).join('\n'));
}
