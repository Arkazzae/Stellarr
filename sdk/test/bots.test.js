import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { connectBot, decline } from "../bots/index.js";
import { gatewayAddress, isLocalHost } from "../bots/address.js";
import { selfSigned } from "./self-signed.js";
import { invoke, ready, startGateway } from "./fake-gateway.js";

const fixture = name => readFile(new URL(`./fixtures/${name}`, import.meta.url), "utf8");
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

function recorder() {
  const lines = [];
  const add = level => (...parts) => lines.push(`${level}: ${parts.map(String).join(" ")}`);
  return { lines, info: add("info"), warn: add("warn"), error: add("error"), text: () => lines.join("\n") };
}

// Short timers, so no test waits for the real ones. random() = 0 puts a delay at half its ceiling.
const quick = { upgradeTimeoutMs: 400, disabledRetryMs: 60, baseMs: 20, maxMs: 80, random: () => 0 };

async function until(test, what, timeout = 3000) {
  const deadline = Date.now() + timeout;
  while (!test()) {
    if (Date.now() > deadline) throw new Error("timed out waiting for " + what);
    await sleep(5);
  }
}

/** Opens a gateway, and a bot against it that has been given `ready`. */
async function session(t, { commands = {}, gateway, ready: frame = {}, ...options } = {}) {
  const gw = gateway ?? (await startGateway());
  if (!gateway) t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands, logger: logs, internals: quick, ...options });
  const conn = await gw.connection(0);
  conn.send(ready(frame));
  const bot = await pending;
  t.after(() => bot.close());
  return { gw, conn, bot, logs };
}

/** A bot that is still trying: nothing resolves it, so the test stops it by signal. */
function trying(t, gw, options = {}) {
  const logs = recorder();
  const stop = new AbortController();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick, signal: stop.signal, ...options });
  pending.catch(() => {});
  t.after(() => stop.abort());
  return { logs, stop, pending };
}

test("the upgrade carries the bearer credential and the bot subprotocol on /hubs/bots", async t => {
  const { gw } = await session(t);
  const [upgrade] = gw.upgrades;
  assert.equal(upgrade.url, "/hubs/bots");
  assert.equal(upgrade.headers.authorization, "Bearer tok");
  assert.equal(upgrade.headers["sec-websocket-protocol"], "stellarr.bot.v1");
});

test("ws:// without allowPlaintext, and with it for a public host name, is rejected before any request", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const logs = recorder();
  const base = { token: "tok", commands: {}, logger: logs, internals: quick };
  await assert.rejects(connectBot({ ...base, instance: gw.origin }), /not encrypted/);
  await assert.rejects(connectBot({ ...base, instance: gw.origin, allowPlaintext: false }), /not encrypted/);
  await assert.rejects(connectBot({ ...base, instance: "ws://stellarr.example.com", allowPlaintext: true }), /one label/);
  await assert.rejects(connectBot({ ...base, instance: "http://203.0.113.7:3000", allowPlaintext: true }), /not a loopback/);
  await sleep(50);
  assert.equal(gw.upgrades.length, 0);
  assert.equal(gw.plainRequests, 0);
});

test("ws:// with allowPlaintext connects to loopback, and a container's one-label name is accepted", async t => {
  const { gw, bot } = await session(t);
  assert.equal(gw.upgrades.length, 1);
  assert.ok(bot);
  const named = gatewayAddress("http://stellarr:8080", { allowPlaintext: true });
  assert.equal(named.url, "ws://stellarr:8080/hubs/bots");
  assert.equal(named.secure, false);
  assert.equal(gatewayAddress("https://stellarr.example").url, "wss://stellarr.example/hubs/bots");
  assert.equal(gatewayAddress("wss://stellarr.example:8443/").url, "wss://stellarr.example:8443/hubs/bots");
});

