import assert from "node:assert/strict";
import { resolveObjectURL } from "node:buffer";
import test from "node:test";
import { connect } from "../client.js";
import { createRoom } from "../dev/room.js";
import { ASSET_STORE, assetLimits, assetPath, assetUrl, claimAssets, createAssetBridge, openAssetRelease, retainAssets,
  wipeAssetStore } from "../host/assets.js";
import { createMedia } from "../media.js";
import { fakeCaches, fileServer } from "./fake-caches.js";

const key = "6f1d2c3b-4a59-4e6f-8a7b-9c0d1e2f3a4b";
const base = `https://chat.test/_activity/${key}/`;
const scope = "https://chat.test/_stellarr/activity-assets/";
const A = "9f77e982-01b8-4934-ada0-1fb14cc3dd71";
const B = "18f8c6a1-26ea-471b-a6db-eb11c353095c";
const d1 = "b".repeat(64), d2 = "c".repeat(64);
const bytes = (length, seed = 1) => Uint8Array.from({ length }, (_, index) => (index * 31 + seed) % 251);
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

/** One launch's store, closed when the test ends. */
function launch(t, { files, install = A, digest = d1, storage, fetch, account = "u-ada", at = base, ...options }) {
  const index = { digest, files: Object.entries(files).map(([path, data]) => ({ path, bytes: data.byteLength })) };
  const assets = openAssetRelease({ base: at, release: { install, digest }, account, index: async () => index, storage, scope,
    fetch, ...options });
  t.after(() => assets.dispose());
  return assets;
}

/** One request of the frame through its bridge, with the progress it heard. */
function ask(bridge, data) {
  const progress = [];
  return new Promise(resolve => bridge.request(data, message => {
    if (message.op === "assetProgress") progress.push(message);
    else resolve({ ...message, progress });
  }));
}
let serial = 0;
const get = (bridge, path) => ask(bridge, { op: "assetGet", id: ++serial, path });
const status = (bridge, paths) => ask(bridge, { op: "assetStatus", id: ++serial, paths });
const blobBytes = async blob => new Uint8Array(await blob.arrayBuffer());
const ledger = async storage => (await (await storage.open(ASSET_STORE)).match(scope + "ledger"))?.json();
const kept = (stored, install, digest) => stored(ASSET_STORE).filter(url => url.startsWith(scope + install + "/" + digest + "/"))
  .map(url => decodeURIComponent(url.slice((scope + install + "/" + digest + "/").length)));

test("a path that could leave the launch's address or mean something else in a URL is refused", () => {
  for (const path of ["index.html", "packs/world.bin", "audio/Theme Song.ogg", "zdjęcia/łódź.png", "a/b/c/d.e.f", "LICENSE"]) {
    assert.equal(assetPath(path), path, path);
    const url = assetUrl(base, path);
    assert.ok(url.startsWith(base), path);
    assert.equal(url.slice(base.length).split("/").map(decodeURIComponent).join("/"), path);
  }
  const refused = ["", "/api/me", "//evil.test/x", "../api/me", "./index.html", "a/../../api", "packs/./x", ".env", "a/.git/config",
    "%2e%2e/%2e%2e/api/me", "a%2fb", "%00", "a?b=1", "a#b", "https://evil.test/x", "javascript:alert(1)", "c:/x", "a\\..\\..\\api",
    "a//b", "a/", "_stellarr/sdk/v1.js", "_stellarr/avatars/a/b", "x/node_modules/y", "tab\there", "line\nbreak", "\ud800",
    "x".repeat(513), "ż".repeat(257)];
  for (const path of refused) {
    assert.equal(assetPath(path), null, JSON.stringify(path));
    assert.equal(assetUrl(base, path), null, JSON.stringify(path));
  }
  for (const value of [undefined, null, 7, ["a"], { path: "a" }]) assert.equal(assetPath(value), null);
  assert.equal(assetPath("x".repeat(512)), "x".repeat(512));
  assert.equal(assetUrl("https://chat.test/_activity/k", "a"), null, "a base without its slash is refused");
});

