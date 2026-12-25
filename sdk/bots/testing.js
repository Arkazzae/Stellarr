// @stellarr/sdk/bots/testing: an instance for the tests of a bot, in the test's own process and without a network.
// It speaks the gateway's protocol (section 5 of sdk/BOT-CONTRACT.md) on a loopback port and keeps the rules a
// bot's code can meet. It has one server with one installation, and no members, database or Cockpit.
import { randomBytes, randomUUID } from "node:crypto";
import { createServer } from "node:http";
import { checkBotManifest } from "../dev/bot-manifest.js";
import { gatewayPath, subprotocol } from "./address.js";
import { sendFeature } from "./outbox.js";
import { accept, offered } from "./testing-socket.js";
import { messageUnits, trimmed } from "./text.js";

const invocationMs = 15000;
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
  const messages = [];
  const stored = new Map(); // channel and key -> message
  const refusals = [];
  const invocations = new Map(); // interactionId -> how its answer is given
  const sockets = new Set();
  let live = null; // the connection of the worker
  let arrived = [];

  const say = frame => live?.send(frame);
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
        connection.send(answer ? { type: "interaction.result", interactionId } : { type: "interaction.error", interactionId, code: "unknown_interaction" });
        invocations.delete(interactionId);
        answer?.(frame.type === "interaction.reply" ? { text: trimmed(frame.text) } : { declined: true, ...(frame.reason === undefined ? {} : { reason: frame.reason }) });
        break;
      }
      default: connection.close(1002, "unknown frame type");
    }
  }

  const server = createServer((_, response) => { response.writeHead(400); response.end("Not a WebSocket upgrade"); });
  server.on("connection", socket => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });
  server.on("upgrade", (request, socket) => {
    socket.on("error", () => {});
    if (request.url !== gatewayPath || !offered(request).includes(subprotocol)) { socket.end("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"); return; }
    const connection = accept(request, socket, subprotocol);
    if (request.headers.authorization !== `Bearer ${token}`) { connection.close(4401, "unauthorized"); return; }
    live?.close(4001, "superseded");
    live = connection;
    connection.listen(frame => receive(connection, frame));
    socket.on("close", () => { if (live === connection) live = null; });
    say({
      type: "ready", instanceId: randomUUID(), appId: randomUUID(), serverTime: new Date().toISOString(), pingIntervalMs, maxFrameBytes: 32768,
      revisionGraceDays: 30, revisions: { current: manifest.version, pinned: [manifest.version] }, features: [sendFeature]
    });
    say(destinations());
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

    async invoke(name, args = {}) {
      const command = manifest.commands.find(item => item.name === name);
      if (!command) throw new Error(`invoke: the manifest declares no command "${name}".`);
      const passed = argumentsOf(command, args);
      await worker();
      const interactionId = randomUUID();
      return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          invocations.delete(interactionId);
          reject(new Error(`invoke: /${name} was not answered within ${invocationMs / 1000} s.`));
        }, invocationMs);
        invocations.set(interactionId, answer => { clearTimeout(timer); resolve(answer); });
        say({
          type: "command.invoke", interactionId, installationId, serverId, channelId: channelIds[0] ?? randomUUID(), actorId: randomUUID(),
          manifestVersion: manifest.version, name, args: passed, expiresAt: new Date(Date.now() + invocationMs).toISOString(), ttlMs: invocationMs
        });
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