test("which hosts may be reached over plain ws://", () => {
  const yes = ["localhost", "127.0.0.1", "127.9.9.9", "10.0.0.5", "172.16.0.1", "172.31.255.1", "192.168.1.20", "169.254.3.4",
    "[::1]", "[fd00::1]", "[fc12::1]", "[fe80::1]", "[febf::1]", "[::ffff:127.0.0.1]", "[::ffff:10.1.2.3]", "stellarr", "dice-bot", "2130706433"];
  const no = ["example.com", "stellarr.local", "8.8.8.8", "172.32.0.1", "172.15.0.1", "192.169.0.1", "11.0.0.1", "[2001:db8::1]", "[fec0::1]",
    "[::ffff:8.8.8.8]", "[::]", "bots.internal."];
  for (const host of yes) assert.ok(isLocalHost(new URL(`http://${host}`).hostname), host);
  for (const host of no) assert.ok(!isLocalHost(new URL(`http://${host}`).hostname), host);
  for (const input of ["https://user:pw@stellarr.example", "https://stellarr.example/path", "https://stellarr.example/?x=1", "ftp://stellarr.example", "stellarr.example", ""])
    assert.throws(() => gatewayAddress(input), /connectBot/, input);
});

test("a redirect on the upgrade is not followed and the credential goes nowhere else", async t => {
  const other = await startGateway();
  const gw = await startGateway();
  t.after(() => Promise.all([other.close(), gw.close()]));
  gw.plan.push({ status: 302, headers: { Location: `${other.origin}/hubs/bots` } });
  const { logs } = trying(t, gw);
  await until(() => gw.upgrades.length >= 2, "a second attempt after the refused upgrade");
  assert.equal(other.upgrades.length, 0);
  assert.equal(other.plainRequests, 0);
  assert.match(logs.text(), /could not be opened/);
});

test("an upgrade refused with 401 ends the attempt on error alone, and a later attempt connects", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  // Node 24 asks again once after a 401, Node 22 does not, so enough refusals are queued for either.
  gw.plan.push({ status: 401 }, { status: 401 });
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick });
  const conn = await gw.connection(0);
  conn.send(ready());
  const bot = await pending;
  t.after(() => bot.close());
  assert.match(logs.text(), /could not be opened/);
  await sleep(150);
  assert.equal(gw.connections.length, 1, "no second attempt from a close event that follows the error");
});

test("an upgrade refused with 429 ends the attempt on error alone, and exactly one reconnect follows", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  gw.plan.push({ status: 429, headers: { "Retry-After": "5" } });
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick });
  const conn = await gw.connection(0);
  conn.send(ready());
  const bot = await pending;
  t.after(() => bot.close());
  await sleep(150);
  assert.equal(gw.upgrades.length, 2, "one refused upgrade, one reconnect, no second one from a trailing close event");
  assert.match(logs.text(), /could not be opened/);
});

test("an upgrade the instance never answers is abandoned after the SDK's own timeout", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const silent = [];
  gw.plan.push((_, socket) => { silent.push(socket); return "silent"; });
  const { logs } = trying(t, gw, { internals: { ...quick, upgradeTimeoutMs: 80 } });
  await until(() => gw.upgrades.length >= 2, "the second attempt");
  assert.match(logs.text(), /did not answer the upgrade/);
  // The server's side of a connection the client gave up on sees the end of its stream.
  await until(() => silent[0].destroyed || silent[0].readableEnded, "the abandoned socket to be torn down");
});

test("a certificate authority is needed for a self-signed instance, and the right one is enough", async t => {
  const tls = selfSigned();
  const unrelated = selfSigned();
  const gw = await startGateway({ tls });
  t.after(() => gw.close());

  const without = trying(t, gw, { instance: gw.origin, allowPlaintext: undefined });
  await until(() => /could not be opened/.test(without.logs.text()), "a refused connection without ca");
  assert.equal(gw.upgrades.length, 0);
  without.stop.abort();

  const wrong = trying(t, gw, { instance: gw.origin, allowPlaintext: undefined, ca: unrelated.cert });
  await until(() => /could not be opened/.test(wrong.logs.text()), "a refused connection with the wrong ca");
  assert.equal(gw.upgrades.length, 0);
  wrong.stop.abort();

  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", commands: {}, ca: tls.cert, logger: logs, internals: quick });
  const conn = await gw.connection(0);
  conn.send(ready());
  const bot = await pending;
  assert.equal(gw.upgrades[0].headers.authorization, "Bearer tok");
  assert.equal(gw.upgrades[0].headers["sec-websocket-protocol"], "stellarr.bot.v1");
  assert.equal(await bot.close(), 1000);
});

