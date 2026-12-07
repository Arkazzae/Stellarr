import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdtemp, readFile, readdir, rm, stat, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test, { after } from "node:test";
import { connect } from "../client.js";
import { startLocal } from "../dev/local.js";
import { createRoom } from "../dev/room.js";
import { createSharedStore, memoryBlobs } from "../dev/storage.js";
import { createFileBridge, fileTransferLimits } from "../host/shared-files.js";

const MiB = 1024 * 1024;
const id = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

/** A room of `people` on two seats, each calling with their own frame; each call moves the clock by 100 ms. */
function room(options = {}, people = ["alice", "bob", "carol"]) {
  let time = 1000;
  const run = createRoom({ permissions: ["storage.shared"], seats: 2, ...options, clock: () => (time += 100) });
  const players = {};
  for (const who of people) {
    const frame = randomUUID();
    const call = input => JSON.parse(JSON.stringify(run({ id: who, name: who }, { ...input, frame })));
    call({ op: "open", initialState: {} });
    players[who] = (input, scope = "instance") => call({ op: "storage", scope, ...input });
  }
  return players;
}

test("the room checks a file's name, type and size before a byte moves, and who may write", () => {
  const { alice, carol } = room();
  assert.deepEqual(alice({ call: "filePut", name: "map.png", type: "image/png", bytes: 3 }),
    { scope: "instance", call: "filePut", actor: "alice", host: false, name: "map.png", type: "image/png", bytes: 3 });
  for (const name of ["", "a\nb", "\ud800", 7]) assert.throws(() => alice({ call: "filePut", name, type: "image/png", bytes: 1 }), { status: 400 });
  assert.throws(() => alice({ call: "filePut", name: "ą".repeat(129), type: "image/png", bytes: 1 }), { status: 413, code: "tooLarge" });
  // A media type is metadata: one plain type, never parameters a browser would act on.
  for (const type of ["text/html;charset=utf-8", "Image/PNG", "image", "", "a/b c"])
    assert.throws(() => alice({ call: "filePut", name: "a", type, bytes: 1 }), { status: 400 });
  for (const bytes of [-1, 1.5, "1"]) assert.throws(() => alice({ call: "filePut", name: "a", type: "image/png", bytes }), { status: 400 });
  assert.throws(() => alice({ call: "filePut", name: "a", type: "image/png", bytes: 16 * MiB + 1 }), { status: 413, code: "tooLarge" });
  // A name the server never gave is no file.
  for (const file of ["", "../x", randomUUID().toUpperCase()]) assert.throws(() => alice({ call: "fileGet", file }), { status: 404, code: "notFound" });
  assert.equal(alice({ call: "fileList", limit: 100 }).limit, 100);
  assert.throws(() => alice({ call: "fileList", limit: 101 }), { status: 400 });
  // Carol came third to two seats: she reads files and keeps none, and her
  // delete goes on to the store, which lets her take only what is hers.
  const file = randomUUID();
  assert.equal(carol({ call: "fileGet", file }).file, file);
  assert.throws(() => carol({ call: "filePut", name: "a", type: "image/png", bytes: 1 }), { status: 403, code: "readOnly" });
  assert.deepEqual(carol({ call: "fileDelete", file }), { scope: "instance", call: "fileDelete", actor: "carol", host: false, file });
});

