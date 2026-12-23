// The keys and signatures of the app's updates, as crates/updater reads them,
// for the tools beside this file.
import { createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

/** The manifest's name among the files of a release. */
export const NAME = 'stellarr-desktop-update.json';
/** The public keys that are compiled into the app. */
export const KEYS = fileURLToPath(new URL('../crates/updater/keys.txt', import.meta.url));
// What an Ed25519 public key has before its 32 bytes in DER.
const DER = Buffer.from('302a300506032b6570032100', 'hex');

/** `name key` lines, `#` before a remark, as an array of [name, key]. */
export function lines(text) {
  return text.split('\n').map(line => line.trim())
    .filter(line => line && !line.startsWith('#'))
    .map(line => {
      const [name, key, more] = line.split(' ');
      if (!key || more !== undefined) throw new Error('A key is a name and base64 on one line.');
      return [name, Buffer.from(key, 'base64')];
    });
}

export const publicKeys = path => lines(readFileSync(path, 'utf8'));

/** A new key as the two lines it is kept in, the secret one and the public one. */
export function newKey(name) {
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  const secret = privateKey.export({ type: 'pkcs8', format: 'der' });
  const known = publicKey.export({ type: 'spki', format: 'der' }).subarray(DER.length);
  return { secret: `${name} ${secret.toString('base64')}`, public: `${name} ${known.toString('base64')}` };
}

/** Puts a line with a signature for each secret key before the text. */
export function signed(text, secrets) {
  const body = Buffer.from(text);
  const signatures = lines(secrets).map(([name, der]) => {
    const key = createPrivateKey({ key: der, type: 'pkcs8', format: 'der' });
    if (key.asymmetricKeyType !== 'ed25519') throw new Error(`The key ${name} is not an Ed25519 key.`);
    return `${name} ${sign(null, body, key).toString('base64')}\n`;
  });
  if (!signatures.length) throw new Error('There is no key to sign with.');
  return Buffer.concat([Buffer.from(signatures.join('')), body]);
}

/** What the file says, once a key of `keys` fits: as the app looks at it. */
export function read(file, keys) {
  const start = file.toString('latin1').search(/^\{/m);
  if (start < 0) throw new Error('This is no manifest.');
  const body = file.subarray(start);
  const fits = lines(file.subarray(0, start).toString()).some(([name, signature]) =>
    keys.some(([known, key]) => {
      if (known !== name || key.length !== 32) return false;
      const spki = createPublicKey({ key: Buffer.concat([DER, key]), type: 'spki', format: 'der' });
      return verify(null, body, spki, signature);
    }));
  if (!fits) throw new Error('No known key signed the manifest.');
  return JSON.parse(body);
}