test("ca fails closed when the runtime's dispatcher is not the plain Agent it can copy", async t => {
  const slots = [Symbol.for("undici.globalDispatcher.1"), Symbol.for("undici.globalDispatcher.2")];
  void globalThis.WebSocket;
  const dispatchers = slots.map(slot => globalThis[slot]).filter(Boolean);
  try {
    // An application that installed its own dispatcher: its class is not the plain Agent.
    for (const dispatcher of dispatchers) Object.defineProperty(dispatcher, "constructor", { value: class ProxyAgent {}, configurable: true });
    await assert.rejects(
      connectBot({ instance: "https://stellarr.example", token: "tok", commands: {}, ca: selfSigned().cert }),
      /`ca` cannot be applied/
    );
  } finally {
    for (const dispatcher of dispatchers) delete dispatcher.constructor;
  }
  await assert.rejects(connectBot({ instance: "https://stellarr.example", token: "tok", commands: {}, ca: 42 }), /PEM/);
});

test("an invocation reaches the handler with the fields of command.invoke and its text goes back as a reply", async t => {
  let seen;
  const { conn } = await session(t, { commands: { rzut: context => { seen = context; return `2d6 → 8 (${context.args.dice})`; } } });
  conn.send(invoke());
  const reply = await conn.frame(frame => frame.type === "interaction.reply");
  assert.deepEqual(reply, { type: "interaction.reply", interactionId: "q9", text: "2d6 → 8 (2d6)" });
  assert.equal(seen.manifestVersion, "1.0.0");
  assert.equal(seen.actorId, "u3");
  assert.equal(seen.installationId, "n4");
  assert.equal(seen.serverId, "s2");
  assert.equal(seen.channelId, "c8");
  assert.equal(seen.name, "rzut");
  assert.equal(seen.ttlMs, 15000);
  assert.deepEqual(seen.args, { dice: "2d6" });
  assert.ok(seen.expiresAt);
});

test("a promise of text is awaited, and decline(reason) sends interaction.decline", async t => {
  const { conn } = await session(t, {
    commands: {
      later: async () => { await sleep(20); return "done"; },
      refuse: ({ args }) => (args.dice ? decline("Use a form like 2d6.") : decline())
    }
  });
  conn.send(invoke({ interactionId: "a", name: "later" }));
  conn.send(invoke({ interactionId: "b", name: "refuse" }));
  conn.send(invoke({ interactionId: "c", name: "refuse", args: {} }));
  assert.deepEqual(await conn.frame(frame => frame.interactionId === "a"), { type: "interaction.reply", interactionId: "a", text: "done" });
  assert.deepEqual(await conn.frame(frame => frame.interactionId === "b"), { type: "interaction.decline", interactionId: "b", reason: "Use a form like 2d6." });
  assert.deepEqual(await conn.frame(frame => frame.interactionId === "c"), { type: "interaction.decline", interactionId: "c" });
});

test("a handler that throws declines with no reason and the error is logged", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: () => { throw new Error("boom in the dice"); } } });
  conn.send(invoke());
  assert.deepEqual(await conn.frame(frame => frame.type.startsWith("interaction.")), { type: "interaction.decline", interactionId: "q9" });
  assert.match(logs.text(), /error: .*threw.*boom in the dice/s);
  conn.send(invoke({ interactionId: "q10" }));
  await conn.frame(frame => frame.interactionId === "q10");
});

test("a command with no handler is declined at once with no reason and logged", async t => {
  const { conn, logs } = await session(t, { commands: { other: () => "x" } });
  conn.send(invoke({ name: "rzut" }));
  assert.deepEqual(await conn.frame(frame => frame.type.startsWith("interaction.")), { type: "interaction.decline", interactionId: "q9" });
  assert.match(logs.text(), /no handler for the command "rzut"/);
});

test("with manifests, connectBot rejects before it connects when a declared command has no handler", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const manifest = JSON.parse(await fixture("bot-manifest-parity.json")).base;
  const declared = manifest.commands.map(command => command.name);
  await assert.rejects(
    connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, manifests: [manifest], logger: recorder(), internals: quick }),
    error => error.message.includes("no handler") && declared.every(name => error.message.includes(`"${name}"`))
  );
  await assert.rejects(
    connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, manifests: [{ ...manifest, id: "Not A Slug" }], logger: recorder(), internals: quick }),
    /not a valid bot manifest/
  );
  await sleep(50);
  assert.equal(gw.upgrades.length, 0);
});

