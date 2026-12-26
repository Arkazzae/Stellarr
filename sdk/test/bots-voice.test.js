// Bots that play in a voice channel: the reader of Ogg Opus, a session and its two connections, and the test
// instance whose clock the test drives.
import assert from "node:assert/strict";
import { createReadStream } from "node:fs";
import { readFile } from "node:fs/promises";
import test from "node:test";
import { connectBot, VoiceError } from "../bots/index.js";
import { OggReader, packetFault } from "../bots/opus.js";
import { startTestInstance } from "../bots/testing.js";
import { invoke, ready } from "./fake-gateway.js";
import { quick, recorder, session, sleep, until } from "./bot-session.js";

const tone = new URL("./fixtures/tone.ogg", import.meta.url); // one second, 51 packets, written by FFmpeg
const plays = { features: ["voice.play"] };

// --- sound ------------------------------------------------------------------------------

/** A packet of one stereo frame of 20 ms that says which one it is. */
const packet = (number, size = 20) => { const bytes = Buffer.alloc(size, 7); bytes[0] = 0xfc; bytes.writeUInt32BE(number, 1); return bytes; };
const packets = (count, from = 0) => Array.from({ length: count }, (_, at) => packet(from + at));
const numbers = list => list.map(bytes => Buffer.from(bytes).readUInt32BE(1));

function crc(bytes) {
  let value = 0;
  for (const byte of bytes) {
    value ^= byte << 24;
    for (let bit = 0; bit < 8; bit++) value = value < 0 ? (value << 1) ^ 0x04c11db7 : value << 1;
  }
  return value >>> 0;
}

/** One Ogg page with these lacing values. `flags`: 1 goes on from the last page, 2 is the first of its stream. */
function page(lacing, body, { flags = 0, serial = 1 } = {}) {
  const head = Buffer.alloc(27);
  head.write("OggS");
  head[5] = flags;
  head.writeUInt32LE(serial, 14);
  head[26] = lacing.length;
  const whole = Buffer.concat([head, Buffer.from(lacing), body]);
  whole.writeUInt32LE(crc(whole), 22);
  return whole;
}

/** Pages with these packets, each page of at most `segments` lacing values. */
function pages(list, { serial = 1, segments = 255 } = {}) {
  const lacing = [];
  for (const bytes of list) lacing.push(...Array(Math.floor(bytes.length / 255)).fill(255), bytes.length % 255);
  const body = Buffer.concat(list);
  const out = [];
  for (let at = 0, from = 0; at < lacing.length; at += segments) {
    const some = lacing.slice(at, at + segments);
    const size = some.reduce((sum, value) => sum + value, 0);
    out.push(page(some, body.subarray(from, from + size), { serial, flags: at > 0 && lacing[at - 1] === 255 ? 1 : 0 }));
    from += size;
  }
  return Buffer.concat(out);
}

const head = (channels = 2, more = {}) => {
  const bytes = Buffer.from("OpusHead\x01\x02\x38\x01\x80\xbb\x00\x00\x00\x00\x00", "latin1");
  bytes[9] = channels;
  return page([bytes.length], bytes, { flags: 2, ...more });
};
const tags = (size = 16, more = {}) => pages([Buffer.concat([Buffer.from("OpusTags"), Buffer.alloc(size)])], more);
const ogg = (list, more) => Buffer.concat([head(2, more), tags(16, more), pages(list, more)]);

function readAll(bytes, step = bytes.length) {
  const reader = new OggReader();
  const read = [];
  for (let at = 0; at < bytes.length; at += step) read.push(...reader.push(bytes.subarray(at, at + step)));
  reader.end();
  return read;
}

test("the reader finds the packets of a file FFmpeg wrote, wherever its bytes are cut", async () => {
  const file = await readFile(tone);
  const whole = readAll(file);
  assert.equal(whole.length, 51);
  assert.deepEqual(whole.map(packetFault).filter(Boolean), []);
  for (const step of [1, 7, 1000]) assert.deepEqual(readAll(file, step), whole, `in pieces of ${step}`);
});

