import assert from "node:assert/strict";
import { randomUUID } from "node:crypto";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test, { after } from "node:test";
import { connect } from "../client.js";
import { startLocal } from "../dev/local.js";
import { createRoom, storageLimits } from "../dev/room.js";
import { createSharedStore } from "../dev/storage.js";

const fixture = JSON.parse(await readFile(new URL("./fixtures/storage-limits.json", import.meta.url)));

test("the simulator keeps shared storage to the limits the server keeps", () => {
  assert.deepEqual({ ...storageLimits }, fixture.limits);
});

/** A room of `people`, each calling with their own frame; each call moves the clock by `step` ms. */
function room(options, people = ["alice", "bob"], step = 100) {
  let time = 1000;
  const run = createRoom({ permissions: ["storage.shared"], ...options, clock: () => time });
  const players = {};
  for (const id of people) {
    const frame = randomUUID();
    const call = input => JSON.parse(JSON.stringify(run({ id, name: id }, { ...input, frame })));
    call({ op: "open", initialState: {} });
    players[id] = input => {
      time += step;
      return call({ op: "storage", scope: "instance", ...input });
    };
  }
  return { players, run, advance: ms => { time += ms; } };
}

test("the room says who may read and write shared storage, and checks every argument", () => {
  const { players: { alice, bob, carol } } = room({ seats: 2 }, ["alice", "bob", "carol"]);
  assert.deepEqual(alice({ call: "recordSet", key: "k", value: { a: 1 }, expected: 0 }),
    { scope: "instance", call: "recordSet", actor: "alice", host: false, key: "k", value: '{"a":1}', bytes: 7, expected: 0 });
  // Carol came third to two seats: she reads and does not write.
  assert.equal(carol({ call: "recordGet", key: "k" }).key, "k");
  assert.throws(() => carol({ call: "recordSet", key: "k", value: 1 }), { status: 403, code: "readOnly" });
  assert.throws(() => carol({ call: "boardSave", board: "best", score: 1 }), { status: 403, code: "readOnly" });
  // Each person writes only their own entry under shared authority.
  assert.equal(alice({ call: "boardSave", board: "best", score: 3, for: "alice" }).person, "alice");
  assert.throws(() => alice({ call: "boardSave", board: "best", score: 3, for: "bob" }), { status: 403, code: "readOnly" });
  assert.equal(bob({ call: "boardGet", board: "best", person: "alice" }).person, "alice");
  for (const key of ["", "a\nb", "\u0085", "\ud800", 7])
    assert.throws(() => alice({ call: "recordGet", key }), { status: 400 });
  assert.equal(alice({ call: "recordGet", key: "ą".repeat(128) }).key.length, 128);
  assert.throws(() => alice({ call: "recordGet", key: "ą".repeat(129) }), { status: 413, code: "tooLarge" });
  assert.throws(() => alice({ call: "recordSet", key: "k", value: "x".repeat(64 * 1024) }), { status: 413, code: "tooLarge" });
  assert.throws(() => alice({ call: "boardSave", board: "best", score: 1, data: "x".repeat(4096) }), { status: 413, code: "tooLarge" });
  for (const board of ["Best", "", "a".repeat(65), "best!"])
    assert.throws(() => alice({ call: "boardTop", board }), { status: 400 });
  for (const score of [Infinity, "1", null]) assert.throws(() => alice({ call: "boardSave", board: "best", score }), { status: 400 });
  assert.throws(() => alice({ call: "recordList", limit: 101 }), { status: 400 });
  assert.throws(() => alice({ call: "recordSet", key: "k", value: 1, expected: -1 }), { status: 400 });
  assert.throws(() => alice({ call: "elsewhere" }), { status: 400 });
  assert.throws(() => alice({ call: "recordGet", key: "k", scope: "server" }), { status: 400 });
});

test("each participant makes 16 storage calls a second, on a budget apart from state writes", () => {
  const { players: { alice, bob }, advance } = room({}, ["alice", "bob"], 0);
  for (let i = 0; i < 16; i++) bob({ call: "recordGet", key: "k" });
  assert.throws(() => bob({ call: "recordGet", key: "k" }), { status: 429, code: "rateLimited" });
  assert.equal(alice({ call: "recordGet", key: "k" }).key, "k");
  advance(1000);
  assert.equal(bob({ call: "recordGet", key: "k" }).key, "k");
});