test("with manifests, every pinned revision without one is logged after ready and after revisions.changed", async t => {
  const manifest = JSON.parse(await fixture("bot-manifest-parity.json")).base;
  const commands = Object.fromEntries(manifest.commands.map(command => [command.name, () => "ok"]));
  const { conn, logs } = await session(t, {
    commands,
    manifests: [manifest],
    ready: { revisions: { current: "9.0.0", pinned: [manifest.version, "8.0.0", "9.0.0"] } }
  });
  assert.match(logs.text(), /revision 8\.0\.0/);
  assert.match(logs.text(), /revision 9\.0\.0/);
  assert.doesNotMatch(logs.text(), new RegExp(`revision ${manifest.version.replaceAll(".", "\\.")}[ ,]`));
  const before = logs.lines.length;
  conn.send({ type: "revisions.changed", current: "10.0.0", pinned: ["10.0.0"] });
  await until(() => logs.lines.length > before, "a log line for the new revision");
  assert.match(logs.lines.at(-1), /revision 10\.0\.0/);

  const plain = await session(t, { commands: { a: () => "x" } });
  assert.doesNotMatch(plain.logs.text(), /revision/, "without manifests nothing is said about revisions");
});

test("a ping is answered with a pong", async t => {
  const { conn } = await session(t);
  conn.send({ type: "ping" });
  assert.deepEqual(await conn.frame(frame => frame.type === "pong"), { type: "pong" });
});

test("a connection silent for twice the ping interval is treated as lost and the worker reconnects", async t => {
  const { gw, conn, logs } = await session(t, { ready: { pingIntervalMs: 60 } });
  const second = await gw.connection(1, 2000);
  assert.ok(second);
  await conn.hasEnded();
  assert.match(logs.text(), /nothing arrived for twice the ping interval/);
});

test("any frame keeps a connection alive", async t => {
  const { gw, conn } = await session(t, { ready: { pingIntervalMs: 100 } });
  for (let i = 0; i < 6; i++) { conn.send({ type: "ping" }); await sleep(60); }
  assert.equal(gw.connections.length, 1);
});

for (const code of [1001, 1002, 1009, 1012, 1013]) {
  test(`close code ${code}: the worker reconnects`, async t => {
    const { gw, conn, logs } = await session(t);
    conn.close(code, "because");
    const second = await gw.connection(1, 2000);
    second.send(ready());
    assert.equal(gw.upgrades.length, 2);
    if (code === 1002 || code === 1009) assert.match(logs.text(), new RegExp(`warn: .*${code}`));
  });
}

test("reconnection backs off exponentially after close codes, and resets only after ready", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const internals = { ...quick, baseMs: 100, maxMs: 1600, random: () => 1 }; // delays of exactly 100, 200, 400, 800
  const { stop } = trying(t, gw, { internals });
  for (let i = 0; i < 4; i++) {
    const conn = await gw.connection(i, 3000);
    conn.close(1013);
  }
  const at = gw.upgrades.map(upgrade => upgrade.at);
  const gaps = [at[1] - at[0], at[2] - at[1], at[3] - at[2]];
  assert.ok(gaps[0] >= 90, `first gap ${gaps[0]}`);
  assert.ok(gaps[1] >= 190, `second gap ${gaps[1]}`);
  assert.ok(gaps[2] >= 390, `third gap ${gaps[2]}`);
  const fifth = await gw.connection(4, 3000);
  fifth.send(ready());
  await sleep(30);
  fifth.close(1013);
  const sixth = await gw.connection(5, 3000);
  assert.ok(gw.upgrades[5].at - gw.upgrades[4].at < 600, "after a ready the delay starts over (it would be 800 ms)");
  stop.abort();
  assert.ok(sixth);
});

test("4001 stops for good: bot.closed resolves with the code and the cause is logged", async t => {
  const { gw, conn, bot, logs } = await session(t);
  conn.close(4001, "superseded");
  assert.equal(await bot.closed, 4001);
  assert.match(logs.text(), /error: .*superseded.*4001/s);
  await sleep(150);
  assert.equal(gw.upgrades.length, 1, "it does not reconnect");
});

for (const code of [4001, 4401]) {
  test(`${code} stops for good even when the server drops the socket right after the close frame`, async t => {
    const { gw, conn, bot } = await session(t);
    conn.closeAbruptly(code, "gone");
    assert.equal(await bot.closed, code);
    await sleep(150);
    assert.equal(gw.upgrades.length, 1, "no reconnection from an error that arrives before the close event");
  });
}