test("the reader follows packets over pages, passes other streams and long comments, and goes on with the next track", () => {
  const long = [packet(1, 700), packet(2, 255), packet(3, 510), packet(4, 1275), packet(5, 30)];
  for (const segments of [1, 2, 3, 255]) assert.deepEqual(readAll(ogg(long, { segments })), long, `${segments} in a page`);
  const cover = page([8], Buffer.from("\x80theora ", "latin1"), { flags: 2, serial: 9 });
  const beside = Buffer.concat([cover, head(), tags(300000), pages([Buffer.alloc(3000)], { serial: 9 }), pages(packets(3))]);
  assert.deepEqual(numbers(readAll(beside, 4000)), [0, 1, 2]);
  assert.deepEqual(numbers(readAll(Buffer.concat([ogg(packets(2)), ogg(packets(2, 2), { serial: 5 })]))), [0, 1, 2, 3]);
  const middle = Buffer.concat([head(), tags(), page([20, 20], Buffer.concat(packets(2)), { flags: 1 })]);
  assert.deepEqual(numbers(readAll(middle)), [1], "a packet whose beginning is missing is left out");
});

test("the reader says what is wrong with a stream that is broken or is no sound for a voice channel", () => {
  const good = ogg(packets(5));
  const flipped = Buffer.from(good);
  flipped[good.length - 3] ^= 1;
  const lost = Buffer.concat([ogg(packets(2)), Buffer.from("lost"), pages(packets(2))]);
  for (const [bytes, why] of [
    [flipped, /checksum/], [lost, /does not begin where it should/], [good.subarray(0, -1), /ends in the middle/],
    [Buffer.concat([head(6), tags()]), /mono or stereo, found 6/], [page([7], Buffer.from("\x01vorbis"), { flags: 2 }), /no Opus sound/],
    [pages(packets(1)), /no Opus sound/], [Buffer.concat([head(), tags(), pages([Buffer.alloc(4000)], { segments: 2 })]), /does not end/]
  ]) assert.throws(() => readAll(bytes), why);
  assert.equal(packetFault(packet(1)), undefined);
  for (const [bytes, why] of [
    [Buffer.alloc(0), /1 to 1275 bytes, found 0/], [packet(1, 1276), /found 1276/], ["sound", /Uint8Array/],
    [Buffer.from([0xf0, 1]), /one of 10 ms/], [Buffer.from([0xfd, 1]), /two of 20 ms/], [Buffer.from([0x18, 1]), /one of 60 ms/]
  ]) assert.match(packetFault(bytes), why);
});

// --- a session ----------------------------------------------------------------------------

const called = (overrides = {}) => invoke({ voice: { channelId: "v1" }, ...overrides });
const joined = (overrides = {}) => ({ type: "voice.joined", interactionId: "q9", sessionId: "s1", installationId: "n4", channelId: "v1", ticket: "t1", listeners: 2, ...overrides });
const is = type => frame => frame.type === type;
const has = (sound, ms, received, ended = 0) => sound.send({ type: "buffer", ms, received, ended });

/** What a connection of the sound was given: the number of each packet, and the commands between them. */
function given(sound) {
  const order = [];
  sound.listenBinary(message => { for (let at = 0; at < message.length; at += 2 + message.readUInt16BE(at)) order.push(message.readUInt32BE(at + 3)); });
  sound.listen(frame => order.push(frame.type));
  return order;
}

/** A bot in a voice channel of the fake gateway, whose connection for the sound waits for what the instance says. */
async function seated(t, options = {}) {
  const seen = {};
  const { gw, conn, bot, logs } = await session(t, {
    ready: plays, commands: { rzut: async context => { seen.context = context; seen.voice = await context.joinVoice(); return "Here."; } }, ...options
  });
  conn.send(called());
  assert.deepEqual(await conn.frame(is("voice.join")), { type: "voice.join", interactionId: "q9" });
  conn.send(joined());
  const sound = await gw.connection(1);
  const order = given(sound);
  await until(() => seen.voice, "the session");
  /** Lets the bot open connection `index` for the sound, after the one there was is gone. */
  const again = async index => {
    const asked = () => conn.received.filter(is("voice.resume"));
    await until(() => asked().length === index - 1, "the bot to ask for a ticket");
    assert.deepEqual(asked().at(-1), { type: "voice.resume", sessionId: "s1" });
    conn.send({ type: "voice.ticket", sessionId: "s1", ticket: `t${index}` });
    const next = await gw.connection(index);
    return { sound: next, order: given(next) };
  };
  return { gw, conn, bot, logs, sound, order, again, seen, ...seen };
}