test("the frame reaches only files of its own release, whatever names the release itself holds", async t => {
  const { storage } = fakeCaches();
  // The author of a release picks its file names as well as the frame's code.
  const files = { "index.html": bytes(10), "%2e%2e/%2e%2e/api/me": bytes(5), "../escape": bytes(5), "a?b": bytes(5),
    "_stellarr/sdk/v1.js": bytes(5), "c:/x": bytes(5) };
  const server = fileServer(base, files);
  const assets = launch(t, { files, storage, fetch: server.fetch });
  assert.deepEqual([...(await assets.files()).keys()], ["index.html"]);
  const bridge = createAssetBridge(assets);
  for (const path of ["%2e%2e/%2e%2e/api/me", "../escape", "a?b", "_stellarr/sdk/v1.js", "c:/x", "missing.bin", "/index.html",
    "_stellarr/avatars/u/a", 42, undefined]) {
    const reply = await get(bridge, path);
    assert.equal(reply.code, "notFound", JSON.stringify(path));
  }
  assert.equal((await status(bridge, ["index.html", "../escape"])).code, "notFound");
  assert.equal((await status(bridge, "index.html")).code, "notFound");
  assert.equal((await ask(bridge, { op: "assetPreload", id: ++serial, paths: Array(assetLimits.files + 1).fill("index.html") })).code, "notFound");
  assert.equal(server.calls.length, 0, "nothing was fetched");
  const all = await status(bridge);
  assert.deepEqual(all.value.files, [{ path: "index.html", bytes: 10, cached: false }]);
});

test("a file is fetched once, below the launch's address, without credentials or redirects, and handed over as a Blob", async t => {
  const { storage, stored } = fakeCaches();
  const world = bytes(300_000), logo = bytes(64, 7);
  const files = { "packs/world one.bin": world, "art/logo.png": logo };
  const server = fileServer(base, files);
  const first = createAssetBridge(launch(t, { files, storage, fetch: server.fetch }));
  const reply = await get(first, "packs/world one.bin");
  assert.equal(reply.op, "reply");
  assert.ok(reply.value.blob instanceof Blob, "a Blob, never a transferred buffer");
  assert.deepEqual(await blobBytes(reply.value.blob), world);
  assert.equal(server.calls.length, 1);
  assert.equal(server.calls[0].url, base + "packs/world%20one.bin");
  assert.deepEqual({ ...server.calls[0].init, signal: undefined },
    { credentials: "omit", redirect: "error", cache: "no-store", mode: "same-origin", referrerPolicy: "no-referrer", signal: undefined });
  const last = reply.progress.at(-1);
  assert.deepEqual({ loaded: last.loaded, total: last.total, done: last.done, files: last.files },
    { loaded: world.byteLength, total: world.byteLength, done: 1, files: 1 });
  assert.equal((await get(first, "art/logo.png")).value.blob.type, "image/png");
  assert.deepEqual(kept(stored, A, d1).sort(), ["art/logo.png", "packs/world one.bin"]);

  // The next launch has a new package address and finds the file on the device.
  const nextKey = `https://chat.test/_activity/${"0".repeat(8)}-4a59-4e6f-8a7b-9c0d1e2f3a4b/`;
  const nextServer = fileServer(nextKey, files);
  const next = createAssetBridge(launch(t, { files, storage, fetch: nextServer.fetch, at: nextKey }));
  const again = await get(next, "packs/world one.bin");
  assert.deepEqual(await blobBytes(again.value.blob), world);
  assert.equal(nextServer.calls.length, 0, "the second launch made no request");
  const whole = (await status(next)).value;
  assert.deepEqual(whole, { supported: true, persistent: true, cachedBytes: world.byteLength + logo.byteLength,
    totalBytes: world.byteLength + logo.byteLength, files: [
      { path: "packs/world one.bin", bytes: world.byteLength, cached: true }, { path: "art/logo.png", bytes: logo.byteLength, cached: true }] });
  assert.equal((await ledger(storage)).releases[A + "/" + d1].bytes, world.byteLength + logo.byteLength);
});

