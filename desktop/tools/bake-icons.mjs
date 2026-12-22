// Run with Node 22+ from any directory. Bakes the application icon in the
// sizes Windows, macOS and the Linux desktops ask for from the web client's
// 512 px icon, the one the AppImage and the installed web app already show.
// Own PNG reading, scaling and writing, so no image library or browser is
// needed.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { deflateSync, inflateSync } from 'node:zlib';

const source = new URL('../../web/public/pwa/icon-512.png', import.meta.url);
const output = new URL('../packaging/icons/stellarr.ico', import.meta.url);
// 100 % to 300 % of the small, medium and large shell icons, and the 256 px
// image the large views take.
const sizes = [16, 20, 24, 32, 40, 48, 64, 256];
// The hicolor sizes the deb and rpm install below the web client's own 192
// and 512 px files.
const linux = new URL('../packaging/linux/icons/', import.meta.url);
const linuxSizes = [16, 24, 32, 48, 64, 128, 256];
// The Mac's, by the icon file's own names: a size, or half of it on a Retina
// screen. The 1024 px image is left out, because the source has 512.
const mac = new URL('../packaging/icons/stellarr.icns', import.meta.url);
const macSizes = {
  icp4: 16, icp5: 32, ic07: 128, ic08: 256, ic09: 512,
  ic11: 32, ic12: 64, ic13: 256, ic14: 512,
};