test("a file's author deletes it from any seat, a spectator nobody else's, and under host authority the host any", () => {
  let time = 1000;
  const shared = createSharedStore({ clock: () => time, blobs: memoryBlobs() });
  /** A room whose people call with frames of their own. */
  function people(authority, names) {
    const run = createRoom({ permissions: ["storage.shared"], authority, clock: () => (time += 100) });
    const frames = Object.fromEntries(names.map(name => [name, randomUUID()]));
    const as = name => input => JSON.parse(JSON.stringify(run({ id: name, name }, { ...input, frame: frames[name] })));
    const opened = Object.fromEntries(names.map(name => [name, as(name)({ op: "open", initialState: {} })]));
    return { as, opened };
  }
  const put = act => shared.putFile(act({ op: "storage", scope: "instance", call: "filePut", name: "f", type: "a/b", bytes: 1 }), null, Buffer.from("x")).id;
  const drop = (act, file) => shared.run(act({ op: "storage", scope: "instance", call: "fileDelete", file }), null);
  const kept = file => shared.run({ scope: "instance", call: "fileInfo", file }, null).file !== null;

  // Shared authority: Carol keeps a file while seated, then gives up her seat.
  const plain = people("shared", ["alice", "carol"]);
  const [mine, hers] = [put(plain.as("carol")), put(plain.as("alice"))];
  plain.as("carol")({ op: "seat", claim: false });
  assert.throws(() => put(plain.as("carol")), { status: 403, code: "readOnly" });
  assert.throws(() => drop(plain.as("carol"), hers), { status: 403, code: "readOnly" });
  assert.deepEqual(drop(plain.as("carol"), mine), {});
  assert.deepEqual([kept(mine), kept(hers)], [false, true]);

  // Host authority: Alice hosts, keeps two files and hands the session to Bob.
  const hosted = people("host", ["alice", "bob"]);
  assert.equal(hosted.opened.bob.host, "alice");
  const [first, second] = [put(hosted.as("alice")), put(hosted.as("alice"))];
  assert.equal(hosted.as("alice")({ op: "transfer", to: "bob", epoch: hosted.opened.bob.epoch }).host, "bob");
  // A former host deletes her own file, and the host anybody's.
  assert.deepEqual(drop(hosted.as("alice"), first), {});
  const verdict = hosted.as("bob")({ op: "storage", scope: "instance", call: "fileDelete", file: second });
  assert.equal(verdict.host, true);
  assert.deepEqual(shared.run(verdict, null), {});
  assert.deepEqual([kept(first), kept(second), kept(hers)], [false, false, true]);
});

test("an account's own files are its own: a spectator keeps them, nobody else reads them, and only the account's 64 MiB holds them", () => {
  const { shared, put, run, players } = files();
  const blobs = memoryBlobs();
  const kept = createSharedStore({ blobs });
  // Carol came third to two seats, and keeps her own file.
  const mine = kept.putFile(players.carol({ call: "filePut", name: "n.txt", type: "text/plain", bytes: 2 }, "mine"), "room-1", Buffer.from("hi"));
  assert.equal(kept.readFile(players.carol({ call: "fileGet", file: mine.id }, "mine"), "room-1").bytes.toString(), "hi");
  for (const scope of ["mine", "instance", "channel"]) {
    assert.throws(() => kept.readFile(players.bob({ call: "fileGet", file: mine.id }, scope), "room-1"), { code: "notFound" });
    assert.deepEqual(kept.run(players.bob({ call: "fileList" }, scope), "room-1").items, []);
  }
  assert.deepEqual(kept.run(players.bob({ call: "fileDelete", file: mine.id }, "mine"), "room-1"), {});
  assert.deepEqual(kept.run(players.carol({ call: "fileList" }, "mine"), "room-1").items, [mine]);
  // Nine 16 MiB files in three accounts' own scopes: no channel cap, each account's own.
  for (const who of ["alice", "bob"]) for (let index = 0; index < 4; index++) put(who, 16 * MiB, "mine");
  assert.throws(() => put("alice", 1, "mine"), { code: "quota" });
  assert.throws(() => put("alice", 1, "channel"), { code: "quota" });
  put("carol", 16 * MiB, "mine");
  assert.deepEqual(shared.usage().mine, { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 9, fileBytes: 144 * MiB, accounts: 3 });
  assert.equal(run("carol", { call: "fileList" }, "mine").items.length, 1);
});

/** The simulator's store, by default with bytes that only say how long they are and are kept nowhere. */
function files(options = {}) {
  let time = 5000;
  const nowhere = { write() {}, read() { return null; }, remove() {} };
  const shared = createSharedStore({ clock: () => time++, blobs: nowhere, ...options });
  const players = room({ seats: 3 }, ["alice", "bob", "carol"]);
  const put = (who, size, scope = "instance", channel = "room-1") =>
    shared.putFile(players[who]({ call: "filePut", name: "f.bin", type: "application/octet-stream", bytes: size }, scope), channel, { length: size });
  const run = (who, input, scope = "instance", channel = "room-1") => shared.run(players[who](input, scope), channel);
  return { shared, put, run, players };
}