test("a one-label host name connects, here localhost", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: `http://localhost:${gw.port}`, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick });
  const conn = await gw.connection(0);
  conn.send(ready());
  const bot = await pending;
  t.after(() => bot.close());
  assert.equal(gw.upgrades[0].headers.host, `localhost:${gw.port}`);
});

test("4401 stops for good, also on the first connection before any ready", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick });
  const conn = await gw.connection(0);
  conn.close(4401);
  const bot = await pending;
  assert.equal(await bot.closed, 4401);
  assert.match(logs.text(), /error: .*4401.*new token/s);
  await sleep(150);
  assert.equal(gw.upgrades.length, 1);
});

test("4403 is retried once a minute (here, the injected delay) until the bot is enabled again", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: { ...quick, disabledRetryMs: 100 } });
  const first = await gw.connection(0);
  first.close(4403);
  const bot = await pending;
  t.after(() => bot.close());
  const second = await gw.connection(1, 2000);
  second.close(4403);
  const third = await gw.connection(2, 2000);
  assert.ok(gw.upgrades[1].at - gw.upgrades[0].at >= 90, "waits the retry delay, with no growth of backoff");
  third.send(ready());
  third.send({ type: "ping" });
  await third.frame(frame => frame.type === "pong");
  assert.match(logs.text(), /disabled/);
});

test("close() ends the connection with 1000 and resolves closed", async t => {
  const { gw, conn, bot } = await session(t);
  assert.equal(await bot.close(), 1000);
  assert.equal(await bot.closed, 1000);
  assert.equal(conn.closedWith, 1000, "closed settles after the closing handshake, not before");
  await sleep(100);
  assert.equal(gw.upgrades.length, 1);
});

test("a reply retried over a new connection reuses the same text and the handler runs once", async t => {
  let calls = 0;
  const { gw, conn } = await session(t, { commands: { rzut: () => `roll ${++calls}` } });
  conn.send(invoke());
  const first = await conn.frame(frame => frame.type === "interaction.reply");
  conn.drop();
  const second = await gw.connection(1, 2000);
  second.send(ready());
  const again = await second.frame(frame => frame.type === "interaction.reply");
  assert.deepEqual(again, first);
  assert.equal(calls, 1);
  second.send({ type: "interaction.result", interactionId: "q9", messageId: "m5" });
  second.drop();
  const third = await gw.connection(2, 2000);
  third.send(ready());
  await sleep(80);
  assert.equal(third.received.length, 0, "an acknowledged reply is not sent again, and an invocation is never replayed");
  assert.equal(calls, 1);
});

test("a reply computed while the socket is down goes out after the next ready", async t => {
  let release;
  const { gw, conn } = await session(t, { commands: { rzut: () => new Promise(resolve => { release = () => resolve("late roll"); }) } });
  conn.send(invoke());
  await until(() => release, "the handler to start");
  conn.drop();
  const second = await gw.connection(1, 2000);
  release();
  await sleep(40);
  assert.equal(second.received.length, 0, "nothing is sent before ready");
  second.send(ready());
  assert.deepEqual(await second.frame(frame => frame.type === "interaction.reply"), { type: "interaction.reply", interactionId: "q9", text: "late roll" });
});

test("a reply is not retried once its window has passed, or after the instance says a retry is pointless", async t => {
  const { gw, conn } = await session(t, {
    commands: { rzut: () => "roll" },
    internals: { ...quick, baseMs: 400, maxMs: 400, random: () => 1 }
  });
  conn.send(invoke({ interactionId: "short", ttlMs: 100 }));
  conn.send(invoke({ interactionId: "refused", ttlMs: 60000 }));
  await conn.frame(frame => frame.interactionId === "short");
  await conn.frame(frame => frame.interactionId === "refused");
  conn.send({ type: "interaction.error", interactionId: "refused", code: "expired" });
  await sleep(20);
  conn.drop();
  const second = await gw.connection(1, 3000); // after 400 ms: the short window is over
  second.send(ready());
  await sleep(80);
  assert.deepEqual(second.received, []);
});

