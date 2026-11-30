import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdir, mkdtemp, writeFile, rm, symlink } from "node:fs/promises";
import { request } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { manifestOf, pack, readRelease, unpack } from "../dev/files.js";
import { startLocal } from "../dev/local.js";
import { createTileRelay } from "../dev/tiles.js";

const manifest = { protocol: 1, id: "example", name: "Example", description: "SDK test.", version: "1.3.0-beta.2+dev" };

function localRequest(origin, token, action, route = "room") {
  return fetch(origin + "/_stellarr/dev/" + route, {
    method: "POST", headers: { Origin: origin, "Content-Type": "application/json" },
    body: JSON.stringify({ token, action }),
  });
}

test("the manifest enforces known grants, seats and SemVer", () => {
  assert.deepEqual(manifestOf(JSON.stringify(manifest)), manifest);
  for (const invalid of [{ permissions: ["microphone"] }, { version: "1.0" }, { version: "1.0.0-beta.01" },
    { seats: 0 }, { authority: "owner" }, { devices: ["watch"] }])
    assert.throws(() => manifestOf(JSON.stringify({ ...manifest, ...invalid })), { status: 400 });
});

test("launch modes are optional and a declaration contains unique supported modes", () => {
  assert.equal(manifestOf(JSON.stringify(manifest)).launchModes, undefined);
  for (const launchModes of [["voice"], ["personal"], ["personal", "voice"]])
    assert.deepEqual(manifestOf(JSON.stringify({ ...manifest, launchModes })).launchModes, launchModes);
  for (const launchModes of [[], ["other"], ["voice", "voice"], ["personal", "personal"], "voice", null])
    assert.throws(() => manifestOf(JSON.stringify({ ...manifest, launchModes })), /Expected launchModes/);
});

test("local open chooses the default mode and honors a declared override", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-launch-modes-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "index.html"), "<title>Launch modes</title>");
  for (const { launchModes, mode, expected } of [
    { expected: "voice" },
    { launchModes: ["personal", "voice"], expected: "voice" },
    { launchModes: ["personal", "voice"], mode: "personal", expected: "personal" },
    { launchModes: ["personal", "voice"], mode: "voice", expected: "voice" },
    { launchModes: ["personal"], expected: "personal" },
  ]) {
    await writeFile(join(folder, "stellarr.json"), JSON.stringify({ ...manifest, launchModes }));
    const { origin, server } = await startLocal(folder, 0, { mode });
    try {
      const response = await localRequest(origin, randomUUID(), { op: "open", frame: randomUUID(), initialState: {} });
      assert.equal(response.status, 200);
      assert.equal((await response.json()).launchMode, expected);
    } finally {
      await new Promise(resolve => server.close(resolve));
    }
  }
  await assert.rejects(startLocal(folder, 0, { mode: "voice" }), /does not declare the voice launch mode/);
  await assert.rejects(startLocal(folder, 0, { mode: "other" }), /Choose --mode personal or --mode voice/);
});

test("personal preview tokens isolate state, host and camera tiles, and resume on reload", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-personal-preview-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "index.html"), "<title>Personal preview</title>");
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({
    ...manifest, launchModes: ["voice", "personal"], authority: "host", permissions: ["media.cameraTile"],
  }));
  let time = 1000;
  const { origin, server } = await startLocal(folder, 0, { mode: "personal", clock: () => time });
  t.after(() => new Promise(resolve => server.close(resolve)));
  const alice = { token: randomUUID(), frame: randomUUID() };
  const bob = { token: randomUUID(), frame: randomUUID() };
  const action = (player, input) => localRequest(origin, player.token, { frame: player.frame, ...input });
  const open = (player, score) => action(player, { op: "open", initialState: { score } }).then(response => response.json());
  const [first, second] = await Promise.all([open(alice, 1), open(bob, 99)]);
  assert.notEqual(first.sessionId, second.sessionId);
  assert.equal(first.host, first.me.id);
  assert.equal(second.host, second.me.id);
  assert.deepEqual(first.participants.map(person => person.id), [first.me.id]);
  assert.deepEqual(second.participants.map(person => person.id), [second.me.id]);
  assert.equal((await action(alice, { op: "write", patch: { score: 5 }, sequence: 1, epoch: first.epoch })).status, 200);
  const updatedBob = await (await action(bob, { op: "read" })).json();
  assert.deepEqual(updatedBob.changes[0].state, { score: 99 });

  const image = "data:image/jpeg;base64,/9j/2Q==";
  assert.equal((await localRequest(origin, alice.token, { op: "put", image }, "tile")).status, 200);
  for (const [player, expected] of [[alice, image], [bob, null]]) {
    const tiles = await localRequest(origin, player.token, { op: "get", ids: [first.me.id] }, "tile");
    assert.deepEqual(await tiles.json(), { [first.me.id]: expected });
  }

  assert.equal((await action(alice, { op: "disconnect" })).status, 200);
  const reloaded = { token: alice.token, frame: randomUUID() };
  const resumed = await open(reloaded, 0);
  assert.equal(resumed.sessionId, first.sessionId);
  assert.equal(resumed.me.id, first.me.id);
  assert.equal(resumed.host, first.host);
  assert.deepEqual(resumed.changes[0].state, { score: 5 });
  assert.equal((await action(alice, { op: "read" })).status, 403);

  time += (first.limits.graceSeconds + first.limits.emptySeconds + 60) * 1000;
  const later = await open({ token: alice.token, frame: randomUUID() }, 0);
  assert.notEqual(later.sessionId, first.sessionId);
  assert.deepEqual(later.changes[0].state, { score: 0 });
});

