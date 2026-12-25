// Messages a bot posts on its own: `bot.send`, `bot.destinations` and what an older instance makes of them.
import assert from "node:assert/strict";
import test from "node:test";
import { connectBot, SendError, splitText } from "../bots/index.js";
import { invoke, ready, startGateway } from "./fake-gateway.js";
import { quick, recorder, session, sleep, trying, until } from "./bot-session.js";

const features = ["messages.send"];
const place = (installationId, ...channelIds) => ({ installationId, channelIds });
const listed = (installations, more = false) => ({ type: "destinations.changed", installations, more });
const sends = conn => conn.received.filter(frame => frame.type === "message.send");
const answer = (frame, rest) => ({ type: rest.code ? "message.error" : "message.result", installationId: frame.installationId, channelId: frame.channelId, key: frame.key, ...rest });
const internals = { ...quick, receiptMs: 60 };

/** A bot on an instance that takes messages, which let it post in `places`. */
async function posting(t, { places = [place("n4", "c8")], ...options } = {}) {
  const gw = await startGateway();
  t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, logger: logs, internals: { ...quick, receiptMs: 3000 }, ...options });
  const conn = await gw.connection(0);
  conn.send(ready({ features }));
  conn.send(listed(places));
  const bot = await pending;
  t.after(() => bot.close());
  return { gw, conn, bot, logs };
}

/** The `at`th message on the connection, once it is there. */
async function sent(conn, at = 0) {
  await until(() => sends(conn).length > at, `message ${at}`);
  return sends(conn)[at];
}

const refusal = async (promise, code) => {
  const error = await promise.then(() => assert.fail("it was sent"), found => found);
  assert.ok(error instanceof SendError, String(error));
  assert.equal(error.code, code, error.message);
  return error;
};

test("a message goes out trimmed, with its key, and resolves with the receipt", async t => {
  const { conn, bot, logs } = await posting(t);
  const pending = bot.send({ installationId: "n4", channelId: "c8", text: "  build 12 passed\n", key: "build-12" });
  const frame = await sent(conn);
  assert.deepEqual(frame, { type: "message.send", installationId: "n4", channelId: "c8", key: "build-12", text: "build 12 passed" });
  conn.send(answer(frame, { messageId: "m1" }));
  assert.deepEqual(await pending, { messageId: "m1", installationId: "n4", channelId: "c8", key: "build-12" });
  assert.equal(logs.text(), "", "a message that went well is nothing to log");
});

test("connectBot resolves once the whole list is known, and onDestinations can use the bot", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const told = [];
  let bot;
  const pending = connectBot({
    instance: gw.origin, token: "tok", allowPlaintext: true, logger: recorder(), internals: quick,
    onDestinations: list => told.push([list, bot.destinations])
  });
  let resolved = false;
  pending.then(() => { resolved = true; });
  const conn = await gw.connection(0);
  conn.send(ready({ features }));
  conn.send(listed([place("n4", "c8", "c9")], true));
  await sleep(40);
  assert.equal(resolved, false, "more of the list is to come");
  conn.send(listed([place("n5", "c1")]));
  bot = await pending;
  t.after(() => bot.close());
  const all = [["n4", "c8"], ["n4", "c9"], ["n5", "c1"]].map(([installationId, channelId]) => ({ installationId, channelId }));
  assert.deepEqual(bot.destinations, all);
  await until(() => told.length === 1, "the first list");
  assert.deepEqual(told[0], [all, all]);

  // Later frames say what changed, whole for the installations they name.
  conn.send(listed([place("n4", "c9")]));
  conn.send(listed([place("n5")]));
  await until(() => told.length === 3, "both changes");
  assert.deepEqual(bot.destinations, [{ installationId: "n4", channelId: "c9" }]);

  // The list after a reconnection is whole again; the same one is no news, a shorter one is.
  conn.drop();
  const second = await gw.connection(1);
  second.send(ready({ features }));
  second.send(listed([place("n4", "c9")]));
  await sleep(40);
  assert.equal(told.length, 3);
  second.drop();
  const third = await gw.connection(2);
  assert.equal(bot.destinations.length, 1, "what is known stands while there is no connection");
  third.send(ready({ features }));
  third.send(listed([]));
  await until(() => told.length === 4, "the shorter list");
  assert.deepEqual(bot.destinations, []);
});

