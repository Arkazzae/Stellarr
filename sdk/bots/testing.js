// @stellarr/sdk/bots/testing: an instance for the tests of a bot, in the test's own process and without a network.
// It speaks the gateway's protocol (section 5 of sdk/BOT-CONTRACT.md) on a loopback port and keeps the rules a
// bot's code can meet. It has one server with one installation and one channel to talk in, and no database or Cockpit.
import { randomBytes, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { checkBotManifest, historyPermission, mentionPermission } from "../dev/bot-manifest.js";
import { gatewayPath, subprotocol } from "./address.js";
import { sendFeature } from "./outbox.js";
import { conversationFeature } from "./reading.js";
import { answerFits, Chat, names } from "./testing-chat.js";
import { accept, offered } from "./testing-socket.js";
import { VoiceRoom } from "./testing-voice.js";
import { messageUnits, trimmed } from "./text.js";
import { voiceFeature, voicePath, voiceProtocol } from "./voice.js";

const invocationMs = 15000;
const conversationMs = 300000; // for a message that calls the bot, and for a command of a bot that reads
const maxFrameBytes = 640 * 1024;
const pingIntervalMs = 20000;
const fits = {
  string: value => typeof value === "string" && trimmed(value) !== "",
  integer: value => Number.isSafeInteger(value),
  boolean: value => typeof value === "boolean"
};

/** The arguments as the instance would pass them on, or an Error for a call no member could make. */
function argumentsOf(command, args) {
  const passed = {};
  for (const [name, value] of Object.entries(args)) {
    const option = command.options.find(item => item.name === name);
    if (!option) throw new Error(`invoke: /${command.name} has no option "${name}".`);
    if (!fits[option.type](value)) throw new Error(`invoke: the option "${name}" of /${command.name} takes ${option.type === "integer" ? "an" : "a"} ${option.type}.`);
    passed[name] = option.type === "string" ? trimmed(value) : value;
  }
  const missing = command.options.find(option => option.required && !Object.hasOwn(passed, option.name));
  if (missing) throw new Error(`invoke: /${command.name} needs the option "${missing.name}".`);
  return passed;
}

/** Starts the instance with the bot of `manifest` installed. It may post in `channels` channels, one by default. */
export async function startTestInstance({ manifest, channels = 1 } = {}) {
  const problems = checkBotManifest(JSON.stringify(manifest) ?? "");
  if (problems.length) throw new Error("startTestInstance: `manifest` is not a valid bot manifest:\n  " + problems.join("\n  "));
  const token = randomBytes(24).toString("base64url");
  const [installationId, serverId] = [randomUUID(), randomUUID()];
  const posts = manifest.permissions.includes(sendFeature);
  let channelIds = posts ? Array.from({ length: channels }, () => randomUUID()) : [];
  const room = channelIds[0] ?? randomUUID(); // where commands are used and people talk
  const reads = manifest.permissions.includes(historyPermission);
  const chat = new Chat({ slug: manifest.id, name: manifest.name, reads });
  const messages = [];
  const stored = new Map(); // channel and key -> message
  const refusals = [];
  const invocations = new Map(); // interactionId -> how its answer is given
  const sockets = new Set();
  let live = null; // the connection of the worker
  let arrived = [];

  const say = frame => live?.send(frame);
  const voice = new VoiceRoom({ installationId, say, plays: manifest.permissions.includes(voiceFeature) });
  const destinations = () => ({ type: "destinations.changed", installations: [{ installationId, channelIds }], more: false });

  function settle(frame) {
    const { installationId: installation, channelId, key } = frame;
    const text = typeof frame.text === "string" ? trimmed(frame.text) : "";
    const refuse = (code, retryAfterMs) => ({ type: "message.error", installationId: installation, channelId, key, code, retryAfterMs });
    if (typeof key !== "string" || !/^[\x21-\x7e]{1,64}$/.test(key) || text.length < 1 || text.length > messageUnits) return refuse("invalid_message");
    const planned = refusals.shift();
    if (planned) return refuse(planned.code, planned.retryAfterMs);
    if (installation !== installationId) return refuse("unknown_installation");
    if (!posts) return refuse("not_permitted");
    if (!channelIds.includes(channelId)) return refuse("channel_not_allowed");
    const place = JSON.stringify([channelId, key]);
    if (!stored.has(place)) {
      stored.set(place, Object.freeze({ messageId: randomUUID(), installationId, channelId, key, text }));
      messages.push(stored.get(place));
      if (channelId === room) chat.add(chat.self, text);
    }
    const message = stored.get(place);
    return message.text === text ? { type: "message.result", installationId, channelId, key, messageId: message.messageId } : refuse("conflict");
  }

  function receive(connection, frame) {
    switch (frame.type) {
      case "pong": break;
      case "message.send": connection.send(settle(frame)); break;
      case "interaction.reply":
      case "interaction.decline": {
        const { interactionId } = frame;
        const answer = invocations.get(interactionId);
        const text = frame.type === "interaction.reply" ? trimmed(frame.text) : undefined;
        const refuse = code => connection.send({ type: "interaction.error", interactionId, code });
        if (!answer) { refuse("unknown_interaction"); break; }
        if (text !== undefined && !answer.fits(text)) { refuse("invalid_reply"); break; }
        invocations.delete(interactionId);
        chat.end(interactionId);
        const messageId = text === undefined ? undefined : chat.add(chat.self, text, { replyTo: answer.source }).id;
        connection.send({ type: "interaction.result", interactionId, messageId });
        answer.settle(text === undefined ? { declined: true, ...(frame.reason === undefined ? {} : { reason: frame.reason }) } : { text, messageId });
        break;
      }
      case "voice.join":
      case "voice.leave":
      case "voice.resume":
      case "voice.now": voice.receive(frame); break;
      default: connection.close(1002, "unknown frame type");
    }
  }

  /** Asks the bot, and resolves with what `settle` is given. `source` is the message that called it. */
  function ask(frame, what, { ms, fits, source, seated }) {
    const interactionId = randomUUID();
    chat.begin(interactionId, source);
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        invocations.delete(interactionId);
        chat.end(interactionId);
        reject(new Error(`${what} was not answered within ${ms / 1000} s.`));
      }, ms);
      invocations.set(interactionId, { fits, source, settle: answer => { clearTimeout(timer); resolve(answer); } });
      say({
        ...frame, ...voice.call(interactionId, seated), interactionId, installationId, serverId, channelId: room, manifestVersion: manifest.version,
        expiresAt: new Date(Date.now() + ms).toISOString(), ttlMs: ms
      });
    });
  }

  function answerRead(request, response) {
    const [status, answer] = request.headers.authorization === `Bearer ${token}` ? chat.read(new URL(request.url, "http://localhost")) : [401];
    const file = answer?.file;
    response.writeHead(status, { "Cache-Control": "no-store", "Content-Type": file ? file.shown.type : status === 200 ? "application/json" : "application/problem+json" });
    response.end(file ? file.bytes : JSON.stringify(typeof answer === "string" ? { status, code: answer } : answer ?? { status }));
  }

  const server = createServer((request, response) => {
    if (request.url.startsWith("/api/bot/")) { answerRead(request, response); return; }
    response.writeHead(400);
    response.end("Not a WebSocket upgrade");
  });
  server.on("connection", socket => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });
  server.on("upgrade", (request, socket) => {
    socket.on("error", () => {});
    if (request.url === voicePath && offered(request).includes(voiceProtocol)) {
      if (voice.admits(request.headers.authorization)) voice.connect(accept(request, socket, voiceProtocol));
      else socket.end("HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
      return;
    }
    if (request.url !== gatewayPath || !offered(request).includes(subprotocol)) { socket.end("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return; }
    const connection = accept(request, socket, subprotocol);
    if (request.headers.authorization !== `Bearer ${token}`) { connection.close(4401, "unauthorized"); return; }
    live?.close(4001, "superseded");
    live = connection;
    connection.listen(frame => receive(connection, frame));
    socket.on("close", () => { if (live === connection) live = null; });
    say({
      type: "ready", instanceId: randomUUID(), appId: randomUUID(), serverTime: new Date().toISOString(), pingIntervalMs, maxFrameBytes,
      revisionGraceDays: 30, revisions: { current: manifest.version, pinned: [manifest.version] }, features: [sendFeature, conversationFeature, voiceFeature]
    });
    say(destinations());
    if (voice.session) voice.state();
    for (const worker of arrived.splice(0)) worker();
  });
  await new Promise((resolve, reject) => { server.once("error", reject); server.listen(0, "127.0.0.1", resolve); });
  const pinging = setInterval(() => say({ type: "ping" }), pingIntervalMs);
  pinging.unref();

  /** Resolves when a worker is connected. */
  const worker = () => new Promise((resolve, reject) => {
    if (live) { resolve(); return; }
    const timer = setTimeout(() => reject(new Error("no worker is connected to the test instance.")), 5000);
    arrived.push(() => { clearTimeout(timer); resolve(); });
  });

  return Object.freeze({
    connection: Object.freeze({ instance: `http://127.0.0.1:${server.address().port}`, token, allowPlaintext: true }),
    installationId,
    get channelIds() { return [...channelIds]; },
    get messages() { return [...messages]; },

    voice: voice.face(),

    async invoke(name, args = {}, { voice: seated = false } = {}) {
      const command = manifest.commands.find(item => item.name === name);
      if (!command) throw new Error(`invoke: the manifest declares no command "${name}".`);
      const passed = argumentsOf(command, args);
      await worker();
      const { messageId, ...answer } = await ask({ type: "command.invoke", actorId: randomUUID(), name, args: passed }, `invoke: /${name}`, {
        ms: reads ? conversationMs : invocationMs, fits: text => text.length >= 1 && text.length <= messageUnits, seated
      });
      return answer;
    },

    get transcript() {
      return chat.messages.map(({ shown: { id, author, text, replyTo } }) => Object.freeze({ messageId: id, author: author.name, text, replyTo }));
    },

    async say({ text = "", author = "Ada", attachments, replyTo, voice: seated = false } = {}) {
      if (typeof text !== "string" || (trimmed(text) === "" && !attachments?.length)) throw new Error("say: a message has a `text` or `attachments`.");
      const said = chat.add(chat.member(author), trimmed(text), { attachments, replyTo });
      const mentioned = names(said.text, manifest.id);
      const replied = said.replyTo !== null && chat.find(said.replyTo).shown.author === chat.self;
      if (!manifest.permissions.includes(mentionPermission) || !(mentioned || replied)) return null;
      await worker();
      return ask({ type: "message.invoke", actorId: said.author.id, messageId: said.id, trigger: mentioned ? "mention" : "reply" }, "say: the message", {
        ms: conversationMs, fits: answerFits, source: said.id, seated
      });
    },

    allow(ids) {
      if (!posts) throw new Error(`allow: the manifest does not ask for "${sendFeature}".`);
      channelIds = [...ids];
      say(destinations());
    },

    refuse(code, retryAfterMs) { refusals.push({ code, retryAfterMs }); },

    disconnect() { live?.drop(); },

    async close() {
      clearInterval(pinging);
      for (const socket of sockets) socket.destroy();
      await new Promise(resolve => server.close(resolve));
    }
  });
}