// prune() runs on every frame that arrives, so a ping after the window is what removes a running handler's entry.
async function lapse(conn, ms) {
  await sleep(ms);
  conn.send({ type: "ping" });
  await conn.frame(frame => frame.type === "pong");
}
const lateWarnings = logs => logs.lines.filter(line => /warn: .*interaction q9 came after its window; not sent/.test(line));
const answers = conn => conn.received.filter(frame => frame.type === "interaction.reply" || frame.type === "interaction.decline");

test("an answer that comes after its window, and after the entry was pruned, is logged once and not sent", async t => {
  let release;
  const { conn, logs } = await session(t, { commands: { rzut: () => new Promise(resolve => { release = () => resolve("too late"); }) } });
  conn.send(invoke({ ttlMs: 60 }));
  await until(() => release, "the handler to start");
  await lapse(conn, 100);
  release();
  await sleep(40);
  assert.equal(lateWarnings(logs).length, 1, logs.text());
  assert.deepEqual(answers(conn), []);
});

test("a handler that throws after its window and its entry's pruning logs the late answer and does not claim a decline", async t => {
  let fail;
  const { conn, logs } = await session(t, { commands: { rzut: () => new Promise((_, reject) => { fail = () => reject(new Error("too slow to boom")); }) } });
  conn.send(invoke({ ttlMs: 60 }));
  await until(() => fail, "the handler to start");
  await lapse(conn, 100);
  fail();
  await sleep(40);
  assert.equal(lateWarnings(logs).length, 1, logs.text());
  assert.match(logs.text(), /error: .*threw.*too slow to boom/s);
  assert.doesNotMatch(logs.text(), /threw[^\n]*declined/);
  assert.deepEqual(answers(conn), []);
});

test("an answer that settles inside its window is sent and logs no late warning", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: async () => { await sleep(20); return "in time"; } } });
  conn.send(invoke({ ttlMs: 2000 }));
  assert.equal((await conn.frame(frame => frame.type === "interaction.reply")).text, "in time");
  await lapse(conn, 10);
  assert.doesNotMatch(logs.text(), /after its window/);
});

test("an entry removed by interaction.error or by stopping does not make a late handler log a late answer", async t => {
  const releases = {};
  const { conn, bot, logs } = await session(t, {
    commands: { rzut: ({ interactionId }) => new Promise(resolve => { releases[interactionId] = () => resolve("x"); }) }
  });
  conn.send(invoke({ interactionId: "q9", ttlMs: 60 }));
  conn.send(invoke({ interactionId: "q10", ttlMs: 60 }));
  await until(() => releases.q9 && releases.q10, "the handlers to start");
  conn.send({ type: "interaction.error", interactionId: "q9", code: "expired" });
  await sleep(100);
  releases.q9();
  await sleep(40);
  assert.doesNotMatch(logs.text(), /after its window/, "interaction.error");
  await bot.close();
  releases.q10();
  await sleep(40);
  assert.doesNotMatch(logs.text(), /after its window/, "stopping");
});

const droppedWarnings = (logs, what) => logs.lines.filter(line => new RegExp(`warn: .*${what}`).test(line));
const unsent = logs => droppedWarnings(logs, "answer to interaction q9 could not be sent before its window ended; not sent");
const unreceipted = logs => droppedWarnings(logs, "no receipt came for the answer to interaction q9 before its window ended; the instance may or may not have taken it");

test("an answer computed while the connection is down, whose window ends before a reconnect, logs one warning and is never sent", async t => {
  let release;
  const { gw, conn, logs } = await session(t, { commands: { rzut: () => new Promise(resolve => { release = () => resolve("down roll"); }) } });
  conn.send(invoke({ ttlMs: 150 }));
  await until(() => release, "the handler to start");
  conn.drop();
  const second = await gw.connection(1, 2000);
  release();
  await sleep(200);
  second.send(ready());
  await sleep(60);
  assert.equal(unsent(logs).length, 1, logs.text());
  assert.equal(unreceipted(logs).length, 0, logs.text());
  assert.deepEqual(answers(second), []);
  second.send({ type: "ping" });
  await second.frame(frame => frame.type === "pong");
  assert.equal(unsent(logs).length, 1, "once only");
  assert.deepEqual(answers(second), []);
});

