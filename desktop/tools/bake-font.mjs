// Run `node desktop/tools/bake-font.mjs` with local Chrome and Node 22+.
// Outfit © 2021 The Outfit Project Authors. See web/public/fonts/OFL.txt.
// Chrome rasterization varies by build and platform. Commit the masks so
// runtime builds need neither Chrome nor installed fonts. Each run writes
// text/bake.txt with the Chrome build, platform, command and font hashes.
//
// Format version 4, all numbers little-endian:
//   version u8 = 4, phases u8 = 4, characters u16
//   advances: one u16 per character, in 1/64 px
//   kerning: characters × [left class u8, right class u8], columns u8, rows u8,
//     then rows × columns i16 in 1/64 px; class 0 kerns nothing
//   phase counts: one u8 per character, 4, or 1 for a character baked at
//     whole pixels only
//   records: per character, its phase count × [mask offset u32, left i8,
//     top i8, width u8, height u8]
//   masks: every phase 0 mask in character order, then phases 1, 2 and 3 of
//     the characters baked at four
// Phase p is the glyph drawn p/4 px right of a whole pixel, as the browser
// places text at quarter pixels. Cuts the web draws with tabular figures
// end with the ten tabular digits, after the characters in characters.txt.
//
// The first 130 characters, Polish, German and the punctuation the client
// writes, have all four phases and are cut at the line box. The rest of
// Latin-1 and Latin Extended-A, with € ™ −, have phase 0 only and keep
// their whole ink, so cedillas, commas below and marks over capitals show
// as on the web, beyond the line box where the font draws them.
//
// Kerning is Chrome's: the width of each pair less the widths of its two
// characters, measured as the web sets text, so pairs that span the two
// font files kern nothing, as on the web. Pairs with a space come from page
// text, which kerns across spaces where canvas does not. Tabular figures
// kern nothing.
//
// Masks are cut from page text, which is what the web shows: canvas text
// draws 10 to 17% more ink. Page text keeps baselines on whole pixels, here
// the one nearest to the baseline the masks have always had. Its coverage
// does not depend on the colours, so white on black reads it exactly, and a
// check compares a few glyphs drawn in other colours with their masks.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { arch, platform, release } from "node:os";
import { inflateSync } from "node:zlib";
import { launch } from "../../web/bench/cdp.mjs";

const source = new URL("../../web/public/fonts/", import.meta.url);
const target = new URL("../crates/ui/src/text/", import.meta.url);
const faces = await readFile(new URL("../../web/src/stellarr/styles/themes/font-faces.css", import.meta.url), "utf8");
const ranges = [...faces.matchAll(/url\(\/fonts\/([^)]+)\)[^;]*;\s*unicode-range: ([^;]+);/g)].map((m) => [m[1], m[2]]);
const files = ["latin", "latin-ext"].map((subset) => `outfit-100-900-${subset}.woff2`);
const bytes = await Promise.all(files.map((file) => readFile(new URL(file, source))));
const fonts = bytes.map((data) => data.toString("base64"));
const range = (file) => ranges.find(([name]) => name === file)?.[1] ?? (() => { throw Error("No range for " + file); })();
const ascii = Array.from({length: 95}, (_, i) => String.fromCharCode(i + 32)).join("");
const base = ascii + "ĄĆĘŁŃÓŚŹŻąćęłńóśźżäöüÄÖÜß·…–—„”’“‘•";
// The soft hyphen draws nothing; the client hides it. Characters Outfit
// lacks are left out: the browser draws them in a system font, and so
// does the client.
const latin = Array.from({length: 0x180 - 0xa0}, (_, i) => String.fromCodePoint(0xa0 + i));
const wanted = base + latin.filter((c) => !base.includes(c) && c !== "\u00ad").join("") + "€™−";
let chars = wanted;
const PHASED = Array.from(base).length;
const BLANK = " \u00a0";
const PHASES = 4;
const SIDE = 52;
const ORIGIN = 9;
const COLUMNS = 26;
// Glyphs whose page text ink the masks must match within 2%, in two colour pairs.
const CHECKED = "0D21a";
// Cuts the web draws with tabular figures, CSS font-variant-numeric: tabular-nums.
const TABULAR = new Set(["12"]);
const DIGITS = "0123456789";
const PAIRS = [["154,160,173", "34,35,39"], ["30,31,36", "250,250,252"]];

