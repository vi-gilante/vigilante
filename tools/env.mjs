// The one place that reads this PC's personal values (folders, user name, machine name, email) for the tools.
// They live in a git-ignored `.env` file, never in a tracked file. See docs/decisions/0003-local-env-for-personal-values.md.
//
// Lookup order for each key:
//   1. the process environment (an exported VIG_X wins, handy for one-off runs and CI)
//   2. the file named by VIG_ENV_FILE, if set
//   3. `.env` in the repository root (the folder above tools/)
//   4. `.env` in each folder above the repository, nearest first (the hub root, when the repository is a worktree under it)
// The file format is `KEY=value` per line, `#` starts a comment line, matching quotes around a value are removed,
// nothing is expanded. Tokens, keys and passwords are never values here: only the *location* of their file is.
//
//   node tools/env.mjs keys     prints the key names that are set (never the values)
//   node tools/env.mjs where    prints which file the values came from
import { existsSync, readFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = resolve(here, '..');

/** Every key the tools know, with what it is. `.env.example` mirrors this list. */
export const KEYS = {
  VIG_HUB: 'the release hub folder (holds forks, hints, releases, tools)',
  VIG_RUN_DIR: 'the folder the game and its caches are run from',
  VIG_BUILD_TARGET_DIR: 'cargo target folder kept outside the repository',
  VIG_PROFILE_DIR: 'the Windows user profile folder',
  VIG_USER_NAME: 'the Windows user name',
  VIG_MACHINE_NAME: 'this PC\'s name',
  VIG_EMAIL: 'the owner\'s email address',
  VIG_SIGNING_DIR: 'the folder with the release key and the tokens',
  VIG_RELEASE_KEY_FILE: 'the release signing key file (its location only)',
  VIG_GITEA_TOKEN_FILE: 'the Gitea token file (its location only)',
  VIG_GITHUB_TOKEN_FILE: 'the GitHub mirror token file (its location only)',
  VIG_SSH_KEY_FILE: 'the ssh key used to push to Gitea (its location only)',
  VIG_DOWNLOADS_DIR: 'where release-downloads.js puts its output',
  VIG_FORBIDDEN: 'more strings that must never appear in tracked files or the program, separated by ;',
};

/** Candidate files, in lookup order. */
export function candidates() {
  const list = [];
  if (process.env.VIG_ENV_FILE) list.push(resolve(process.env.VIG_ENV_FILE));
  let dir = REPO_ROOT;
  for (let i = 0; i < 6; i++) {
    list.push(join(dir, '.env'));
    const up = dirname(dir);
    if (up === dir) break;
    dir = up;
  }
  return list;
}

export function parse(text) {
  const out = {};
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line || line.startsWith('#')) continue;
    const eq = line.indexOf('=');
    if (eq < 1) continue;
    let value = line.slice(eq + 1).trim();
    if (value.length >= 2 && (value[0] === '"' || value[0] === "'") && value.at(-1) === value[0]) value = value.slice(1, -1);
    out[line.slice(0, eq).trim()] = value;
  }
  return out;
}

let cache = null;
/** { values, file } : the first existing .env, or none. Process variables are applied per key in `get`. */
export function load() {
  if (cache) return cache;
  cache = { values: {}, file: null };
  for (const file of candidates()) {
    if (existsSync(file)) {
      cache = { values: parse(readFileSync(file, 'utf8')), file };
      break;
    }
  }
  return cache;
}

/** The value of `key`, or '' when it is not set anywhere. */
export function get(key) {
  return (process.env[key] ?? load().values[key] ?? '').trim();
}

/** The value of `key`; stops with a message saying where to set it when it is missing. */
export function need(key, why = '') {
  const v = get(key);
  if (v) return v;
  const where = load().file ? `add it to ${load().file}` : `create .env from .env.example (in the hub root or the repository root)`;
  console.error(`${key} is not set${why ? ` (${why})` : ''}: ${where}, or export ${key}. ${KEYS[key] ? `It is ${KEYS[key]}.` : ''}`);
  process.exit(2);
}

const escape = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
/** A path as a pattern that takes either slash, and either \ or \\. */
const anySlash = (p) => escape(p.replace(/[\\/]+$/, '')).replace(/\\\\|\//g, '[\\\\/]+');

/**
 * What must never be in a tracked file, the program or the packs: [label, RegExp] pairs built from the values.
 * Nothing here is hard-coded; with no .env it returns [] and `complete()` says what is missing.
 */
export function forbidden() {
  const found = [];
  const add = (label, value, make) => { if (value) found.push([label, make(value)]); };
  const user = get('VIG_USER_NAME');
  if (user) {
    found.push(['windows user name', new RegExp(`(Users|home)[\\\\/]+${escape(user)}(?![A-Za-z0-9])|[\\\\/]${escape(user)}[\\\\/]|(?<![A-Za-z0-9])${escape(user)}@`, 'i')]);
  }
  add('email address', get('VIG_EMAIL'), (v) => new RegExp(escape(v.includes('@') ? v : v), 'i'));
  const email = get('VIG_EMAIL');
  if (email.includes('@')) found.push(['email domain', new RegExp(escape(email.split('@')[1].split('.')[0]), 'i')]);
  add('machine name', get('VIG_MACHINE_NAME'), (v) => (v.length >= 8
    ? new RegExp(`(?<![A-Za-z0-9])${escape(v)}(?![A-Za-z0-9])`, 'i')
    : new RegExp(`\\\\\\\\${escape(v)}[\\\\/]`, 'i')));
  for (const key of ['VIG_HUB', 'VIG_RUN_DIR', 'VIG_BUILD_TARGET_DIR', 'VIG_PROFILE_DIR', 'VIG_SIGNING_DIR', 'VIG_DOWNLOADS_DIR']) {
    add('personal drive paths', get(key), (v) => new RegExp(anySlash(v), 'i'));
  }
  for (const extra of get('VIG_FORBIDDEN').split(';').map((s) => s.trim()).filter(Boolean)) {
    found.push(['personal drive paths', new RegExp(anySlash(extra), 'i')]);
  }
  return found;
}

/** Keys the personal-string checks need; the names of those not set. */
export function missingForChecks() {
  return ['VIG_USER_NAME', 'VIG_EMAIL', 'VIG_HUB', 'VIG_RUN_DIR'].filter((k) => !get(k));
}

/** Stops with a clear message when the checks would run blind. */
export function requireForChecks() {
  const miss = missingForChecks();
  if (!miss.length) return;
  console.error(`the personal-string checks need ${miss.join(', ')} (${load().file ? `set them in ${load().file}` : 'create .env from .env.example'}); refusing to run blind.`);
  process.exit(2);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const cmd = process.argv[2];
  if (cmd === 'keys') {
    for (const k of Object.keys(KEYS)) console.log(`${get(k) ? 'set    ' : 'missing'} ${k}`);
  } else if (cmd === 'where') {
    console.log(load().file ?? 'no .env found (process variables only)');
  } else {
    console.log('usage: node tools/env.mjs keys|where');
  }
}