test("under host authority the host writes everything, anybody's entry included, and nobody else writes", () => {
  const { players: { alice, bob } } = room({ authority: "host" });
  assert.equal(alice({ call: "recordDelete", key: "k" }).host, true);
  assert.throws(() => bob({ call: "recordSet", key: "k", value: 1 }), { status: 403, code: "readOnly" });
  assert.throws(() => bob({ call: "boardSave", board: "best", score: 1 }), { status: 403, code: "readOnly" });
  assert.equal(alice({ call: "boardSave", board: "best", score: 9, for: "bob" }).person, "bob");
  assert.equal(alice({ call: "boardRemove", board: "best", for: "bob" }).person, "bob");
  assert.throws(() => alice({ call: "boardSave", board: "best", score: 9, for: "zoe" }), { status: 404, code: "notFound" });
  assert.equal(bob({ call: "boardTop", board: "best" }).limit, 10);
});

test("without the permission every call is refused, reads included", () => {
  const { players: { alice } } = room({ permissions: [] });
  assert.throws(() => alice({ call: "recordGet", key: "k" }), { status: 403, code: "permission" });
});

/** The verdict a fresh room gives `who` on a call, as a transport receives it. */
function verdictOf(who, input) {
  const run = createRoom({ permissions: ["storage.shared"] });
  const frame = randomUUID();
  run({ id: who, name: who }, { op: "open", frame, initialState: {} });
  return JSON.parse(JSON.stringify(run({ id: who, name: who }, { op: "storage", frame, ...input })));
}

/** The simulator's store answering a room's verdicts. */
function store(options = {}) {
  let time = 5000;
  const shared = createSharedStore({ clock: () => time, person: id => ({ id, name: id.toUpperCase(), avatar: null }), ...options });
  const as = (who, scope = "instance", channel = "room-1") => input => shared.run(verdictOf(who, { ...input, scope }), channel);
  return { shared, as, advance: ms => { time += ms; } };
}

test("records compare and set by revision, survive a replayed write and never give a revision twice", () => {
  const { shared, as, advance } = store();
  const alice = as("alice"), bob = as("bob");
  assert.deepEqual(alice({ call: "recordGet", key: "board" }), { record: null });
  const first = alice({ call: "recordSet", key: "board", value: { v: 1 }, expected: 0 }).revision;
  assert.equal(first, 1);
  // The same write again, after a lost answer, succeeds without a new revision.
  assert.equal(alice({ call: "recordSet", key: "board", value: { v: 1 }, expected: 0 }).revision, 1);
  assert.throws(() => bob({ call: "recordSet", key: "board", value: { v: 2 }, expected: 0 }), { status: 409, code: "conflict" });
  advance(10);
  const second = bob({ call: "recordSet", key: "board", value: { v: 2 }, expected: 1 }).revision;
  assert.equal(second, 2);
  assert.deepEqual(alice({ call: "recordGet", key: "board" }).record, { key: "board", revision: 2, value: { v: 2 }, author: "bob", updatedAt: 5010 });
  // An overwrite with no revision always lands; writing what is there changes nothing.
  assert.equal(bob({ call: "recordSet", key: "board", value: { v: 2 } }).revision, 2);
  assert.throws(() => alice({ call: "recordDelete", key: "board", expected: 1 }), { code: "conflict" });
  assert.deepEqual(alice({ call: "recordDelete", key: "board", expected: 2 }), {});
  assert.deepEqual(alice({ call: "recordDelete", key: "board", expected: 2 }), {});
  // Created again, it carries a revision the deleted one never had.
  assert.equal(alice({ call: "recordSet", key: "board", value: 1, expected: 0 }).revision, 3);
  assert.throws(() => alice({ call: "recordSet", key: "board", value: 2, expected: 1 }), { code: "conflict" });
  assert.equal(alice({ call: "recordSet", key: "board", value: null }).revision, 4);
  assert.deepEqual(alice({ call: "recordGet", key: "board" }).record.value, null);
  // What the simulator writes to disk comes back whole, and a wipe keeps counting.
  const restored = createSharedStore({ data: JSON.parse(JSON.stringify(shared.snapshot())) });
  const get = { scope: "instance", call: "recordGet", key: "board" };
  assert.equal(restored.run(get, null).record.revision, 4);
  restored.wipe();
  assert.deepEqual(restored.run(get, null), { record: null });
  assert.equal(restored.snapshot().sequence, 4);
});

