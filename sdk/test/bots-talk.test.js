// Bots that people talk to: `onCall`, what a handler reads while it answers, and the test instance people talk in.
import assert from "node:assert/strict";
import test from "node:test";
import { connectBot, decline, ReadError } from "../bots/index.js";
import { names } from "../bots/testing-chat.js";
import { startTestInstance } from "../bots/testing.js";
import { invoke, startGateway } from "./fake-gateway.js";
import { quick, recorder, session, sleep, until } from "./bot-session.js";
import { selfSigned } from "./self-signed.js";

const talks = { ready: { features: ["conversations"], maxFrameBytes: 655360 } };
const calling = (overrides = {}) => ({
  type: "message.invoke", interactionId: "q9", installationId: "n4", serverId: "s2", channelId: "c8", messageId: "m4", trigger: "mention",
  actorId: "u3", manifestVersion: "1.0.0", expiresAt: new Date(Date.now() + 300000).toISOString(), ttlMs: 300000, ...overrides
});
const message = (id, text, more = {}) => ({
  id, author: { id: "u3", kind: "member", name: "Ada", handle: "ada" }, text, createdAt: "2026-12-25T12:00:00Z", editedAt: null, replyTo: null, attachments: [], ...more
});
const page = (messages, more = {}) => ({ messages, more: false, repliedTo: null, channel: { name: "general" }, server: { name: "Example" }, ...more });
const json = (response, body, status = 200, headers = {}) => { response.writeHead(status, { "Content-Type": "application/json", ...headers }); response.end(JSON.stringify(body)); };
const answerOf = (conn, id = "q9") => conn.frame(frame => frame.interactionId === id);

test("a call gives the handler the frame, the history oldest first and the files, and the answer goes back", async t => {
  const picture = { id: "f1", name: "board.png", type: "image/png", size: 4, width: 2, height: 2 };
  let seen;
  const { gw, conn, bot } = await session(t, {
    ...talks,
    onCall: async call => {
      assert.deepEqual([call.message, call.repliedTo], [null, null], "nothing is read before it is asked for");
      const first = await call.history({ limit: 2 });
      const second = await call.history({ limit: 2, before: first.messages[0].id });
      seen = { call, first, second, file: await call.attachment(call.message.attachments[0], { preview: true }), whole: await call.attachment("f1") };
      return "A **board**.";
    }
  });
  const asked = [];
  gw.plain = (request, response) => {
    asked.push([request.url, request.headers.authorization]);
    const url = new URL(request.url, "http://localhost");
    if (url.pathname.endsWith("/f1")) { response.writeHead(200, { "Content-Type": url.search ? "image/webp" : "image/png" }); response.end(url.search ? "tiny" : "full"); return; }
    json(response, url.searchParams.has("before") ? page([message("m1", "one")]) : page([message("m4", "@helium?", { replyTo: "m2", attachments: [picture] }), message("m3", "three")], { more: true, repliedTo: message("m2", "two") }));
  };
  assert.deepEqual(bot.features, ["conversations"]);

  conn.send(calling());

  assert.deepEqual(await answerOf(conn), { type: "interaction.reply", interactionId: "q9", text: "A **board**." });
  const { type, ...fields } = calling({ expiresAt: seen.call.expiresAt });
  for (const [name, value] of Object.entries(fields)) assert.equal(seen.call[name], value, name);
  assert.equal(seen.call.type, undefined);
  assert.deepEqual(seen.first.messages.map(item => item.text), ["three", "@helium?"]);
  assert.deepEqual([seen.first.more, seen.first.channel, seen.first.server], [true, { name: "general" }, { name: "Example" }]);
  assert.deepEqual(seen.second.messages.map(item => item.text), ["one"]);
  assert.deepEqual([seen.call.message.id, seen.call.repliedTo.text], ["m4", "two"], "the second page changes neither");
  assert.deepEqual([String(seen.file.bytes), seen.file.type], ["tiny", "image/webp"]);
  assert.deepEqual([String(seen.whole.bytes), seen.whole.type], ["full", "image/png"]);
  const base = "/api/bot/interactions/q9/";
  assert.deepEqual(asked.map(([url]) => url), [`${base}messages?limit=2`, `${base}messages?limit=2&before=m3`, `${base}attachments/f1?preview=1`, `${base}attachments/f1`]);
  assert.ok(asked.every(([, credential]) => credential === "Bearer tok"));
});

