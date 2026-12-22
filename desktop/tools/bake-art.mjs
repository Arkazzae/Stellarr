// Run with Node 24+ and Chrome. Bake the same local art and default broken
// stroke variant used by @stellarr/icons. No network or runtime image decoder.
import { readdir, readFile, writeFile } from "node:fs/promises";
import { launch } from "../../web/bench/cdp.mjs";
import { ICON_GLYPHS, iconPaths } from "../../packages/stellarr-icons/src/paths.ts";

const source = path => readFile(new URL("../../" + path, import.meta.url), "base64");
const save = (path, data) => writeFile(new URL("../crates/ui/src/art/" + path, import.meta.url), data);
const paths = Object.keys(ICON_GLYPHS).map(name => iconPaths(name, "broken"));
// The outlines themselves, one icon a line in names.txt order, for drawing
// at a display's own size. `--paths` writes only these, without Chrome.
const outlines = [...paths.map(glyph => glyph.join("|")), "", ""].join("\n");
if (process.argv.includes("--paths")) {
  await save("paths.txt", outlines);
  process.exit(0);
}
const [brand, scene, welcome] = await Promise.all([
  source("website/src/images/logo/small.svg"),
  source("web/public/mascot/69-late-night-chat-400.webp"),
  source("web/public/mascot/01-welcome-104.webp"),
]);
const folder = "web/public/identity/avatars/";
const files = await readdir(new URL("../../"+folder, import.meta.url));
const avatars = await Promise.all(files.filter(f=>f.endsWith(".webp")).sort().slice(0,20).map(f=>source(folder+f)));
const sizes = [10, 12, 13, 14, 15, 16, 18, 20, 22, 24, 32];
async function bake(paths, sizes, brand, scene, welcome, avatars) {
  const canvas = document.createElement("canvas");
  canvas.width = 504;
  canvas.height = 600;
  const ctx = canvas.getContext("2d", {willReadFrequently: true});
  async function load(type, src) {
    const image = new Image();
    image.src = "data:image/" + type + ";base64," + src;
    await image.decode();
    return image;
  }
  function encode(bytes) {
    let str = "";
    for (let i=0; i<bytes.length; i+=8192) str += String.fromCharCode(...bytes.slice(i,i+8192));
    return btoa(str);
  }
  ctx.drawImage(await load("webp", scene), 0, 0);
  ctx.drawImage(await load("webp", welcome), 400, 0);
  for (const [i, src] of avatars.entries()) {
    const x = 400 + i % 2 * 52, y = 104 + Math.floor(i/2)*48;
    ctx.save();
    ctx.beginPath();
    ctx.arc(x+24, y+24, 24, 0, Math.PI*2);
    ctx.clip();
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(await load("webp", src), x, y, 48, 48);
    ctx.restore();
  }
  const pictures = encode(ctx.getImageData(0,0,504,600).data);
  const mark = await load("svg+xml", brand);
  const masks = [];
  for (const size of sizes) {
    for (const glyph of [...paths, null, false]) {
      ctx.resetTransform();
      ctx.clearRect(0,0,size,size);
      if (glyph) {
        ctx.scale(size / 24, size / 24);
        ctx.lineWidth = 1.5;
        ctx.lineJoin = ctx.lineCap = "round";
        for (const path of glyph) ctx.stroke(new Path2D(path));
      } else {
        ctx.drawImage(mark,0,0,size,size);
      }
      const rgba = ctx.getImageData(0,0,size,size).data;
      for (let p=0; p<rgba.length; p+=4) {
        const bars = Math.max(0, Math.min(1, (243-rgba[p])/132));
        masks.push(glyph === false ? Math.round(bars*rgba[p+3]) : rgba[p+3]);
      }
    }
  }
  return [pictures, encode(masks)];
}

const browser = await launch();
try {
  const page = await browser.newPage();
  const [pictures, masks] = await page.call(bake, paths, sizes, brand, scene, welcome, avatars);
  await save("mascot.rgba", Buffer.from(pictures,"base64"));
  await save("icons.bin", Buffer.from(masks,"base64"));
  await save("names.txt", [...Object.keys(ICON_GLYPHS),"brand","bars"].join("\n"));
  await save("paths.txt", outlines);
} finally {
  await browser.close();
}
