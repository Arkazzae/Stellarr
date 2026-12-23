// Records what the web client makes of the messages in
// crates/translate/tests/messages, for the test that holds the app to it:
// pl-en.txt has the translation of each line of pl.txt, and en-pl.txt of
// each of en.txt. The web's own worker and engine run in Chrome, with the
// models of @stellarr/translation, as the server gives them out. languages.txt
// has the language that the web's detector finds in each message of pl.txt,
// en.txt and other.txt: a letter a message, p, e or - for neither.
//
//   node tools/bake-translate.mjs                 records them anew
//   node tools/bake-translate.mjs --check         fails when that would change them
//   node tools/bake-translate.mjs --models DIR    only lays out the models, which
//                                                 the test needs as well
//
// It needs Node.js 22.13, tar and the network, and Chrome unless only the models
// are wanted. The package is the one package-lock.json pins, checked against
// its hash. Text in a file is a message a line, with \n for a line's end.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:http';
import { stripTypeScriptTypes } from 'node:module';
import { tmpdir } from 'node:os';
import { join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { launch } from '../../web/bench/cdp.mjs';

const PAIRS = [['pl', 'en'], ['en', 'pl']];
const messages = new URL('../crates/translate/tests/messages/', import.meta.url);
const web = fileURLToPath(new URL('../../web/public/', import.meta.url));
const detector = new URL('../../web/src/stellarr/lib/chatTranslation/', import.meta.url);

/** What is at the address. The network has two more tries. */
async function download(address, tries = 3) {
  try {
    const response = await fetch(address);
    if (!response.ok) throw new Error(`${address}: ${response.status}`);
    return Buffer.from(await response.arrayBuffer());
  } catch (error) {
    if (tries === 1) throw error;
    console.error(`${error.message}, trying again`);
    await new Promise((later) => setTimeout(later, 5000));
    return download(address, tries - 1);
  }
}

/** Unpacks the package into `folder` and returns where its files are. */
async function unpack(folder) {
  const lock = JSON.parse(readFileSync(new URL('../../package-lock.json', import.meta.url), 'utf8'));
  const { resolved, integrity } = lock.packages['node_modules/@stellarr/translation'];
  const archive = await download(resolved);
  const hash = `sha512-${createHash('sha512').update(archive).digest('base64')}`;
  if (hash !== integrity) throw new Error(`${resolved} is not the package that package-lock.json pins`);
  writeFileSync(join(folder, 'package.tgz'), archive);
  // By its name alone: some tars take a colon in a path for a computer's name.
  execFileSync('tar', ['-xzf', 'package.tgz'], { cwd: folder, stdio: 'inherit' });
  return join(folder, 'package', 'dist');
}

const TYPES = { js: 'text/javascript', json: 'application/json', wasm: 'application/wasm' };

/** A server with an empty page, the web's worker and detector, and what the package holds. */
async function serve(dist) {
  const server = createServer((request, response) => {
    const { pathname } = new URL(request.url, 'http://localhost');
    const root = pathname === '/bergamot-worker.js' ? resolve(web) : resolve(dist);
    const file = join(root, pathname);
    let body = '<!doctype html>';
    let type = 'text/html';
    const module = pathname.match(/^\/detector\/(\w+)$/)?.[1];
    if (module) {
      body = stripTypeScriptTypes(readFileSync(new URL(`${module}.ts`, detector), 'utf8'));
      type = TYPES.js;
    } else if (pathname !== '/') {
      try {
        if (!file.startsWith(root + sep)) throw new Error('outside');
        body = readFileSync(file);
        type = TYPES[pathname.split('.').pop()] ?? 'application/octet-stream';
      } catch {
        response.writeHead(404).end();
        return;
      }
    }
    response.writeHead(200, { 'content-type': type }).end(body);
  });
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready));
  return server;
}

/** Runs in the page: the worker's answers to these texts, one after another. */
async function translate(texts, from, to) {
  const worker = new Worker('/bergamot-worker.js');
  const translations = [];
  for (const [id, text] of texts.entries()) {
    const answer = await new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => resolve(data);
      worker.onerror = ({ message }) => reject(new Error(message));
      worker.postMessage({ type: 'translate', id, text, from, to });
    });
    if (answer.type !== 'result' || answer.id !== id) throw new Error(answer.message);
    translations.push(answer.translation);
  }
  worker.terminate();
  return translations;
}

/** Runs in the page: the language the web finds in each text. */
async function detect(texts) {
  const { detectLanguage } = await import(new URL('/detector/detectLanguage', location.href));
  return texts.map((text) => ({ pl: 'p', en: 'e', und: '-' })[detectLanguage(text)]).join('');
}

const read = (name) => readFileSync(new URL(name, messages), 'utf8').trimEnd().split('\n');
const escape = (text) => text.replaceAll('\\', '\\\\').replaceAll('\n', '\\n');
const unescape = (line) => line.replace(/\\(.)/g, (_, letter) => (letter === 'n' ? '\n' : letter));

async function record(dist, check) {
  const server = await serve(dist);
  const browser = await launch({ flags: ['--no-sandbox'] });
  const open = async () => {
    const page = await browser.newPage();
    await page.goto(`http://127.0.0.1:${server.address().port}/`);
    return page;
  };
  const keep = (name, lines) => {
    if (!check) {
      writeFileSync(new URL(name, messages), `${lines.join('\n')}\n`);
      console.log(`${name}: ${lines.length} lines`);
      return;
    }
    const old = read(name);
    const other = lines.flatMap((line, at) => (line === old[at] ? [] : [`  ${old[at]}\n  ${line}`]));
    if (other.length || old.length !== lines.length) {
      console.error(`${name} is out of date:\n${other.join('\n\n')}`);
      process.exitCode = 1;
    }
  };
  try {
    const page = await open();
    const found = [];
    for (const name of ['pl', 'en', 'other']) {
      found.push(await page.call(detect, read(`${name}.txt`).map(unescape)));
    }
    keep('languages.txt', found);
    for (const [from, to] of PAIRS) {
      const texts = read(`${from}.txt`).map(unescape);
      const lines = await (await open()).call(translate, texts, from, to);
      keep(`${from}-${to}.txt`, lines.map(escape));
    }
  } finally {
    await browser.close();
    server.close();
  }
}

const [option, target] = process.argv.slice(2);
const wrong = option === '--models' ? !target : target || (option && option !== '--check');
if (wrong) throw new Error('usage: bake-translate.mjs [--check | --models DIR]');
const folder = mkdtempSync(join(tmpdir(), 'stellarr-translation-'));
try {
  const dist = await unpack(folder);
  if (target) cpSync(join(dist, 'bergamot-models'), target, { recursive: true });
  else await record(dist, option === '--check');
} finally {
  rmSync(folder, { recursive: true, force: true });
}