test("a handler that throws, declines or returns nothing ends the call, and a bot without onCall declines at once", async t => {
  const outcomes = { a: () => { throw new Error("out of words"); }, b: () => decline("Not now."), c: () => undefined };
  const { conn, logs } = await session(t, { ...talks, onCall: call => outcomes[call.interactionId]() });
  for (const id of ["a", "b", "c"]) conn.send(calling({ interactionId: id }));
  assert.deepEqual(await answerOf(conn, "a"), { type: "interaction.decline", interactionId: "a" });
  assert.deepEqual(await answerOf(conn, "b"), { type: "interaction.decline", interactionId: "b", reason: "Not now." });
  assert.deepEqual(await answerOf(conn, "c"), { type: "interaction.decline", interactionId: "c" });
  assert.match(logs.text(), /the handler of "onCall" threw \(interaction a\); declined: Error: out of words/);

  const without = await session(t, talks);
  without.conn.send(calling());
  assert.equal((await answerOf(without.conn)).type, "interaction.decline");
  assert.match(without.logs.text(), /a message called the bot, and there is no `onCall`/);
});

test("an answer may be as long as a member's message, a command's reply may not, and one the instance cannot take is declined", async t => {
  const long = "a".repeat(20000);
  const { conn, logs } = await session(t, { ...talks, commands: { rzut: () => long }, onCall: call => (call.interactionId === "over" ? "a".repeat(100001) : long) });
  conn.send(calling());
  conn.send(calling({ interactionId: "over" }));
  conn.send(invoke({ interactionId: "command" }));
  assert.equal((await answerOf(conn)).text, long);
  assert.equal((await answerOf(conn, "over")).type, "interaction.decline");
  assert.equal((await answerOf(conn, "command")).type, "interaction.decline");
  assert.match(logs.text(), /the reply of "onCall" must be 1 to 100000 .*the reply of "rzut" must be 1 to 2000/s);

  const from = conn.received.length;
  conn.send({ type: "interaction.error", interactionId: "q9", code: "invalid_reply" });
  assert.deepEqual(await conn.frame(frame => frame.interactionId === "q9", { from }), { type: "interaction.decline", interactionId: "q9" }, "nobody waits for five minutes");
});

test("a private message is a call with a conversation and no channel, and an answer newer than it does not hide it", async t => {
  let seen;
  const { gw, conn } = await session(t, { ...talks, onCall: async call => { seen = { call, page: await call.history({ limit: 1 }) }; return "Yes."; } });
  gw.plain = (_, response) => json(response, page([message("m5", "an answer", { author: { id: "u9", kind: "self", name: "Helium", handle: "helium" } }), message("m4", "and?")], { channel: null }));
  conn.send(calling({ trigger: "direct", channelId: null, conversationId: "c5" }));
  assert.deepEqual(await answerOf(conn), { type: "interaction.reply", interactionId: "q9", text: "Yes." });
  assert.deepEqual([seen.call.trigger, seen.call.channelId, seen.call.conversationId, seen.call.serverId], ["direct", null, "c5", "s2"]);
  assert.deepEqual([seen.call.message.text, seen.page.channel, seen.page.messages.length], ["and?", null, 2]);
});