test("a file whose length is not the index's, or that redirects, is not kept", async t => {
  const { storage, stored } = fakeCaches();
  const files = { "long.bin": bytes(100), "short.bin": bytes(100), "header.bin": bytes(100), "moved.bin": bytes(100), "zipped.json": bytes(100) };
  const server = fileServer(base, files, { answer(url) {
    // A proxy that compresses names the compressed length; the bytes still count.
    if (url.endsWith("zipped.json")) return new Response(bytes(100), { headers: { "Content-Length": "40", "Content-Encoding": "gzip" } });
    if (url.endsWith("long.bin")) return new Response(bytes(101));
    if (url.endsWith("short.bin")) return new Response(bytes(99));
    if (url.endsWith("header.bin")) return new Response(bytes(100), { headers: { "Content-Length": "120" } });
    // fetch() with redirect: "error" rejects a redirect with a TypeError.
    if (url.endsWith("moved.bin")) throw new TypeError("Failed to fetch.");
  } });
  const bridge = createAssetBridge(launch(t, { files, storage, fetch: server.fetch }));
  for (const path of Object.keys(files).filter(path => path !== "zipped.json")) assert.equal((await get(bridge, path)).code, "failed", path);
  assert.deepEqual(await blobBytes((await get(bridge, "zipped.json")).value.blob), bytes(100));
  await forgetKept(storage, "zipped.json");
  assert.equal(server.calls.filter(call => call.url.endsWith("moved.bin")).length, 2, "a network failure is tried once more");
  assert.deepEqual(kept(stored, A, d1), []);
  assert.equal((await ledger(storage)).releases[A + "/" + d1].bytes, 0, "nothing stays counted");
});

/** Deletes one kept file and its count, so a test can look at what the others left. */
async function forgetKept(storage, path) {
  const cache = await storage.open(ASSET_STORE);
  await cache.delete(scope + A + "/" + d1 + "/" + path);
  const book = await ledger(storage);
  book.releases[A + "/" + d1].bytes -= 100;
  await cache.put(scope + "ledger", new Response(JSON.stringify(book)));
}

test("a refusal says why: the lease ended, or no such file", async t => {
  const files = { "gone.bin": bytes(4), "missing.bin": bytes(4), "broken.bin": bytes(4), "left.bin": bytes(4) };
  const statuses = { "gone.bin": 403, "missing.bin": 404, "broken.bin": 500, "left.bin": 410 };
  const server = fileServer(base, files, { answer: url => new Response("", { status: statuses[url.slice(base.length)] }) });
  const bridge = createAssetBridge(launch(t, { files, storage: fakeCaches().storage, fetch: server.fetch }));
  assert.deepEqual(await Promise.all(Object.keys(files).map(async path => (await get(bridge, path)).code)),
    ["ended", "notFound", "failed", "ended"]);
  const index = Object.assign(new Error("Forbidden"), { status: 403 });
  const ended = openAssetRelease({ base, release: { install: B, digest: d1 }, account: "u-ada", scope, storage: fakeCaches().storage,
    index: async () => { throw index; }, fetch: server.fetch });
  t.after(() => ended.dispose());
  assert.equal((await get(createAssetBridge(ended), "gone.bin")).code, "ended");
  assert.equal((await get(createAssetBridge(undefined), "gone.bin")).code, "unavailable");
});