test("files keep to 64 MiB per account, 128 MiB per channel and 512 MiB per activity, both scopes counted", () => {
  const { put, shared } = files();
  for (let index = 0; index < 4; index++) put("alice", 16 * MiB, "channel");
  // Alice has 64 MiB in this activity, in whatever scope.
  assert.throws(() => put("alice", 1), { status: 507, code: "quota" });
  for (let index = 0; index < 4; index++) put("bob", 16 * MiB, "channel");
  // The channel holds 128 MiB of this activity; the instance scope takes more.
  assert.throws(() => put("carol", 1, "channel"), { status: 507, code: "quota" });
  put("carol", 16 * MiB);
  assert.deepEqual(shared.usage(), {
    instance: { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 1, fileBytes: 16 * MiB },
    channel: { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 8, fileBytes: 128 * MiB, channels: 1 },
    mine: { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0, accounts: 0 },
  });
  const crowd = files();
  let kept = 0;
  for (let index = 0; index < 40; index++) {
    const players = room({ seats: 1 }, ["p" + index]);
    try {
      crowd.shared.putFile(players["p" + index]({ call: "filePut", name: "f", type: "a/b", bytes: 16 * MiB }), null, { length: 16 * MiB });
      kept++;
    } catch (error) { assert.equal(error.code, "quota"); }
  }
  assert.equal(kept, 32);
});

test("a file is read, listed by id a page at a time and deleted by its author or the host, and a wipe takes its bytes", () => {
  const blobs = memoryBlobs();
  let saved;
  const { shared, run } = files({ blobs, changed: () => { saved = shared.snapshot(); } });
  const text = Buffer.from("hello");
  const players = room({ seats: 3 }, ["alice", "bob"]);
  const shown = shared.putFile(players.alice({ call: "filePut", name: "a.txt", type: "text/plain", bytes: 5 }), null, text);
  assert.match(shown.id, id);
  assert.deepEqual(shown, { id: shown.id, name: "a.txt", type: "text/plain", size: 5, author: "alice", createdAt: 5000 });
  assert.deepEqual(run("bob", { call: "fileInfo", file: shown.id }), { file: shown });
  const read = shared.readFile(players.bob({ call: "fileGet", file: shown.id }), null);
  assert.deepEqual([read.bytes.toString(), read.type], ["hello", "text/plain"]);
  // Each scope holds its own.
  assert.throws(() => shared.readFile(players.bob({ call: "fileGet", file: shown.id }, "channel"), "room-1"), { status: 404, code: "notFound" });
  for (let index = 0; index < 4; index++)
    shared.putFile(players.bob({ call: "filePut", name: "b", type: "a/b", bytes: 1 }), null, Buffer.from("b"));
  const first = run("alice", { call: "fileList", limit: 3 });
  assert.equal(first.items.length, 3);
  assert.equal(first.next, first.items[2].id);
  const rest = run("alice", { call: "fileList", limit: 3, after: first.next });
  assert.equal(rest.items.length, 2);
  assert.equal(rest.next, null);
  assert.deepEqual([...first.items, ...rest.items].map(item => item.id), [...first.items, ...rest.items].map(item => item.id).sort());

  assert.throws(() => run("bob", { call: "fileDelete", file: shown.id }), { status: 403, code: "readOnly" });
  assert.deepEqual(run("alice", { call: "fileDelete", file: shown.id }), {});
  assert.equal(blobs.read(shown.id), null);
  // A delete whose answer was lost finds nothing to do.
  assert.deepEqual(run("alice", { call: "fileDelete", file: shown.id }), {});
  // Under host authority the host deletes anybody's file.
  const hosted = createRoom({ permissions: ["storage.shared"], authority: "host" });
  const frames = { alice: randomUUID(), bob: randomUUID() };
  for (const who of ["alice", "bob"]) hosted({ id: who, name: who }, { op: "open", frame: frames[who], initialState: {} });
  const theirs = [...first.items, ...rest.items].find(item => item.author === "bob").id;
  const verdict = hosted({ id: "alice", name: "alice" }, { op: "storage", frame: frames.alice, scope: "instance", call: "fileDelete", file: theirs });
  assert.equal(verdict.host, true);
  assert.deepEqual(shared.run(verdict, null), {});

  // What was kept comes back from the snapshot, and a wipe takes every file.
  const again = createSharedStore({ data: JSON.parse(JSON.stringify(saved)), blobs });
  assert.equal(again.usage().instance.files, 3);
  again.wipe();
  assert.equal(again.usage().instance.files, 0);
  for (const item of first.items) assert.equal(blobs.read(item.id), null);
});