test("a command reads the same way, and reads nothing on an instance from before that", async t => {
  const read = async ({ history }) => { try { return (await history()).messages[0].text; } catch (error) { return `${error.name} ${error.code}`; } };
  const { gw, conn } = await session(t, { ...talks, commands: { rzut: read } });
  gw.plain = (_, response) => json(response, page([message("m1", "one")]));
  conn.send(invoke());
  assert.equal((await answerOf(conn)).text, "one");
  gw.plain = (_, response) => json(response, { status: 403, code: "not_permitted" }, 403);
  conn.send(invoke({ interactionId: "q10" }));
  assert.equal((await answerOf(conn, "q10")).text, "ReadError not_permitted");

  const old = await session(t, { ready: { features: [] }, commands: { rzut: read }, onCall: () => "never" });
  assert.equal(old.logs.lines.filter(line => /older than bots people can talk to/.test(line)).length, 1, old.logs.text());
  old.conn.send(invoke());
  assert.equal((await answerOf(old.conn)).text, "ReadError unsupported");
  assert.equal(old.gw.plainRequests, 0, "nothing is asked of it");
  const quiet = await session(t, { ready: { features: [] }, commands: { rzut: read } });
  assert.doesNotMatch(quiet.logs.text(), /people can talk to/, "a bot nobody calls has nothing to be told");
});

test("a read that is refused says why, and one that finds the interaction over aborts the signal", async t => {
  const outcomes = [];
  const { gw, conn } = await session(t, {
    ...talks,
    onCall: async call => {
      for (const read of [() => call.history(), () => call.attachment("f1")]) await assert.rejects(read(), error => { outcomes.push([error.name, error.code]); return error instanceof ReadError; });
      return String(call.signal.aborted);
    }
  });
  const cases = [
    [response => json(response, { status: 410, code: "interaction_ended" }, 410), "interaction_ended", "true"],
    [response => json(response, { status: 413, code: "attachment_limit" }, 413), "attachment_limit", "false"],
    [response => json(response, { status: 404 }, 404), "not_found", "false"],
    [response => json(response, { status: 401 }, 401), "unauthorized", "false"],
    [response => { response.writeHead(302, { Location: "https://elsewhere.example/" }); response.end(); }, "failed", "false"],
    [response => { response.writeHead(502); response.end("<h1>Bad gateway</h1>"); }, "failed", "false"],
    [response => response.destroy(), "failed", "false"]
  ];
  for (const [at, [plain, code, aborted]] of cases.entries()) {
    gw.plain = (_, response) => plain(response);
    conn.send(calling({ interactionId: `q${at}` }));
    assert.equal((await answerOf(conn, `q${at}`)).text, aborted, code);
    assert.deepEqual(outcomes.splice(0), [["ReadError", code], ["ReadError", code]]);
  }
});

test("wrong options are refused before anything is asked", async t => {
  const refused = [];
  const { gw, conn } = await session(t, {
    ...talks,
    onCall: async call => {
      for (const read of [() => call.history({ limit: 0 }), () => call.history({ limit: 101 }), () => call.history({ before: 7 }), () => call.attachment(undefined)])
        await assert.rejects(read(), error => { refused.push(error.code); return true; });
      return "ok";
    }
  });
  conn.send(calling());
  await answerOf(conn);
  assert.deepEqual(refused, Array(4).fill("invalid_request"));
  assert.equal(gw.plainRequests, 0);
});

test("a rate limit is waited for while the window lasts, and not past it", async t => {
  const { gw, conn } = await session(t, { ...talks, onCall: async call => { try { return (await call.history()).messages[0].text; } catch (error) { return `${error.code} ${error.retryAfterMs}`; } } });
  let limited = 1;
  gw.plain = (_, response) => (limited-- > 0 ? json(response, { status: 429, code: "rate_limited" }, 429, { "Retry-After": "1" }) : json(response, page([message("m4", "at last")])));
  const started = performance.now();
  conn.send(calling());
  assert.equal((await answerOf(conn)).text, "at last");
  assert.ok(performance.now() - started >= 950);
  limited = 1;
  conn.send(calling({ interactionId: "short", ttlMs: 900 }));
  assert.equal((await answerOf(conn, "short")).text, "rate_limited 1000");
});

