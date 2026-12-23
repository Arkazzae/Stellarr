// Makes the keys the app's updates are signed with. The owner of the
// repository runs it once, on their own computer:
//
//   node desktop/tools/update-key.mjs
//
// It makes two keys. The release's goes to GitHub, straight into the secret
// STELLARR_UPDATE_KEY of the environment `desktop-release`, which only runs of
// desktop-v* tags may use. The spare's goes to a file for the owner's password
// manager and nowhere else: with it a lost or stolen key can be replaced. The
// public halves go to crates/updater/keys.txt, to be committed. No secret is
// printed.
//
// Once there are keys, it changes them only when it is given the spare:
//
//   node desktop/tools/update-key.mjs --replace <file with the spare key>
//
// The release after that is signed with that spare, which the apps out there
// know, and with the new key, which it brings them.
//
// It needs Node.js and the GitHub CLI (`gh`), signed in as an administrator of
// the repository.
import { spawnSync } from 'node:child_process';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { KEYS, lines, newKey, publicKeys, read, signed } from './update-signing.mjs';

const REPO = 'Arkazzae/Stellarr';
const PLACE = `repos/${REPO}/environments/desktop-release`;
const SECRET = 'STELLARR_UPDATE_KEY';
const TAGS = 'desktop-v*';

const stop = text => {
  console.error(text);
  process.exit(1);
};
function gh(args, input) {
  const run = spawnSync('gh', args, { input: input ?? '', encoding: 'utf8' });
  if (run.error) stop('The GitHub CLI is missing: https://cli.github.com');
  return run;
}
function api(method, path, body) {
  const run = gh(['api', '--method', method, path, ...(body ? ['--input', '-'] : [])], body && JSON.stringify(body));
  if (run.status) throw new Error(`GitHub refused ${method} ${path}: ${run.stderr.trim()}`);
  return run.stdout && JSON.parse(run.stdout);
}

const args = process.argv.slice(2);
const old = publicKeys(KEYS);
let before = '';
if (args.length === 2 && args[0] === '--replace') {
  before = readFileSync(args[1], 'utf8').trim();
  try {
    if (lines(before).length !== 1) throw new Error();
    read(signed('{}', before), old);
  } catch {
    stop(`${args[1]} holds no secret key that fits crates/updater/keys.txt. Nothing was changed.`);
  }
} else if (args.length) {
  stop('Usage: update-key.mjs [--replace <file with the spare key>]');
} else if (old.length) {
  stop('crates/updater/keys.txt has keys already, and the apps out there trust only those.\n' +
    'To change them, name the file with the spare key: update-key.mjs --replace <file>. Nothing was changed.');
}

const admin = gh(['api', `repos/${REPO}`, '--jq', '.permissions.admin']);
if (admin.stdout.trim() !== 'true') stop(`Sign in with \`gh auth login\` as an administrator of ${REPO} first.`);

const number = Math.max(0, ...old.map(([name]) => Number(name.split('-')[1]) || 0)) + 1;
const spareFile = join(homedir(), `stellarr-update-spare-${number}.txt`);
console.log(`This will, for ${REPO}:
  1. make two new keys, release-${number} and spare-${number};
  2. write the secret half of spare-${number} to ${spareFile};
  3. make the environment "desktop-release" on GitHub, for ${TAGS} tags only;
  4. put the secret half of release-${number}${before && ' and the old spare key'} into its secret ${SECRET};
  5. write the public halves to desktop/crates/updater/keys.txt.
No secret is shown.`);
process.stdout.write('Go on? [y/N] ');
const answers = createInterface({ input: process.stdin });
const { value: answer = '' } = await answers[Symbol.asyncIterator]().next();
answers.close();
if (!/^y(es)?$/i.test(answer.trim())) stop('Nothing was changed.');

const [release, spare] = [newKey(`release-${number}`), newKey(`spare-${number}`)];
try {
  // Never over a file that is there: it may be the only copy of a key.
  writeFileSync(spareFile, `${spare.secret}\n`, { mode: 0o600, flag: 'wx' });
} catch (error) {
  stop(`${spareFile} cannot be written (${error.code}). Nothing was changed.`);
}
try {
  api('PUT', PLACE, { deployment_branch_policy: { protected_branches: false, custom_branch_policies: true } });
  const policies = api('GET', `${PLACE}/deployment-branch-policies`).branch_policies;
  for (const { id, name, type } of policies) {
    if (name !== TAGS || type !== 'tag') api('DELETE', `${PLACE}/deployment-branch-policies/${id}`);
  }
  if (!policies.some(({ name, type }) => name === TAGS && type === 'tag')) {
    api('POST', `${PLACE}/deployment-branch-policies`, { name: TAGS, type: 'tag' });
  }
  const secrets = [before, release.secret].filter(Boolean).join('\n');
  const set = gh(['secret', 'set', SECRET, '--env', 'desktop-release', '--repo', REPO], secrets);
  if (set.status) throw new Error(`GitHub did not take the secret: ${set.stderr.trim()}`);
} catch (error) {
  rmSync(spareFile);
  stop(`${error.message}\nThe new keys are gone and keys.txt is as it was. Run this again.`);
}
const remarks = readFileSync(KEYS, 'utf8').split('\n').filter(line => line.startsWith('#'));
writeFileSync(KEYS, `${[...remarks, release.public, spare.public].join('\n')}\n`);
console.log(`Done. Now:
  1. put the text of ${spareFile} into your password manager and delete the file;
  2. commit desktop/crates/updater/keys.txt.`);