test("joinVoice takes the bot to the caller's channel, and the sound goes over a connection of its own", async t => {
  const { gw, conn, context, voice, sound, order } = await seated(t);
  assert.deepEqual(context.voice, { channelId: "v1" });
  assert.equal(await context.joinVoice(), voice, "the same session while the bot is there");
  assert.equal(conn.received.filter(is("voice.join")).length, 1);
  const { url, headers } = gw.upgrades[1];
  assert.deepEqual([url, headers.authorization, headers["sec-websocket-protocol"]], ["/hubs/bots/voice", "Bearer t1", "stellarr.bot.voice.v1"]);
  assert.deepEqual([voice.installationId, voice.channelId, voice.active, voice.listeners, voice.muted, voice.paused, voice.position], ["n4", "v1", true, 2, false, false, 0]);

  let drained = 0;
  voice.on("drained", () => { drained++; });
  const played = voice.play(packets(60), { nowPlaying: " Tone\none " });
  await sleep(30);
  assert.deepEqual(order, [], "nothing before the instance has said what it has");
  has(sound, 0, 0);
  await until(() => order.includes("end"), "the end of the source");
  assert.deepEqual(order, [...Array(60).keys(), "end"]);
  assert.equal(sound.binary.length, 2, "many packets in a message");
  assert.deepEqual(await conn.frame(is("voice.now")), { type: "voice.now", sessionId: "s1", text: "Tone one" });

  has(sound, 600, 61);
  await until(() => voice.position >= 600, "the first half to be over");
  assert.ok(voice.position <= 1200);
  sound.send({ type: "drained", ended: 1 });
  assert.equal(await played, true);
  assert.deepEqual([voice.position, voice.active], [0, true]);
  await until(() => drained === 1, "the event");
  await conn.frame(frame => frame.type === "voice.now" && frame.text === null);
});

test("a source is read a few seconds ahead of what is heard, and no further", async t => {
  const { voice, sound, order } = await seated(t);
  let read = 0;
  let closed = false;
  async function* endless() { try { for (;;) yield packet(read++); } finally { closed = true; } }
  has(sound, 0, 0);
  const played = voice.play(endless());
  await until(() => order.length === 400, "eight seconds");
  has(sound, 8000, 400);
  await sleep(50);
  assert.deepEqual([order.length, read], [400, 401]);
  has(sound, 5000, 400);
  await until(() => order.length === 550, "three more");
  await sleep(50);
  assert.deepEqual([order.length, read, closed], [550, 551, false]);
  voice.stop();
  assert.equal(await played, false);
  await until(() => closed, "the source to be let go");
  await until(() => order.at(-1) === "flush", "what waits to be dropped");
});

test("a connection that breaks goes on with the first packet that was not taken", async t => {
  const { voice, sound, order, again } = await seated(t);
  has(sound, 0, 0);
  const played = voice.play(packets(100));
  await until(() => order.length === 101, "all of it");
  has(sound, 600, 30);
  await until(() => voice.position > 0, "the instance's word");
  sound.drop();
  const second = await again(2);
  has(second.sound, 200, 40);
  await until(() => second.order.includes("end"), "the rest");
  assert.deepEqual(second.order, [...Array.from({ length: 60 }, (_, at) => 40 + at), "end"]);
  // One that says nothing for five seconds, or closes in order, is no better than one that broke.
  second.sound.close(1001, "restart");
  const third = await again(3);
  has(third.sound, 0, 101, 1);
  assert.equal(await played, true, "the end that was not heard of is told by the next connection");
  assert.deepEqual(third.order, []);
});