test("the signal aborts at the end of the window and when the bot is closed, and not once the handler is done", async t => {
  const reasons = [];
  const { bot, conn } = await session(t, {
    ...talks,
    onCall: call => {
      if (call.interactionId === "done") { call.signal.addEventListener("abort", () => reasons.push("done")); return "ok"; }
      return new Promise((_, reject) => call.signal.addEventListener("abort", () => { reasons.push(`${call.interactionId} ${call.signal.reason.code}`); reject(call.signal.reason); }));
    }
  });
  conn.send(calling({ interactionId: "done", ttlMs: 60 }));
  conn.send(calling({ interactionId: "late", ttlMs: 60 }));
  await until(() => reasons.length === 1, "the end of the window");
  await sleep(50);
  conn.send(calling({ interactionId: "open" }));
  conn.send({ type: "ping" });
  await conn.frame(frame => frame.type === "pong");
  await bot.close();
  assert.deepEqual(reasons, ["late interaction_ended", "open closed"]);
});

test("the credential goes to the instance's own origin, over the same certificate as the connection", async t => {
  const tls = selfSigned();
  const gw = await startGateway({ tls });
  t.after(() => gw.close());
  gw.plain = (_, response) => json(response, page([message("m4", "over TLS")]));
  const { conn } = await session(t, { ...talks, gateway: gw, allowPlaintext: undefined, ca: tls.cert, onCall: async call => (await call.history()).messages[0].text });
  conn.send(calling());
  assert.equal((await answerOf(conn)).text, "over TLS");
  assert.equal(gw.plainHeaders[0].authorization, "Bearer tok");
});

const manifest = (permissions, commands = []) => ({
  protocol: 1, id: "helium", version: "1.0.0", name: "Helium", description: "Answers questions.", author: { name: "Example", url: "https://bot.example" }, permissions, commands
});

test("a manifest that asks to be called needs an onCall, before anything is connected", async () => {
  const options = { instance: "https://stellarr.example", token: "tok", manifests: [manifest(["mentions.respond"])] };
  await assert.rejects(connectBot(options), /asks for "mentions\.respond", and there is no `onCall`/);
  await assert.rejects(connectBot({ ...options, manifests: [manifest(["direct.respond"])] }), /asks for "direct\.respond", and there is no `onCall`/);
  await assert.rejects(connectBot({ ...options, onCall: "hello" }), /`onCall` must be a function/);
});

test("the test instance lets a bot's tests talk to it", async t => {
  const status = { name: "status", description: "Says how it is.", options: [] };
  const instance = await startTestInstance({ manifest: manifest(["mentions.respond", "history.read", "commands.respond"], [status]) });
  t.after(() => instance.close());
  const read = async context => (await context.history()).messages.map(({ author, text }) => `${author.name}: ${text}`).join(" / ");
  const bot = await connectBot({
    ...instance.connection, logger: recorder(), internals: quick, commands: { status: read },
    onCall: async call => {
      const said = await read(call);
      if (/secret/.test(call.message.text)) return decline("I will not say.");
      const [file] = call.message.attachments;
      return file ? `${file.name} is ${String((await call.attachment(file)).bytes)}` : `${call.trigger} by ${call.message.author.handle}: ${said}`;
    }
  });
  t.after(() => bot.close());

  assert.equal(await instance.say({ text: "Hello all" }), null, "nobody called it");
  const answer = await instance.say({ text: "@Helium, what was said?", author: "Ben" });
  assert.equal(answer.text, "mention by ben: Ada: Hello all / Ben: @Helium, what was said?");
  const again = await instance.say({ text: "and now?", replyTo: answer.messageId });
  assert.match(again.text, /^reply by ada: .* \/ Helium: mention by ben.* \/ Ada: and now\?$/);
  assert.deepEqual(await instance.say({ text: "@helium the secret?" }), { declined: true, reason: "I will not say." });
  assert.equal((await instance.say({ text: "@helium", attachments: [{ name: "a.txt", type: "text/plain", bytes: Buffer.from("text") }] })).text, "a.txt is text");
  assert.match((await instance.invoke("status")).text, /a\.txt is text$/);
  assert.deepEqual(instance.transcript.slice(0, 3).map(({ author, replyTo }) => [author, replyTo]), [["Ada", null], ["Ben", null], ["Helium", instance.transcript[1].messageId]]);
  await assert.rejects(instance.say({ text: "x", replyTo: "nothing" }), /`replyTo` must be/);
  await assert.rejects(instance.say({}), /a `text` or `attachments`/);
});

