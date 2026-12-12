// Makes the key releases are signed with (ECDSA P-256). Run once.
//
//   node tools/new-signing-key.mjs
//
// The private key goes to %USERPROFILE%\.vigilante-signing\release-key.pem (or VIGILANTE_SIGNING_KEY):
// outside the repository, never printed, never overwritten. Only the public half is printed, for
// PUBLIC_KEYS in apps/vigilante/src/launcher/signature.rs.
import { generateKeyPairSync, createPrivateKey, createPublicKey } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir, userInfo } from 'node:os';
import { dirname, join } from 'node:path';
import { get } from './env.mjs';
import { execFileSync } from 'node:child_process';

const path = process.env.VIGILANTE_SIGNING_KEY || get('VIG_RELEASE_KEY_FILE') || join(homedir(), '.vigilante-signing', 'release-key.pem');
if (!existsSync(path)) {
  mkdirSync(dirname(path), { recursive: true });
  const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
  writeFileSync(path, privateKey.export({ type: 'pkcs8', format: 'pem' }), { flag: 'wx', mode: 0o600 });
  if (process.platform === 'win32') {
    // This account only: the folder's inherited rights are taken off the file.
    execFileSync('icacls', [path, '/inheritance:r', '/grant:r', `${userInfo().username}:F`], { stdio: 'ignore' });
  }
  console.log('private key written (not shown):', path);
} else {
  console.log('private key already there, left as it is:', path);
}
const jwk = createPublicKey(createPrivateKey(readFileSync(path))).export({ format: 'jwk' });
const hex = (b) => Buffer.from(b, 'base64url').toString('hex');
console.log('public key:', hex(jwk.x) + hex(jwk.y));
