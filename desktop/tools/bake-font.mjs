// Run `node desktop/tools/bake-font.mjs` with local Chrome and Node 22+.
// Outfit © 2021 The Outfit Project Authors. See web/public/fonts/OFL.txt.
// Chrome rasterization can vary by version/platform. Commit the masks so
// runtime builds need neither Chrome nor installed fonts.
import { readFile, writeFile } from "node:fs/promises";
import { launch } from "../../web/bench/cdp.mjs";

const source = new URL("../../web/public/fonts/", import.meta.url);
const target = new URL("../crates/ui/src/text/", import.meta.url);
const fonts = await Promise.all(["latin", "latin-ext"].map((subset) =>
  readFile(new URL(`outfit-100-900-${subset}.woff2`, source), "base64")
));
const ascii = Array.from({length: 95}, (_, i) => String.fromCharCode(i + 32)).join("");
const chars = ascii + "ĄĆĘŁŃÓŚŹŻąćęłńóśźżäöüÄÖÜß·…–—„”’“‘•";

async function rasterize(fonts, chars, size, weight) {
  for (const [i, data] of fonts.entries()) {
    const face = new FontFace("Atlas" + i, `url(data:font/woff2;base64,${data})`, {weight: "100 900"});
    document.fonts.add(await face.load());
  }
  const scale = 4;
  const side = 52;
  const origin = 9;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = side * scale;
  const ctx = canvas.getContext("2d", {willReadFrequently: true});
  ctx.scale(scale, scale);
  ctx.font = `${weight} ${size}px Atlas0, Atlas1`;
  return Array.from(chars, (char) => {
    ctx.clearRect(0, 0, side, side);
    ctx.fillText(char, origin, origin + 4 + size * 0.77);
    const advance = Math.round(ctx.measureText(char).width * 64);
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
    if (char === " ") return {advance, bounds: [0,0,0,0], mask: []};
    if (!right || !left || !top || right === side || bottom === side) throw Error("Invalid glyph " + char);
    // Keep faint antialiasing at the tips of capitals within the line box.
    top = Math.max(origin, top);
    bottom = Math.min(origin + size + 4, bottom);
    const mask = [];
    for (let y = top; y < bottom; y++) {
      mask.push(...alpha.slice(y * side + left, y * side + right));
    }
    return {advance, bounds: [left - origin, top - origin, right - left, bottom - top], mask};
  });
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
  for (const name of asked.length ? all.filter((n) => asked.includes(String(n))) : all) {
    const size = parseInt(name, 10);
    const cut = String(name).split("-")[1];
    const weight = /^\d+$/.test(cut ?? "") ? Number(cut)
      : cut === "bold" ? 700 : cut === "semibold" || size >= 16 ? 600 : size === 15 ? 400 : 450;
    const glyphs = await page.call(rasterize, fonts, chars, size, weight);
    const records = Buffer.alloc(glyphs.length * 8);
    const masks = [];
    glyphs.forEach(({advance, bounds, mask}, i) => {
      records.writeUInt16LE(advance, i * 8);
      records.writeUInt16LE(records.length + masks.length, i * 8 + 2);
      records.set(bounds, i * 8 + 4);
      masks.push(...mask);
    });
    await writeFile(new URL(`${name}.bin`, target), Buffer.concat([records, Buffer.from(masks)]));
  }
  await writeFile(new URL("characters.txt", target), chars);
  await writeFile(new URL("OFL.txt", target), await readFile(new URL("OFL.txt", source)));
} finally {
  await browser.close();
}