test("an onDestinations that fails is logged and stops nothing", async t => {
  const { conn, bot, logs } = await posting(t, { onDestinations: async () => { throw new Error("no such file"); } });
  await until(() => /onDestinations failed: Error: no such file/.test(logs.text()), "the failure in the log");
  const pending = bot.send({ channelId: "c8", text: "still here" });
  conn.send(answer(await sent(conn), { messageId: "m1" }));
  await pending;
});

test("messages of one installation go one at a time in the order of the calls, and do not hold up another's", async t => {
  const { conn, bot } = await posting(t, { places: [place("n4", "c8"), place("n5", "c1")] });
  const first = bot.send({ channelId: "c8", text: "one", key: "1" });
  const second = bot.send({ channelId: "c8", text: "two", key: "2" });
  const other = bot.send({ channelId: "c1", text: "three", key: "3" });
  await sent(conn, 1);
  await sleep(30);
  assert.deepEqual(sends(conn).map(frame => [frame.installationId, frame.text]), [["n4", "one"], ["n5", "three"]]);
  conn.send(answer(sends(conn)[1], { messageId: "m3" }));
  assert.equal((await other).messageId, "m3");
  conn.send(answer(sends(conn)[0], { messageId: "m1" }));
  await first;
  conn.send(answer(await sent(conn, 2), { messageId: "m2" }));
  assert.equal((await second).messageId, "m2");
});

test("a message whose receipt was lost with the connection goes out again, the same, on the next", async t => {
  const { gw, conn, bot } = await posting(t);
  const pending = bot.send({ channelId: "c8", text: "3 commits" });
  const frame = await sent(conn);
  assert.match(frame.key, /^[0-9a-f-]{36}$/, "a key of the SDK's own");
  conn.drop();
  const waiting = bot.send({ channelId: "c8", text: "4 commits", key: "4" });
  const next = await gw.connection(1);
  await sleep(20);
  assert.equal(sends(next).length, 0, "nothing goes out before ready");
  next.send(ready({ features }));
  next.send(listed([place("n4", "c8")]));
  assert.deepEqual(await sent(next), frame);
  next.send(answer(frame, { messageId: "m1" }));
  assert.equal((await pending).messageId, "m1");
  next.send(answer(await sent(next, 1), { messageId: "m2" }));
  assert.equal((await waiting).messageId, "m2");
});

test("a refusal after an attempt without an answer says that the message may be there", async t => {
  const { gw, conn, bot } = await posting(t);
  const pending = bot.send({ channelId: "c8", text: "3 commits" });
  await sent(conn);
  conn.drop();
  const next = await gw.connection(1);
  next.send(ready({ features }));
  next.send(listed([]));
  next.send(answer(await sent(next), { code: "channel_not_allowed" }));
  const error = await refusal(pending, "channel_not_allowed");
  assert.equal(error.uncertain, true);
  assert.match(error.message, /may be there/);
});

test("a message the instance says nothing about is sent again with its key", async t => {
  const { conn, bot } = await posting(t, { internals });
  const pending = bot.send({ channelId: "c8", text: "hello" });
  const second = await sent(conn, 1);
  assert.deepEqual(second, sends(conn)[0]);
  conn.send(answer(second, { messageId: "m1" }));
  conn.send(answer(second, { messageId: "m1" })); // the late answer to the first attempt
  assert.equal((await pending).messageId, "m1");
  await sleep(100);
  assert.equal(sends(conn).length, 2, "the receipt ended it");
});

test("the rate limit is waited out inside timeoutMs, and refuses with how long to wait past it", async t => {
  const { conn, bot } = await posting(t);
  const first = bot.send({ channelId: "c8", text: "one", key: "1", timeoutMs: 1000 });
  const second = bot.send({ channelId: "c8", text: "two", key: "2", timeoutMs: 1000 });
  conn.send(answer(await sent(conn), { code: "rate_limited", retryAfterMs: 60 }));
  const at = Date.now();
  const again = await sent(conn, 1);
  assert.ok(Date.now() - at >= 50, "it waited");
  assert.equal(again.key, "1", "the order stays");
  conn.send(answer(again, { messageId: "m1" }));
  await first;
  conn.send(answer(await sent(conn, 2), { code: "rate_limited", retryAfterMs: 5000 }));
  const error = await refusal(second, "rate_limited");
  assert.deepEqual([error.retryAfterMs, error.uncertain, error.key], [5000, false, "2"]);
});

