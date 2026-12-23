// The releases an update is rehearsed with: a throwaway key, the packages of
// this very build as a release signed with it, and a server that gives them
// out as GitHub does, or gives something wrong. Only a build of the app with
// the feature `rehearsal` asks it and trusts the key (crates/updater).
//
//   node tools/update-rehearsal.mjs key <folder>
//   node tools/update-rehearsal.mjs broken <program>
//   node tools/update-rehearsal.mjs release <folder> <X.Y.Z> <packages>
//   node tools/update-rehearsal.mjs serve <folder> <port>
//
// `key` writes <folder>/secret.txt and <folder>/keys.txt. `broken` builds a
// program that calls itself version 0.0.2 of the app and ends as soon as it is
// opened; the packaging scripts take it for the app's and put what they make
// into <folder>/broken. `release` copies the packages under a release's names
// to <folder>/files and signs the manifest, and one of version 0.0.0 in
// <folder>/older.json. It does the same for the ones in <folder>/broken.
// `serve` listens on this machine alone, refuses a request that carries more
// than a plain client's name, and writes each as a line to
// <folder>/requests.txt. What <folder>/fault.txt says, it does wrong:
//
//   signature   the manifest is not quite the one that was signed
//   key         the manifest is signed by a key nobody knows
//   older       the manifest is a good one, of the version before
//   byte        one byte in the middle of every package is another
//   cut         every package breaks off in the middle
//   broken      the newest version is the one in <folder>/broken
//   down        nothing is answered at all
import { spawnSync } from 'node:child_process';
import { appendFileSync, copyFileSync, createReadStream, existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { basename, dirname, join, resolve } from 'node:path';
import { Transform, pipeline } from 'node:stream';
import { fileURLToPath } from 'node:url';
import { NAME, newKey, publicKeys, read, signed } from './update-signing.mjs';

const [command, folder, ...rest] = process.argv.slice(2);
const secretFile = join(folder ?? '', 'secret.txt');
const keysFile = join(folder ?? '', 'keys.txt');
const olderFile = join(folder ?? '', 'older.json');
const brokenFolder = join(folder ?? '', 'broken');
const BROKEN = '0.0.2';

if (command === 'key') {
  mkdirSync(folder, { recursive: true });
  const key = newKey('rehearsal');
  writeFileSync(secretFile, `${key.secret}\n`, { mode: 0o600 });
  writeFileSync(keysFile, `${key.public}\n`);
} else if (command === 'broken') {
  broken(folder);
} else if (command === 'release') {
  const [version, packages] = rest;
  release(join(folder, 'files'), version, packages);
  if (existsSync(brokenFolder)) release(join(brokenFolder, 'files'), BROKEN, brokenFolder);
  // A good one of the version before all others, for whoever tries to go back.
  const { version: _, ...body } = read(readFileSync(join(folder, 'files', NAME)), publicKeys(keysFile));
  writeFileSync(olderFile, signed(JSON.stringify({ version: '0.0.0', ...body }), readFileSync(secretFile, 'utf8')));
} else if (command === 'serve') {
  serve(Number(rest[0]));
} else {
  console.error('Usage: update-rehearsal.mjs key | broken | release | serve <path> …');
  process.exit(1);
}

function broken(program) {
  mkdirSync(dirname(program), { recursive: true });
  const says = `stellarr-desktop ${BROKEN}`;
  const windows = process.platform === 'win32';
  // C# where Windows has a compiler of its own, which also writes the version
  // into the file, where the installer's script looks for it.
  const source = windows ? `[assembly: System.Reflection.AssemblyFileVersion("${BROKEN}.0")]
class Broken {
  static int Main(string[] words) {
    if (words.Length != 1 || words[0] != "--version") return 1;
    System.Console.WriteLine("${says}");
    return 0;
  }
}
` : `#include <stdio.h>
#include <string.h>
int main(int count, char **words) {
  if (count != 2 || strcmp(words[1], "--version")) return 1;
  puts("${says}");
  return 0;
}
`;
  const file = `${program}.${windows ? 'cs' : 'c'}`;
  writeFileSync(file, source);
  const run = windows
    ? spawnSync(join(process.env.SystemRoot, 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'),
      ['/nologo', `/out:${resolve(program)}`, resolve(file)], { stdio: 'inherit' })
    : spawnSync('cc', ['-o', program, file], { stdio: 'inherit' });
  if (run.status !== 0) process.exit(1);
}

function release(files, version, packages) {
  mkdirSync(files, { recursive: true });
  // A package that is no release's has a longer version in its name.
  const names = [
    [/^stellarr-desktop_.*_amd64\.deb$/, `stellarr-desktop_${version}_amd64.deb`],
    [/^stellarr-desktop-.*-1\.x86_64\.rpm$/, `stellarr-desktop-${version}-1.x86_64.rpm`],
    [/^stellarr-desktop-.*-1-x86_64\.pkg\.tar\.zst$/, `stellarr-desktop-${version}-1-x86_64.pkg.tar.zst`],
    [/^Stellarr-(Setup-x64\.exe|Portable-x64\.zip|x86_64\.AppImage|arm64\.dmg)$/, ''],
  ];
  for (const path of readdirSync(packages, { recursive: true })) {
    const name = basename(path);
    const found = names.find(([known]) => known.test(name));
    if (found) copyFileSync(join(packages, path), join(files, found[1] || name));
  }
  const run = spawnSync(process.execPath,
    [fileURLToPath(new URL('update-manifest.mjs', import.meta.url)), files, version, '--some', keysFile],
    { stdio: 'inherit', env: { ...process.env, STELLARR_UPDATE_KEY: readFileSync(secretFile, 'utf8') } });
  if (run.status !== 0) process.exit(1);
}

function serve(port) {
  const given = files => {
    const good = readFileSync(join(files, NAME));
    const { version, ...body } = read(good, publicKeys(keysFile));
    return { files, good, version, body };
  };
  const whole = given(join(folder, 'files'));
  const { version: newest, body: all } = whole;
  const wrong = {
    signature: () => Buffer.from(whole.good.toString().replace('"product"', '"produkt"')),
    key: () => signed(JSON.stringify({ version: newest, ...all }), newKey('rehearsal').secret),
    older: () => readFileSync(olderFile),
  };
  const fault = () => {
    try {
      return readFileSync(join(folder, 'fault.txt'), 'utf8').trim();
    } catch {
      return '';
    }
  };
  createServer((request, response) => {
    const { method, url, headers } = request;
    const more = Object.keys(headers).filter(name => !['accept', 'host', 'range', 'user-agent'].includes(name));
    const plain = method === 'GET' && !more.length && headers['user-agent'] === 'Stellarr-Desktop';
    const range = headers.range ? ` ${headers.range}` : '';
    appendFileSync(join(folder, 'requests.txt'), `${plain ? method : `REFUSED ${JSON.stringify(headers)}`} ${url}${range}\n`);
    if (!plain) return response.writeHead(400).end();
    const now = fault();
    if (now === 'down') return request.destroy();
    const { files, good, version, body } = now === 'broken' ? given(join(brokenFolder, 'files')) : whole;
    const give = (type, content) => response.writeHead(200, { 'content-type': type, 'content-length': content.length }).end(content);
    const base = '/stellarr-rehearsal';
    if (url === `${base}/tags`) {
      const tags = ['0.0.0', version].map(v => ({ ref: `refs/tags/desktop-v${v}`, object: { type: 'commit' } }));
      return give('application/json; charset=utf-8', Buffer.from(JSON.stringify(tags)));
    }
    const name = basename(url);
    const known = name === NAME || Object.values(body.packages).some(({ file }) => file === name);
    // GitHub sends whoever wants a file on to where it keeps them.
    if (known && url === `${base}/files/desktop-v${version}/${name}`) {
      return response.writeHead(302, { location: `${base}/store/${name}` }).end();
    }
    if (!known || url !== `${base}/store/${name}`) return response.writeHead(404).end();
    if (name === NAME) return give('application/octet-stream', wrong[now]?.() ?? good);
    const path = join(files, name);
    const { size } = statSync(path);
    const from = Number(/^bytes=(\d+)-$/.exec(headers.range)?.[1] ?? 0);
    if (from >= size) return response.writeHead(416).end();
    response.writeHead(from ? 206 : 200, {
      'content-type': 'application/octet-stream',
      'content-length': size - from,
      ...(from && { 'content-range': `bytes ${from}-${size - 1}/${size}` }),
    });
    const middle = Math.floor(size / 2);
    let at = from;
    const faulty = new Transform({
      transform(chunk, _, done) {
        const inside = middle - at;
        at += chunk.length;
        if (now === 'byte' && inside >= 0 && inside < chunk.length) chunk[inside] ^= 1;
        done(now === 'cut' && at > middle ? new Error('cut') : null, chunk);
      },
    });
    // The app may leave in the middle, which is no fault here.
    pipeline(createReadStream(path, { start: from }), faulty, response, () => {});
  }).listen(port, '127.0.0.1', () => console.log(`Giving out ${newest} on port ${port}.`));
}