// The characters Outfit draws itself: their width does not depend on the
// family after it.
function outfit(chars) {
  const span = document.createElement("span");
  document.body.append(span);
  const width = (c, family) => {
    span.style.cssText = `position:absolute;white-space:pre;font:400 40px Outfit, ${family}`;
    span.textContent = c;
    return span.getBoundingClientRect().width;
  };
  const kept = Array.from(chars).filter((c) => width(c, "'Courier New', monospace") === width(c, "'Times New Roman', serif"));
  span.remove();
  return kept.join("");
}

async function setup(fonts, ranges) {
  for (const [i, data] of fonts.entries()) {
    // Advances come from canvas as they always have, masks from page text set as the web sets it.
    const url = `url(data:font/woff2;base64,${data})`;
    document.fonts.add(await new FontFace("Atlas" + i, url, {weight: "100 900"}).load());
    document.fonts.add(await new FontFace("Outfit", url, {weight: "100 900", unicodeRange: ranges[i]}).load());
  }
  await document.fonts.ready;
  document.body.style.cssText = "margin:0";
}

// Lays each character out once per phase, one cell apart, and returns the advances.
async function lay(cells, size, weight, side, origin, columns, colours) {
  const tnum = ";font-variant-numeric:tabular-nums";
  document.body.textContent = "";
  document.body.style.background = `rgb(${colours[1]})`;
  const style = `position:absolute;font:${weight} ${size}px/${size + 4}px Outfit;white-space:pre;-webkit-font-smoothing:antialiased;color:rgb(${colours[0]})`;
  // Page text sits on a whole pixel: the one nearest the old canvas baseline.
  const probe = document.createElement("div");
  probe.style.cssText = style;
  const mark = document.createElement("span");
  mark.style.cssText = "display:inline-block;vertical-align:baseline";
  probe.append("x", mark);
  document.body.append(probe);
  const natural = mark.getBoundingClientRect().top - probe.getBoundingClientRect().top;
  probe.remove();
  const baseline = Math.round(4 + size * 0.77);
  cells.forEach(([char, phase], k) => {
    const div = document.createElement("div");
    div.style.cssText = `${style};left:${(k % columns) * side + origin}px;top:${Math.floor(k / columns) * side + origin + baseline - natural}px;text-indent:${phase / 4}px${cells[k][2] ? tnum : ""}`;
    div.textContent = char;
    document.body.append(div);
  });
  await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
  const ctx = document.createElement("canvas").getContext("2d");
  ctx.font = `${weight} ${size}px Atlas0, Atlas1`;
  // Canvas has no tabular figures: a run of a hundred in the page gives their advance.
  const run = document.createElement("span");
  run.style.cssText = `${style}${tnum}`;
  run.textContent = "0123456789".repeat(10);
  document.body.append(run);
  const figure = run.getBoundingClientRect().width / 100;
  run.remove();
  return cells.map(([char, , tabular]) => Math.round((tabular ? figure : ctx.measureText(char).width) * 64));
}

// Chrome's pair adjustments in 1/64 px, and the tabular figures' largest one,
// which must be nothing.
function kern(chars, blanks, size, weight) {
  const ctx = document.createElement("canvas").getContext("2d");
  ctx.font = `${weight} ${size}px Outfit`;
  const one = Array.from(chars, (c) => ctx.measureText(c).width);
  const pairs = Array.from(chars, (a, i) => Array.from(chars, (b, j) => Math.round((ctx.measureText(a + b).width - one[i] - one[j]) * 64)));
  // Canvas shapes the words between spaces apart, page text does not: "A"
  // and "J" after a space kern there. A run of sixteen space pairs gives
  // both of a character's pairs with the space below a 64th of a pixel.
  // The no-break space kerns as the space does.
  const page = document.createElement("span");
  page.style.cssText = `position:absolute;white-space:pre;font:${weight} ${size}px Outfit`;
  document.body.append(page);
  const run = (t) => { page.textContent = t.repeat(16); return page.getBoundingClientRect().width - 16 * Array.from(t, (c) => one[chars.indexOf(c)]).reduce((a, b) => a + b); };
  for (const blank of blanks) {
    const space = chars.indexOf(blank);
    Array.from(chars).forEach((c, i) => {
      if (blanks.includes(c)) return;
      // 16 pairs one way and 15 the other in each run.
      const [after, before] = [run(blank + c), run(c + blank)];
      pairs[space][i] = Math.round(((16 * after - 15 * before) / 31) * 64);
      pairs[i][space] = Math.round(((16 * before - 15 * after) / 31) * 64);
    });
  }
  page.remove();
  const span = document.createElement("span");
  span.style.cssText = `position:absolute;white-space:pre;font:${weight} ${size}px Outfit;font-variant-numeric:tabular-nums`;
  document.body.append(span);
  const wide = (t) => { span.textContent = t.repeat(16); return span.getBoundingClientRect().width / 16; };
  let figures = 0;
  for (const d of "0123456789") for (const o of " .,:-/–+%·0123456789") {
    figures = Math.max(figures, Math.abs(wide(d + o) - wide(d) - wide(o)), Math.abs(wide(o + d) - wide(o) - wide(d)));
  }
  span.remove();
  return {pairs, figures};
}