test("every other code of the instance refuses at once, a later one included, and the next message goes on", async t => {
  const { conn, bot } = await posting(t);
  const codes = ["unknown_installation", "not_permitted", "channel_not_allowed", "conflict", "invalid_message", "out_of_paper"];
  for (const [at, code] of codes.entries()) {
    const pending = bot.send({ channelId: "c8", text: "hello", key: `k${at}` });
    conn.send(answer(await sent(conn, at), { code }));
    const error = await refusal(pending, code);
    assert.deepEqual([error.name, error.key, error.uncertain, error.retryAfterMs], ["SendError", `k${at}`, false, undefined]);
    assert.ok(error.message.startsWith("bot.send: ") && error.message.endsWith(`(${code}).`), error.message);
  }
});

test("a message without a receipt in time is given up, and says whether it may be there", async t => {
  const { conn, bot, gw } = await posting(t);
  const error = await refusal(bot.send({ channelId: "c8", text: "one", timeoutMs: 40 }), "timeout");
  assert.equal(error.uncertain, true);
  // Its receipt, come too late, is not taken for the next message's.
  const next = bot.send({ channelId: "c8", text: "two", key: "2" });
  const [first, second] = [await sent(conn), await sent(conn, 1)];
  conn.send(answer(first, { messageId: "late" }));
  conn.send(answer(second, { messageId: "m2" }));
  assert.equal((await next).messageId, "m2");
  // One that never went out is known not to be there.
  gw.plan.push(...Array(20).fill({ status: 503 }));
  conn.drop();
  await until(() => gw.upgrades.length > 1, "the loss to be noticed");
  const unsent = await refusal(bot.send({ channelId: "c8", text: "three", timeoutMs: 40 }), "timeout");
  assert.equal(unsent.uncertain, false);
});

test("an instance from before messages: send is unsupported, nothing goes out, and commands work as they did", async t => {
  const manifest = { protocol: 1, id: "both", version: "1.0.0", name: "Both", description: "Does both.", author: { name: "Example", url: "https://bot.example" }, permissions: ["commands.respond", "messages.send"], commands: [{ name: "rzut", description: "Rolls.", options: [] }] };
  const told = [];
  const { gw, conn, bot, logs } = await session(t, { commands: { rzut: () => "7" }, manifests: [manifest], onDestinations: list => told.push(list) });
  assert.deepEqual(bot.destinations, []);
  assert.match(logs.text(), /older than messages a bot sends on its own/);
  const error = await refusal(bot.send({ installationId: "n4", channelId: "c8", text: "hello" }), "unsupported");
  assert.equal(error.uncertain, false);
  conn.send(invoke());
  assert.equal((await conn.frame(frame => frame.type === "interaction.reply")).text, "7");
  assert.deepEqual(sends(conn), []);
  assert.deepEqual(told, []);

  // The instance is updated: the next connection takes them.
  conn.drop();
  const next = await gw.connection(1);
  const waiting = bot.send({ channelId: "c8", text: "hello" });
  next.send(ready({ features }));
  next.send(listed([place("n4", "c8")]));
  next.send(answer(await sent(next), { messageId: "m1" }));
  assert.equal((await waiting).installationId, "n4", "a channel is looked up once the list is there");
  assert.equal(told.length, 1);
});

test("an instance that went back to an older version refuses what waits", async t => {
  const { gw, conn, bot } = await posting(t);
  const pending = [bot.send({ channelId: "c8", text: "one" }), bot.send({ channelId: "c8", text: "two" })];
  const refused = Promise.all(pending.map(promise => refusal(promise, "unsupported")));
  await sent(conn);
  conn.drop();
  const next = await gw.connection(1);
  next.send(ready());
  const errors = await refused;
  assert.deepEqual(errors.map(error => error.uncertain), [true, false]);
  assert.deepEqual([sends(next), bot.destinations], [[], []]);
});

test("closing the bot refuses what waits and what comes after", async t => {
  const { conn, bot } = await posting(t);
  const pending = refusal(bot.send({ channelId: "c8", text: "one" }), "closed");
  await sent(conn);
  await bot.close();
  assert.equal((await pending).uncertain, true);
  assert.equal((await refusal(bot.send({ channelId: "c8", text: "two" }), "closed")).uncertain, false);
});

test("a send without an installation finds it by the channel, also before the first list", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, logger: recorder(), internals: quick });
  (await gw.connection(0)).close(4403, "disabled");
  const bot = await pending;
  t.after(() => bot.close());
  const known = bot.send({ channelId: "c1", text: "hello" });
  const unknown = refusal(bot.send({ channelId: "c7", text: "hello" }), "channel_not_allowed");
  const conn = await gw.connection(1);
  conn.send(ready({ features }));
  conn.send(listed([place("n4", "c8"), place("n5", "c1")]));
  await unknown;
  const frame = await sent(conn);
  assert.deepEqual([frame.installationId, frame.channelId], ["n5", "c1"]);
  conn.send(answer(frame, { messageId: "m1" }));
  await known;
  assert.equal(sends(conn).length, 1);
});

