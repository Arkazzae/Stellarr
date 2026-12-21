// Run `node desktop/tools/bake-outfit.mjs` with Node 22+. No Chrome and no
// network: it unpacks the web client's Outfit WOFF2 subsets into plain
// TrueType files the native client rasterizes at the display's own size.
// Outfit © 2021 The Outfit Project Authors. See web/public/fonts/OFL.txt.
//
// WOFF2 (https://www.w3.org/TR/WOFF2/) keeps every table but glyf and loca
// as it was; those two come back from the transformed glyph streams. Each
// output is the same variable font, outlines and variations untouched, so
// widths match the masks tools/bake-font.mjs bakes from the same files.
// `--check` compares the committed files with a fresh conversion.
import { createHash } from "node:crypto";
import { readFile, writeFile } from "node:fs/promises";
import { brotliDecompressSync } from "node:zlib";

const source = new URL("../../web/public/fonts/", import.meta.url);
const target = new URL("../crates/ui/src/text/", import.meta.url);
const subsets = ["latin", "latin-ext"];

// The known table tags, in the order of WOFF2's five-bit index.
const TAGS = [
  "cmap", "head", "hhea", "hmtx", "maxp", "name", "OS/2", "post", "cvt ", "fpgm", "glyf", "loca", "prep",
  "CFF ", "VORG", "EBDT", "EBLC", "gasp", "hdmx", "kern", "LTSH", "PCLT", "VDMX", "vhea", "vmtx", "BASE",
  "GDEF", "GPOS", "GSUB", "EBSC", "JSTF", "MATH", "CBDT", "CBLC", "COLR", "CPAL", "SVG ", "sbix", "acnt",
  "avar", "bdat", "bloc", "bsln", "cvar", "fdsc", "feat", "fmtx", "fvar", "gvar", "hsty", "just", "lcar",
  "mort", "morx", "opbd", "prop", "trak", "Zapf", "Silf", "Glat", "Gloc", "Feat", "Sill",
];

class Reader {
  constructor(bytes, at = 0, end = bytes.length) {
    this.bytes = bytes;
    this.at = at;
    this.end = end;
  }
  need(n) {
    if (this.at + n > this.end) throw Error("WOFF2 stream ends early");
  }
  u8() {
    this.need(1);
    return this.bytes[this.at++];
  }
  u16() {
    this.need(2);
    const v = this.bytes.readUInt16BE(this.at);
    this.at += 2;
    return v;
  }
  i16() {
    this.need(2);
    const v = this.bytes.readInt16BE(this.at);
    this.at += 2;
    return v;
  }
  u32() {
    this.need(4);
    const v = this.bytes.readUInt32BE(this.at);
    this.at += 4;
    return v;
  }
  take(n) {
    this.need(n);
    const part = this.bytes.subarray(this.at, this.at + n);
    this.at += n;
    return part;
  }
  base128() {
    let value = 0;
    for (let i = 0; i < 5; i++) {
      const byte = this.u8();
      if (i === 0 && byte === 0x80) throw Error("WOFF2 number has a leading zero");
      if (value & 0xfe000000) throw Error("WOFF2 number overflows");
      value = (value << 7) | (byte & 0x7f);
      if (!(byte & 0x80)) return value >>> 0;
    }
    throw Error("WOFF2 number is too long");
  }
  u255() {
    const code = this.u8();
    if (code === 253) return this.u16();
    if (code === 255) return this.u8() + 253;
    if (code === 254) return this.u8() + 253 * 2;
    return code;
  }
  // A stream that starts here and is `n` bytes long.
  split(n) {
    this.need(n);
    const part = new Reader(this.bytes, this.at, this.at + n);
    this.at += n;
    return part;
  }
}

// One point delta from the glyph stream, as the WOFF2 triplet table gives it.
function triplet(flag, glyphs) {
  const sign = (bit, value) => (bit & 1 ? value : -value);
  if (flag < 10) return [0, sign(flag, ((flag & 14) << 7) + glyphs.u8())];
  if (flag < 20) return [sign(flag, (((flag - 10) & 14) << 7) + glyphs.u8()), 0];
  if (flag < 84) {
    const b0 = flag - 20;
    const b1 = glyphs.u8();
    return [sign(flag, 1 + (b0 & 0x30) + (b1 >> 4)), sign(flag >> 1, 1 + ((b0 & 0x0c) << 2) + (b1 & 0x0f))];
  }
  if (flag < 120) {
    const b0 = flag - 84;
    const [x, y] = [glyphs.u8(), glyphs.u8()];
    return [sign(flag, 1 + (Math.floor(b0 / 12) << 8) + x), sign(flag >> 1, 1 + (((b0 % 12) >> 2) << 8) + y)];
  }
  if (flag < 124) {
    const [a, b, c] = [glyphs.u8(), glyphs.u8(), glyphs.u8()];
    return [sign(flag, (a << 4) + (b >> 4)), sign(flag >> 1, ((b & 0x0f) << 8) + c)];
  }
  const [a, b, c, d] = [glyphs.u8(), glyphs.u8(), glyphs.u8(), glyphs.u8()];
  return [sign(flag, (a << 8) + b), sign(flag >> 1, (c << 8) + d)];
}