test("a page lists keys in byte order under a prefix, and ends at its size or about 1 MiB of values", () => {
  const { as } = store();
  const alice = as("alice");
  // U+FFFF sorts after U+10000 in UTF-16 but before it in UTF-8, as SQLite sorts.
  for (const key of ["img/\u{10000}", "img/￿", "img/a", "note", "img/b"]) alice({ call: "recordSet", key, value: key });
  const page = alice({ call: "recordList", prefix: "img/", limit: 3 });
  assert.deepEqual(page.items.map(item => item.key), ["img/a", "img/b", "img/￿"]);
  assert.equal(page.next, "img/￿");
  assert.equal(page.items[0].bytes, 7);
  const rest = alice({ call: "recordList", prefix: "img/", after: page.next });
  assert.deepEqual(rest.items.map(item => item.key), ["img/\u{10000}"]);
  assert.equal(rest.next, null);
  const big = "x".repeat(60 * 1024);
  for (let i = 0; i < 20; i++) alice({ call: "recordSet", key: "big/" + String(i).padStart(2, "0"), value: big });
  const capped = alice({ call: "recordList", prefix: "big/", limit: 100 });
  assert.equal(capped.items.length, 17);
  assert.equal(capped.next, "big/16");
});

test("record quotas count every scope of the activity, and a channel holds at most 2000", () => {
  const { as, shared } = store();
  const here = as("alice", "channel", "room-1"), there = as("alice", "channel", "room-2");
  for (let i = 0; i < storageLimits.channelRecords; i++) here({ call: "recordSet", key: "k" + i, value: i });
  assert.throws(() => here({ call: "recordSet", key: "one-more", value: 1 }), { status: 507, code: "quota" });
  // Rewriting a record it holds is no new record.
  here({ call: "recordSet", key: "k1", value: "again" });
  there({ call: "recordSet", key: "k1", value: "elsewhere" });
  assert.equal(here({ call: "recordGet", key: "k1" }).record.value, "again");
  assert.deepEqual(as("alice")({ call: "recordGet", key: "k1" }), { record: null });
  assert.throws(() => as("alice", "channel", null)({ call: "recordGet", key: "k1" }), { status: 400 });
  const { instance, channel } = shared.usage();
  assert.deepEqual(instance, { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0 });
  assert.equal(channel.records, 2001);
  assert.equal(channel.channels, 2);
  const many = createSharedStore();
  const big = "x".repeat(60 * 1024);
  const verdict = (key, value) => ({ scope: "instance", call: "recordSet", key, value: JSON.stringify(value),
    bytes: Buffer.byteLength(JSON.stringify(value)), actor: "alice", host: false });
  let stored = 0;
  try { for (;; stored++) many.run(verdict("big" + stored, big), null); }
  catch (error) { assert.equal(error.code, "quota"); }
  assert.equal(stored, Math.floor(storageLimits.recordBytes / (big.length + 2)));
});

test("boards keep the better score atomically and rank ties by who came first", () => {
  const { as, advance } = store();
  const alice = as("alice"), bob = as("bob");
  assert.deepEqual(alice({ call: "boardSave", board: "speed", score: 30, data: { lap: 1 } }),
    { saved: true, score: 30, data: { lap: 1 }, updatedAt: 5000 });
  advance(5);
  assert.deepEqual(alice({ call: "boardSave", board: "speed", score: 40, keep: "lower" }),
    { saved: false, score: 30, data: { lap: 1 }, updatedAt: 5000 });
  assert.equal(alice({ call: "boardSave", board: "speed", score: 30, keep: "lower" }).saved, false);
  bob({ call: "boardSave", board: "speed", score: 30 });
  const fastest = bob({ call: "boardTop", board: "speed", order: "asc" });
  assert.equal(fastest.total, 2);
  assert.deepEqual(fastest.items.map(item => [item.rank, item.person.id, item.person.name]), [[1, "alice", "ALICE"], [2, "bob", "BOB"]]);
  advance(5);
  bob({ call: "boardSave", board: "speed", score: 25, keep: "lower" });
  assert.equal(alice({ call: "boardGet", board: "speed", order: "asc" }).entry.rank, 2);
  assert.equal(alice({ call: "boardGet", board: "speed" }).entry.rank, 1);
  assert.deepEqual(alice({ call: "boardTop", board: "speed", offset: 1, limit: 1 }).items.map(item => item.rank), [2]);
  alice({ call: "boardRemove", board: "speed" });
  assert.deepEqual(alice({ call: "boardGet", board: "speed" }), { entry: null });
  assert.deepEqual(alice({ call: "boardGet", board: "elsewhere" }), { entry: null });
});