// The green channel of a screenshot, which is the coverage for white on black.
function green(png) {
  let pos = 8, w, h, type;
  const idat = [];
  while (pos < png.length) {
    const len = png.readUInt32BE(pos), kind = png.toString("ascii", pos + 4, pos + 8), data = png.subarray(pos + 8, pos + 8 + len);
    if (kind === "IHDR") [w, h, type] = [data.readUInt32BE(0), data.readUInt32BE(4), data[9]];
    if (kind === "IDAT") idat.push(data);
    pos += 12 + len;
  }
  const bpp = type === 6 ? 4 : 3, stride = w * bpp, raw = inflateSync(Buffer.concat(idat)), out = new Uint8Array(w * h);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const filter = raw[y * (stride + 1)], line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let i = 0; i < stride; i++) {
      const a = i >= bpp ? line[i - bpp] : 0, b = prev[i], c = i >= bpp ? prev[i - bpp] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      line[i] = (line[i] + [0, a, b, (a + b) >> 1, pa <= pb && pa <= pc ? a : pb <= pc ? b : c][filter]) & 255;
    }
    for (let x = 0; x < w; x++) out[y * w + x] = line[x * bpp + 1];
    prev = line;
  }
  return {w, h, g: out};
}

async function shoot(page, cells, size, weight, colours) {
  const advances = await page.call(lay, cells, size, weight, SIDE, ORIGIN, COLUMNS, colours);
  const width = COLUMNS * SIDE, height = Math.ceil(cells.length / COLUMNS) * SIDE;
  await page.resize(width, height);
  const shot = await page.cmd("Page.captureScreenshot", {format: "png", clip: {x: 0, y: 0, width, height, scale: 1}});
  const {w, g} = green(Buffer.from(shot.data, "base64"));
  const [fg, bg] = colours.map((c) => Number(c.split(",")[1]));
  // Coverage of one cell from its pixels, in 0..255.
  const cell = (k) => {
    const x0 = (k % COLUMNS) * SIDE, y0 = Math.floor(k / COLUMNS) * SIDE;
    return Uint8Array.from({length: SIDE * SIDE}, (_, i) =>
      Math.round(Math.min(1, Math.max(0, (g[(y0 + Math.floor(i / SIDE)) * w + x0 + i % SIDE] - bg) / (fg - bg))) * 255));
  };
  return {advances, cell};
}

