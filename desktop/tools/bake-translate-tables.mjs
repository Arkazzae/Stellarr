// Writes what crates/translate has in common with the web client into
// crates/translate/src/tables, as plain text the crate reads:
//
//   words.txt     the listed words of each language, from languageWords.ts
//   trigrams.txt  how often three letters stand together in Polish and in
//                 English, from languageProfiles.ts
//   letters.txt   the letters with marks that each plain letter stands for,
//                 from Node's own Unicode tables
//   models.txt    the name, the size and the SHA-256 of each file of the
//                 models, from artifacts/manifest.json
//
//   node tools/bake-translate-tables.mjs           writes them anew
//   node tools/bake-translate-tables.mjs --check   fails when that would change them
import { readFileSync, writeFileSync } from 'node:fs';

const repository = new URL('../../', import.meta.url);
const tables = new URL('../crates/translate/src/tables/', import.meta.url);
// A checkout on Windows ends its lines with two signs.
const text = (file) => readFileSync(file, 'utf8').replaceAll('\r\n', '\n');
const read = (path) => text(new URL(path, repository));
const web = 'web/src/stellarr/lib/chatTranslation/';

function words() {
  const source = read(`${web}languageWords.ts`);
  const lists = [...source.matchAll(/^ {2}(\w+): `([^`]*)`,$/gm)];
  return lists.map(([, language, list]) => [language, ...new Set(list.trim().split(/\s+/))].join(' '));
}

function trigrams() {
  const source = read(`${web}languageProfiles.ts`);
  // A language with its total, then the letters at each level.
  const lines = source.matchAll(/^ {2}(\w+): \{\n {4}total: (\d+),$|^ {6}\[(\d+), "([^"]+)"\],$/gm);
  return [...lines].map(([, language, total, level, grams]) => `${language ?? level} ${total ?? grams}`);
}

function letters() {
  const marked = new Map();
  for (let code = 0xc0; code <= 0x1eff; code += 1) {
    const letter = String.fromCodePoint(code);
    const plain = letter.normalize('NFD').replace(/\p{M}/gu, '');
    if (letter !== letter.toLowerCase() || !/^[a-z]$/.test(plain)) continue;
    marked.set(plain, `${marked.get(plain) ?? ''}${letter}`);
  }
  return [...marked].sort().map(([plain, all]) => `${plain} ${all}`);
}

function models() {
  return JSON.parse(read('artifacts/manifest.json')).artifacts
    .filter(({ path }) => /^bergamot-models\/\w+\//.test(path))
    .map(({ path, size, sha256 }) => `${path.slice('bergamot-models/'.length)} ${size} ${sha256}`);
}

// What is left when the source no longer looks as expected.
const least = { words: 15, trigrams: 15, letters: 20, models: 6 };

for (const [name, lines] of Object.entries({ words: words(), trigrams: trigrams(), letters: letters(), models: models() })) {
  if (lines.length < least[name]) throw new Error(`${name}: only ${lines.length} lines were found`);
  const file = new URL(`${name}.txt`, tables);
  const baked = `${lines.join('\n')}\n`;
  if (!process.argv.includes('--check')) writeFileSync(file, baked);
  else if (text(file) !== baked) {
    throw new Error(`${name}.txt is out of date: run desktop/tools/bake-translate-tables.mjs`);
  }
}