test("a channel keeps 16 boards and the activity 64, counted across scopes", () => {
  const { as } = store();
  for (let i = 0; i < 16; i++) as("alice", "channel", "room-1")({ call: "boardSave", board: "b" + i, score: i });
  assert.throws(() => as("alice", "channel", "room-1")({ call: "boardSave", board: "b16", score: 1 }), { code: "quota" });
  for (let room = 2; room <= 4; room++)
    for (let i = 0; i < 16; i++) as("alice", "channel", "room-" + room)({ call: "boardSave", board: "b" + i, score: i });
  assert.throws(() => as("alice")({ call: "boardSave", board: "b0", score: 1 }), { code: "quota" });
  // An entry on a board that exists is no new board.
  as("bob", "channel", "room-1")({ call: "boardSave", board: "b0", score: 1 });
});

test("an account's own scope is its own to write, whatever its seat and whoever hosts, and keeps no boards", () => {
  const { players: { carol } } = room({ seats: 2 }, ["alice", "bob", "carol"]);
  const own = input => carol({ ...input, scope: "mine" });
  // Carol only watches the table, and still writes her own records and files.
  assert.deepEqual(own({ call: "recordSet", key: "k", value: 1 }),
    { scope: "mine", call: "recordSet", actor: "carol", host: false, key: "k", value: "1", bytes: 1 });
  assert.equal(own({ call: "filePut", name: "a.txt", type: "text/plain", bytes: 1 }).actor, "carol");
  for (const call of ["boardSave", "boardTop", "boardGet", "boardRemove"])
    assert.throws(() => own({ call, board: "best", score: 1 }), { status: 400 });
  const { players: { alice, bob } } = room({ authority: "host" });
  // Under host authority Bob writes his own data, and the host is nobody's host there.
  assert.equal(bob({ call: "recordDelete", key: "k", scope: "mine" }).host, false);
  assert.equal(alice({ call: "fileDelete", file: randomUUID(), scope: "mine" }).host, false);
  assert.throws(() => bob({ call: "recordSet", key: "k", value: 1 }), { status: 403, code: "readOnly" });
});

test("an account's own records are kept apart for each account, 2000 each, counted with the activity", () => {
  let time = 0;
  const shared = createSharedStore({ clock: () => ++time });
  const as = (actor, scope = "mine") => input => shared.run({ scope, actor, host: false, ...input }, "room-1");
  const set = (actor, key, value, scope) => as(actor, scope)({ call: "recordSet", key, value: JSON.stringify(value), bytes: 8 });
  assert.deepEqual(set("alice", "doc", "hers"), { revision: 1 });
  assert.equal(as("bob")({ call: "recordGet", key: "doc" }).record, null);
  assert.equal(as("alice", "instance")({ call: "recordGet", key: "doc" }).record, null);
  assert.equal(as("alice")({ call: "recordGet", key: "doc" }).record.value, "hers");
  assert.deepEqual(as("bob")({ call: "recordList" }), { items: [], next: null });
  for (let i = 1; i < 2000; i++) set("alice", "k" + i, i);
  assert.throws(() => set("alice", "more", 1), { status: 507, code: "quota" });
  // Writing a record she has is no new record; Bob has his own 2000.
  assert.equal(set("alice", "doc", "again").revision > 1, true);
  assert.equal(set("bob", "doc", "his").revision > 1, true);
  const used = shared.usage();
  assert.deepEqual([used.mine.records, used.mine.accounts, used.channel.channels, used.instance.records], [2001, 2, 0, 0]);
  assert.throws(() => as("alice")({ call: "boardTop", board: "best", order: "desc", limit: 10, offset: 0 }), { status: 400 });
  // The activity's 10000 count every scope together.
  for (let i = 0; i < 7999; i++) set("p" + Math.floor(i / 2000), "k" + i, i);
  assert.throws(() => set("zoe", "one", 1), { code: "quota" });
});