test("without history.read the test instance shows the calling message and the one it replies to, and nothing after the end", async t => {
  const instance = await startTestInstance({ manifest: manifest(["mentions.respond"]) });
  t.after(() => instance.close());
  let last;
  const bot = await connectBot({ ...instance.connection, logger: recorder(), internals: quick, onCall: async call => { last = call; return (await call.history()).messages.map(item => item.text).join(" / "); } });
  t.after(() => bot.close());
  await instance.say({ text: "one" });
  const first = await instance.say({ text: "@helium two" });
  assert.equal(first.text, "@helium two");
  assert.equal((await instance.say({ text: "three", replyTo: first.messageId })).text, "@helium two / three");
  await assert.rejects(last.history(), { code: "interaction_ended" });
});

test("a member writes to the bot of the test instance in private, and nobody else's words are in it", async t => {
  const instance = await startTestInstance({ manifest: manifest(["direct.respond", "mentions.respond"]) });
  t.after(() => instance.close());
  const calls = [];
  let hold = Promise.resolve();
  const bot = await connectBot({
    ...instance.connection, logger: recorder(), internals: quick,
    onCall: async call => {
      const { messages, channel } = await call.history({ limit: calls.length ? 1 : 50 });
      calls.push({ call, channel, texts: messages.map(({ author, text }) => `${author.name}: ${text}`), text: call.message.text });
      await hold;
      return `to ${call.message.text}`;
    }
  });
  t.after(() => bot.close());

  await instance.say({ text: "in the channel" });
  assert.equal((await instance.say({ text: "one", direct: true })).text, "to one");
  let release;
  hold = new Promise(resolve => { release = resolve; });
  const second = instance.say({ text: "two", direct: true });
  await until(() => calls.length === 2, "the second call");
  const later = [instance.say({ text: "three", direct: true }), instance.say({ text: "four", direct: true })];
  await sleep(30);
  assert.equal(calls.length, 2, "one call of a conversation at a time");
  release();
  assert.equal((await second).text, "to two");
  assert.deepEqual((await Promise.all(later)).map(answer => answer.text), ["to four", "to four"], "what was said meanwhile is one call");
  assert.equal((await instance.say({ text: "hi", author: "Ben", direct: true })).text, "to hi");

  assert.deepEqual(calls.map(({ texts }) => texts), [
    ["Ada: one"],
    ["Ada: two"],
    ["Ada: four", "Helium: to two"],
    ["Ben: hi"]
  ]);
  const [first, , , ben] = calls.map(({ call }) => call);
  assert.deepEqual([first.trigger, first.channelId, calls[0].channel], ["direct", null, null]);
  assert.notEqual(first.conversationId, ben.conversationId);
  assert.notEqual(first.actorId, ben.actorId);
  assert.deepEqual(instance.transcript.map(({ text }) => text), ["in the channel"]);

  await assert.rejects(instance.say({ text: "x", direct: true, replyTo: "m" }), /a private message has no `replyTo`/);
  const other = await startTestInstance({ manifest: manifest(["mentions.respond"]) });
  t.after(() => other.close());
  await assert.rejects(other.say({ text: "x", direct: true }), /the manifest does not ask for "direct\.respond"/);
});

test("whom a message names", () => {
  for (const text of ["@helium", "hey @Helium.", "(@helium)", "@helium, hi", "*@helium*"]) assert.ok(names(text, "helium"), text);
  for (const text of ["helium", "`@helium`", "```\n@helium\n```", "me@helium", "@helium-2", "@heliums", "https://chat.example/@helium"]) assert.ok(!names(text, "helium"), text);
});