test("a frame runs four downloads at a time and lets 64 requests wait; past that it is refused", async t => {
  const files = Object.fromEntries(Array.from({ length: 80 }, (_, index) => ["file-" + index + ".bin", bytes(8, index)]));
  const waiting = [];
  const server = fileServer(base, files, { answer: (url, init) => new Promise((resolve, reject) => {
    waiting.push(() => resolve(new Response(files[url.slice(base.length)])));
    init.signal.addEventListener("abort", () => reject(init.signal.reason), { once: true });
  }) });
  const bridge = createAssetBridge(launch(t, { files, storage: fakeCaches().storage, fetch: server.fetch }));
  const ids = [];
  const replies = Array.from({ length: assetLimits.concurrent + assetLimits.queued }, (_, index) => {
    const id = ++serial;
    ids.push(id);
    return ask(bridge, { op: "assetGet", id, path: "file-" + index + ".bin" });
  });
  assert.equal((await get(bridge, "file-79.bin")).code, "rateLimited");
  await sleep(20);
  assert.equal(server.calls.length, assetLimits.concurrent);
  bridge.cancel(ids[0]);
  await sleep(20);
  assert.equal(server.calls.length, assetLimits.concurrent + 1, "a cancel frees its place");
  const cancelled = server.calls.find(call => call.url === base + "file-0.bin");
  assert.ok(cancelled.init.signal.aborted, "and stops its download");
  assert.equal(server.calls.filter(call => call.init.signal.aborted).length, 1);
  while (server.calls.length < replies.length || waiting.length) {
    waiting.shift()?.();
    await sleep(1);
  }
  const answered = await Promise.all(replies.slice(1));
  assert.ok(answered.every(reply => reply.value?.blob instanceof Blob));
  bridge.reset();
});

test("frames that ask for one file share its download, which stops once every one of them has gone", async t => {
  const files = { "pack.bin": bytes(1000) };
  const { storage } = fakeCaches();
  let release;
  const server = fileServer(base, files, { answer: (url, init) => new Promise((resolve, reject) => {
    release = () => resolve(new Response(files["pack.bin"]));
    init.signal.addEventListener("abort", () => reject(init.signal.reason), { once: true });
  }) });
  const one = launch(t, { files, storage, fetch: server.fetch }), two = launch(t, { files, storage, fetch: server.fetch });
  const both = [one.get("pack.bin"), two.get("pack.bin")];
  await sleep(10);
  release();
  const [first, second] = await Promise.all(both);
  assert.equal(server.calls.length, 1);
  assert.deepEqual(await blobBytes(first), await blobBytes(second));

  const cold = { "cold.bin": bytes(10) };
  const leaving = fileServer(base, cold, { answer: (url, init) => new Promise((resolve, reject) =>
    init.signal.addEventListener("abort", () => reject(init.signal.reason), { once: true })) });
  const three = launch(t, { files: cold, storage, fetch: leaving.fetch, install: B });
  const stops = [new AbortController(), new AbortController()];
  const asked = stops.map(stop => three.get("cold.bin", { signal: stop.signal }));
  await sleep(10);
  stops[0].abort();
  await assert.rejects(asked[0], { code: "aborted" });
  assert.ok(!leaving.calls[0].init.signal.aborted, "one caller is still there");
  stops[1].abort();
  await assert.rejects(asked[1], { code: "aborted" });
  assert.ok(leaving.calls[0].init.signal.aborted);
});

test("installations never share copies, and a frame never sees another installation's files", async t => {
  const { storage, stored } = fakeCaches();
  const same = bytes(50);
  const ours = { "shared.bin": same, "only-a.bin": bytes(5) }, theirs = { "shared.bin": same };
  const serverA = fileServer(base, ours), serverB = fileServer(base, theirs);
  const a = createAssetBridge(launch(t, { files: ours, storage, fetch: serverA.fetch, install: A }));
  const b = createAssetBridge(launch(t, { files: theirs, storage, fetch: serverB.fetch, install: B }));
  await get(a, "shared.bin");
  await get(a, "only-a.bin");
  assert.deepEqual((await status(b)).value.files, [{ path: "shared.bin", bytes: 50, cached: false }], "B does not learn that A has it");
  assert.equal((await get(b, "only-a.bin")).code, "notFound");
  await get(b, "shared.bin");
  assert.equal(serverB.calls.length, 1, "an identical file is downloaded and stored again");
  assert.deepEqual(kept(stored, A, d1).sort(), ["only-a.bin", "shared.bin"]);
  assert.deepEqual(kept(stored, B, d1), ["shared.bin"]);
});