test("pausing, stopping, a signal and another source", async t => {
  const { voice, sound, order } = await seated(t);
  has(sound, 0, 0);
  const first = voice.play(packets(3));
  await until(() => order.length === 4, "the first");
  voice.pause();
  voice.pause();
  assert.equal(voice.paused, true);
  has(sound, 60, 4);
  await until(() => order.length === 5, "the pause");
  await sleep(100);
  assert.equal(voice.position, 0, "time stands still");
  const stop = new AbortController();
  const second = voice.play(packets(2, 10), { signal: stop.signal });
  assert.equal(await first, false, "another source takes its place");
  assert.equal(voice.paused, false);
  await until(() => order.at(-1) === "end" && order.length > 6, "the second");
  assert.deepEqual(order, [0, 1, 2, "end", "pause", "flush", "resume", 10, 11, "end"]);
  stop.abort();
  assert.equal(await second, false);
  const third = voice.play(packets(1, 20));
  await until(() => order.includes(20) && order.at(-1) === "end", "the third");
  assert.deepEqual(order.slice(10), ["flush", 20, "end"]);
  sound.send({ type: "drained", ended: 2 });
  await sleep(20);
  assert.equal(voice.active, true);
  sound.send({ type: "drained", ended: 3 });
  assert.equal(await third, true, "the ends of what was stopped are counted too");
  assert.equal(await voice.play(packets(1), { signal: stop.signal }), false);
  assert.throws(() => voice.on("end", () => {}), TypeError);
  await assert.rejects(voice.play(packets(1), { nowPlaying: 7 }), TypeError);
});

test("a source that cannot be played is refused after what came before the fault", async t => {
  const { voice, sound, order, logs } = await seated(t);
  has(sound, 0, 0);
  const isFault = why => error => error instanceof VoiceError && error.code === "invalid_sound" && why.test(error.message);
  await assert.rejects(voice.play("song.mp3"), isFault(/must be a ReadableStream/));
  await assert.rejects(voice.play([Buffer.from("ID3 is no Opus")]), isFault(/every packet must hold one frame of 20 ms/));
  await assert.rejects(voice.play(["2"]), isFault(/must give Uint8Arrays/));
  assert.equal(await voice.play([]), true, "nothing is played in no time");
  assert.deepEqual(order, []);

  const cut = voice.play(ogg(packets(5)).subarray(0, -4));
  cut.catch(() => {});
  await sleep(30);
  assert.deepEqual(order, [], "the only page never ended");
  await assert.rejects(cut, isFault(/ends in the middle of a page/));

  async function* breaks() { yield packet(1); throw new Error("the disk is gone"); }
  const broken = voice.play(breaks());
  await until(() => order.length === 2, "what came before");
  assert.deepEqual(order, [1, "end"]);
  sound.send({ type: "drained", ended: 1 });
  await assert.rejects(broken, /^Error: the disk is gone$/);
  const loud = voice.play(packets(400).map((_, at) => packet(at, 1275)));
  await until(() => order.at(-1) === "end" && order.length > 3, "the loud part");
  assert.ok(order.length < 110, "two seconds above the rate are let through");
  sound.send({ type: "drained", ended: 2 });
  await assert.rejects(loud, isFault(/more than 256 kbit/));
  assert.match(logs.text(), /the disk is gone/, "a bot that does not wait reads it in its log");
});

test("sound the instance refuses is not sent to it again", async t => {
  const { voice, sound, order, again } = await seated(t);
  has(sound, 0, 0);
  const played = voice.play(packets(3));
  await until(() => order.length === 4, "the source");
  sound.close(1002, "a packet is not 20 ms");
  await assert.rejects(played, /the instance refused the sound: a packet is not 20 ms \(invalid_sound\)/);
  const next = await again(2);
  has(next.sound, 20, 1);
  const after = voice.play(packets(1, 9));
  await until(() => next.order.length === 3, "the next source");
  assert.deepEqual(next.order, ["flush", 9, "end"]);
  has(next.sound, 0, 4, 1);
  assert.equal(await after, true);
});