// Writes a simple glyph the plain TrueType way: one flag per point, no
// repeats, each delta in one byte where it fits.
function simple(contours, points, instructions, box, overlap) {
  const out = [];
  const u16 = (v) => out.push((v >> 8) & 0xff, v & 0xff);
  u16(contours.length);
  box.forEach(u16);
  contours.forEach(u16);
  u16(instructions.length);
  out.push(...instructions);
  const xs = [];
  const ys = [];
  points.forEach(([dx, dy, on], i) => {
    let flag = on ? 1 : 0;
    if (i === 0 && overlap) flag |= 0x40;
    for (const [d, short, same, bytes] of [[dx, 0x02, 0x10, xs], [dy, 0x04, 0x20, ys]]) {
      if (d === 0) flag |= same;
      else if (d >= -255 && d <= 255) {
        flag |= short | (d > 0 ? same : 0);
        bytes.push(Math.abs(d));
      } else bytes.push((d >> 8) & 0xff, d & 0xff);
    }
    out.push(flag);
  });
  out.push(...xs, ...ys);
  return Buffer.from(out);
}

// Rebuilds glyf and loca from the transformed glyf table (WOFF2 5.1, 5.3).
function glyphs(table) {
  const head = new Reader(table);
  head.u16();
  const options = head.u16();
  const count = head.u16();
  const format = head.u16();
  const sizes = Array.from({length: 7}, () => head.u32());
  const [nContours, nPoints, flags, data, composites, boxes, code] = sizes.map((n) => head.split(n));
  const bitmap = boxes.take(((count + 31) >> 5) * 4);
  const overlaps = options & 1 ? head.take((count + 7) >> 3) : null;
  const has = (bits, i) => (bits[i >> 3] & (0x80 >> (i & 7))) !== 0;
  const parts = [];
  for (let i = 0; i < count; i++) {
    const contours = nContours.i16();
    const explicit = has(bitmap, i);
    if (contours === 0) {
      if (explicit) throw Error(`empty glyph ${i} has a bounding box`);
      parts.push(Buffer.alloc(0));
    } else if (contours > 0) {
      const ends = [];
      let total = 0;
      for (let c = 0; c < contours; c++) {
        total += nPoints.u255();
        ends.push(total - 1);
      }
      const points = [];
      let [x, y] = [0, 0];
      let box = [Infinity, Infinity, -Infinity, -Infinity];
      for (let p = 0; p < total; p++) {
        const flag = flags.u8();
        const [dx, dy] = triplet(flag & 0x7f, data);
        points.push([dx, dy, !(flag & 0x80)]);
        x += dx;
        y += dy;
        box = [Math.min(box[0], x), Math.min(box[1], y), Math.max(box[2], x), Math.max(box[3], y)];
      }
      const length = data.u255();
      const instructions = code.take(length);
      if (explicit) box = [boxes.i16(), boxes.i16(), boxes.i16(), boxes.i16()];
      parts.push(simple(ends, points, instructions, box, overlaps && has(overlaps, i)));
    } else {
      if (!explicit) throw Error(`composite glyph ${i} has no bounding box`);
      const start = composites.at;
      let more = true;
      let hinted = false;
      while (more) {
        const flag = composites.u16();
        composites.u16();
        composites.take(flag & 0x0001 ? 4 : 2);
        composites.take(flag & 0x0008 ? 2 : flag & 0x0040 ? 4 : flag & 0x0080 ? 8 : 0);
        hinted ||= (flag & 0x0100) !== 0;
        more = (flag & 0x0020) !== 0;
      }
      const body = composites.bytes.subarray(start, composites.at);
      const top = Buffer.alloc(10);
      top.writeInt16BE(-1, 0);
      [boxes.i16(), boxes.i16(), boxes.i16(), boxes.i16()].forEach((v, k) => top.writeInt16BE(v, 2 + 2 * k));
      const tail = [];
      if (hinted) {
        const length = data.u255();
        tail.push(Buffer.from([length >> 8, length & 0xff]), code.take(length));
      }
      parts.push(Buffer.concat([top, body, ...tail]));
    }
  }
  // Long offsets need four-byte steps, short ones two.
  const step = format ? 4 : 2;
  const offsets = [0];
  const padded = parts.map((part) => {
    const pad = (step - (part.length % step)) % step;
    offsets.push(offsets.at(-1) + part.length + pad);
    return Buffer.concat([part, Buffer.alloc(pad)]);
  });
  const loca = Buffer.alloc((count + 1) * step);
  offsets.forEach((o, i) => (format ? loca.writeUInt32BE(o, 4 * i) : loca.writeUInt16BE(o / 2, 2 * i)));
  return {glyf: Buffer.concat(padded), loca, format};
}

