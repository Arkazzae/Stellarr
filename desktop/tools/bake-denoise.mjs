// Copies the SpeexDSP and RNNoise sources that the web's suppressor recipes
// build (artifacts/recipes/speex and rnnoise) into crates/denoise/upstream/,
// from the commits and the model that artifacts/manifest.json pins, and makes
// RNNoise's weights file from that model with upstream's own write_weights.c.
// For GTCRN it lays out the sources artifacts/recipes/gtcrn/snapshot.sh pins
// and runs the steps of gtcrn-wasm's build/build-wasm.sh that come before
// Emscripten, which turn the model into C, then copies that C in with the
// front end and the FFT it is compiled with.
//
//   node tools/bake-denoise.mjs [--check]
//
// It needs git, tar, a C compiler (CC, or cc) and the network, and for GTCRN
// also uv with Python 3.12 or newer, cmake, and protobuf's protoc and C++
// library, so it runs on a build machine, not in the workspace checks.
// --check makes everything again and fails when any committed file differs
// or is missing or extra.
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
// GTCRN's front end (STFT, the 3:1 resampler and the entry points) and the
// bidirectional GRU it runs by hand, from gtcrn-wasm's build directory.
const GTCRN = ['gtcrn_dsp.c', 'gtcrn_gru.c'];
// What the generator writes: the three parts of the network as onnx2c makes
// them, and rewrite_gru.py's glue and GRU weights that chain them.
const GTCRN_MODEL = ['gtcrn_glue.c', 'gtcrn_gru_weights.c', 'gtcrn_part0.c', 'gtcrn_part1.c', 'gtcrn_part2.c'];
// The FFT the front end calls, and what it includes.
const PFFFT = [
  'LICENSE.txt',
  'include/pffft/pffft.h',
  'src/pffft.c',
  'src/pffft_common.c',
  'src/pffft_priv_impl.h',
  'src/simd/pf_altivec_float.h',
  'src/simd/pf_float.h',
  'src/simd/pf_neon_float.h',
  'src/simd/pf_scalar_float.h',
  'src/simd/pf_sse1_float.h',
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

/**
 * The GTCRN recipe's snapshots, read from snapshot.sh itself: each
 * `snapshot REPO COMMIT DIR [PATHS...]` line, with the script's `name=value`
 * variables put into DIR as the shell would.
 */
function gtcrnSnapshots() {
  const script = readFileSync(join(repo, 'artifacts/recipes/gtcrn/snapshot.sh'), 'utf8');
  const variables = new Map();
  const expand = (word) => word.replace(/^"(.*)"$/, '$1').replace(/\$(\w+)/g, (_, name) => {
    if (!variables.has(name)) throw new Error(`snapshot.sh uses $${name} before setting it`);
    return variables.get(name);
  });
  const snapshots = [];
  for (const line of script.split('\n')) {
    const assignment = line.match(/^(\w+)=(\S+)$/);
    if (assignment) variables.set(assignment[1], expand(assignment[2]));
    const call = line.match(/^snapshot (\S+) ([0-9a-f]{40}) (.+)$/);
    if (call) {
      const [dir, ...paths] = call[3].trim().split(/\s+/).map(expand);
      snapshots.push({ project: call[1], commit: call[2], dir, paths });
    }
  }
  return snapshots;
}
const gtcrnPins = gtcrnSnapshots();
const gtcrnPin = (project) => {
  const pin = gtcrnPins.find((snapshot) => snapshot.project === project);
  if (!pin) throw new Error(`artifacts/recipes/gtcrn/snapshot.sh does not snapshot ${project}`);
  return pin;
};
if (!from('noise-suppression/gtcrn-wasm').startsWith(gtcrnPin('sapphi-red/gtcrn-wasm').commit)) {
  throw new Error('artifacts/manifest.json and the GTCRN recipe name different gtcrn-wasm commits');
}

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

/** The recipe's `snapshot`: the commit's tree, or the paths given, with no Git metadata. */
function snapshot({ project, commit, dir, paths }, root) {
  const source = join(root, '.source');
  execFileSync('git', ['init', '-q', source]);
  execFileSync('git', ['-C', source, 'fetch', '-q', '--depth', '1', '--filter=blob:none', `https://github.com/${project}.git`, commit]);
  const tree = execFileSync('git', ['-C', source, 'archive', commit, ...paths], { maxBuffer: 1 << 30 });
  mkdirSync(join(root, dir), { recursive: true });
  execFileSync('tar', ['-x', '-C', join(root, dir)], { input: tree });
  rmSync(source, { recursive: true, force: true });
}

/**
 * Steps 1 to 3 of build/build-wasm.sh in `build`, as the script runs them,
 * with uv held to the commit's lock: rewrite_gru.py splits the model and
 * writes the glue, onnx2c turns each part into C, and the native check runs
 * that C against onnxruntime on the original model. Git is kept from looking
 * above the snapshot, which has no Git metadata, so onnx2c's header names no
 * branch or commit wherever this runs. Python's string hashing is fixed:
 * rewrite_gru.py orders the two GRU outputs that enter the middle part by
 * iterating a set, so with a random seed the parameters of that part and
 * the glue's buffers come out in either order from run to run. Either order
 * computes the same; a fixed seed writes the same files every time.
 */
function generateGtcrn(root, build) {
  const env = { ...process.env, GIT_CEILING_DIRECTORIES: root, PYTHONHASHSEED: '0' };
  const run = (command, args, options = {}) => execFileSync(command, args, { cwd: build, env, maxBuffer: 1 << 30, ...options });
  const shown = { stdio: ['ignore', 'inherit', 'inherit'] };
  mkdirSync(join(build, 'out'), { recursive: true });
  run('uv', ['run', '--frozen', 'rewrite_gru.py', 'gtcrn/stream/onnx_models/gtcrn_simple.onnx', 'out'], shown);
  if (!readFileSync(join(build, 'out/gtcrn_glue.c'), 'utf8').includes('void entry(const float tensor_mix[1][257][1][2]')) {
    throw new Error("the generated glue's entry signature changed; gtcrn_dsp.c and the crate call it as before");
  }
  run('cmake', ['-S', 'onnx2c', '-B', 'out/onnx2c-build', '-DCMAKE_BUILD_TYPE=Release'], { stdio: 'ignore' });
  run('cmake', ['--build', 'out/onnx2c-build', '--parallel', '--target', 'onnx2c'], { stdio: 'ignore' });
  for (const part of [0, 1, 2]) {
    writeFileSync(join(build, `out/gtcrn_part${part}.c`), run('out/onnx2c-build/onnx2c', [`out/gtcrn_part${part}.onnx`]));
  }
  const cc = process.env.CC ?? 'cc';
  for (const part of [0, 1, 2]) {
    run(cc, ['-O1', '-c', `-Dentry=entry_p${part}`, `out/gtcrn_part${part}.c`, '-o', `out/native_part${part}.o`]);
  }
  run(cc, [
    '-O1', '-o', 'out/native_check', 'native_harness.c', 'gtcrn_gru.c', 'out/gtcrn_glue.c', 'out/gtcrn_gru_weights.c',
    'out/native_part0.o', 'out/native_part1.o', 'out/native_part2.o', '-lm',
  ]);
  run('uv', ['run', '--frozen', 'check_native.py', 'out/native_check', 'gtcrn/stream/onnx_models/gtcrn_simple.onnx'], shown);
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

  // GTCRN, in the recipe's own tree, generated where the recipe generates it.
  const gtcrnRoot = join(work, 'gtcrn-recipe');
  mkdirSync(gtcrnRoot);
  for (const pin of gtcrnPins) snapshot(pin, gtcrnRoot);
  const build = join(gtcrnRoot, 'gtcrn/build');
  generateGtcrn(gtcrnRoot, build);
  files.set('gtcrn/LICENSE', readFileSync(join(gtcrnRoot, 'gtcrn/LICENSE')));
  for (const path of GTCRN) files.set(`gtcrn/${path}`, readFileSync(join(build, path)));
  files.set('gtcrn/model/LICENSE', readFileSync(join(build, 'gtcrn/LICENSE')));
  for (const path of GTCRN_MODEL) files.set(`gtcrn/model/${path}`, readFileSync(join(build, 'out', path)));
  for (const path of PFFFT) files.set(`pffft/${path}`, readFileSync(join(build, 'pffft', path)));
  const gtcrnModel = readFileSync(join(build, 'gtcrn/stream/onnx_models/gtcrn_simple.onnx'));

  const github = (project) => `https://github.com/${project}.git ${gtcrnPin(project).commit}`;
  files.set('PINS', Buffer.from([
    `speexdsp ${speexUrl} ${speexCommit}`,
    `rnnoise ${rnnoiseUrl} ${rnnoiseCommit}`,
    `rnnoise model ${modelUrl} sha256 ${named}`,
    `rnnoise/model/weights.bin sha256 ${sha256(weights)}`,
    `gtcrn ${github('sapphi-red/gtcrn-wasm')}`,
    `gtcrn model ${github('Xiaobin-Rong/gtcrn')} stream/onnx_models/gtcrn_simple.onnx sha256 ${sha256(gtcrnModel)}`,
    `gtcrn generator ${github('kraiskil/onnx2c')}, rewrite_gru.py under gtcrn's build/uv.lock`,
    `pffft ${github('marton78/pffft')}`,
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