test("the instance moves, mutes and ends a session, and the bot leaves it", async t => {
  const { gw, conn, voice, sound, bot, seen } = await seated(t);
  has(sound, 0, 0);
  const heard = [];
  const off = voice.on("listeners", count => heard.push(count));
  voice.on("left", reason => heard.push(reason));
  const state = { type: "voice.state", sessionId: "s1", installationId: "n4", channelId: "v2", listeners: 5, muted: true };
  conn.send(state);
  await until(() => voice.muted, "the state");
  assert.deepEqual([voice.channelId, voice.listeners], ["v2", 5]);
  off();
  conn.send({ ...state, listeners: 1, muted: false });
  await until(() => voice.listeners === 1, "the next state");
  const played = voice.play(packets(5));
  const leaving = voice.leave();
  assert.deepEqual(await conn.frame(is("voice.leave")), { type: "voice.leave", sessionId: "s1" });
  conn.send({ type: "voice.left", sessionId: "s1", reason: "left" });
  await leaving;
  assert.equal(await played, false);
  assert.deepEqual([voice.active, heard], [false, [5, "left"]]);
  assert.equal(await voice.play(packets(1)), false);
  voice.setNowPlaying("Nothing");
  await voice.leave();

  const join = async (interactionId, sessionId) => {
    conn.send(called({ interactionId }));
    await conn.frame(frame => frame.type === "voice.join" && frame.interactionId === interactionId);
    conn.send(joined({ interactionId, sessionId }));
    await conn.frame(frame => frame.type === "interaction.reply" && frame.interactionId === interactionId);
  };
  await join("q10", "s2");
  (await gw.connection(2)).close(4000, "kicked");
  await until(() => !seen.voice.active, "the second to end");
  await join("q11", "s3");
  await bot.close();
  const left = conn.received.filter(is("voice.leave")).map(frame => frame.sessionId);
  assert.deepEqual(left, ["s1", "s3"], "the connection of the sound may be the first to say that it is over, and a bot that is closed does not stay behind");
});

test("a bot that is started again leaves a channel it knows nothing of", async t => {
  const { conn } = await session(t, { ready: plays });
  conn.send({ type: "voice.state", sessionId: "old", installationId: "n4", channelId: "v1", listeners: 1, muted: false });
  assert.deepEqual(await conn.frame(is("voice.leave")), { type: "voice.leave", sessionId: "old" });
});

test("a session outlives the connection to the gateway", async t => {
  const { gw, conn, voice, sound, order } = await seated(t);
  has(sound, 0, 0);
  const played = voice.play(packets(2), { nowPlaying: "Tone" });
  await until(() => order.length === 3, "the source");
  conn.drop();
  const next = await gw.connection(2);
  next.send(ready(plays));
  assert.deepEqual(await next.frame(is("voice.now")), { type: "voice.now", sessionId: "s1", text: "Tone" });
  next.send({ type: "voice.state", sessionId: "s1", installationId: "n4", channelId: "v1", listeners: 3, muted: false });
  has(sound, 0, 3, 1);
  assert.equal(await played, true);
  await until(() => voice.listeners === 3, "the state");
  assert.equal(next.received.some(is("voice.leave")), false);
});