test("clean-up keeps the releases the list names and those a frame uses, and no list deletes nothing", async t => {
  const { storage, stored } = fakeCaches();
  const files = { "a.bin": bytes(10) };
  const open = (install, digest) => {
    const assets = launch(t, { files, storage, fetch: fileServer(base, files).fetch, install, digest });
    return assets;
  };
  const old = open(A, d1), running = open(A, d2), other = open(B, d1);
  for (const assets of [old, running, other]) await assets.get("a.bin");
  old.dispose();
  other.dispose();
  assert.equal(await retainAssets({ keep: null, storage, scope }), false, "an older server's list deletes nothing");
  assert.equal(kept(stored, B, d1).length, 1);
  // An Update to d2 while a session still runs d1 would list both; here the
  // list names only d2, B was disabled, and the frame on d2 is open.
  assert.equal(await retainAssets({ keep: [{ install: A, digest: d2 }], storage, scope }), true);
  assert.deepEqual([kept(stored, A, d1), kept(stored, A, d2), kept(stored, B, d1)], [[], ["a.bin"], []]);
  assert.equal(await retainAssets({ keep: [{ install: A, digest: d2 }], storage, scope }), false, "the same list costs nothing");
  // Uninstall: the list no longer names A, but its frame is still open.
  await retainAssets({ keep: [], storage, scope });
  assert.deepEqual(kept(stored, A, d2), ["a.bin"]);
  running.dispose();
  await retainAssets({ keep: [], storage, scope });
  assert.deepEqual(kept(stored, A, d2), [], "once the frame closes, the next list deletes it");
  assert.deepEqual((await ledger(storage)).releases, {});
});

test("another account's copies are gone before this one uses the store", async t => {
  const { storage, stored } = fakeCaches();
  const files = { "a.bin": bytes(10) };
  const server = fileServer(base, files);
  await launch(t, { files, storage, fetch: server.fetch, account: "u-ada" }).get("a.bin");
  assert.equal(kept(stored, A, d1).length, 1);
  await claimAssets({ account: "u-bob", storage, scope });
  assert.deepEqual(stored(ASSET_STORE), [scope + "ledger"]);
  assert.equal((await ledger(storage)).owner, "u-bob");
  await launch(t, { files, storage, fetch: server.fetch, account: "u-bob" }).get("a.bin");
  assert.equal(server.calls.length, 2);
  // A store without a ledger has no known owner: emptied too.
  const bare = fakeCaches();
  await (await bare.storage.open(ASSET_STORE)).put(scope + A + "/" + d1 + "/a.bin", new Response("x"));
  await claimAssets({ account: "u-ada", storage: bare.storage, scope });
  assert.deepEqual(bare.stored(ASSET_STORE), [scope + "ledger"]);
});

test("a wipe deletes everything, and a download still under way writes nothing after it", async t => {
  const { storage, stored } = fakeCaches();
  const files = { "a.bin": bytes(10), "b.bin": bytes(20) };
  let release;
  const server = fileServer(base, files, { answer: (url, init) => url.endsWith("b.bin") ? new Promise((resolve, reject) => {
    release = () => resolve(new Response(files["b.bin"]));
    init.signal.addEventListener("abort", () => reject(init.signal.reason), { once: true });
  }) : undefined });
  const assets = launch(t, { files, storage, fetch: server.fetch });
  await assets.get("a.bin");
  const late = assets.get("b.bin");
  await sleep(10);
  await wipeAssetStore(storage);
  release();
  await assert.rejects(late, { code: "unavailable" });
  assert.equal(await storage.has(ASSET_STORE), false);
  assert.deepEqual(stored(ASSET_STORE), []);
  // The next use claims an empty store and downloads again.
  await assets.get("a.bin");
  assert.equal(server.calls.filter(call => call.url.endsWith("a.bin")).length, 2);
});