test("a dual-mode activity still shares one room across local voice tabs", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-voice-preview-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "index.html"), "<title>Voice preview</title>");
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ ...manifest, launchModes: ["personal", "voice"], authority: "host" }));
  const { origin, server } = await startLocal(folder, 0, { mode: "voice" });
  t.after(() => new Promise(resolve => server.close(resolve)));
  const open = async score => (await localRequest(origin, randomUUID(), {
    op: "open", frame: randomUUID(), initialState: { score },
  })).json();
  const first = await open(1);
  const second = await open(99);
  assert.equal(second.sessionId, first.sessionId);
  assert.equal(second.host, first.me.id);
  assert.deepEqual(second.changes[0].state, { score: 1 });
  assert.deepEqual(second.participants.map(person => person.id), [first.me.id, second.me.id]);
});
function get(url, headers = {}) {
  return new Promise((resolve, reject) => {
    request(url, { headers }, response => {
      const chunks = [];
      response.on("data", bytes => chunks.push(bytes));
      response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }));
    }).on("error", reject).end();
  });
}

test("the local CLI frames the activity on its own address with an opaque origin by default", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-opaque-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ ...manifest, connects: [{ host: "player.example", why: "Watch video" }] }));
  await writeFile(join(folder, "index.html"), "<title>Test activity</title>");
  await writeFile(join(folder, "pack.sep"), Buffer.from("0123456789"));
  await mkdir(join(folder, "release"));
  await writeFile(join(folder, "release", "stellarr-release.json"), "{}");
  await writeFile(join(folder, "release", "example-0123456789abcdef.zip"), "archive");
  const { server, origin } = await startLocal(folder, 0);
  t.after(() => new Promise(resolve => server.close(resolve)));
  const config = await (await fetch(origin + "/_stellarr/config")).json();
  assert.equal(config.opaque, true);
  assert.equal(config.origin, "null");
  assert.deepEqual(config.embedHosts, ["player.example"]);
  const files = config.frame.replace(/index\.html$/, "");
  assert.match(files, new RegExp("^" + origin + "/_activity/[0-9a-f-]{36}/$"));
  const page = await get(config.frame);
  assert.equal(page.status, 200);
  assert.equal(page.headers["content-type"], "text/html; charset=utf-8");
  assert.equal(page.headers["access-control-allow-origin"], "*");
  assert.match(page.headers["content-security-policy"], /^sandbox allow-scripts allow-forms allow-presentation allow-downloads; /);
  assert.match(page.headers["content-security-policy"], new RegExp(`frame-ancestors ${origin};`));
  // A file of any type, read in part across origins.
  const part = await get(files + "pack.sep", { range: "bytes=2-4" });
  assert.equal(part.status, 206);
  assert.equal(part.headers["content-type"], "application/octet-stream");
  assert.equal(part.body.toString(), "234");
  assert.equal(part.headers["content-range"], "bytes 2-4/10");
  assert.equal(part.headers["access-control-expose-headers"], "Content-Range, Accept-Ranges");
  // As on the instance: the files only under the launch's key, the SDK across
  // origins, never a service or shared worker, and no package at the root.
  assert.equal((await get(origin + "/_activity/" + randomUUID() + "/index.html")).status, 403);
  assert.equal((await get(config.frame, { "service-worker": "script" })).status, 403);
  assert.equal((await get(config.frame, { "sec-fetch-dest": "sharedworker" })).status, 403);
  assert.equal((await get(origin + "/pack.sep")).status, 404);
  // What a release of the folder leaves out is missing here too.
  assert.equal((await get(files + "release/example-0123456789abcdef.zip")).status, 404);
  assert.equal((await get(files + "release/stellarr-release.json")).status, 404);
  assert.equal((await get(files + ".hidden")).status, 404);
  for (const module of ["v1.js", "media.js", "embed-frame.js"]) {
    const sdk = await get(origin + "/_stellarr/sdk/" + module);
    assert.equal(sdk.status, 200);
    assert.equal(sdk.headers["access-control-allow-origin"], "*");
    assert.equal(sdk.headers["content-security-policy"], undefined);
  }
  const embed = await get(files + "_stellarr/embed.html");
  assert.equal(embed.status, 200);
  assert.match(embed.headers["content-security-policy"], /frame-src https:\/\/player\.example;/);
  assert.match((await get(origin + "/")).body.toString(), /iframe id="activity"/);
  assert.match((await get(origin + "/")).headers["content-security-policy"], /frame-src 'self';/);
  assert.equal((await get(origin + "/_stellarr/host/frame.js")).status, 200);
});