test("the room keeps notices of changed records for the frames that watch, one per key, and says when some were missed", () => {
  let time = 1000;
  const run = createRoom({ permissions: ["storage.shared"], clock: () => time });
  const frames = {};
  const as = who => input => JSON.parse(JSON.stringify(run({ id: who, name: who }, { ...input, frame: frames[who] })));
  for (const who of ["alice", "bob", "carol"]) {
    frames[who] = randomUUID();
    as(who)({ op: "open", initialState: {} });
  }
  const read = who => {
    const { stored, storedMissed } = as(who)({ op: "read", after: 0 });
    return { stored, storedMissed };
  };
  for (const scopes of [["server"], "instance", ["instance", "instance"], ["a", "b", "c", "d"]])
    assert.throws(() => as("bob")({ op: "watch", scopes }), { status: 400 });
  assert.deepEqual(as("bob")({ op: "watch", scopes: ["instance", "mine"] }), { watching: ["instance", "mine"] });
  as("carol")({ op: "watch", scopes: ["channel"] });
  const notice = (key, revision, extra = {}) => ({ scope: "instance", key, revision, deleted: false, author: "alice", updatedAt: time, ...extra });
  // Alice wrote it: her frame knows, Bob watches the instance, Carol does not.
  assert.deepEqual(run.stored(notice("doc", 1), { skip: "alice" }), ["bob"]);
  assert.deepEqual(run.stored(notice("doc", 2)), ["bob"]);
  run.stored(notice("other", 3));
  assert.deepEqual(read("bob").stored.map(item => [item.key, item.revision]), [["doc", 2], ["other", 3]]);
  assert.deepEqual(read("bob"), { stored: undefined, storedMissed: undefined });
  assert.deepEqual(read("carol"), { stored: undefined, storedMissed: undefined });
  // An account's own scope reaches that account alone.
  assert.deepEqual(run.stored(notice("note", 4, { scope: "mine", author: "carol" }), { owner: "carol" }), []);
  assert.deepEqual(run.stored(notice("note", 5, { scope: "mine", author: "bob" }), { owner: "bob" }), ["bob"]);
  assert.deepEqual(read("bob").stored, [notice("note", 5, { scope: "mine", author: "bob" })]);
  // More than a frame holds: it hears that it missed some, and reads again.
  for (let i = 0; i <= storageLimits.notices; i++) run.stored(notice("k" + i, 10 + i));
  assert.deepEqual(read("bob"), { stored: undefined, storedMissed: true });
  run.stored(notice("doc", 99, { deleted: true }));
  assert.deepEqual(read("bob").stored, [notice("doc", 99, { deleted: true })]);
  // A frame that is away misses what happens meanwhile.
  time += 6000;
  as("alice")({ op: "read", after: 0 });
  run.stored(notice("doc", 100));
  assert.deepEqual(read("bob"), { stored: undefined, storedMissed: true });
  // An empty list stops the notices; a new frame watches nothing until it asks.
  as("bob")({ op: "watch", scopes: [] });
  assert.deepEqual(run.stored(notice("doc", 101)), []);
  as("bob")({ op: "watch", scopes: ["instance"] });
  frames.bob = randomUUID();
  as("bob")({ op: "open", initialState: {} });
  assert.deepEqual(run.stored(notice("doc", 102)), []);
  const ungranted = createRoom({});
  const frame = randomUUID();
  ungranted({ id: "a", name: "a" }, { op: "open", frame, initialState: {} });
  assert.throws(() => ungranted({ id: "a", name: "a" }, { op: "watch", frame, scopes: ["instance"] }), { status: 403, code: "permission" });
});

// The clients below stand in for frames; a window stays until every session closed.
const previousWindow = globalThis.window;
after(() => {
  if (previousWindow) globalThis.window = previousWindow;
  else delete globalThis.window;
});