test("the device budget deletes the releases used longest ago, and a file larger than it arrives uncached", async t => {
  const { storage, stored } = fakeCaches();
  let clock = 1000;
  const now = () => clock;
  const open = (install, digest, files) => launch(t, { files, storage, fetch: fileServer(base, files).fetch, install, digest, budget: 100, now });
  const first = open(A, d1, { "a.bin": bytes(60) });
  await first.get("a.bin");
  first.dispose();
  clock += 1000;
  const second = open(B, d1, { "b.bin": bytes(30) });
  await second.get("b.bin");
  second.dispose();
  clock += 1000;
  const third = open(A, d2, { "c.bin": bytes(50), "huge.bin": bytes(150) });
  await third.get("c.bin");
  assert.deepEqual([kept(stored, A, d1), kept(stored, B, d1), kept(stored, A, d2)], [[], ["b.bin"], ["c.bin"]],
    "the release used longest ago made room");
  const huge = await third.get("huge.bin");
  assert.equal(huge.size, 150);
  const files = (await status(createAssetBridge(third))).value.files;
  assert.deepEqual(files.map(file => [file.path, file.cached]), [["c.bin", true], ["huge.bin", false]]);
  assert.deepEqual(kept(stored, B, d1), ["b.bin"], "nothing was deleted for a file that cannot fit");
});

test("a release nobody used for 30 days goes at the next clean-up", async t => {
  const { storage, stored } = fakeCaches();
  const files = { "a.bin": bytes(10) };
  const assets = launch(t, { files, storage, fetch: fileServer(base, files).fetch, now: () => 0 });
  await assets.get("a.bin");
  assets.dispose();
  await retainAssets({ keep: [{ install: A, digest: d1 }], storage, scope, now: assetLimits.idleMs - 1 });
  assert.equal(kept(stored, A, d1).length, 1);
  await retainAssets({ keep: [{ install: A, digest: d1 }, { install: B, digest: d1 }], storage, scope, now: assetLimits.idleMs + 1 });
  assert.equal(kept(stored, A, d1).length, 0);
});

test("a full device is not an error: the file arrives uncached", async t => {
  const { storage, stored } = fakeCaches({ quota: 10 });
  const files = { "big.bin": bytes(20) };
  const server = fileServer(base, files);
  const assets = launch(t, { files, storage, fetch: server.fetch });
  assert.deepEqual(await blobBytes(await assets.get("big.bin")), files["big.bin"]);
  assert.deepEqual(kept(stored, A, d1), []);
  assert.equal(server.calls.length, 2, "fetched again, uncached, once the store refused it");
  assert.equal((await ledger(storage)).releases[A + "/" + d1].bytes, 0);
});

test("a download that stops sending fails after the stall time", async t => {
  const files = { "slow.bin": bytes(10) };
  const server = fileServer(base, files, { answer: () => new Response(new ReadableStream({ start(sink) { sink.enqueue(bytes(2)); } })) });
  const assets = launch(t, { files, storage: fakeCaches().storage, fetch: server.fetch, stallMs: 30 });
  await assert.rejects(assets.get("slow.bin"), { code: "failed", message: "The download stalled." });
});

// The frame's half, with a fake parent on the other port.
function frame(t, hosted, answer) {
  const previous = { window: globalThis.window, location: globalThis.location, fetch: globalThis.fetch };
  const posted = [];
  globalThis.window = { parent: { postMessage(type, _origin, [port]) {
    port.onmessage = ({ data }) => { posted.push(data); answer?.(data, port); };
  } } };
  const media = createMedia({ context: {}, permissions: [], assets: hosted });
  t.after(() => {
    media.dispose();
    for (const [name, value] of Object.entries(previous)) {
      if (value === undefined) delete globalThis[name];
      else globalThis[name] = value;
    }
  });
  return { assets: media.assets, media, posted };
}

