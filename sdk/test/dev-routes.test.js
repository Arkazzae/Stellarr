import assert from "node:assert/strict";
import { createHash, randomUUID } from "node:crypto";
import { mkdir, mkdtemp, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { startLocal } from "../dev/local.js";

const manifest = { protocol: 1, id: "tile-race", name: "Tile Race", description: "Claim tiles.", version: "1.4.0",
  launchModes: ["voice", "personal"], seats: 4, permissions: ["storage.shared"] };

/** A preview of a small activity, with its saves and storage kept apart; closed after the test. */
async function preview(t, { mode = "voice", html = "<title>Tile Race</title>" } = {}) {
  const folder = await mkdtemp(join(tmpdir(), "activity-tools-"));
  const kept = await mkdtemp(join(tmpdir(), "activity-tools-data-"));
  await writeFile(join(folder, "index.html"), html);
  await writeFile(join(folder, "stellarr.json"), JSON.stringify(manifest));
  const local = await startLocal(folder, 0, { mode, progressDir: join(kept, "progress"), storageDir: join(kept, "storage") });
  const streams = new Set();
  t.after(async () => {
    for (const stream of streams) stream.abort();
    await new Promise(resolve => local.server.close(resolve));
    await Promise.all([rm(folder, { recursive: true, force: true }), rm(kept, { recursive: true, force: true })]);
  });
  const { origin } = local;
  /** A call to one of the page's tools, as the page makes it. */
  const tool = async (route, token, action = {}, { method = "POST", from = origin } = {}) => {
    const response = await fetch(origin + "/_stellarr/dev/" + route, { method,
      headers: { Origin: from, "Content-Type": "application/json" }, body: method === "POST" ? JSON.stringify({ token, action }) : undefined });
    return { status: response.status, body: await response.json().catch(() => null) };
  };
  /** A player whose frame calls the room. */
  const player = async (token = randomUUID()) => {
    const frame = randomUUID();
    const call = async action => {
      const response = await fetch(origin + "/_stellarr/dev/room", { method: "POST",
        headers: { Origin: origin, "Content-Type": "application/json" }, body: JSON.stringify({ token, action: { frame, ...action } }) });
      return { status: response.status, body: await response.json().catch(() => null) };
    };
    const opened = (await call({ op: "open", initialState: {} })).body;
    return { token, call, opened, id: opened.me.id };
  };
  /** The page's event stream; `next()` resolves with the next event. */
  const listen = async (token, headers = {}) => {
    const stream = new AbortController();
    streams.add(stream);
    const response = await fetch(origin + "/_stellarr/dev/events?token=" + token, { headers, signal: stream.signal });
    if (!response.ok) return { status: response.status };
    const reader = response.body.getReader();
    const decoder = new TextDecoder();
    let buffered = "";
    const waiting = [];
    const events = [];
    void (async () => {
      try {
        for (;;) {
          const { value, done } = await reader.read();
          if (done) return;
          buffered += decoder.decode(value, { stream: true });
          let end;
          while ((end = buffered.indexOf("\n\n")) >= 0) {
            const block = buffered.slice(0, end);
            buffered = buffered.slice(end + 2);
            const data = block.split("\n").find(line => line.startsWith("data: "));
            if (!data) continue;
            const event = JSON.parse(data.slice(6));
            if (waiting.length) waiting.shift()(event);
            else events.push(event);
          }
        }
      } catch { /* Aborted. */ }
    })();
    return { status: response.status,
      next: (ms = 5000) => events.length ? Promise.resolve(events.shift()) : new Promise((resolve, reject) => {
        const heard = event => { clearTimeout(timer); resolve(event); };
        const timer = setTimeout(() => {
          waiting.splice(waiting.indexOf(heard), 1);
          reject(new Error("No event"));
        }, ms);
        waiting.push(heard);
      }),
      close: () => stream.abort() };
  };
  return { folder, origin, tool, player, listen };
}

const routes = [["activity", {}], ["progress", { op: "view" }], ["storage/browse", {}], ["revoke", { id: "0".repeat(24) }], ["end", {}]];

test("each of the page's tools refuses another origin, another method and a page without a player", async t => {
  const { tool } = await preview(t);
  const token = randomUUID();
  for (const [route, action] of routes) {
    assert.equal((await tool(route, token, action, { from: "http://evil.example" })).status, 403, route + " from another origin");
    assert.equal((await tool(route, token, action, { method: "GET" })).status, 403, route + " with GET");
    assert.equal((await tool(route, "not a token", action)).status, 400, route + " without a token");
    assert.equal((await tool(route, undefined, action)).status, 400, route + " without a token");
  }
});

test("Activity shows the manifest, the release and what validate warns of", async t => {
  const { origin, tool } = await preview(t, { html: '<title>Tile Race</title><script src="/app.js"></script>' });
  const { status, body } = await tool("activity", randomUUID());
  assert.equal(status, 200);
  assert.deepEqual(body.manifest, manifest);
  assert.equal(body.changed, false);
  assert.equal(body.launchMode, "voice");
  assert.equal(body.dedicated, false);
  assert.match(body.frame, new RegExp("^" + origin + "/_activity/[0-9a-f-]{36}/index\\.html$"));
  assert.equal(body.package.files, 2);
  const assets = await (await fetch(origin + "/_stellarr/dev/assets")).json();
  assert.equal(body.package.digest, assets.digest, "the release the frame's assets come from");
  assert.equal(body.package.bytes, assets.files.reduce((sum, file) => sum + file.bytes, 0));
  assert.deepEqual(body.warnings, ['Warning in index.html: "/app.js" resolves from the instance root. Use a package-relative URL. For Vite builds, set base: "./".']);
});

test("Your save shows this player's session.progress and deletes it", async t => {
  const { tool, player } = await preview(t);
  const alice = await player();
  const bob = await player();
  assert.deepEqual((await tool("progress", alice.token, { op: "view" })).body, { revision: 0, data: null, bytes: 0, limit: 65536 });
  assert.equal((await alice.call({ op: "saveProgress", data: { level: 3 }, expected: 0 })).status, 200);
  assert.deepEqual((await tool("progress", alice.token, { op: "view" })).body, { revision: 1, data: { level: 3 }, bytes: 11, limit: 65536 });
  assert.equal((await tool("progress", bob.token, { op: "view" })).body.data, null, "only the player's own");
  assert.equal((await tool("progress", alice.token, { op: "something" })).status, 400);
  assert.deepEqual((await tool("progress", alice.token, { op: "delete" })).body, {});
  assert.deepEqual((await tool("progress", alice.token, { op: "view" })).body, { revision: 0, data: null, bytes: 0, limit: 65536 });
  assert.deepEqual((await alice.call({ op: "loadProgress" })).body, { revision: 0, data: null });
});

test("Browse shows each scope this player reaches, the channel in a voice room only", async t => {
  const { tool, player } = await preview(t);
  const alice = await player();
  const bob = await player();
  const store = (who, scope, call, args) => who.call({ op: "storage", scope, call, ...args });
  assert.equal((await store(alice, "instance", "recordSet", { key: "best", value: { score: 12 } })).status, 200);
  assert.equal((await store(alice, "channel", "recordSet", { key: "round", value: 2 })).status, 200);
  assert.equal((await store(alice, "mine", "recordSet", { key: "secret", value: "hers" })).status, 200);
  assert.equal((await store(bob, "mine", "recordSet", { key: "secret", value: "his" })).status, 200);
  assert.equal((await store(alice, "instance", "boardSave", { board: "wins", score: 5 })).status, 200);
  assert.equal((await store(bob, "instance", "boardSave", { board: "wins", score: 9 })).status, 200);
  const { body } = await tool("storage/browse", alice.token);
  assert.equal(body.instance.records.count, 1);
  const [best] = body.instance.records.items;
  assert.deepEqual([best.key, best.value, best.author.id, best.bytes], ["best", { score: 12 }, alice.id, 12]);
  assert.equal(body.instance.boards.count, 1);
  assert.deepEqual(body.instance.boards.items[0].top.map(entry => [entry.person.id, entry.score]), [[bob.id, 9], [alice.id, 5]]);
  assert.equal(body.channel.records.items[0].value, 2);
  assert.deepEqual(body.mine.records.items.map(item => item.value), ["hers"], "never another's own");
  assert.equal(body.instance.files.count, 0);

  const solo = await preview(t, { mode: "personal" });
  const carol = await solo.player();
  assert.equal((await solo.tool("storage/browse", carol.token)).body.channel, null);
});

test("Remove lets a player go from the room, and their frame ends", async t => {
  const { tool, player } = await preview(t);
  const alice = await player();
  const bob = await player();
  assert.equal((await tool("revoke", alice.token, { id: "not an id" })).status, 400);
  assert.equal((await tool("revoke", alice.token, { id: bob.id })).status, 200);
  assert.equal((await bob.call({ op: "read" })).status, 403, "the removed frame is no longer active");
  const view = (await alice.call({ op: "read" })).body;
  assert.deepEqual(view.participants.map(person => person.id), [alice.id]);
});

test("End session starts a new room and tells every page of it", async t => {
  const { tool, player, listen } = await preview(t);
  const alice = await player();
  const bob = await player();
  const heard = await listen(bob.token);
  assert.equal(heard.status, 200);
  assert.equal((await tool("end", alice.token, { page: "page-1" })).status, 200);
  assert.deepEqual(await heard.next(), { type: "ended", page: "page-1" });
  assert.equal((await alice.call({ op: "read" })).status, 410, "the old room is over");
  const again = await player(alice.token);
  assert.notEqual(again.opened.sessionId, alice.opened.sessionId);
  assert.deepEqual(again.opened.participants.map(person => person.id), [alice.id], "the new room starts empty");
});

test("in personal rooms, End session ends only the player's own and tells only their pages", async t => {
  const { tool, player, listen } = await preview(t, { mode: "personal" });
  const alice = await player();
  const bob = await player();
  const hers = await listen(alice.token);
  const his = await listen(bob.token);
  assert.equal((await tool("end", alice.token, { page: "p" })).status, 200);
  assert.equal((await hers.next()).type, "ended");
  await assert.rejects(his.next(300), /No event/);
  assert.equal((await alice.call({ op: "read" })).status, 410, "her session ended");
  const again = await player(alice.token);
  assert.notEqual(again.opened.sessionId, alice.opened.sessionId);
  assert.equal((await bob.call({ op: "read" })).status, 200);
});

test("the event stream refuses another site and tells of files the release publishes", async t => {
  const { folder, origin, listen } = await preview(t);
  const token = randomUUID();
  assert.equal((await listen(token, { Origin: "http://evil.example" })).status, 403);
  assert.equal((await listen(token, { "Sec-Fetch-Site": "cross-site" })).status, 403);
  assert.equal((await listen("not a token")).status, 400);
  const stream = await listen(token, { Origin: origin, "Sec-Fetch-Site": "same-origin" });
  assert.equal(stream.status, 200);
  // The watch starts with the first page that listens.
  await new Promise(resolve => setTimeout(resolve, 300));
  // A folder the release leaves out changes nothing.
  await mkdir(join(folder, ".cache"));
  await writeFile(join(folder, ".cache", "x.txt"), "x");
  await assert.rejects(stream.next(500), /No event/);
  await writeFile(join(folder, "index.html"), "<title>Tile Race 2</title>");
  assert.deepEqual(await stream.next(), { type: "files" });
  // Saving the same bytes again is no new release.
  await writeFile(join(folder, "index.html"), "<title>Tile Race 2</title>");
  await assert.rejects(stream.next(500), /No event/);
  await writeFile(join(folder, "stellarr.json"), JSON.stringify({ ...manifest, description: "Claim more tiles." }));
  const told = [await stream.next(), await stream.next()].map(event => event.type).sort();
  assert.deepEqual(told, ["files", "manifest"]);
  await writeFile(join(folder, "stellarr.json"), "{");
  const invalid = await stream.next();
  assert.equal(invalid.type, "invalid");
  assert.equal(typeof invalid.message, "string");
});

test("the digest Activity shows changes with the files", async t => {
  const { folder, tool } = await preview(t);
  const before = (await tool("activity", randomUUID())).body.package.digest;
  await writeFile(join(folder, "index.html"), "<title>Changed</title>");
  const after = (await tool("activity", randomUUID())).body.package.digest;
  assert.notEqual(after, before);
  assert.equal(after.length, createHash("sha256").digest("hex").length);
});