/** One embedded client on a room and store, as a host page wires them. */
async function client(t, { permissions = ["storage.shared"], storage = true, launchMode = "voice", place = { id: "room-1" },
  storageMine = true, storageWatch = true, seats = 1 } = {}) {
  const run = createRoom({ permissions, seats });
  const shared = createSharedStore();
  const sessions = [];
  t.after(() => Promise.allSettled(sessions.map(session => session.close())));
  return async (id, { lose, refuse } = {}) => {
    const page = globalThis.window = new EventTarget();
    page.parent = { postMessage(kind, _, [port]) {
      if (kind !== "stellarr:dev-connect:v1") return;
      port.onmessage = ({ data: { id: serial, input } }) => {
        const refusal = refuse?.(input);
        if (refusal) return port.postMessage({ id: serial, error: refusal.message, status: refusal.status, code: refusal.code });
        try {
          let value = run({ id, name: id }, input);
          if (input.op === "open") Object.assign(value, { launchMode, place, storage, storageMine, storageWatch });
          if (input.op === "storage") {
            const verdict = value;
            value = shared.run(verdict, place?.id ?? null, change => run.stored({ scope: verdict.scope, ...change },
              { owner: verdict.scope === "mine" ? id : undefined, skip: id }));
          }
          if (lose?.(input)) throw new Error("Lost answer");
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

test("session.storage keeps records and boards in two scopes, retries a function and names each refusal", async t => {
  let lost = 0;
  const join = await client(t);
  const alice = await join("alice", { lose: input => input.op === "storage" && input.call === "recordSet" && lost++ === 0 });
  const bob = await join("bob");
  assert.ok(alice.capabilities.includes("storage") && alice.capabilities.includes("storage.shared"));
  // The first answer is lost; the replay of the same compare-and-set succeeds.
  assert.equal(await alice.storage.records.set("doc", { lines: 1 }, { expected: 0 }), 1);
  const value = { lines: 2 };
  const pending = alice.storage.records.set("doc", value, { expected: 1 });
  value.lines = 99;
  assert.equal(await pending, 2);
  assert.deepEqual((await bob.storage.records.get("doc")).value, { lines: 2 });
  let calls = 0;
  const added = await alice.storage.records.set("count", current => {
    calls++;
    return (current ?? 0) + 1;
  });
  assert.equal(added, 3);
  assert.equal(calls, 1);
  assert.equal(await alice.storage.records.set("count", () => undefined), undefined);
  await assert.rejects(alice.storage.records.set("doc", { lines: 3 }, { expected: 1 }), { name: "StorageError", code: "conflict" });
  await assert.rejects(alice.storage.records.set("doc", () => 1, { expected: 1 }), TypeError);
  await assert.rejects(alice.storage.records.get(""), TypeError);
  await assert.rejects(alice.storage.records.set("doc", "x".repeat(70000)), { code: "tooLarge" });
  // Bob arrived to a full room of one seat: he reads only.
  await assert.rejects(bob.storage.records.delete("doc"), { code: "readOnly" });
  await assert.rejects(bob.storage.board("best").save({ score: 1 }), { code: "readOnly" });
  assert.equal(await alice.storage.channel.records.get("doc"), null);
  await alice.storage.channel.records.set("doc", "here");
  assert.equal((await bob.storage.channel.records.get("doc")).value, "here");
  assert.deepEqual((await alice.storage.records.list({ prefix: "do" })).items.map(item => item.key), ["doc"]);
  const best = alice.storage.board("best");
  assert.equal((await best.save({ score: 7, data: { level: 2 } }, { keep: "higher" })).saved, true);
  assert.equal((await best.save({ score: 5 }, { keep: "higher" })).saved, false);
  const top = await bob.storage.board("best").top();
  assert.deepEqual(top.items.map(item => [item.rank, item.person.id, item.score, item.data]), [[1, "alice", 7, { level: 2 }]]);
  assert.equal((await bob.storage.board("best").get("alice")).rank, 1);
  assert.equal(await bob.storage.board("best").get(), null);
  assert.throws(() => alice.storage.board("Best"), TypeError);
});

test("solo launches have no channel scope, and the permission and the host decide the rest", async t => {
  const solo = await (await client(t, { launchMode: "personal", place: null }))("alice");
  assert.equal(solo.storage.channel, null);
  assert.equal((await solo.storage.records.set("k", 1)), 1);
  const ungranted = await (await client(t, { permissions: [] }))("alice");
  assert.ok(!ungranted.capabilities.includes("storage"));
  await assert.rejects(ungranted.storage.records.get("k"), { code: "permission" });
  const older = await (await client(t, { storage: false }))("alice");
  assert.ok(!older.capabilities.includes("storage"));
  await assert.rejects(older.storage.board("b").top(), { code: "unavailable" });
});

/** Waits until `check` holds, as frames poll the room every 200 ms. */
async function until(check, ms = 3000) {
  const end = Date.now() + ms;
  while (!check()) {
    if (Date.now() > end) throw new Error("Timed out");
    await new Promise(resolve => setTimeout(resolve, 20));
  }
}

test("records.watch hears what others change under a prefix, first that it may have missed some, and never its own writes", async t => {
  const join = await client(t, { seats: 3 });
  const alice = await join("alice");
  const bob = await join("bob");
  assert.ok(bob.capabilities.includes("storage.watch") && bob.capabilities.includes("storage.mine"));
  const heard = [];
  const stop = bob.storage.records.watch(change => heard.push(change), { prefix: "pages/" });
  const own = [];
  alice.storage.records.watch(change => own.push(change));
  await until(() => heard.length === 1 && own.length === 1);
  assert.deepEqual(heard, [{ missed: true }]);
  await alice.storage.records.set("pages/one", { title: "One" });
  await alice.storage.records.set("other", 1);
  const revision = await alice.storage.records.set("pages/one", { title: "One, again" });
  await until(() => heard.length === 2);
  assert.deepEqual(heard[1], { key: "pages/one", revision, deleted: false, author: "alice", updatedAt: heard[1].updatedAt });
  await bob.storage.records.set("pages/two", 2);
  await alice.storage.records.delete("pages/one");
  await until(() => heard.length === 3 && own.length === 2);
  assert.deepEqual([heard[2].key, heard[2].deleted, heard[2].revision], ["pages/one", true, revision]);
  // Alice hears Bob's write, and nothing of her own.
  assert.deepEqual(own.slice(1).map(change => change.key), ["pages/two"]);
  // Another channel's data and Bob's own scope are not Alice's to hear.
  const elsewhere = [];
  alice.storage.channel.records.watch(change => elsewhere.push(change));
  await until(() => elsewhere.length === 1);
  await bob.storage.mine.records.set("pages/secret", 1);
  await bob.storage.channel.records.set("pages/here", 1);
  await until(() => elsewhere.length === 2);
  assert.equal(elsewhere[1].key, "pages/here");
  stop();
  await alice.storage.records.set("pages/three", 3);
  await new Promise(resolve => setTimeout(resolve, 450));
  assert.equal(heard.length, 3);
  assert.throws(() => bob.storage.records.watch("no"), TypeError);
  assert.throws(() => bob.storage.records.watch(() => {}, { prefix: "a\nb" }), TypeError);
});

test("a watch refused for too many storage calls is asked again, and its listener still goes live", async t => {
  let asked = 0;
  const join = await client(t);
  const busy = { status: 429, code: "rateLimited", message: "Too many storage calls." };
  const alice = await join("alice", { refuse: input => (input.op === "watch" && asked++ === 0 ? busy : undefined) });
  const heard = [];
  alice.storage.records.watch(change => heard.push(change));
  await until(() => heard.length === 1, 4000);
  assert.deepEqual(heard, [{ missed: true }]);
  assert.equal(asked, 2);
});

test("storage.mine keeps each account's records apart, for a spectator too, and a host without it refuses", async t => {
  const join = await client(t);
  const alice = await join("alice");
  const bob = await join("bob");
  // Bob has no seat and still keeps his own.
  assert.equal(await bob.storage.mine.records.set("note", "his"), 1);
  await alice.storage.mine.records.set("note", "hers");
  assert.equal((await bob.storage.mine.records.get("note")).value, "his");
  assert.equal((await alice.storage.mine.records.get("note")).value, "hers");
  assert.equal(await alice.storage.records.get("note"), null);
  assert.deepEqual((await bob.storage.mine.records.list()).items.map(item => item.value), ["his"]);
  assert.equal("board" in bob.storage.mine, false);
  const mineHeard = [];
  alice.storage.mine.records.watch(change => mineHeard.push(change));
  await until(() => mineHeard.length === 1);
  await bob.storage.mine.records.set("note", "his, again");
  await new Promise(resolve => setTimeout(resolve, 450));
  assert.deepEqual(mineHeard, [{ missed: true }]);
  const older = await (await client(t, { storageMine: false, storageWatch: false }))("alice");
  assert.ok(older.capabilities.includes("storage") && !older.capabilities.includes("storage.mine") && !older.capabilities.includes("storage.watch"));
  await assert.rejects(older.storage.mine.records.get("k"), { name: "StorageError", code: "unavailable" });
  await assert.rejects(older.storage.mine.files.list(), { code: "unavailable" });
  assert.throws(() => older.storage.records.watch(() => {}), { name: "StorageError", code: "unavailable" });
  assert.equal(await older.storage.records.set("k", 1), 1);
  const ungranted = await (await client(t, { permissions: [] }))("alice");
  assert.throws(() => ungranted.storage.mine.records.watch(() => {}), { code: "permission" });
  await assert.rejects(ungranted.storage.mine.records.get("k"), { code: "permission" });
});

test("stellarr dev keeps shared storage on disk per port, names the voice room's channel and clears on request", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-storage-"));
  const storageDir = await mkdtemp(join(tmpdir(), "activity-storage-data-"));
  t.after(() => Promise.all([rm(folder, { recursive: true, force: true }), rm(storageDir, { recursive: true, force: true })]));
  await writeFile(join(folder, "index.html"), "<title>Storage</title>");
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ protocol: 1, id: "board", name: "Board", description: "Storage test.",
    version: "1.0.0", launchModes: ["voice", "personal"], permissions: ["storage.shared"] }));
  const call = (origin, token, action, route = "room") => fetch(origin + "/_stellarr/dev/" + route, {
    method: "POST", headers: { Origin: origin, "Content-Type": "application/json" }, body: JSON.stringify({ token, action }) });
  const start = async mode => {
    const local = await startLocal(folder, 0, { mode, storageDir });
    t.after(() => new Promise(resolve => local.server.close(resolve)));
    return local.origin;
  };
  const voice = await start("voice");
  const token = randomUUID(), frame = randomUUID();
  const opened = await (await call(voice, token, { op: "open", frame, initialState: {} })).json();
  assert.equal(opened.storage, true);
  assert.match(opened.place.id, /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/);
  const set = await call(voice, token, { op: "storage", frame, scope: "channel", call: "recordSet", key: "k", value: { v: 1 } });
  assert.deepEqual(await set.json(), { revision: 1 });
  const conflict = await call(voice, token, { op: "storage", frame, scope: "channel", call: "recordSet", key: "k", value: 2, expected: 0 });
  assert.equal(conflict.status, 409);
  assert.equal(conflict.headers.get("X-Stellarr-Code"), "conflict");
  const port = new URL(voice).port;
  const saved = JSON.parse(await readFile(join(storageDir, (await readdirOne(storageDir)), port, "shared.json"), "utf8"));
  assert.equal(saved.sequence, 1);
  const solo = await start("personal");
  const soloFrame = randomUUID();
  const soloOpened = await (await call(solo, token, { op: "open", frame: soloFrame, initialState: {} })).json();
  assert.equal(soloOpened.place, null);
  const refused = await call(solo, token, { op: "storage", frame: soloFrame, scope: "channel", call: "recordGet", key: "k" });
  assert.equal(refused.status, 400);
  const cleared = await call(voice, token, undefined, "storage/clear");
  assert.equal(cleared.status, 200);
  assert.equal((await cleared.json()).channel.records, 0);
  const gone = await call(voice, token, { op: "storage", frame, scope: "channel", call: "recordGet", key: "k" });
  assert.deepEqual(await gone.json(), { record: null });
});

test("stellarr dev tells a watching player of another's writes, and keeps each player's own scope to them", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-watch-"));
  const storageDir = await mkdtemp(join(tmpdir(), "activity-watch-data-"));
  t.after(() => Promise.all([rm(folder, { recursive: true, force: true }), rm(storageDir, { recursive: true, force: true })]));
  await writeFile(join(folder, "index.html"), "<title>Watch</title>");
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ protocol: 1, id: "notes", name: "Notes", description: "Watch test.",
    version: "1.0.0", launchModes: ["voice", "personal"], permissions: ["storage.shared"] }));
  const local = await startLocal(folder, 0, { mode: "voice", storageDir });
  t.after(() => new Promise(resolve => local.server.close(resolve)));
  const player = async () => {
    const token = randomUUID(), frame = randomUUID();
    const call = async action => {
      const response = await fetch(local.origin + "/_stellarr/dev/room", { method: "POST",
        headers: { Origin: local.origin, "Content-Type": "application/json" }, body: JSON.stringify({ token, action: { frame, ...action } }) });
      return { status: response.status, code: response.headers.get("X-Stellarr-Code"), body: await response.json().catch(() => null) };
    };
    const opened = (await call({ op: "open", initialState: {} })).body;
    return { call, opened };
  };
  const alice = await player();
  const bob = await player();
  assert.equal(alice.opened.storageMine, true);
  assert.equal(alice.opened.storageWatch, true);
  assert.deepEqual((await bob.call({ op: "watch", scopes: ["instance", "channel", "mine"] })).body, { watching: ["instance", "channel", "mine"] });
  await alice.call({ op: "storage", scope: "instance", call: "recordSet", key: "doc", value: 1 });
  await alice.call({ op: "storage", scope: "mine", call: "recordSet", key: "secret", value: "hers" });
  const read = (await bob.call({ op: "read", after: 0 })).body;
  assert.deepEqual(read.stored.map(item => [item.scope, item.key, item.author === alice.opened.me.id]), [["instance", "doc", true]]);
  // Bob reads his own scope, where Alice's record is not.
  assert.deepEqual((await bob.call({ op: "storage", scope: "mine", call: "recordGet", key: "secret" })).body, { record: null });
  assert.deepEqual((await bob.call({ op: "storage", scope: "mine", call: "recordList" })).body, { items: [], next: null });
  assert.equal((await alice.call({ op: "storage", scope: "mine", call: "recordGet", key: "secret" })).body.record.value, "hers");
  const cleared = await fetch(local.origin + "/_stellarr/dev/storage/clear", { method: "POST", headers: { Origin: local.origin } });
  assert.deepEqual((await cleared.json()).mine, { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0, accounts: 0 });
});

async function readdirOne(folder) {
  const { readdir } = await import("node:fs/promises");
  const [only] = await readdir(folder);
  return only;
}