test("an answer that was sent and never acknowledged logs one warning once its window has ended", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke({ ttlMs: 80 }));
  await conn.frame(frame => frame.type === "interaction.reply");
  await lapse(conn, 120);
  assert.equal(unreceipted(logs).length, 1, logs.text());
  assert.equal(unsent(logs).length, 0, logs.text());
  conn.send({ type: "ping" });
  await conn.frame(frame => frame.type === "pong");
  assert.equal(unreceipted(logs).length, 1, "once only");
  assert.doesNotMatch(logs.text(), /after its window; not sent/);
});

test("a receipt that lands just after the window settles its interaction: no warning, and the entry is gone", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke({ ttlMs: 80 }));
  await conn.frame(frame => frame.type === "interaction.reply");
  await sleep(120);
  conn.send({ type: "interaction.result", interactionId: "q9", messageId: "m1" });
  await sleep(40);
  conn.send({ type: "ping" });
  await conn.frame(frame => frame.type === "pong");
  assert.deepEqual(logs.lines.filter(line => /q9|window/.test(line)), [], logs.text());
});

test("an interaction.error that lands just after the window is logged as the refusal it is, not as a missing receipt", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke({ ttlMs: 80 }));
  await conn.frame(frame => frame.type === "interaction.reply");
  await sleep(120);
  conn.send({ type: "interaction.error", interactionId: "q9", code: "expired" });
  await sleep(40);
  assert.equal(logs.lines.filter(line => /warn: .*the instance refused the answer to interaction q9: expired\./.test(line)).length, 1, logs.text());
  assert.equal(unreceipted(logs).length, 0, logs.text());
});

test("an answer that was acknowledged or refused logs nothing about its window", async t => {
  const { conn, logs } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke({ interactionId: "q9", ttlMs: 80 }));
  conn.send(invoke({ interactionId: "q10", ttlMs: 80 }));
  await conn.frame(frame => frame.interactionId === "q9");
  await conn.frame(frame => frame.interactionId === "q10");
  conn.send({ type: "interaction.result", interactionId: "q9", messageId: "m1" });
  conn.send({ type: "interaction.error", interactionId: "q10", code: "expired" });
  await sleep(120);
  conn.send({ type: "ping" });
  await conn.frame(frame => frame.type === "pong");
  assert.deepEqual(logs.lines.filter(line => /window/.test(line)), []);
});

test("stopping the worker with an unacknowledged answer logs nothing about its window", async t => {
  const { conn, bot, logs } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke({ ttlMs: 80 }));
  await conn.frame(frame => frame.type === "interaction.reply");
  await bot.close();
  await sleep(120);
  assert.doesNotMatch(logs.text(), /window/);
});

test("rate_limited is retried after retryAfterMs on the same connection, other errors are not", async t => {
  const { conn } = await session(t, { commands: { rzut: () => "roll" } });
  conn.send(invoke());
  await conn.frame(frame => frame.interactionId === "q9");
  conn.send({ type: "interaction.error", interactionId: "q9", code: "rate_limited", retryAfterMs: 40 });
  await until(() => conn.received.filter(frame => frame.type === "interaction.reply").length === 2, "the reply to be sent again");
  conn.send({ type: "interaction.error", interactionId: "q9", code: "conflict" });
  await sleep(80);
  assert.equal(conn.received.filter(frame => frame.type === "interaction.reply").length, 2);
});

test("unknown frame types, unknown fields and unreadable text are ignored", async t => {
  const { conn } = await session(t, { commands: { rzut: () => "roll" }, ready: { somethingNew: { a: 1 }, features: ["future-thing"] } });
  conn.send({ type: "future.frame", payload: [1, 2] });
  conn.sendText("not json at all");
  conn.sendText("[1,2,3]");
  conn.sendText('"text"');
  conn.send({ nothing: "typed" });
  conn.send({ ...invoke(), brandNewField: true });
  assert.equal((await conn.frame(frame => frame.type === "interaction.reply")).text, "roll");
  conn.send({ type: "ping", extra: 1 });
  await conn.frame(frame => frame.type === "pong");
});

test("an invocation is handled once even if the same id arrives twice", async t => {
  let calls = 0;
  const { conn } = await session(t, { commands: { rzut: () => `roll ${++calls}` } });
  conn.send(invoke());
  conn.send(invoke());
  await conn.frame(frame => frame.type === "interaction.reply");
  await sleep(50);
  assert.equal(calls, 1);
});

