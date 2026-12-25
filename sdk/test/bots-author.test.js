// What helps the author of a bot: why a connection fails, signals, and the instance for a bot's own tests.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createServer } from "node:net";
import test from "node:test";
import { gatewayAddress } from "../bots/address.js";
import { diagnose } from "../bots/diagnose.js";
import { connectBot, decline, escapeText, SendError, splitText } from "../bots/index.js";
import { startTestInstance } from "../bots/testing.js";
import { ready, startGateway } from "./fake-gateway.js";
import { quick, recorder, session, trying, until } from "./bot-session.js";
import { selfSigned } from "./self-signed.js";

const why = /why it could not be opened: (.*)/;
const said = async logs => {
  await until(() => why.test(logs.text()), "the cause in the log");
  return why.exec(logs.text())[1];
};

test("a connection that cannot be opened is explained, by asking again without the credential", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const answers = [
    [(_, response) => { response.writeHead(400); response.end("Not a WebSocket upgrade"); }, /reverse proxy in front of it must pass WebSocket upgrades/],
    [(_, response) => { response.writeHead(302, { Location: "https://elsewhere.example/hubs/bots" }); response.end(); }, /redirects to https:\/\/elsewhere\.example\. .*never followed/],
    [(_, response) => { response.writeHead(429, { "Retry-After": "7" }); response.end(); }, /listens again in 7 s/],
    [(_, response) => { response.writeHead(404); response.end("<h1>Not found</h1>"); }, /no bot gateway at/],
    [(_, response) => { response.writeHead(502); response.end(); }, /answers 502: the instance is starting/],
    [(_, response) => { response.end("<h1>Welcome</h1>"); }, /answers 200 where the bot gateway should be/]
  ];
  for (const [plain, expected] of answers) {
    gw.plain = plain;
    gw.plan.push(...Array(40).fill({ status: 400 }));
    const [before, from] = [gw.plainRequests, gw.upgrades.length];
    const { logs, stop } = trying(t, gw);
    assert.match(await said(logs), expected);
    await until(() => gw.upgrades.length > from + 3, "more attempts");
    stop.abort();
    assert.equal(gw.plainRequests, before + 1, "asked once, not at every attempt");
    gw.plan.length = 0;
  }
  assert.ok(gw.plainHeaders.every(headers => headers.authorization === undefined));
});

test("nothing at the address, a certificate no one trusts, and TLS where there is none are each named", async t => {
  const free = createServer();
  await new Promise(resolve => free.listen(0, "127.0.0.1", resolve));
  const { port } = free.address();
  await new Promise(resolve => free.close(resolve));
  assert.match(await said(trying(t, { origin: `http://127.0.0.1:${port}` }).logs), /nothing listens at http:\/\/127\.0\.0\.1/);

  const gw = await startGateway({ tls: selfSigned() });
  t.after(() => gw.close());
  assert.match(await said(trying(t, gw, { allowPlaintext: undefined }).logs), /not signed by an authority this machine trusts\. Pass .*`ca`/);
  assert.match(await said(trying(t, gw, { allowPlaintext: undefined, ca: selfSigned().cert }).logs), /neither the one given as `ca` nor signed by it/);

  const plain = await startGateway();
  t.after(() => plain.close());
  assert.match(await said(trying(t, { origin: plain.origin.replace("http", "https") }).logs), /does not speak TLS/);
});

test("the causes that a test cannot make are read from the runtime's codes", async () => {
  const address = gatewayAddress("https://stellarr.example");
  const failing = cause => diagnose(address, { request: async () => { throw Object.assign(new TypeError("fetch failed"), { cause }); }, timeoutMs: 100 });
  const cases = [["ENOTFOUND", /the name stellarr\.example does not resolve/], ["EAI_AGAIN", /does not resolve/], ["ETIMEDOUT", /does not answer/],
    ["CERT_HAS_EXPIRED", /has expired/], ["ERR_TLS_CERT_ALTNAME_INVALID", /for another name/], ["ECONNRESET", /could not be reached \(ECONNRESET\)/]];
  for (const [code, expected] of cases) assert.match(await failing({ code }), expected);
  assert.match(await failing({ errors: [{ code: "ECONNREFUSED" }] }), /nothing listens/, "several addresses were tried");
  assert.match(await failing(undefined), /fetch failed/);
});

