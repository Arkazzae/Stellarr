// Copies the SpeexDSP sources that the web's suppressor recipe builds
// (artifacts/recipes/speex) into crates/denoise/upstream/, from the commit
// that artifacts/manifest.json pins.
//
//   node tools/bake-denoise.mjs [--check]
//
// It needs git and the network, so it runs on a build machine, not in the
// workspace checks. --check makes everything again and fails when any
// committed file differs or is missing or extra.
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = fileURLToPath(new URL('../../', import.meta.url));
const out = fileURLToPath(new URL('../crates/denoise/upstream/', import.meta.url));

// The preprocessor and what it includes, as the Speex recipe compiles it.
const SPEEX = [
  'COPYING',
  'include/speex/speex_echo.h',
  'include/speex/speex_preprocess.h',
  'include/speex/speexdsp_types.h',
  'libspeexdsp/arch.h',
  'libspeexdsp/fftwrap.c',
  'libspeexdsp/fftwrap.h',
  'libspeexdsp/filterbank.c',
  'libspeexdsp/filterbank.h',
  'libspeexdsp/math_approx.h',
  'libspeexdsp/os_support.h',
  'libspeexdsp/preprocess.c',
  'libspeexdsp/smallft.c',
  'libspeexdsp/smallft.h',
];
// The recipe's own files, which stand in for what configure would write and
// for the echo canceller the preprocessor is never given.
const SPEEX_RECIPE = ['include/os_support_custom.h', 'include/speexdsp_config_types.h', 'no_echo.c'];

const manifest = JSON.parse(readFileSync(join(repo, 'artifacts/manifest.json'), 'utf8'));
const from = (id) => {
  const artifact = manifest.artifacts.find((a) => a.id === id);
  if (!artifact) throw new Error(`artifacts/manifest.json has no ${id}`);
  return artifact.upstream.from;
};
const speexPin = from('noise-suppression/speex-wasm').match(/^(https:\/\/\S+\.git)#([0-9a-f]{40})$/);
if (!speexPin) throw new Error('the manifest names its sources in a form this tool does not read');

function checkout(url, commit, dir) {
  mkdirSync(dir, { recursive: true });
  execFileSync('git', ['init', '-q'], { cwd: dir });
  execFileSync('git', ['fetch', '-q', '--depth', '1', url, commit], { cwd: dir });
  execFileSync('git', ['checkout', '-q', 'FETCH_HEAD'], { cwd: dir });
}

const work = mkdtempSync(join(tmpdir(), 'bake-denoise-'));
const files = new Map();
try {
  const [, speexUrl, speexCommit] = speexPin;
  const speex = join(work, 'speexdsp');
  checkout(speexUrl, speexCommit, speex);

  for (const path of SPEEX) files.set(`speexdsp/${path}`, readFileSync(join(speex, path)));
  for (const path of SPEEX_RECIPE) {
    files.set(`speexdsp/recipe/${path}`, readFileSync(join(repo, 'artifacts/recipes/speex', path)));
  }
  files.set('PINS', Buffer.from(`speexdsp ${speexUrl} ${speexCommit}\n`));
} finally {
  rmSync(work, { recursive: true, force: true });
}

function listed(dir) {
  return readdirSync(dir, { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile())
    .map((entry) => relative(dir, join(entry.parentPath, entry.name)).split('\\').join('/'));
}

if (process.argv.includes('--check')) {
  const present = new Set(listed(out));
  const problems = [];
  for (const [path, bytes] of files) {
    if (!present.delete(path)) problems.push(`missing ${path}`);
    else if (!readFileSync(join(out, path)).equals(bytes)) problems.push(`differs ${path}`);
  }
  for (const path of present) problems.push(`extra ${path}`);
  if (problems.length) throw new Error(`Re-run desktop/tools/bake-denoise.mjs:\n  ${problems.join('\n  ')}`);
} else {
  rmSync(out, { recursive: true, force: true });
  for (const [path, bytes] of files) {
    mkdirSync(dirname(join(out, path)), { recursive: true });
    writeFileSync(join(out, path), bytes);
  }
}