test("a frame has 4 transfers under way and 32 waiting; more are refused, and a cancel or a reset ends them", async () => {
  const started = [];
  const host = {
    put: (file, { signal }) => new Promise((resolve, reject) => {
      started.push({ resolve, signal });
      signal.addEventListener("abort", () => reject(signal.reason), { once: true });
    }),
    get: async () => new Blob(["x"], { type: "text/plain" }),
  };
  const bridge = createFileBridge(host);
  const replies = new Map();
  const send = message => { if (message.op === "reply") replies.set(message.id, message); };
  const blob = new Blob(["hi"]);
  const total = fileTransferLimits.concurrent + fileTransferLimits.queued;
  for (let index = 1; index <= total + 1; index++)
    bridge.request({ op: "filePut", id: index, scope: "instance", blob, name: "a", type: "a/b" }, send);
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(started.length, 4);
  assert.deepEqual(replies.get(total + 1), { op: "reply", id: total + 1, error: "Too many files are being sent or fetched.", code: "rateLimited" });
  started[0].resolve({ id: randomUUID(), name: "a", type: "a/b", size: 2, author: "alice", createdAt: 1, extra: "dropped" });
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.equal(started.length, 5);
  assert.deepEqual(Object.keys(replies.get(1).value.file), ["id", "name", "type", "size", "author", "createdAt"]);
  bridge.cancel(2);
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.ok(started[1].signal.aborted);
  assert.equal(replies.has(2), false);
  bridge.reset();
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.ok(started.every(({ signal }, index) => index === 0 || signal.aborted));
  // A fresh bridge, as the next frame gets, refuses what no server keeps.
  const next = createFileBridge(host);
  next.request({ op: "filePut", id: 1, scope: "instance", blob: new Blob([new Uint8Array(16 * MiB + 1)]), name: "a", type: "a/b" }, send);
  next.request({ op: "fileGet", id: 2, scope: "server", file: randomUUID() }, send);
  createFileBridge(undefined).request({ op: "fileGet", id: 3, scope: "instance", file: randomUUID() }, send);
  await new Promise(resolve => setTimeout(resolve, 0));
  assert.deepEqual([replies.get(1).code, replies.get(2).code, replies.get(3).code], ["tooLarge", "failed", "unavailable"]);
});

// The clients below stand in for frames; a window stays until every session closed.
const previousWindow = globalThis.window;
after(() => {
  if (previousWindow) globalThis.window = previousWindow;
  else delete globalThis.window;
});

/** Embedded clients on one room and store, with a page that carries file bytes as the web client does. */
async function client(t, { storageFiles = true, launchMode = "voice", place = { id: "room-1" } } = {}) {
  const run = createRoom({ permissions: ["storage.shared"], seats: 1 });
  const shared = createSharedStore();
  const sessions = [];
  t.after(() => Promise.allSettled(sessions.map(session => session.close())));
  return async who => {
    let frame;
    const channel = place?.id ?? null;
    const bridge = createFileBridge({
      async put({ scope, blob, name, type }) {
        const bytes = Buffer.from(await blob.arrayBuffer());
        return shared.putFile(run({ id: who, name: who }, { op: "storage", frame, scope, call: "filePut", name, type, bytes: bytes.length }), channel, bytes);
      },
      async get({ scope, file }) {
        const { bytes, type } = shared.readFile(run({ id: who, name: who }, { op: "storage", frame, scope, call: "fileGet", file }), channel);
        return new Blob([bytes], { type });
      },
    });
    const page = globalThis.window = new EventTarget();
    page.parent = { postMessage(kind, _, [port]) {
      if (kind === "stellarr:media:v1") {
        port.onmessage = ({ data }) => {
          if (data.op === "cancel") bridge.cancel(data.id);
          else if (data.op === "filePut" || data.op === "fileGet") bridge.request(data, message => port.postMessage(message));
        };
        return;
      }
      if (kind !== "stellarr:dev-connect:v1") return;
      port.onmessage = ({ data: { id: serial, input } }) => {
        try {
          frame ??= input.frame;
          let value = run({ id: who, name: who }, input);
          if (input.op === "open") Object.assign(value, { launchMode, place, storage: true, storageFiles, storageMine: true });
          if (input.op === "storage") value = shared.run(value, channel);
          port.postMessage({ id: serial, value });
        } catch (error) {
          port.postMessage({ id: serial, error: error.message, status: error.status ?? 0, ...(error.code ? { code: error.code } : {}) });
        }
      };
    } };
    const session = await connect();
    sessions.push(session);
    return session;
  };
}

