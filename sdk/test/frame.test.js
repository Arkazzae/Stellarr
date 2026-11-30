import assert from "node:assert/strict";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { embedDocument, embedFrameScript, frameAttributes, frameHeaders, framePermissions, sdkHeaders } from "../host/frame.js";
import { mediaType, mediaTypes, serveAsset } from "../dev/files.js";
import { startLocal } from "../dev/local.js";

// The server checks the same cases (api/crates/server/src/activities/frame.rs).
const fixture = JSON.parse(await readFile(new URL("./fixtures/frame-parity.json", import.meta.url)));
const types = JSON.parse(await readFile(new URL("./fixtures/media-types.json", import.meta.url)));
const files = `${fixture.origin}/_activity/${fixture.key}/`;
const lower = headers => Object.fromEntries(Object.entries(headers).map(([name, value]) => [name.toLowerCase(), String(value)]));
const without = (headers, ...names) => Object.fromEntries(Object.entries(headers).filter(([name]) => !names.includes(name)));

function get(url, headers = {}) {
  return new Promise((resolve, reject) => {
    request(url, { headers }, response => {
      const chunks = [];
      response.on("data", bytes => chunks.push(bytes));
      response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }));
    }).on("error", reject).end();
  });
}

/** A response as `serveAsset` writes it. */
async function served(path, bytes, manifest, headers, opaque) {
  let status, written, body;
  const res = { writeHead(code, values) { status = code; written = lower(values); }, end(data) { body = data ?? Buffer.alloc(0); } };
  await serveAsset(res, path, bytes, manifest, fixture.origin, { method: "GET", headers }, opaque ? files : undefined);
  return { status, headers: written, body };
}

test("each frame has the server's sandbox, allow and headers", async () => {
  for (const frame of fixture.frames) {
    const { opaque, connects, permissions, label } = frame;
    assert.deepEqual(frameAttributes({ opaque, permissions }), { sandbox: frame.sandbox, allow: frame.allow }, label);
    assert.deepEqual(lower(frameHeaders({ origin: fixture.origin, files: opaque ? files : undefined, connects, permissions })), frame.headers, label);
    const manifest = { connects, permissions };
    const file = await served("index.html", Buffer.from("<p>"), manifest, {}, opaque);
    assert.deepEqual(without(file.headers, "content-type", "content-length", "accept-ranges"), frame.headers, label);
    assert.equal(file.headers["accept-ranges"], "bytes", label);
    if (opaque) assert.ok(frame.headers["content-security-policy"].startsWith(`sandbox ${frame.sandbox};`), label);
  }
  for (const embed of fixture.embeds) {
    const page = embedDocument({ origin: fixture.origin, connects: embed.connects });
    assert.deepEqual(lower(page.headers), embed.headers, embed.label);
    assert.equal(page.body, embed.body, embed.label);
  }
  assert.deepEqual(lower(sdkHeaders), fixture.sdk);
  assert.equal(embedFrameScript, fixture.embedFrameScript);
});

test("an undeclared frame permission leaves the frame as it was, and a declared one adds only itself", () => {
  const plain = { sandbox: "allow-scripts allow-forms allow-presentation allow-downloads", allow: "autoplay; encrypted-media; fullscreen; picture-in-picture" };
  assert.deepEqual(frameAttributes({ opaque: true, permissions: ["media.gifs", "media.cameraTile"] }), plain);
  assert.deepEqual(framePermissions, ["input.pointerLock", "clipboard.write", "display.wakeLock"]);
  const only = permission => frameAttributes({ opaque: true, permissions: [permission] });
  assert.deepEqual(only("input.pointerLock"), { ...plain, sandbox: plain.sandbox + " allow-pointer-lock" });
  assert.deepEqual(only("clipboard.write"), { ...plain, allow: plain.allow + "; clipboard-write" });
  assert.deepEqual(only("display.wakeLock"), { ...plain, allow: plain.allow + "; screen-wake-lock" });
});

test("every file answers ranges as the server does, whatever its type", async () => {
  for (const { label, range, ifRange, length, status, contentRange, first, last } of fixture.ranges.cases) {
    const bytes = Buffer.from(Array.from({ length }, (_, index) => index));
    // Node joins a header sent on two lines with a comma.
    const headers = { ...(range === null ? {} : { range: [range].flat().join(", ") }), ...(ifRange ? { "if-range": ifRange } : {}) };
    for (const path of ["clip.mp4", "pack.sep", "index.html"]) {
      for (const opaque of [true, false]) {
        const answer = await served(path, bytes, {}, headers, opaque);
        assert.equal(answer.status, status, label);
        assert.equal(answer.headers["content-range"], contentRange ?? undefined, label);
        assert.equal(answer.headers["accept-ranges"], "bytes", label);
        const expected = first === undefined ? (status === 200 ? bytes : Buffer.alloc(0)) : bytes.subarray(first, last + 1);
        assert.deepEqual(answer.body, expected, label);
        assert.equal(answer.headers["content-length"], String(expected.length), label);
      }
    }
  }
});

test("files are served with the server's types, and any other file as binary data", () => {
  assert.deepEqual(mediaTypes, types.extensions);
  for (const [extension, type] of Object.entries(types.extensions)) {
    assert.equal(mediaType("file." + extension), type);
    assert.equal(mediaType("FILE." + extension.toUpperCase()), type);
  }
  for (const { path, type } of types.paths) assert.equal(mediaType(path), type, path);
  assert.equal(mediaType("unknown.ext"), types.default);
});

test("the simulator serves the fixture's headers in both frames, with each frame permission", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-frame-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "index.html"), "<title>Frame</title>");
  for (const frame of fixture.frames) {
    await writeFile(join(folder, "stellarr.json"), JSON.stringify({
      protocol: 1, id: "frame", name: "Frame", description: "Frame parity.", version: "1.0.0",
      connects: frame.connects, permissions: frame.permissions,
    }));
    const { server, origin } = await startLocal(folder, 0, { dedicated: !frame.opaque });
    try {
      const config = await (await fetch(origin + "/_stellarr/config")).json();
      const frameUrl = new URL(config.frame);
      const key = frameUrl.pathname.split("/")[2];
      // *.localhost names resolve in the browser; here the request names the host itself.
      const page = await get(origin + frameUrl.pathname, { host: frameUrl.host });
      assert.equal(page.status, 200, frame.label);
      // The same headers with the simulator's own address in place of the instance's.
      // (An approved host that is the instance itself stays as it is.)
      const expected = JSON.parse(JSON.stringify(frame.headers).replaceAll(fixture.origin + "/", origin + "/")
        .replaceAll("frame-ancestors " + fixture.origin, "frame-ancestors " + origin).replaceAll(fixture.key, key));
      assert.deepEqual(without(page.headers, "content-type", "content-length", "accept-ranges", "date", "connection", "keep-alive"), expected, frame.label);
      assert.deepEqual(frameAttributes({ opaque: config.opaque, permissions: config.permissions }), { sandbox: frame.sandbox, allow: frame.allow }, frame.label);
    } finally {
      await new Promise(resolve => server.close(resolve));
    }
  }
});