test("joinVoice says why the bot cannot play there", async t => {
  const failures = [];
  const commands = { rzut: async context => { try { await context.joinVoice(); } catch (error) { failures.push(error); } return "Sorry."; } };
  const { conn } = await session(t, { ready: plays, commands, internals: { ...quick, voiceAnswerMs: 300 } });
  conn.send(called({ voice: null }));
  await conn.frame(is("voice.join"));
  conn.send({ type: "voice.error", interactionId: "q9", code: "rate_limited", retryAfterMs: 1500 });
  await until(() => failures.length === 1, "the refusal");
  assert.ok(failures[0] instanceof VoiceError);
  assert.deepEqual([failures[0].code, failures[0].retryAfterMs], ["rate_limited", 1500]);
  conn.send(called({ interactionId: "q10" }));
  await until(() => failures.length === 2, "no answer");
  assert.equal(failures[1].code, "timeout");
  conn.send(joined({ interactionId: "q10" }));
  assert.equal((await conn.frame(is("voice.leave"))).sessionId, "s1", "nobody waits for a session that comes too late");

  const older = await session(t, { commands });
  older.conn.send(invoke());
  await until(() => failures.length === 3, "the refusal of an older instance");
  assert.equal(failures[2].code, "unsupported");
  assert.equal(older.conn.received.some(is("voice.join")), false);
});

// --- the test instance --------------------------------------------------------------------

test("the test instance plays what a bot plays when the test says that time has passed", async t => {
  const option = { name: "song", description: "What to play.", type: "string", required: true };
  const command = (name, options = []) => ({ name, description: "Does it.", options });
  const manifest = {
    protocol: 1, id: "jukebox", version: "1.0.0", name: "Jukebox", description: "Plays sound.", author: { name: "Example", url: "https://bot.example" },
    permissions: ["commands.respond", "voice.play"], commands: [command("play", [option]), command("skip"), command("where")]
  };
  const instance = await startTestInstance({ manifest });
  t.after(() => instance.close());
  const ends = [];
  let voice;
  const bot = await connectBot({
    ...instance.connection, manifests: [manifest], logger: recorder(), internals: quick,
    commands: {
      play: async ({ args, joinVoice }) => {
        try { voice = await joinVoice(); }
        catch (error) { return error.code; }
        voice.play(createReadStream(tone), { nowPlaying: args.song }).then(whole => ends.push(whole));
        return `Playing ${args.song}.`;
      },
      skip: () => { voice.stop(); return "Skipped."; },
      where: ({ voice: place }) => (place ? "In a voice channel." : "Nowhere.")
    }
  });
  t.after(() => bot.close());

  assert.deepEqual(await instance.invoke("where"), { text: "Nowhere." });
  assert.deepEqual(await instance.invoke("where", {}, { voice: true }), { text: "In a voice channel." });
  assert.deepEqual(await instance.invoke("play", { song: "Tone" }), { text: "not_in_voice" });
  instance.voice.refuse("busy");
  assert.deepEqual(await instance.invoke("play", { song: "Tone" }, { voice: true }), { text: "busy" });
  assert.equal(instance.voice.joined, false);

  assert.deepEqual(await instance.invoke("play", { song: "Tone" }, { voice: true }), { text: "Playing Tone." });
  assert.equal(instance.voice.joined, true);
  assert.equal(await instance.voice.advance(400), 400);
  assert.deepEqual([instance.voice.packets.length, instance.voice.nowPlaying, voice.channelId], [20, "Tone", instance.voice.channelId]);
  voice.pause();
  await until(() => instance.voice.paused, "the pause");
  assert.equal(await instance.voice.advance(400), 0);
  voice.resume();
  await until(() => !instance.voice.paused, "the end of the pause");
  assert.equal(await instance.voice.advance(60000), 620, "no further than the end");
  await until(() => ends.length === 1, "the bot to hear of it");
  assert.deepEqual(instance.voice.packets.map(bytes => Buffer.from(bytes)), readAll(await readFile(tone)));

  await instance.invoke("play", { song: "Again" }, { voice: true });
  await instance.voice.advance(200);
  instance.voice.disconnect();
  assert.equal(await instance.voice.advance(200), 200, "a connection that breaks is not heard");
  await instance.invoke("skip");
  await until(() => ends.length === 2, "the end of the second");
  assert.deepEqual(ends, [true, false]);
  assert.equal(instance.voice.packets.length, 51 + 20);
  instance.voice.listen(4);
  instance.voice.mute(true);
  await until(() => voice.muted && voice.listeners === 4, "the state");
  instance.voice.remove();
  await until(() => !voice.active, "the end");
  assert.equal(instance.voice.joined, false);
});