const crcTable = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = bytes => {
  let c = 0xffffffff;
  for (const b of bytes) c = crcTable[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

// An 8-bit RGBA, non-interlaced PNG as rows of bytes.
function decode(png) {
  const signature = [137, 80, 78, 71, 13, 10, 26, 10];
  if (!signature.every((b, i) => png[i] === b)) throw new Error('Not a PNG');
  let width = 0, height = 0;
  const data = [];
  for (let at = 8; at < png.length;) {
    const length = png.readUInt32BE(at);
    const type = png.toString('latin1', at + 4, at + 8);
    const body = png.subarray(at + 8, at + 8 + length);
    if (type === 'IHDR') {
      width = body.readUInt32BE(0);
      height = body.readUInt32BE(4);
      const [depth, colour, , , interlace] = body.subarray(8);
      if (depth !== 8 || colour !== 6 || interlace !== 0) throw new Error('Expected 8-bit RGBA without interlacing');
    } else if (type === 'IDAT') {
      data.push(body);
    }
    at += 12 + length;
  }
  const raw = inflateSync(Buffer.concat(data));
  const stride = width * 4;
  const pixels = Buffer.alloc(stride * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    for (let x = 0; x < stride; x++) {
      const left = x >= 4 ? pixels[y * stride + x - 4] : 0;
      const up = y > 0 ? pixels[(y - 1) * stride + x] : 0;
      const corner = x >= 4 && y > 0 ? pixels[(y - 1) * stride + x - 4] : 0;
      const guess = [0, left, up, (left + up) >> 1, paeth(left, up, corner)][filter];
      if (guess === undefined) throw new Error(`Unknown PNG filter ${filter}`);
      pixels[y * stride + x] = (line[x] + guess) & 0xff;
    }
  }
  return { width, height, pixels };
}

function paeth(a, b, c) {
  const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
  return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
}

function encode({ width, height, pixels }) {
  const stride = width * 4;
  const rows = [];
  for (let y = 0; y < height; y++) {
    const line = pixels.subarray(y * stride, (y + 1) * stride);
    const above = y > 0 ? pixels.subarray((y - 1) * stride, y * stride) : Buffer.alloc(stride);
    // The filter with the smallest sum of signed bytes, as libpng picks it.
    let best;
    for (let filter = 0; filter < 5; filter++) {
      const out = Buffer.alloc(stride + 1);
      out[0] = filter;
      let cost = 0;
      for (let x = 0; x < stride; x++) {
        const left = x >= 4 ? line[x - 4] : 0;
        const corner = x >= 4 ? above[x - 4] : 0;
        const guess = [0, left, above[x], (left + above[x]) >> 1, paeth(left, above[x], corner)][filter];
        out[x + 1] = (line[x] - guess) & 0xff;
        cost += out[x + 1] < 128 ? out[x + 1] : 256 - out[x + 1];
      }
      if (!best || cost < best.cost) best = { cost, out };
    }
    rows.push(best.out);
  }
  const chunk = (type, body) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(body.length);
    head.write(type, 4, 'latin1');
    const tail = Buffer.alloc(4);
    tail.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), body])));
    return Buffer.concat([head, body, tail]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 6, 0, 0, 0], 8);
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(Buffer.concat(rows), { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

const toLinear = v => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4);
const toSrgb = v => (v <= 0.0031308 ? v * 12.92 : 1.055 * v ** (1 / 2.4) - 0.055);

// Each target pixel averages the source area it covers, in linear light with
// premultiplied alpha, so thin light strokes keep their weight on dark.
function scale({ width, height, pixels }, size) {
  if (width !== height) throw new Error('Expected a square icon');
  const weights = Array.from({ length: size }, (_, i) => {
    const from = (i * width) / size, to = ((i + 1) * width) / size;
    const taps = [];
    for (let s = Math.floor(from); s < Math.ceil(to); s++) {
      taps.push([s, Math.min(to, s + 1) - Math.max(from, s)]);
    }
    return taps;
  });
  const linear = new Float64Array(width * height * 4);
  for (let p = 0; p < width * height; p++) {
    const a = pixels[p * 4 + 3] / 255;
    for (let c = 0; c < 3; c++) linear[p * 4 + c] = toLinear(pixels[p * 4 + c] / 255) * a;
    linear[p * 4 + 3] = a;
  }
  const out = Buffer.alloc(size * size * 4);
  for (let y = 0; y < size; y++) {
    for (let x = 0; x < size; x++) {
      const sum = [0, 0, 0, 0];
      let total = 0;
      for (const [sy, wy] of weights[y]) {
        for (const [sx, wx] of weights[x]) {
          const w = wx * wy, p = (sy * width + sx) * 4;
          for (let c = 0; c < 4; c++) sum[c] += linear[p + c] * w;
          total += w;
        }
      }
      const a = sum[3] / total;
      const at = (y * size + x) * 4;
      for (let c = 0; c < 3; c++) {
        out[at + c] = a > 0 ? Math.round(toSrgb(Math.min(1, sum[c] / total / a)) * 255) : 0;
      }
      out[at + 3] = Math.round(a * 255);
    }
  }
  return { width: size, height: size, pixels: out };
}

// An icon file of PNG images, which Windows reads at every size since Vista.
function icon(images) {
  const head = Buffer.alloc(6 + 16 * images.length);
  head.writeUInt16LE(0, 0);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(images.length, 4);
  let offset = head.length;
  images.forEach(({ size, png }, i) => {
    const entry = 6 + 16 * i;
    head[entry] = size % 256;
    head[entry + 1] = size % 256;
    head.writeUInt16LE(1, entry + 4);
    head.writeUInt16LE(32, entry + 6);
    head.writeUInt32LE(png.length, entry + 8);
    head.writeUInt32LE(offset, entry + 12);
    offset += png.length;
  });
  return Buffer.concat([head, ...images.map(i => i.png)]);
}

// The Mac's icons stand on a tile of 824 in a picture of 1024, with nothing
// around it.
function inset({ width, height, pixels }) {
  const margin = Math.round((width * (1024 / 824 - 1)) / 2);
  const size = width + 2 * margin;
  const out = Buffer.alloc(size * size * 4);
  for (let y = 0; y < height; y++) {
    pixels.copy(out, ((y + margin) * size + margin) * 4, y * width * 4, (y + 1) * width * 4);
  }
  return { width: size, height: size, pixels: out };
}

// A Mac icon file: each PNG behind its name and length.
function icns(images) {
  const entry = (name, body) => {
    const head = Buffer.alloc(8);
    head.write(name, 0, 'latin1');
    head.writeUInt32BE(8 + body.length, 4);
    return Buffer.concat([head, body]);
  };
  return entry('icns', Buffer.concat(images.map(({ name, png }) => entry(name, png))));
}

const original = decode(readFileSync(source));
writeFileSync(output, icon(sizes.map(size => ({ size, png: encode(scale(original, size)) }))));
mkdirSync(linux, { recursive: true });
for (const size of linuxSizes) writeFileSync(new URL(`${size}.png`, linux), encode(scale(original, size)));
const tile = inset(original);
writeFileSync(mac, icns(Object.entries(macSizes).map(([name, size]) => ({ name, png: encode(scale(tile, size)) }))));
