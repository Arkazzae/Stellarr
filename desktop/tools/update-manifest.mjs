// Writes stellarr-desktop-update.json, by which the app finds a new version
// and knows its packages for ours (crates/updater), beside the packages of a
// release.
//
//   node desktop/tools/update-manifest.mjs <folder> <X.Y.Z> [--some] [keys.txt]
//
// STELLARR_UPDATE_KEY holds the secret key as update-key.mjs made it. What
// comes out has to fit a key the app knows, in crates/updater/keys.txt or in
// the file named. Without a secret key there is no manifest, and the app tells
// nobody of the release; for a tag that is an error once the app has keys.
// A package that is missing is an error too, but for the disk image, which may
// join the others later, and unless --some is given.
// desktop-release.yml runs it for the draft and again when the disk image
// joins the draft. It uses Node.js and no packages.
import { createHash } from 'node:crypto';
import { closeSync, existsSync, openSync, readSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { KEYS, NAME, publicKeys, read, signed } from './update-signing.mjs';

const args = process.argv.slice(2);
const some = args.includes('--some');
const [folder, version, known = KEYS] = args.filter(arg => arg !== '--some');
const fail = text => {
  console.error(`::error::${text}`);
  process.exit(1);
};
if (!folder || !/^(0|[1-9]\d*)(\.(0|[1-9]\d*)){2}$/.test(version ?? '')) {
  fail('Usage: update-manifest.mjs <folder> <X.Y.Z> [--some] [keys.txt]');
}

const manifest = join(folder, NAME);
const keys = publicKeys(known);
const secret = process.env.STELLARR_UPDATE_KEY?.trim();
if (!secret) {
  if (existsSync(manifest)) fail(`${NAME} is there already, and STELLARR_UPDATE_KEY is not set to sign it anew.`);
  if (keys.length && process.env.GITHUB_REF_TYPE === 'tag') fail('STELLARR_UPDATE_KEY is not set: no app would hear of this version.');
  console.log('::warning::STELLARR_UPDATE_KEY is not set: the app will tell nobody of this version.');
  process.exit(0);
}

const files = {
  'windows-x64-installer': 'Stellarr-Setup-x64.exe',
  'windows-x64-portable': 'Stellarr-Portable-x64.zip',
  'linux-x64-appimage': 'Stellarr-x86_64.AppImage',
  'linux-x64-deb': `stellarr-desktop_${version}_amd64.deb`,
  'linux-x64-rpm': `stellarr-desktop-${version}-1.x86_64.rpm`,
  'linux-x64-pacman': `stellarr-desktop-${version}-1-x86_64.pkg.tar.zst`,
  'macos-arm64': 'Stellarr-arm64.dmg',
};

function digest(path) {
  const hash = createHash('sha256');
  const file = openSync(path, 'r');
  const buffer = Buffer.alloc(1 << 20);
  for (let read; (read = readSync(file, buffer)) > 0;) hash.update(buffer.subarray(0, read));
  closeSync(file);
  return hash.digest('hex');
}
const packages = {};
for (const [kind, file] of Object.entries(files)) {
  const path = join(folder, file);
  if (!existsSync(path)) {
    if (some || kind === 'macos-arm64') continue;
    fail(`${file} is missing.`);
  }
  packages[kind] = { file, size: statSync(path).size, sha256: digest(path) };
}
const date = new Date().toISOString().slice(0, 10);
const text = JSON.stringify({ format: 1, product: 'stellarr-desktop', version, date, packages }, null, 2);
const file = signed(`${text}\n`, secret);
try {
  read(file, keys);
} catch {
  fail(`STELLARR_UPDATE_KEY is not the secret half of a key in ${known}.`);
}
writeFileSync(manifest, file);
console.log(`${NAME} names ${Object.keys(packages).length} packages of ${version}:`);
for (const { file, size, sha256 } of Object.values(packages)) console.log(`${sha256}  ${file} (${size} bytes)`);