test("a missing token and one copied with more than itself are told apart", async () => {
  const options = { instance: "https://stellarr.example" };
  await assert.rejects(connectBot({ ...options, token: undefined }), /`token` is missing/);
  for (const token of ["Bearer abc", "abc\n", "\u201cabc\u201d"]) await assert.rejects(connectBot({ ...options, token }), /exactly as Cockpit showed it/);
  await assert.rejects(connectBot({ ...options, token: "abc", onDestinations: "log" }), /`onDestinations` must be a function/);
  await assert.rejects(connectBot({ ...options, token: "abc", onState: "log" }), /`onState` must be a function/);
});

test("the state tells a worker that is online, trying, disabled and stopped apart, from before it has connected", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const states = [];
  gw.plan.push({ status: 502 });
  const { pending, logs } = trying(t, gw, { onState: state => { states.push(state); if (state === "disabled") throw new Error("not mine to handle"); } });
  (await gw.connection(0)).close(4403);
  const bot = await pending;
  assert.equal(bot.state, "disabled", "connectBot resolved, and not for a ready connection");
  assert.deepEqual(bot.features, []);

  const second = await gw.connection(1);
  assert.equal(bot.state, "disabled", "until the instance says otherwise");
  second.send(ready({ features: ["example.later"] }));
  await until(() => bot.state === "ready", "a ready connection");
  assert.deepEqual(bot.features, ["example.later"]);

  second.close(1012);
  await until(() => bot.state === "connecting", "the loss of it");
  assert.deepEqual(bot.features, ["example.later"], "still what is known of the instance");
  (await gw.connection(2)).close(4401);
  assert.equal(await bot.closed, 4401);
  assert.equal(bot.state, "closed");
  assert.deepEqual(states, ["disabled", "ready", "connecting", "closed"], "only changes are told");
  assert.match(logs.text(), /onState failed: Error: not mine to handle/);
});

test("a bot learns at the start whether the instance takes messages of its own", async t => {
  const { bot } = await session(t);
  assert.equal(bot.state, "ready");
  assert.deepEqual(bot.features, []);
  await bot.close();
  assert.equal(bot.state, "closed");
});

test("escapeText leaves nothing in a text that a message would format", () => {
  const cases = [
    ["fix_the_thing in *main*", "fix\\_the\\_thing in \\*main\\*"],
    ["~~old~~ ||secret|| `code` a\\b", "\\~\\~old\\~\\~ \\|\\|secret\\|\\| \\`code\\` a\\\\b"],
    ["[docs](https://example.com/a_b)", "\\[docs\\](https\\://example.com/a\\_b)"],
    ["HTTP://example.com", "HTTP\\://example.com"],
    ["ship it :rocket: at 12:30, or :x:", "ship it \\:rocket: at 12:30, or :x:"],
    ["@everyone, 1 < 2 & #7 - done.", "@everyone, 1 < 2 & #7 - done."]
  ];
  for (const [text, expected] of cases) assert.equal(escapeText(text), expected);
  assert.throws(() => escapeText(undefined), /must be a string/);
  // A backslash stays with what it escapes when a text has to be cut inside a word.
  assert.deepEqual(splitText(escapeText("ab**"), 5), ["ab\\*", "\\*"]);
  assert.deepEqual(splitText(escapeText("a\\bc"), 3), ["a\\\\", "bc"]);
});