test("session.storage.files sends and fetches bytes through the page, describes and lists them, and names each refusal", async t => {
  const join = await client(t);
  const alice = await join("alice");
  const bob = await join("bob");
  assert.ok(alice.capabilities.includes("storage.files"));
  assert.equal("fileTransfers" in alice.media, false);
  const seen = [];
  const file = await alice.storage.files.put(new Blob(["hello"], { type: "text/plain;charset=utf-8" }), { name: "a.txt", onProgress: progress => seen.push(progress) });
  assert.deepEqual({ ...file, id: undefined, createdAt: undefined },
    { id: undefined, name: "a.txt", type: "text/plain", size: 5, author: "alice", createdAt: undefined });
  assert.deepEqual(seen.at(-1), { loaded: 5, total: 5 });
  const fetched = await bob.storage.files.get(file.id);
  assert.deepEqual([await fetched.text(), fetched.type], ["hello", "text/plain"]);
  const shown = await bob.storage.files.url(file.id);
  assert.match(shown.url, /^blob:/);
  assert.deepEqual([shown.type, shown.size], ["text/plain", 5]);
  shown.release();
  assert.deepEqual(await bob.storage.files.info(file.id), file);
  assert.deepEqual(await bob.storage.files.list(), { items: [file], next: null });
  // Each scope holds its own files.
  assert.equal(await bob.storage.channel.files.info(file.id), null);
  await assert.rejects(bob.storage.channel.files.get(file.id), { name: "StorageError", code: "notFound" });
  // A File keeps its own name; a type that is not plain becomes bytes.
  const named = await alice.storage.channel.files.put(new File(["<p>"], "page.html", { type: "Text/HTML; charset=x" }));
  assert.deepEqual([named.name, named.type], ["page.html", "text/html"]);
  const untyped = await alice.storage.channel.files.put(new Blob(["x"], { type: "nonsense" }));
  assert.deepEqual([untyped.name, untyped.type], ["file", "application/octet-stream"]);

  // Bob arrived to a full room of one seat: he reads only.
  await assert.rejects(bob.storage.files.put(new Blob(["b"])), { code: "readOnly" });
  await assert.rejects(bob.storage.files.delete(file.id), { code: "readOnly" });
  await assert.rejects(alice.storage.files.put(new Blob([new Uint8Array(16 * MiB + 1)])), { code: "tooLarge" });
  await assert.rejects(alice.storage.files.put("text"), TypeError);
  await assert.rejects(alice.storage.files.put(new Blob(["x"]), { type: "text/html; charset=utf-8" }), TypeError);
  await assert.rejects(alice.storage.files.get("../etc"), { code: "notFound" });
  const stopped = new AbortController();
  stopped.abort();
  await assert.rejects(alice.storage.files.put(new Blob(["x"]), { signal: stopped.signal }), { code: "aborted" });
  await alice.storage.files.delete(file.id);
  await assert.rejects(bob.storage.files.get(file.id), { code: "notFound" });
  assert.equal(await bob.storage.files.info(file.id), null);
});

test("session.storage.mine.files keeps an account's files for that account alone", async t => {
  const join = await client(t);
  const alice = await join("alice");
  const bob = await join("bob");
  // Bob has no seat and keeps his own file.
  const his = await bob.storage.mine.files.put(new Blob(["his"]), { name: "his.txt" });
  assert.equal(await (await bob.storage.mine.files.get(his.id)).text(), "his");
  await assert.rejects(alice.storage.mine.files.get(his.id), { code: "notFound" });
  await assert.rejects(alice.storage.files.get(his.id), { code: "notFound" });
  assert.deepEqual(await alice.storage.mine.files.list(), { items: [], next: null });
  assert.deepEqual((await bob.storage.mine.files.list()).items, [his]);
  await bob.storage.mine.files.delete(his.id);
  assert.equal(await bob.storage.mine.files.info(his.id), null);
});