async function rasterize(page, size, weight, tabular) {
  const set = Array.from(chars).map((c, i) => [c, false, i < PHASED ? PHASES : 1])
    .concat(tabular ? Array.from(DIGITS, (c) => [c, true, PHASES]) : []);
  const cells = set.flatMap(([char, tnum, count]) => Array.from({length: count}, (_, phase) => [char, phase, tnum]));
  const first = set.map((_, i) => set.slice(0, i).reduce((sum, [, , count]) => sum + count, 0));
  const {advances, cell} = await shoot(page, cells, size, weight, ["255,255,255", "0,0,0"]);
  const lost = new Map();
  const reach = new Map();
  const mask = (char, k, whole) => {
    const alpha = cell(k);
    let left = SIDE, top = SIDE, right = 0, bottom = 0;
    alpha.forEach((value, i) => {
      if (!value) return;
      const x = i % SIDE, y = Math.floor(i / SIDE);
      left = Math.min(left, x);
      top = Math.min(top, y);
      right = Math.max(right, x + 1);
      bottom = Math.max(bottom, y + 1);
    });
    if (BLANK.includes(char)) return {bounds: [0, 0, 0, 0], mask: []};
    if (!right || !left || !top || right === SIDE || bottom === SIDE) throw Error("Invalid glyph " + char);
    // Keep faint antialiasing at the tips of capitals within the line box,
    // and note how much ink that cuts off. Characters baked whole keep all
    // of it: note how far it reaches past the line box.
    const line = [ORIGIN, Math.ceil(ORIGIN + size + 4)];
    const box = whole ? [0, SIDE] : line;
    if (whole && (top < line[0] || bottom > line[1])) {
      const [up, down] = reach.get(char) ?? [0, 0];
      reach.set(char, [Math.max(up, line[0] - top), Math.max(down, bottom - line[1])]);
    }
    let all = 0, out = 0;
    alpha.forEach((a, i) => { const y = Math.floor(i / SIDE); all += a; if (y < box[0] || y >= box[1]) out += a; });
    if (out) lost.set(char, Math.max(lost.get(char) ?? 0, out / all));
    top = Math.max(box[0], top);
    bottom = Math.min(box[1], bottom);
    const rows = [];
    for (let y = top; y < bottom; y++) {
      rows.push(...alpha.slice(y * SIDE + left, y * SIDE + right));
    }
    return {bounds: [left - ORIGIN, top - ORIGIN, right - left, bottom - top], mask: rows};
  };
  const glyphs = set.map(([char, , count], i) => ({
    advance: advances[first[i]],
    phases: Array.from({length: count}, (_, phase) => mask(char, first[i] + phase, count === 1)),
  }));
  // The same glyphs in other colours carry the same ink as their masks.
  let worst = 0;
  const ink = [];
  for (const colours of PAIRS) {
    const {cell} = await shoot(page, Array.from(CHECKED, (char) => [char, 0]), size, weight, colours);
    Array.from(CHECKED).forEach((char, k) => {
      const page = cell(k).reduce((sum, a) => sum + a, 0);
      if (colours === PAIRS[0]) ink.push(`${char} ${(page / 255).toFixed(1)}`);
      const baked = glyphs[chars.indexOf(char)].phases[0].mask.reduce((sum, a) => sum + a, 0);
      worst = Math.max(worst, Math.abs(baked / page - 1));
      if (Math.abs(baked / page - 1) > 0.02) throw Error(`${char} at ${size} px: mask ink ${baked}, page text ${page} in ${colours}`);
    });
  }
  const {pairs, figures} = await page.call(kern, chars, BLANK, size, weight);
  if (figures > 1.5 / 64) throw Error(`Tabular figures kern by ${figures} px at ${size} px`);
  return {glyphs, worst, pairs, ink, lost, reach};
}

// Characters with the same row of pairs share a left class, and with the
// same column a right class. Class 0 is the one that kerns nothing.
function classes(pairs) {
  const group = (key) => {
    const ids = new Map([[key(-1), 0]]);
    return pairs.map((_, i) => {
      const k = key(i);
      if (!ids.has(k)) ids.set(k, ids.size);
      return ids.get(k);
    });
  };
  const zero = pairs.map(() => 0).join();
  const left = group((i) => i < 0 ? zero : pairs[i].join());
  const right = group((j) => j < 0 ? zero : pairs.map((row) => row[j]).join());
  const rows = Math.max(...left) + 1, columns = Math.max(...right) + 1;
  if (rows > 255 || columns > 255) throw Error(`${rows} × ${columns} kerning classes`);
  const table = new Int16Array(rows * columns);
  pairs.forEach((row, i) => row.forEach((k, j) => { table[left[i] * columns + right[j]] = k; }));
  return {left, right, rows, columns, table};
}

function encode(glyphs, pairs) {
  const n = glyphs.length;
  const {left, right, rows, columns, table} = classes(pairs);
  const kerning = 4 + 2 * n;
  const counts = kerning + 2 * n + 2 + 2 * table.length;
  const records = counts + n;
  const first = glyphs.map((_, i) => glyphs.slice(0, i).reduce((sum, g) => sum + g.phases.length, 0));
  const head = Buffer.alloc(records + 8 * (first[n - 1] + glyphs[n - 1].phases.length));
  head.writeUInt8(4, 0);
  head.writeUInt8(PHASES, 1);
  head.writeUInt16LE(n, 2);
  glyphs.forEach(({advance}, i) => head.writeUInt16LE(advance, 4 + 2 * i));
  // Tabular figures, after the measured characters, kern nothing.
  glyphs.forEach((_, i) => {
    head.writeUInt8(left[i] ?? 0, kerning + 2 * i);
    head.writeUInt8(right[i] ?? 0, kerning + 2 * i + 1);
  });
  head.writeUInt8(columns, kerning + 2 * n);
  head.writeUInt8(rows, kerning + 2 * n + 1);
  table.forEach((k, i) => head.writeInt16LE(k, kerning + 2 * n + 2 + 2 * i));
  glyphs.forEach(({phases}, i) => head.writeUInt8(phases.length, counts + i));
  const masks = [];
  let offset = head.length;
  for (let phase = 0; phase < PHASES; phase++) {
    glyphs.forEach(({phases}, i) => {
      if (phase >= phases.length) return;
      const {bounds: [left, top, width, height], mask} = phases[phase];
      const at = records + 8 * (first[i] + phase);
      head.writeUInt32LE(offset, at);
      head.writeInt8(left, at + 4);
      head.writeInt8(top, at + 5);
      head.writeUInt8(width, at + 6);
      head.writeUInt8(height, at + 7);
      masks.push(Buffer.from(mask));
      offset += mask.length;
    });
  }
  return Buffer.concat([head, ...masks]);
}