test("replies and declines the instance would refuse are not sent: they become a decline", async t => {
  const outcomes = {
    blank: () => "   \n ",
    empty: () => "",
    long: () => "x".repeat(2001),
    nothing: () => undefined,
    number: () => 5,
    control: () => decline("line\nbreak"),
    wordy: () => decline("y".repeat(201)),
    fits: () => "z".repeat(2000),
    reasonFits: () => decline("r".repeat(200)),
    big: () => "w".repeat(400)
  };
  const { conn, logs } = await session(t, { commands: outcomes, ready: { maxFrameBytes: 300 } });
  const bare = id => ({ type: "interaction.decline", interactionId: id });
  const results = {};
  for (const name of Object.keys(outcomes)) conn.send(invoke({ interactionId: name, name }));
  for (const name of Object.keys(outcomes)) results[name] = await conn.frame(frame => frame.interactionId === name);
  for (const name of ["blank", "empty", "long", "nothing", "number", "control", "wordy", "big"]) assert.deepEqual(results[name], bare(name), name);
  assert.equal(results.reasonFits.reason.length, 200);
  // 2,000 units is within the contract but over this instance's announced frame size: declined, never truncated.
  assert.deepEqual(results.fits, bare("fits"));
  assert.match(logs.text(), /not blank/);
  assert.match(logs.text(), /frame limit/);

  const roomy = await session(t, { commands: { fits: outcomes.fits } });
  roomy.conn.send(invoke({ interactionId: "fits", name: "fits" }));
  assert.equal((await roomy.conn.frame(frame => frame.interactionId === "fits")).text.length, 2000);
});

test("a reply is measured after trimming, with the instance's white space, and sent as returned", async t => {
  // `reply_text` in api/crates/server/src/bots/replies.rs trims with `trimmed`
  // (`trim_matches(char::is_whitespace)`, Unicode White_Space) and counts UTF-16 units, 1 to 2,000.
  const padded = " \n\t" + "a".repeat(2000) + "\u3000 \r\n";
  const outcomes = {
    padded: () => padded,
    over: () => " " + "a".repeat(2001) + " ",
    blankUnicode: () => "\u0085\u2028\u3000\u00a0",
    // JS trim() strips U+FEFF; White_Space does not, so the instance counts it and accepts the text.
    feffOnly: () => "\ufeff",
    feffOver: () => "\ufeff" + "b".repeat(2000) + "\ufeff",
    feffFits: () => "\ufeff" + "b".repeat(1998) + "\ufeff",
    // JS trim() leaves U+0085; White_Space has it, so the instance trims it: 2,000 units plus two of them fit.
    nelEdges: () => "\u0085" + "c".repeat(2000) + "\u0085",
    // A character outside the basic plane is two units.
    astralFits: () => "\u{1F600}".repeat(1000),
    astralOver: () => "\u{1F600}".repeat(1000) + "d"
  };
  const { conn, logs } = await session(t, { commands: outcomes });
  for (const name of Object.keys(outcomes)) conn.send(invoke({ interactionId: name, name }));
  const results = {};
  for (const name of Object.keys(outcomes)) results[name] = await conn.frame(frame => frame.interactionId === name);
  const bare = id => ({ type: "interaction.decline", interactionId: id });
  assert.equal(results.padded.type, "interaction.reply");
  assert.equal(results.padded.text, padded);
  for (const name of ["over", "blankUnicode", "astralOver", "feffOver"]) assert.deepEqual(results[name], bare(name), name);
  assert.equal(results.feffOnly.text, "\ufeff");
  assert.equal(results.feffFits.text.length, 2000);
  assert.equal(results.nelEdges.text.length, 2002);
  assert.equal(results.astralFits.text.length, 2000);
  assert.match(logs.text(), /after white space is trimmed/);
});

test("options are checked before anything is sent", async () => {
  const good = { instance: "https://stellarr.example", token: "tok", commands: {} };
  await assert.rejects(connectBot(), /options are required/);
  await assert.rejects(connectBot({ ...good, token: "" }), /token/);
  await assert.rejects(connectBot({ ...good, token: "has space" }), /token/);
  await assert.rejects(connectBot({ ...good, commands: { rzut: "not a function" } }), /commands/);
  await assert.rejects(connectBot({ ...good, manifests: "nope" }), /manifests/);
  const stopped = new AbortController();
  stopped.abort(new Error("already stopped"));
  await assert.rejects(connectBot({ ...good, signal: stopped.signal }), /already stopped/);
});