test("a host that carries no file bytes says so, and a solo launch has no channel files", async t => {
  const older = await (await client(t, { storageFiles: false }))("alice");
  assert.ok(older.capabilities.includes("storage") && !older.capabilities.includes("storage.files"));
  await assert.rejects(older.storage.files.put(new Blob(["x"])), { code: "unavailable" });
  await assert.rejects(older.storage.files.list(), { code: "unavailable" });
  // Records still work there.
  assert.equal(await older.storage.records.set("k", 1), 1);
  const solo = await (await client(t, { launchMode: "personal", place: null }))("alice");
  assert.equal(solo.storage.channel, null);
  const kept = await solo.storage.files.put(new Blob(["solo"]), { name: "s" });
  assert.equal(await (await solo.storage.files.get(kept.id)).text(), "solo");
});

test("stellarr dev keeps file bytes on disk per port, after the room's verdict, and clears them with the rest", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-files-"));
  const storageDir = await mkdtemp(join(tmpdir(), "activity-files-data-"));
  t.after(() => Promise.all([rm(folder, { recursive: true, force: true }), rm(storageDir, { recursive: true, force: true })]));
  await writeFile(join(folder, "index.html"), "<title>Files</title>");
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ protocol: 1, id: "board", name: "Board", description: "Files test.",
    version: "1.0.0", launchModes: ["voice", "personal"], permissions: ["storage.shared"] }));
  const local = await startLocal(folder, 0, { mode: "voice", storageDir });
  t.after(() => new Promise(resolve => local.server.close(resolve)));
  const origin = local.origin;
  const token = randomUUID(), frame = randomUUID();
  const room = (action, route = "room") => fetch(origin + "/_stellarr/dev/" + route, {
    method: "POST", headers: { Origin: origin, "Content-Type": "application/json" }, body: JSON.stringify({ token, action }) });
  assert.equal((await room({ op: "open", frame, initialState: {} })).status, 200);
  const upload = (query, body, headers = {}) => fetch(origin + "/_stellarr/dev/storage/files?" + new URLSearchParams(query), {
    method: "POST", headers: { Origin: origin, "X-Stellarr-Token": token, "X-Stellarr-Frame": frame, ...headers }, body });
  const put = await upload({ scope: "channel", name: "save.bin", type: "application/x-save" }, Buffer.from("level 3"));
  assert.equal(put.status, 200, await put.clone().text());
  const file = await put.json();
  assert.deepEqual([file.name, file.type, file.size], ["save.bin", "application/x-save", 7]);
  const refused = await upload({ scope: "channel", name: "a", type: "text/html;charset=utf-8" }, Buffer.from("<p>"));
  assert.equal(refused.status, 400);
  const elsewhere = await fetch(origin + "/_stellarr/dev/storage/files?scope=instance&name=a&type=a%2Fb",
    { method: "POST", headers: { Origin: "http://evil.test", "X-Stellarr-Token": token, "X-Stellarr-Frame": frame }, body: "x" });
  assert.equal(elsewhere.status, 403);

  const got = await room({ call: "fileGet", scope: "channel", file: file.id, frame }, "storage/file");
  assert.equal(got.status, 200);
  assert.equal(got.headers.get("content-type"), "application/octet-stream");
  assert.equal(got.headers.get("x-content-type-options"), "nosniff");
  assert.equal(got.headers.get("x-stellarr-file-type"), "application/x-save");
  assert.equal(await got.text(), "level 3");
  const other = await room({ call: "fileGet", scope: "instance", file: file.id, frame }, "storage/file");
  assert.equal(other.status, 404);
  assert.equal(other.headers.get("X-Stellarr-Code"), "notFound");
  const listed = await (await room({ op: "storage", frame, scope: "channel", call: "fileList" })).json();
  assert.deepEqual(listed, { items: [file], next: null });

  const [project] = await readdir(storageDir);
  const kept = join(storageDir, project, new URL(origin).port, "files", file.id);
  assert.equal((await stat(kept)).size, 7);
  assert.equal(JSON.parse(await readFile(join(storageDir, project, new URL(origin).port, "shared.json"), "utf8")).files.length, 1);
  const cleared = await room(undefined, "storage/clear");
  assert.equal((await cleared.json()).channel.files, 0);
  await assert.rejects(stat(kept), { code: "ENOENT" });
});