function checksum(bytes) {
  const padded = Buffer.concat([bytes, Buffer.alloc((4 - (bytes.length % 4)) % 4)]);
  let sum = 0;
  for (let i = 0; i < padded.length; i += 4) sum = (sum + padded.readUInt32BE(i)) >>> 0;
  return sum;
}

function decode(woff) {
  const r = new Reader(woff);
  if (r.u32() !== 0x774f4632) throw Error("not a WOFF2 file");
  const flavor = r.u32();
  if (flavor === 0x74746366) throw Error("font collections are not handled");
  r.u32();
  const count = r.u16();
  r.u16();
  r.u32();
  const compressed = r.u32();
  r.take(24);
  const entries = [];
  for (let i = 0; i < count; i++) {
    const flags = r.u8();
    const tag = (flags & 63) === 63 ? r.take(4).toString("latin1") : TAGS[flags & 63];
    const version = flags >> 6;
    const length = r.base128();
    const transformed = tag === "glyf" || tag === "loca" ? version === 0 : version !== 0;
    entries.push({tag, transformed, length: transformed ? r.base128() : length});
  }
  const data = brotliDecompressSync(r.take(compressed));
  const tables = new Map();
  let at = 0;
  for (const entry of entries) {
    tables.set(entry.tag, {...entry, bytes: data.subarray(at, at + entry.length)});
    at += entry.length;
  }
  if (at !== data.length) throw Error("WOFF2 tables do not fill the stream");
  for (const {tag, transformed} of entries) {
    if (transformed && tag !== "glyf" && tag !== "loca") throw Error(`transformed ${tag} is not handled`);
  }
  const glyf = tables.get("glyf");
  if (glyf?.transformed) {
    const rebuilt = glyphs(glyf.bytes);
    glyf.bytes = rebuilt.glyf;
    tables.get("loca").bytes = rebuilt.loca;
    const head = Buffer.from(tables.get("head").bytes);
    head.writeInt16BE(rebuilt.format, 50);
    tables.get("head").bytes = head;
  }
  // An sfnt with its tables sorted by tag, each on a four-byte boundary.
  const tags = [...tables.keys()].sort();
  const shift = 2 ** Math.floor(Math.log2(tags.length));
  const header = Buffer.alloc(12 + 16 * tags.length);
  header.writeUInt32BE(flavor, 0);
  header.writeUInt16BE(tags.length, 4);
  header.writeUInt16BE(shift * 16, 6);
  header.writeUInt16BE(Math.log2(shift), 8);
  header.writeUInt16BE(tags.length * 16 - shift * 16, 10);
  const bodies = [];
  let offset = header.length;
  tags.forEach((tag, i) => {
    let bytes = tables.get(tag).bytes;
    if (tag === "head") {
      bytes = Buffer.from(bytes);
      bytes.writeUInt32BE(0, 8);
    }
    const at = 12 + 16 * i;
    header.write(tag, at, "latin1");
    header.writeUInt32BE(checksum(bytes), at + 4);
    header.writeUInt32BE(offset, at + 8);
    header.writeUInt32BE(bytes.length, at + 12);
    const pad = Buffer.alloc((4 - (bytes.length % 4)) % 4);
    bodies.push(bytes, pad);
    offset += bytes.length + pad.length;
  });
  const font = Buffer.concat([header, ...bodies]);
  const head = header.readUInt32BE(12 + 16 * tags.indexOf("head") + 8);
  font.writeUInt32BE((0xb1b0afba - checksum(font)) >>> 0, head + 8);
  return font;
}

const check = process.argv.includes("--check");
const sha = (data) => createHash("sha256").update(data).digest("hex");
let stale = false;
for (const subset of subsets) {
  const woff = await readFile(new URL(`outfit-100-900-${subset}.woff2`, source));
  const font = decode(woff);
  const out = new URL(`outfit-${subset}.ttf`, target);
  if (check) {
    const committed = await readFile(out).catch(() => Buffer.alloc(0));
    if (!committed.equals(font)) {
      console.error(`outfit-${subset}.ttf differs from the WOFF2 file; run node desktop/tools/bake-outfit.mjs`);
      stale = true;
    }
  } else {
    await writeFile(out, font);
    console.log(`outfit-${subset}.ttf ${font.length} bytes, sha256 ${sha(font)}, from WOFF2 sha256 ${sha(woff)}`);
  }
}
if (stale) process.exit(1);