test("stopOnSignals closes the bot on SIGTERM, before and after it has connected, and the process ends", async t => {
  const gw = await startGateway();
  t.after(() => gw.close());
  const source = `
    import { connectBot } from ${JSON.stringify(new URL("../bots/index.js", import.meta.url).href)};
    const bot = await connectBot({ instance: ${JSON.stringify(gw.origin)}, token: "tok", allowPlaintext: true, stopOnSignals: true });
    console.log("connected");
    const code = await bot.closed;
    console.log("closed " + code, process.listenerCount("SIGTERM"));
  `;
  const run = () => {
    const child = spawn(process.execPath, ["--input-type=module", "-e", source], { stdio: ["ignore", "pipe", "inherit"] });
    t.after(() => child.kill("SIGKILL"));
    const lines = [];
    child.stdout.on("data", chunk => lines.push(String(chunk)));
    return { child, out: () => lines.join(""), ended: new Promise(resolve => child.on("exit", (code, signal) => resolve([code, signal]))) };
  };

  const connected = run();
  const conn = await gw.connection(0, 10000);
  conn.send(ready());
  await until(() => connected.out().includes("connected"), "the bot to connect", 10000);
  connected.child.kill("SIGTERM");
  assert.deepEqual(await connected.ended, [0, null]);
  assert.match(connected.out(), /closed 1000 0/);
  assert.equal(conn.closedWith, 1000);

  const early = run();
  await gw.connection(1, 10000); // and never ready
  early.child.kill("SIGTERM");
  assert.deepEqual(await early.ended, [0, null]);
  assert.match(early.out(), /closed 1000 0/);
});

const manifest = {
  protocol: 1, id: "reporter", version: "1.0.0", name: "Reporter", description: "Posts and answers.", author: { name: "Example", url: "https://bot.example" },
  permissions: ["commands.respond", "messages.send"],
  commands: [{ name: "status", description: "Says how a branch is.", options: [{ name: "branch", description: "Which.", type: "string", required: true }, { name: "last", description: "How many.", type: "integer", required: false }] }]
};

test("the test instance runs a bot's commands and keeps what it posts", async t => {
  const instance = await startTestInstance({ manifest, channels: 2 });
  t.after(() => instance.close());
  const logs = recorder();
  const told = [];
  const bot = await connectBot({
    ...instance.connection, manifests: [manifest], logger: logs, internals: quick, onDestinations: list => told.push(list.length),
    commands: { status: ({ args }) => (args.branch === "gone" ? decline("No such branch.") : ` ${args.branch} is green (${args.last ?? "all"}) `) }
  });
  t.after(() => bot.close());

  assert.deepEqual(await instance.invoke("status", { branch: " main ", last: 3 }), { text: "main is green (3)" });
  assert.deepEqual(await instance.invoke("status", { branch: "gone" }), { declined: true, reason: "No such branch." });
  await assert.rejects(instance.invoke("stat"), /no command "stat"/);
  await assert.rejects(instance.invoke("status"), /needs the option "branch"/);
  await assert.rejects(instance.invoke("status", { branch: "main", last: "3" }), /takes an integer/);

  const [first, second] = instance.channelIds;
  assert.deepEqual(bot.destinations.map(place => place.channelId), [first, second]);
  const receipt = await bot.send({ channelId: first, text: "3 commits ", key: "push-7" });
  assert.deepEqual(await bot.send({ channelId: first, text: "3 commits", key: "push-7" }), receipt, "a repeat posts nothing");
  await assert.rejects(bot.send({ channelId: first, text: "4 commits", key: "push-7" }), { code: "conflict" });
  await bot.send({ channelId: second, text: "3 commits", key: "push-7" });
  assert.deepEqual(instance.messages.map(({ channelId, text }) => [channelId, text]), [[first, "3 commits"], [second, "3 commits"]]);

  instance.refuse("rate_limited", 20);
  instance.disconnect();
  await bot.send({ channelId: second, text: "5 commits" });
  assert.equal(instance.messages.length, 3);
  instance.allow([second]);
  await until(() => bot.destinations.length === 1, "the new list");
  await assert.rejects(bot.send({ installationId: instance.installationId, channelId: first, text: "more" }), SendError);
  assert.deepEqual(told, [2, 1]);
});

test("the test instance refuses a wrong token and a wrong manifest", async t => {
  const instance = await startTestInstance({ manifest });
  t.after(() => instance.close());
  const bot = await connectBot({ ...instance.connection, token: "other", logger: recorder(), commands: {} });
  assert.equal(await bot.closed, 4401);
  await assert.rejects(startTestInstance({ manifest: { ...manifest, protocol: 2 } }), /protocol: must be the integer 1/);
  await assert.rejects(startTestInstance(), /not a valid bot manifest/);
});