test("what breaks a rule is refused with the rule and never sent", async t => {
  const { conn, bot } = await posting(t);
  const good = { channelId: "c8", text: "hello" };
  const cases = [
    [undefined, /channelId/], [{ ...good, channelId: "" }, /channelId/], [{ ...good, installationId: 5 }, /installationId/],
    [{ channelId: "c8" }, /`text` must be a string, found undefined/], [{ ...good, text: " \u0085\n" }, /blank/],
    [{ ...good, text: "a".repeat(2001) }, /found 2001; splitText/],
    [{ ...good, key: "two words" }, /key/], [{ ...good, key: "k".repeat(65) }, /key/], [{ ...good, key: "é" }, /key/], [{ ...good, key: 7 }, /key/],
    [{ ...good, timeoutMs: 0 }, /timeoutMs/], [{ ...good, timeoutMs: Infinity }, /timeoutMs/]
  ];
  for (const [options, rule] of cases) assert.match((await refusal(bot.send(options), "invalid_message")).message, rule);
  assert.deepEqual(sends(conn), []);
  // Half of a character would make the frame unreadable and cost the bot its connection.
  const pending = bot.send({ ...good, text: "cut \u{1f3b2}".slice(0, -1) });
  const frame = await sent(conn);
  assert.equal(frame.text, "cut \ufffd");
  conn.send(answer(frame, { messageId: "m1" }));
  await pending;
});

test("a reply cut in the middle of a character is repaired too", async t => {
  const { conn } = await session(t, { commands: { rzut: () => "cut \u{1f3b2}".slice(0, -1) } });
  conn.send(invoke());
  const reply = await conn.frame(frame => frame.type === "interaction.reply");
  assert.equal(reply.text, "cut \ufffd");
});

test("a bot that only posts needs no commands, and one that declares some needs their handlers", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const manifest = { protocol: 1, id: "reporter", version: "1.0.0", name: "Reporter", description: "Posts.", author: { name: "Example", url: "https://bot.example" }, permissions: ["messages.send"], commands: [] };
  const { pending } = trying(t, gw, { commands: undefined, manifests: [manifest] });
  const conn = await gw.connection(0);
  conn.send(ready({ features }));
  conn.send(listed([]));
  assert.deepEqual((await pending).destinations, []);
  const answers = { ...manifest, permissions: ["commands.respond"], commands: [{ name: "rzut", description: "Rolls.", options: [] }] };
  await assert.rejects(connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, manifests: [answers] }), /no handler for the declared command "rzut"/);
});

test("splitText cuts at line ends, then at spaces, and never inside a character", () => {
  assert.deepEqual(splitText("  short \n"), ["short"]);
  assert.deepEqual(splitText(" \n "), []);
  assert.deepEqual(splitText("aaaa\nbbbb\ncccc", 10), ["aaaa\nbbbb", "cccc"]);
  assert.deepEqual(splitText("aaaa\nbbbb\ncccc", 9), ["aaaa\nbbbb", "cccc"], "a line that fits exactly stays whole");
  assert.deepEqual(splitText("a\nbbb bbb bbb", 9), ["a\nbbb bbb", "bbb"], "a line end that leaves a part nearly empty is not one");
  assert.deepEqual(splitText("aaaaaaa", 3), ["aaa", "aaa", "a"]);
  const family = "\u{1f469}\u200d\u{1f467}"; // one character of five units
  assert.deepEqual(splitText("ab" + family + "c", 6), ["ab", family + "c"]);
  assert.deepEqual(splitText("\u{1f3b2}\u{1f3b2}", 3), ["\u{1f3b2}", "\u{1f3b2}"]);
  const long = splitText(("word ".repeat(30) + "\n").repeat(60));
  assert.ok(long.length > 4 && long.every(part => part.length >= 1 && part.length <= 2000));
  assert.equal(long.join(" ").split(/\s+/).length, 1800, "no word is lost");
  assert.equal(splitText("\u{1f3b2}".repeat(3000)).join(""), "\u{1f3b2}".repeat(3000));
  for (const [text, limit] of [[5, 10], ["a", 0], ["a", 1.5]]) assert.throws(() => splitText(text, limit), TypeError);
});