test("session.assets asks the parent and gets the Blob it sent, with progress", async t => {
  const blob = new Blob([bytes(40)], { type: "model/gltf-binary" });
  const { assets, media, posted } = frame(t, true, (data, port) => {
    if (data.op === "assetGet") {
      port.postMessage({ op: "assetProgress", id: data.id, loaded: 20, total: 40, done: 0, files: 1 });
      port.postMessage({ op: "reply", id: data.id, value: { blob } });
    }
    if (data.op === "assetStatus") port.postMessage({ op: "reply", id: data.id, value: { supported: true, paths: data.paths } });
    if (data.op === "assetPreload") port.postMessage({ op: "reply", id: data.id, error: "Too many files are loading.", code: "rateLimited" });
  });
  const seen = [];
  const got = await assets.get("models/ship.glb", { onProgress: progress => seen.push(progress) });
  assert.deepEqual(await blobBytes(got), bytes(40));
  assert.deepEqual(seen, [{ loaded: 20, total: 40, files: { done: 0, total: 1 } }]);
  assert.deepEqual(posted[0], { op: "assetGet", path: "models/ship.glb", id: posted[0].id });
  const shown = await assets.url("models/ship.glb");
  assert.match(shown.url, /^blob:/);
  assert.deepEqual({ type: shown.type, size: shown.size }, { type: "model/gltf-binary", size: 40 });
  assert.equal(resolveObjectURL(shown.url).size, 40);
  shown.release();
  assert.equal(resolveObjectURL(shown.url), undefined);
  assert.deepEqual((await assets.status(["a.bin", "a.bin"])).paths, ["a.bin"]);
  await assert.rejects(assets.preload(["a.bin"]), { code: "rateLimited" });
  // A path that breaks the rules never reaches the parent.
  const before = posted.length;
  for (const path of ["../api/me", "%2e%2e/x", "/x", "a?b"]) await assert.rejects(assets.get(path), { code: "notFound" });
  await assert.rejects(assets.status(["ok.bin", "../x"]), { code: "notFound" });
  await assert.rejects(assets.get(7), TypeError);
  assert.equal(posted.length, before);
  const stop = new AbortController();
  const waiting = assets.get("never.bin", { signal: stop.signal });
  stop.abort();
  await assert.rejects(waiting, { code: "aborted" });
  await sleep(10);
  assert.deepEqual(posted.slice(-2).map(data => data.op), ["assetGet", "cancel"]);
  assert.equal(posted.at(-1).id, posted.at(-2).id);
  const kept = await assets.url("models/ship.glb");
  const open = assets.get("pending.bin");
  media.dispose();
  await assert.rejects(open, { code: "unavailable" });
  assert.equal(resolveObjectURL(kept.url), undefined, "closing the session revokes its URLs");
});

test("without the capability, files come from the package each time and nothing is kept", async t => {
  const pack = bytes(64);
  const { assets, posted } = frame(t, false);
  globalThis.location = new URL(base + "levels/index.html");
  const asked = [];
  globalThis.fetch = async (url, init) => {
    asked.push(url);
    if (url.endsWith("missing.bin")) return new Response("", { status: 404 });
    if (url.endsWith("gone.bin")) return new Response("", { status: 403 });
    return new Response(pack, { headers: { "Content-Type": "application/octet-stream", "Content-Length": "64" } });
  };
  const seen = [];
  assert.deepEqual(await blobBytes(await assets.get("packs/a b.bin", { onProgress: value => seen.push(value) })), pack);
  assert.deepEqual(asked, [base + "packs/a%20b.bin"], "from the package root, not the page's folder");
  assert.deepEqual(seen.at(-1), { loaded: 64, total: 64, files: { done: 1, total: 1 } });
  await assert.rejects(assets.get("missing.bin"), { code: "notFound" });
  await assert.rejects(assets.get("gone.bin"), { code: "ended" });
  await assert.rejects(assets.get("%2e%2e/%2e%2e/api/me"), { code: "notFound" });
  assert.equal(asked.length, 3);
  assert.deepEqual(await assets.status(["packs/a b.bin"]), { supported: false, persistent: false, cachedBytes: 0, totalBytes: null,
    files: [{ path: "packs/a b.bin", bytes: null, cached: false }] });
  assert.deepEqual((await assets.preload(["packs/a b.bin"])).files[0].cached, false);
  assert.equal(asked.length, 3, "preload downloads nothing where nothing is kept");
  assert.deepEqual(posted, []);
  // A dedicated origin's package, and a paired preview's draft, is the origin itself.
  globalThis.location = new URL("https://label.games.test/index.html");
  await assets.get("packs/x.bin");
  assert.equal(asked.at(-1), "https://label.games.test/packs/x.bin");
  globalThis.location = new URL("https://draft.activity.example/levels/index.html");
  await assets.get("audio/Theme Song żółw.ogg");
  assert.equal(asked.at(-1), "https://draft.activity.example/audio/Theme%20Song%20%C5%BC%C3%B3%C5%82w.ogg");
});

