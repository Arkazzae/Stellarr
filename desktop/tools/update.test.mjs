// Checks the tools the app's updates are signed with: `node --test`, without a
// network, a real key or the real `gh`, whose place a stand-in takes.
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { delimiter, join } from 'node:path';
import { after, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { NAME, newKey, publicKeys, read } from './update-signing.mjs';

const made = [];
after(() => made.forEach(folder => rmSync(folder, { recursive: true })));
function temporary() {
  const folder = mkdtempSync(join(tmpdir(), 'stellarr-update-'));
  made.push(folder);
  return folder;
}
const desktop = fileURLToPath(new URL('..', import.meta.url));

/** A copy of the tools with a home, a keys.txt and a `gh` of its own. */
function owner(admin = 'true', broken = '') {
  const root = temporary();
  for (const path of ['tools', 'crates/updater', 'home', 'path']) mkdirSync(join(root, path), { recursive: true });
  for (const tool of ['key', 'signing', 'manifest']) cpSync(join(desktop, `tools/update-${tool}.mjs`), join(root, `tools/update-${tool}.mjs`));
  const keys = join(root, 'crates/updater/keys.txt');
  writeFileSync(keys, '# A remark that stays.\n');
  // It writes down what it was asked and answers as GitHub would.
  writeFileSync(join(root, 'path/gh'), `#!${process.execPath}
const { appendFileSync, readFileSync } = require('node:fs');
const args = process.argv.slice(2);
appendFileSync(${JSON.stringify(join(root, 'asked.txt'))}, JSON.stringify({ args, input: readFileSync(0, 'utf8') }) + '\\n');
if (args.includes('--jq')) console.log(${JSON.stringify(admin)});
if (args.includes('GET')) console.log('{"branch_policies":[{"id":7,"name":"main","type":"branch"}]}');
if (${JSON.stringify(broken)} && args.includes(${JSON.stringify(broken)})) { console.error('no such thing'); process.exit(1); }
`, { mode: 0o755 });
  const env = { ...process.env, HOME: join(root, 'home'), PATH: join(root, 'path') + delimiter + process.env.PATH };
  return {
    keys,
    home: join(root, 'home'),
    root,
    run: (input, ...args) => spawnSync(process.execPath, [join(root, 'tools/update-key.mjs'), ...args], { env, input, encoding: 'utf8' }),
    asked: () => existsSync(join(root, 'asked.txt'))
      ? readFileSync(join(root, 'asked.txt'), 'utf8').trim().split('\n').map(line => JSON.parse(line)) : [],
  };
}
const secrets = asked => asked.filter(({ args }) => args[0] === 'secret');

function packages(folder, but) {
  for (const name of ['Stellarr-Setup-x64.exe', 'Stellarr-Portable-x64.zip', 'Stellarr-x86_64.AppImage',
    'stellarr-desktop_1.2.3_amd64.deb', 'stellarr-desktop-1.2.3-1.x86_64.rpm',
    'stellarr-desktop-1.2.3-1-x86_64.pkg.tar.zst']) {
    if (name !== but) writeFileSync(join(folder, name), `made-up ${name}`);
  }
}
function manifest(folder, secret, keys, env = {}) {
  return spawnSync(process.execPath, [join(desktop, 'tools/update-manifest.mjs'), folder, '1.2.3', keys],
    { env: { ...process.env, GITHUB_REF_TYPE: '', STELLARR_UPDATE_KEY: secret, ...env }, encoding: 'utf8' });
}

const posix = { skip: process.platform === 'win32' && 'the stand-in for gh is a script' };

test('the first keys go to the secret, the owner and keys.txt', posix, () => {
  const { run, asked, keys, home } = owner();
  const done = run('y\n');
  assert.equal(done.status, 0, done.stderr);
  const all = asked();
  assert.deepEqual(all.map(({ args }) => args.slice(0, 4).join(' ')), [
    'api repos/Arkazzae/Stellarr --jq .permissions.admin',
    'api --method PUT repos/Arkazzae/Stellarr/environments/desktop-release',
    'api --method GET repos/Arkazzae/Stellarr/environments/desktop-release/deployment-branch-policies',
    'api --method DELETE repos/Arkazzae/Stellarr/environments/desktop-release/deployment-branch-policies/7',
    'api --method POST repos/Arkazzae/Stellarr/environments/desktop-release/deployment-branch-policies',
    'secret set STELLARR_UPDATE_KEY --env',
  ]);
  assert.deepEqual(JSON.parse(all[4].input), { name: 'desktop-v*', type: 'tag' });
  const spare = join(home, 'stellarr-update-spare-1.txt');
  assert.equal(statSync(spare).mode & 0o777, 0o600);
  const secret = all.at(-1).input;
  assert.match(secret, /^release-1 \S+$/);
  assert.match(readFileSync(spare, 'utf8'), /^spare-1 \S+\n$/);
  assert.deepEqual(publicKeys(keys).map(([name, key]) => [name, key.length]), [['release-1', 32], ['spare-1', 32]]);
  assert.match(readFileSync(keys, 'utf8'), /^# A remark that stays\.\n/);
  for (const kept of [secret, readFileSync(spare, 'utf8')]) {
    assert.ok(!`${done.stdout}${done.stderr}${JSON.stringify(all.map(({ args }) => args))}`.includes(kept.split(' ')[1].trim()));
  }

  // Either half signs what the app then believes.
  for (const kept of [secret, readFileSync(spare, 'utf8')]) {
    const release = temporary();
    packages(release);
    const written = manifest(release, kept, keys);
    assert.equal(written.status, 0, written.stderr);
    const said = read(readFileSync(join(release, NAME)), publicKeys(keys));
    assert.equal(said.version, '1.2.3');
    assert.equal(Object.keys(said.packages).length, 6);
  }
});

test('nothing changes without a yes, without the right to, or when GitHub refuses', posix, () => {
  for (const [who, input] of [[owner(), '\n'], [owner(), ''], [owner('false'), 'y\n'], [owner('true', 'PUT'), 'y\n'], [owner('true', 'secret'), 'y\n']]) {
    const done = who.run(input);
    assert.equal(done.status, 1);
    assert.equal(publicKeys(who.keys).length, 0);
    assert.ok(!existsSync(join(who.home, 'stellarr-update-spare-1.txt')));
  }
});

test('a spare that is there already is not written over', posix, () => {
  const { run, asked, home } = owner();
  const spare = join(home, 'stellarr-update-spare-1.txt');
  writeFileSync(spare, 'kept');
  assert.equal(run('y\n').status, 1);
  assert.equal(readFileSync(spare, 'utf8'), 'kept');
  assert.equal(asked().length, 1);
});

test('keys change only for whoever has the spare', posix, () => {
  const { run, asked, keys, home, root } = owner();
  assert.equal(run('y\n').status, 0);
  const before = publicKeys(keys);
  const spare = join(home, 'stellarr-update-spare-1.txt');
  const wrong = join(root, 'wrong.txt');
  writeFileSync(wrong, newKey('spare-1').secret);
  const asks = asked().length;
  assert.match(run('y\n').stderr, /has keys already/);
  assert.match(run('y\n', '--replace', wrong).stderr, /no secret key that fits/);
  assert.equal(asked().length, asks);
  assert.deepEqual(publicKeys(keys), before);

  assert.equal(run('y\n', '--replace', spare).status, 0);
  assert.deepEqual(publicKeys(keys).map(([name]) => name), ['release-2', 'spare-2']);
  const secret = secrets(asked()).at(-1).input;
  assert.match(secret, /^spare-1 \S+\nrelease-2 \S+$/);
  // The apps out there and the new ones believe the next release.
  const release = temporary();
  packages(release);
  assert.equal(manifest(release, secret, keys).status, 0);
  for (const known of [before, publicKeys(keys)]) {
    assert.equal(read(readFileSync(join(release, NAME)), known).version, '1.2.3');
  }
});

test('a manifest is whole and signed by a known key, or there is none', () => {
  const keys = join(temporary(), 'keys.txt');
  const key = newKey('release-1');
  writeFileSync(keys, `${key.public}\n`);
  const release = temporary();
  packages(release, 'Stellarr-Setup-x64.exe');
  assert.match(manifest(release, key.secret, keys).stderr, /Stellarr-Setup-x64\.exe is missing/);
  packages(release);
  assert.match(manifest(release, newKey('release-1').secret, keys).stderr, /not the secret half/);
  assert.ok(!existsSync(join(release, NAME)));

  // Without the secret: a warning, but an error for a tag.
  const without = manifest(release, '', keys);
  assert.equal(without.status, 0);
  assert.match(without.stdout, /^::warning::/);
  assert.ok(!existsSync(join(release, NAME)));
  assert.equal(manifest(release, '', keys, { GITHUB_REF_TYPE: 'tag' }).status, 1);

  // The disk image joins later, and the manifest is written anew.
  assert.equal(manifest(release, key.secret, keys).status, 0);
  writeFileSync(join(release, 'Stellarr-arm64.dmg'), 'made-up disk image');
  assert.equal(manifest(release, '', keys).status, 1);
  assert.equal(manifest(release, key.secret, keys).status, 0);
  const file = readFileSync(join(release, NAME));
  const { packages: named } = read(file, publicKeys(keys));
  assert.equal(named['macos-arm64'].size, 18);
  file[file.length - 5] ^= 1;
  assert.throws(() => read(file, publicKeys(keys)), /No known key/);
});
