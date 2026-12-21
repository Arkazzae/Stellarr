// Run `node desktop/tools/bake-font.mjs` with local Chrome and Node 22+.
// Outfit © 2021 The Outfit Project Authors. See web/public/fonts/OFL.txt.
// Chrome rasterization varies by build and platform. Commit the masks so
// runtime builds need neither Chrome nor installed fonts. Each run writes
// text/bake.txt with the Chrome build, platform, command and font hashes.
//
// Format version 2, all numbers little-endian:
//   version u8 = 2, phases u8 = 4, characters u16
//   advances: one u16 per character, in 1/64 px
//   records: characters × phases × [mask offset u32, left i8, top i8, width u8, height u8]
//   masks: every phase 0 mask in character order, then phases 1, 2 and 3
// Phase p is the glyph drawn p/4 px right of a whole pixel, as the browser
// places text at quarter pixels.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { arch, platform, release } from "node:os";
import { launch } from "../../web/bench/cdp.mjs";

const source = new URL("../../web/public/fonts/", import.meta.url);
const target = new URL("../crates/ui/src/text/", import.meta.url);
const files = ["latin", "latin-ext"].map((subset) => `outfit-100-900-${subset}.woff2`);
const bytes = await Promise.all(files.map((file) => readFile(new URL(file, source))));
const fonts = bytes.map((data) => data.toString("base64"));
const ascii = Array.from({length: 95}, (_, i) => String.fromCharCode(i + 32)).join("");
const chars = ascii + "ĄĆĘŁŃÓŚŹŻąćęłńóśźżäöüÄÖÜß·…–—„”’“‘•";
const PHASES = 4;

async function rasterize(fonts, chars, size, weight, phases) {
  for (const [i, data] of fonts.entries()) {
    const face = new FontFace("Atlas" + i, `url(data:font/woff2;base64,${data})`, {weight: "100 900"});
    document.fonts.add(await face.load());
  }
  // A quarter pixel is one canvas pixel at this scale, so every phase is
  // the same raster moved right, averaged into whole pixels.
  const scale = 4;
  const side = 52;
  const origin = 9;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = side * scale;
  const ctx = canvas.getContext("2d", {willReadFrequently: true});
  ctx.scale(scale, scale);
  ctx.font = `${weight} ${size}px Atlas0, Atlas1`;
  const mask = (char, phase) => {
    ctx.clearRect(0, 0, side, side);
    ctx.fillText(char, origin + phase / scale, origin + 4 + size * 0.77);
    const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height);
    const sums = new Uint16Array(side * side);
    for (let y = 0; y < canvas.height; y++) {
      for (let x = 0; x < canvas.width; x++) {
        sums[Math.floor(y / scale) * side + Math.floor(x / scale)] += data[4 * (y * canvas.width + x) + 3];
      }
    }
    const alpha = Uint8Array.from(sums, sum => Math.round(sum / (scale * scale)));
    let left = side, top = side, right = 0, bottom = 0;
    alpha.forEach((value, i) => {
      if (!value) return;
      const x = i % side, y = Math.floor(i / side);
      left = Math.min(left, x);
      top = Math.min(top, y);
      right = Math.max(right, x + 1);
      bottom = Math.max(bottom, y + 1);
    });
    if (char === " ") return {bounds: [0, 0, 0, 0], mask: []};
    if (!right || !left || !top || right === side || bottom === side) throw Error("Invalid glyph " + char);
    // Keep faint antialiasing at the tips of capitals within the line box.
    top = Math.max(origin, top);
    bottom = Math.min(origin + size + 4, bottom);
    const rows = [];
    for (let y = top; y < bottom; y++) {
      rows.push(...alpha.slice(y * side + left, y * side + right));
    }
    return {bounds: [left - origin, top - origin, right - left, bottom - top], mask: rows};
  };
  return Array.from(chars, (char) => ({
    advance: Math.round(ctx.measureText(char).width * 64),
    phases: Array.from({length: phases}, (_, phase) => mask(char, phase)),
  }));
}

function encode(glyphs) {
  const n = glyphs.length;
  const records = 4 + 2 * n;
  const head = Buffer.alloc(records + 8 * PHASES * n);
  head.writeUInt8(2, 0);
  head.writeUInt8(PHASES, 1);
  head.writeUInt16LE(n, 2);
  glyphs.forEach(({advance}, i) => head.writeUInt16LE(advance, 4 + 2 * i));
  const masks = [];
  let offset = head.length;
  for (let phase = 0; phase < PHASES; phase++) {
    glyphs.forEach(({phases}, i) => {
      const {bounds: [left, top, width, height], mask} = phases[phase];
      const at = records + 8 * (i * PHASES + phase);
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
  // Transcript authors and messages share a 15px line box in the web client.
  // The heavier small cuts serve rail captions, badges and server marks, and
  // cuts named by their weight serve the rest of the rail and room header.
  // Names given on the command line bake only those masks.
  const all = [12, 13, 14, 15, "15-semibold", 16, 18, 19, 20, 25, 28, "11-semibold", "13-semibold", "14-bold",
    "10-700", "11-500", "13-550", "14-500", "14-600", "16-550"];
  const asked = process.argv.slice(2);
  const names = asked.length ? all.filter((n) => asked.includes(String(n))) : all;
  for (const name of names) {
    const size = parseInt(name, 10);
    const cut = String(name).split("-")[1];
    const weight = /^\d+$/.test(cut ?? "") ? Number(cut)
      : cut === "bold" ? 700 : cut === "semibold" || size >= 16 ? 600 : size === 15 ? 400 : 450;
    const glyphs = await page.call(rasterize, fonts, chars, size, weight, PHASES);
    await writeFile(new URL(`${name}.bin`, target), encode(glyphs));
  }
  const chrome = execFileSync(browser.executable, ["--version"], {encoding: "utf8"}).trim();
  const sha = (data) => createHash("sha256").update(data).digest("hex");
  await writeFile(new URL("bake.txt", target), [
    `command: node desktop/tools/bake-font.mjs${asked.length ? " " + asked.join(" ") : ""}`,
    `masks: ${names.join(" ")}`,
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