test("capabilities name assets only where the host offers it, and session.assets is there either way", async t => {
  const previousWindow = globalThis.window;
  const sessions = [];
  t.after(async () => {
    await Promise.allSettled(sessions.map(session => session.close()));
    if (previousWindow) globalThis.window = previousWindow;
    else delete globalThis.window;
  });
  async function open(offered) {
    const room = createRoom();
    const page = globalThis.window = new EventTarget();
    page.parent = { postMessage(kind, _, [port]) {
      if (kind !== "stellarr:dev-connect:v1") return;
      port.onmessage = ({ data: { id, input } }) => {
        const value = room({ id: "alice", name: "Alice" }, input);
        if (input.op === "open" && offered) value.assets = true;
        port.postMessage({ id, value });
      };
    } };
    const session = await connect();
    sessions.push(session);
    return session;
  }
  const offered = await open(true);
  assert.ok(offered.capabilities.includes("assets"));
  assert.equal(typeof offered.assets.get, "function");
  const plain = await open(false);
  assert.ok(!plain.capabilities.includes("assets"));
  assert.equal((await plain.assets.status()).supported, false);
});

test("stellarr dev lists the folder's release for the store, and an edit is a new release", async t => {
  const { mkdtemp, writeFile, mkdir, rm } = await import("node:fs/promises");
  const { tmpdir } = await import("node:os");
  const { join } = await import("node:path");
  const { startLocal } = await import("../dev/local.js");
  const folder = await mkdtemp(join(tmpdir(), "stellarr-assets-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ protocol: 1, id: "packs", name: "Packs", description: "Big files.",
    version: "1.0.0", launchModes: ["personal"] }));
  await writeFile(join(folder, "index.html"), "<p>Packs</p>");
  await mkdir(join(folder, "packs"));
  await writeFile(join(folder, "packs", "world.bin"), bytes(4096));
  await writeFile(join(folder, ".env"), "SECRET=1");
  const opened = [];
  t.after(() => { for (const server of opened) server.close(); });
  const start = async dedicated => {
    const { server, origin } = await startLocal(folder, 0, { dedicated });
    opened.push(server);
    return origin;
  };
  const origin = await start(false);
  const first = await (await fetch(origin + "/_stellarr/dev/assets")).json();
  assert.match(first.install, /^preview-[0-9a-f]{24}$/);
  assert.match(first.digest, /^[0-9a-f]{64}$/);
  assert.deepEqual(first.files, [{ path: "index.html", bytes: 12 }, { path: "packs/world.bin", bytes: 4096 },
    { path: "stellarr.json", bytes: (await (await import("node:fs/promises")).stat(join(folder, "stellarr.json"))).size }],
  "what a release of the folder would publish, and nothing else");
  for (const module of ["/_stellarr/host/assets.js", "/_stellarr/host/asset-store.js"])
    assert.equal((await fetch(origin + module)).status, 200, module);
  // The parent fetches as `openAssetRelease` does: the same files the frame reads.
  const config = await (await fetch(origin + "/_stellarr/config")).json();
  const file = await fetch(new URL("packs/world.bin", config.frame), { credentials: "omit", redirect: "error", cache: "no-store" });
  assert.deepEqual(new Uint8Array(await file.arrayBuffer()), bytes(4096));
  await writeFile(join(folder, "packs", "world.bin"), bytes(4096, 2));
  const second = await (await fetch(origin + "/_stellarr/dev/assets")).json();
  assert.equal(second.install, first.install);
  assert.notEqual(second.digest, first.digest, "an edit is an Update");
  assert.equal((await fetch(await start(true) + "/_stellarr/dev/assets")).status, 404, "a dedicated origin gets no copies in stage 1");
});