const browser = await launch();
try {
  const page = await browser.newPage();
  await page.call(setup, fonts, files.map(range));
  chars = await page.call(outfit, wanted);
  if (!chars.startsWith(base)) throw Error("Outfit lacks a base character");
  const left = Array.from(wanted).filter((c) => !chars.includes(c)).join("");
  console.log(`${Array.from(chars).length} characters; not in Outfit: ${left}`);
  // Transcript authors and messages share a 15px line box in the web client.
  // The heavier small cuts serve rail captions, badges and server marks, and
  // cuts named by their weight serve the rest of the rail and room header.
  // Names given on the command line bake only those masks.
  // Plain sizes are the web's body weight, 400, up to 15 px and 600 from 16
  // px up, where they serve headings. 16.5 px is the large message text.
  const all = [12, 13, 14, 15, "15-semibold", 16, 18, 19, 20, 25, 28, "11-semibold", "13-semibold", "14-bold",
    "10-700", "11-500", "13-550", "14-500", "14-600", "16-550", 11, "16.5-400"];
  const asked = process.argv.slice(2);
  const names = asked.length ? all.filter((n) => asked.includes(String(n))) : all;
  let worst = 0;
  for (const name of names) {
    const size = parseFloat(name);
    const cut = String(name).split("-")[1];
    const weight = /^\d+$/.test(cut ?? "") ? Number(cut)
      : cut === "bold" ? 700 : cut === "semibold" || size >= 16 ? 600 : 400;
    const baked = await rasterize(page, size, weight, TABULAR.has(String(name)));
    worst = Math.max(worst, baked.worst);
    await writeFile(new URL(`${name}.bin`, target), encode(baked.glyphs, baked.pairs));
    const lost = [...baked.lost].filter(([, f]) => f >= 0.001).sort((a, b) => b[1] - a[1]).slice(0, 8);
    const kerned = baked.pairs.flat().filter((k) => k).length;
    const [up, down] = [0, 1].map((side) => [...baked.reach].sort((a, b) => b[1][side] - a[1][side])[0] ?? ["", [0, 0]]);
    console.log(`${name}: ${weight}, ${kerned} kerned pairs, page ink ${baked.ink.join(", ")}; line box cuts ${lost.map(([c, f]) => `${c} ${(f * 100).toFixed(2)}%`).join(", ") || "nothing"}; whole ink reaches ${up[1][0]} px above (${up[0]}) and ${down[1][1]} px below (${down[0]})`);
  }
  const chrome = execFileSync(browser.executable, ["--version"], {encoding: "utf8"}).trim();
  const sha = (data) => createHash("sha256").update(data).digest("hex");
  await writeFile(new URL("bake.txt", target), [
    `command: node desktop/tools/bake-font.mjs${asked.length ? " " + asked.join(" ") : ""}`,
    `masks: ${names.join(" ")}`,
    `characters: ${PHASED} at four phases, cut at the line box; ${Array.from(chars).length - PHASED} more of U+00A0 to U+017F with € ™ − at phase 0 with their whole ink; not in Outfit: ${left}`,
    "source: page text, white on black at 1x, -webkit-font-smoothing: antialiased",
    `tabular figures: ${[...TABULAR].join(" ")}, from page text with font-variant-numeric: tabular-nums`,
    "kerning: canvas pair widths in the web's Outfit faces, pairs with a space from page text, 1/64 px",
    `check: ${CHECKED} in ${PAIRS.map(([fg, bg]) => `rgb(${fg}) on rgb(${bg})`).join(" and ")} within ${(worst * 100).toFixed(2)}% of the masks' ink`,
    `chrome: ${chrome} (${browser.executable})`,
    `platform: ${platform()} ${release()} ${arch()}`,
    `node: ${process.version}`,
    ...files.map((file, i) => `font: web/public/fonts/${file} sha256 ${sha(bytes[i])}`),
    "",
  ].join("\n"));
  await writeFile(new URL("characters.txt", target), chars);
  await writeFile(new URL("OFL.txt", target), await readFile(new URL("OFL.txt", source)));
} finally {
  await browser.close();
}
