// Copies the SpeexDSP and RNNoise sources that the web's suppressor recipes
// build (artifacts/recipes/speex and rnnoise) into crates/denoise/upstream/,
// from the commits and the model that artifacts/manifest.json pins, and makes
// RNNoise's weights file from that model with upstream's own write_weights.c.
//
//   node tools/bake-denoise.mjs [--check]
//
// It needs git, tar, a C compiler (CC, or cc) and the network, so it runs on a
// build machine, not in the workspace checks. --check makes everything again
// and fails when any committed file differs or is missing or extra.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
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
// The library files the RNNoise recipe compiles, without its model, and what
// they include. nnet_default.c is left out as the recipe leaves it out; the
// crate's own c/rnnoise_layers.c takes its place.
const RNNOISE = [
  'AUTHORS',
  'COPYING',
  'include/rnnoise.h',
  'src/_kiss_fft_guts.h',
  'src/arch.h',
  'src/celt_lpc.c',
  'src/celt_lpc.h',
  'src/common.h',
  'src/cpu_support.h',
  'src/denoise.c',
  'src/denoise.h',
  'src/kiss_fft.c',
  'src/kiss_fft.h',
  'src/nnet.c',
  'src/nnet.h',
  'src/nnet_arch.h',
  'src/opus_types.h',
  'src/parse_lpcnet_weights.c',
  'src/pitch.c',
  'src/pitch.h',
  'src/rnn.c',
  'src/rnn.h',
  'src/rnnoise_tables.c',
  'src/vec.h',
  'src/x86/x86_arch_macros.h',
];

const manifest = JSON.parse(readFileSync(join(repo, 'artifacts/manifest.json'), 'utf8'));
const from = (id) => {
  const artifact = manifest.artifacts.find((a) => a.id === id);
  if (!artifact) throw new Error(`artifacts/manifest.json has no ${id}`);
  return artifact.upstream.from;
};
const speexPin = from('noise-suppression/speex-wasm').match(/^(https:\/\/\S+\.git)#([0-9a-f]{40})$/);
const rnnoisePin = from('noise-suppression/rnnoise-wasm').match(
  /^(https:\/\/\S+\.git)#([0-9a-f]{40}), with the model (https:\/\/\S+\/rnnoise_data-([0-9a-f]{64})\.tar\.gz)$/,
);
if (!speexPin || !rnnoisePin) throw new Error('the manifest names its sources in a form this tool does not read');

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');

/**
 * The model's C source holds its weights as arrays, about 78 MB of them, each
 * inside an `#ifndef USE_WEIGHTS_FILE` block; what remains is init_rnnoise,
 * which finds the arrays by name in a weights file. The crate builds with
 * USE_WEIGHTS_FILE and reads weights.bin, so it keeps only that remainder,
 * which is what the compiler would keep of the whole file.
 */
function withoutArrays(text) {
  const kept = [];
  let depth = 0;
  for (const line of text.split('\n')) {
    if (depth > 0) {
      if (/^\s*#\s*if/.test(line)) depth += 1;
      else if (/^\s*#\s*endif/.test(line)) depth -= 1;
      else if (depth === 1 && /^\s*#\s*el/.test(line)) throw new Error('an #else under USE_WEIGHTS_FILE');
      continue;
    }
    if (/^\s*#\s*ifndef\s+USE_WEIGHTS_FILE\b/.test(line)) {
      depth = 1;
      continue;
    }
    if (line.trim() === '' && kept.length > 0 && kept[kept.length - 1].trim() === '') continue;
    kept.push(line);
  }
  return kept.join('\n');
}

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
  const [, rnnoiseUrl, rnnoiseCommit, modelUrl, modelHash] = rnnoisePin;
  const speex = join(work, 'speexdsp');
  const rnnoise = join(work, 'rnnoise');
  checkout(speexUrl, speexCommit, speex);
  checkout(rnnoiseUrl, rnnoiseCommit, rnnoise);

  for (const path of SPEEX) files.set(`speexdsp/${path}`, readFileSync(join(speex, path)));
  for (const path of SPEEX_RECIPE) {
    files.set(`speexdsp/recipe/${path}`, readFileSync(join(repo, 'artifacts/recipes/speex', path)));
  }
  for (const path of RNNOISE) files.set(`rnnoise/${path}`, readFileSync(join(rnnoise, path)));

  // The commit names its model by the archive's sha256, as the recipe checks.
  const named = readFileSync(join(rnnoise, 'model_version'), 'utf8').trim();
  if (named !== modelHash) throw new Error(`the manifest's model is ${modelHash}; the commit names ${named}`);
  const response = await fetch(modelUrl);
  if (!response.ok) throw new Error(`${modelUrl} answered ${response.status}`);
  const archive = Buffer.from(await response.arrayBuffer());
  if (sha256(archive) !== named) throw new Error(`the model archive is ${sha256(archive)}, not ${named}`);
  const model = join(work, 'model');
  mkdirSync(model);
  writeFileSync(join(work, 'model.tar.gz'), archive);
  execFileSync('tar', ['-xzf', join(work, 'model.tar.gz'), '-C', model, 'src/rnnoise_data.c', 'src/rnnoise_data.h']);
  const data = readFileSync(join(model, 'src/rnnoise_data.c'), 'utf8');
  files.set('rnnoise/model/rnnoise_data.h', readFileSync(join(model, 'src/rnnoise_data.h')));
  files.set('rnnoise/model/rnnoise_data.c', Buffer.from(withoutArrays(data)));

  // The full model's arrays, without the float copies the recipe's
  // DISABLE_DEBUG_FLOAT leaves out, in upstream's weights file format.
  const writer = join(work, 'write_weights');
  execFileSync(process.env.CC ?? 'cc', [
    '-O1', '-w', '-DDISABLE_DEBUG_FLOAT',
    `-I${join(model, 'src')}`, `-I${join(rnnoise, 'include')}`, `-I${join(rnnoise, 'src')}`,
    join(rnnoise, 'src/write_weights.c'), join(rnnoise, 'src/parse_lpcnet_weights.c'),
    '-lm', '-o', writer,
  ], { stdio: ['ignore', 'ignore', 'inherit'] });
  execFileSync(writer, [], { cwd: work });
  const weights = readFileSync(join(work, 'weights_blob.bin'));
  files.set('rnnoise/model/weights.bin', weights);

  files.set('PINS', Buffer.from([
    `speexdsp ${speexUrl} ${speexCommit}`,
    `rnnoise ${rnnoiseUrl} ${rnnoiseCommit}`,
    `rnnoise model ${modelUrl} sha256 ${named}`,
    `rnnoise/model/weights.bin sha256 ${sha256(weights)}`,
    '',
  ].join('\n')));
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