test("the local CLI serves its shell and activity on different hosts with --dedicated-origin and supports media seeks", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-assets-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ ...manifest, connects: [{ host: "player.example", why: "Watch video" }] }));
  await writeFile(join(folder, "index.html"), "<title>Test activity</title>");
  await writeFile(join(folder, "clip.mp4"), Buffer.from("0123456789"));
  const { server, origin } = await startLocal(folder, 0, { dedicated: true });
  t.after(() => new Promise(resolve => server.close(resolve)));
  const opened = await (await localRequest(origin, randomUUID(), { op: "open", frame: randomUUID(), initialState: {} })).json();
  assert.deepEqual(opened.embedHosts, ["player.example"]);
  assert.equal((await fetch(origin + "/_stellarr/media.js")).status, 200);
  assert.equal((await fetch(origin + "/_stellarr/host/gif-fixtures.js")).status, 200);
  const config = await (await fetch(origin + "/_stellarr/config")).json();
  const frame = new URL(config.frame).origin;
  assert.equal(config.opaque, false);
  assert.equal(config.origin, frame);
  assert.notEqual(frame, origin);
  assert.match(await (await fetch(origin)).text(), /iframe id="activity"/);
  assert.equal((await fetch(origin + "/clip.mp4")).status, 404);
  assert.equal((await fetch(origin + "/_activity/" + randomUUID() + "/index.html")).status, 403);
  function asset(path, headers = {}) {
    return new Promise((resolve, reject) => {
      request(origin + path, { headers: { host: new URL(frame).host, ...headers } }, response => {
        const chunks = [];
        response.on("data", bytes => chunks.push(bytes));
        response.on("end", () => resolve({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks).toString() }));
      }).on("error", reject).end();
    });
  }
  assert.equal((await asset("/_stellarr/host/devices.js")).status, 404);
  const documentCsp = (await asset("/")).headers["content-security-policy"];
  const scripts = documentCsp.split(";").find(directive => directive.trim().startsWith("script-src "));
  assert.match(scripts, /'wasm-unsafe-eval'/);
  assert.doesNotMatch(scripts, /'unsafe-eval'/);
  // GIFs reach the frame as bytes and show as blob: URLs, as on an instance.
  assert.match(documentCsp.split(";").find(directive => directive.trim().startsWith("img-src ")), /\bblob:/);
  assert.match((await asset("/_stellarr/sdk/media.js")).headers["permissions-policy"], /camera=\(\)/);
  const seek = await asset("/clip.mp4", { range: "bytes=3-6" });
  assert.equal(seek.status, 206);
  assert.equal(seek.body, "3456");
  assert.equal(seek.headers["content-range"], "bytes 3-6/10");
  assert.equal((await asset("/clip.mp4", { range: "bytes=11-" })).status, 416);
});

test("artwork is optional for previews and mandatory for release validation", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-artwork-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const manifestFile = join(folder, "stellarr.json");
  const describe = fields => writeFile(manifestFile, JSON.stringify({ ...manifest, ...fields }));
  const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const webp = Buffer.concat([Buffer.from("RIFF"), Buffer.alloc(4), Buffer.from("WEBP")]);
  await writeFile(join(folder, "index.html"), "<title>Artwork fixture</title>");
  await describe({});
  assert.equal(unpack(await pack(folder)).manifest.icon, undefined);
  await assert.rejects(readRelease(folder), /Add an icon path/);

  await mkdir(join(folder, "art"));
  await writeFile(join(folder, "art", "scene.webp"), webp);
  await describe({ cover: "art/scene.webp" });
  assert.equal(unpack(await pack(folder)).manifest.cover, "art/scene.webp");
  await assert.rejects(readRelease(folder), /Add an icon path/);

  await describe({ icon: "art/logo.PNG" });
  await assert.rejects(startLocal(folder, 0), /declared icon is missing/);
  await assert.rejects(readRelease(folder), /declared icon is missing/);
  await writeFile(join(folder, "art", "logo.PNG"), png);
  assert.equal((await readRelease(folder)).manifest.cover, undefined);
  await describe({ icon: "art/logo.PNG", cover: "art/scene.webp" });
  assert.equal((await readRelease(folder)).manifest.cover, "art/scene.webp");

  await writeFile(join(folder, "art", "scene.webp"), png);
  await assert.rejects(startLocal(folder, 0), /cover must match its image extension/);
  await assert.rejects(pack(folder), /cover must match its image extension/);
  await assert.rejects(readRelease(folder), /cover must match its image extension/);
  const invalid = Object.fromEntries([
    ["stellarr.json", Buffer.from(JSON.stringify({ ...manifest, icon: "logo.jpg" })).toString("base64")],
    ["index.html", "eA=="], ["logo.jpg", png.toString("base64")],
  ]);
  assert.throws(() => unpack(invalid), /icon must match its image extension/);

  await writeFile(join(folder, "art", "scene.webp"), Buffer.concat([webp, Buffer.alloc(2 * 1024 * 1024)]));
  await assert.rejects(readRelease(folder), /2048 KiB/);
  await describe({ icon: "art/logo.PNG" });
  await writeFile(join(folder, "art", "logo.PNG"), Buffer.concat([png, Buffer.alloc(512 * 1024)]));
  await assert.rejects(readRelease(folder), /512 KiB/);
  await writeFile(join(folder, "art", "logo.jpg"), Buffer.from([0xff, 0xd8, 0xff]));
  await describe({ icon: "art/logo.jpg" });
  assert.equal((await readRelease(folder)).manifest.icon, "art/logo.jpg");

  if (process.platform !== "win32") {
    await symlink("logo.jpg", join(folder, "art", "linked.jpg"));
    await describe({ icon: "art/linked.jpg" });
    await assert.rejects(startLocal(folder, 0), /must be a file inside the activity/);
    await assert.rejects(readRelease(folder), /declared icon is missing/);
  }
});

test("artwork paths use normal relative raster filenames", () => {
  for (const path of ["/icon.png", "../icon.png", "dir/../icon.png", "dir//icon.png",
    ".hidden/icon.png", "node_modules/icon.png", "_stellarr/icon.png", "dir\\icon.png",
    "dir/a:b.png", "dir/hash#.png", "dir/query?.png", "dir/%20.png", "dir/icon\n.png",
    "https://external.invalid/logo.png", "art/icon.svg", "icon.gif", "icon.avif"]) {
    assert.throws(() => manifestOf(JSON.stringify({ ...manifest, icon: path })), { status: 400 }, String(path));
  }
  assert.equal(manifestOf(JSON.stringify({ ...manifest, icon: "art/large logo.jpeg" })).icon, "art/large logo.jpeg");
});
test("camera relay clears expired and stopped images", () => {
  let now = 0;
  const tile = createTileRelay(() => now);
  const image = "data:image/jpeg;base64,/9j/2Q==";
  tile("bob", { op: "put", image });
  assert.equal(tile("alice", { op: "get", ids: ["bob"] }).bob, image);
  now = 2000;
  assert.equal(tile("alice", { op: "get", ids: ["bob"] }).bob, null);
  tile("bob", { op: "put", image });
  tile("bob", { op: "clear" });
  assert.equal(tile("alice", { op: "get", ids: ["bob"] }).bob, null);
});

test("a local preview restores the player's private save after restarting the CLI", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-save-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const project = join(folder, "project");
  const progressDir = join(folder, "saves");
  await mkdir(project);
  await writeFile(join(project, "index.html"), "<title>Save test</title>");
  await writeFile(join(project, "stellarr.json"), JSON.stringify(manifest));
  const token = randomUUID();
  let frame = randomUUID();
  let sim = await startLocal(project, 0, { progressDir });
  const port = sim.server.address().port;
  const action = input => localRequest(sim.origin, token, { ...input, frame });
  t.after(() => new Promise(resolve => sim.server.close(resolve)));
  const first = await (await action({ op: "open", initialState: {} })).json();
  const save = { op: "saveProgress", expected: 0, data: { level: 7 } };
  assert.deepEqual(await (await action(save)).json(), { revision: 1 });
  assert.deepEqual(await (await action(save)).json(), { revision: 1 });
  assert.equal((await action({ ...save, data: { level: 8 } })).status, 409);
  await new Promise(resolve => sim.server.close(resolve));
  sim = await startLocal(project, port, { progressDir });
  frame = randomUUID();
  const next = await (await action({ op: "open", initialState: {} })).json();
  assert.equal(next.me.id, first.me.id);
  assert.notEqual(next.sessionId, first.sessionId);
  assert.deepEqual(await (await action({ op: "loadProgress" })).json(), { revision: 1, data: { level: 7 } });
});
