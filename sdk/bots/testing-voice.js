// The voice channel of the instance in `testing.js`: one session, whose sound is played when the test says so.
import { randomBytes, randomUUID } from "node:crypto";
import { packetFault, packetMs } from "./opus.js";

export class VoiceRoom {
  constructor({ installationId, say, plays }) {
    this.installationId = installationId;
    this.say = say; // a frame to the worker
    this.plays = plays;
    this.calls = new Set(); // the interactions of members who sit in the channel
    this.channelId = randomUUID();
    this.listeners = 1;
    this.muted = false;
    this.packets = [];
    this.refusals = [];
    this.session = null;
    this.waiters = new Set();
    this.privateCalls = new Set();
  }

  /** What an invocation says of where the member sits. */
  call(interactionId, seated, direct) {
    if (direct) { this.privateCalls.add(interactionId); return {}; }
    if (!this.plays) return {};
    if (seated) this.calls.add(interactionId);
    return { voice: seated ? { channelId: this.channelId } : null };
  }

  state() {
    this.say({ type: "voice.state", sessionId: this.session.id, installationId: this.installationId, channelId: this.channelId, listeners: this.listeners, muted: this.muted });
  }

  receive({ type, interactionId, sessionId, text }) {
    if (type === "voice.join") {
      const code = this.refusals.shift() ?? (!this.plays || this.privateCalls.has(interactionId) ? "not_permitted" : this.calls.has(interactionId) ? undefined : "not_in_voice");
      if (code) { this.say({ type: "voice.error", interactionId, code }); return; }
      this.session ??= { id: randomUUID(), nowPlaying: null, held: [], paused: false, received: 0, ended: 0, connection: null };
      this.session.ticket = randomBytes(24).toString("base64url");
      this.say({ type: "voice.joined", interactionId, sessionId: this.session.id, installationId: this.installationId, channelId: this.channelId, ticket: this.session.ticket, listeners: this.listeners });
      if (this.muted) this.state();
      return;
    }
    const session = this.session?.id === sessionId ? this.session : null;
    if (type === "voice.leave") this.end("left", sessionId);
    else if (!session) { if (type === "voice.resume") this.say({ type: "voice.left", sessionId, reason: "error" }); }
    else if (type === "voice.resume") {
      session.ticket = randomBytes(24).toString("base64url");
      this.say({ type: "voice.ticket", sessionId, ticket: session.ticket });
    } else if (type === "voice.now") { session.nowPlaying = text; this.wake(); }
  }

  end(reason, sessionId = this.session?.id) {
    const session = this.session?.id === sessionId ? this.session : null;
    if (session) {
      this.session = null;
      session.connection?.close(4000, reason);
    }
    this.say({ type: "voice.left", sessionId, reason });
    this.wake();
  }

  /** Whether the ticket opens the connection of the sound. It does so once. */
  admits(authorization) {
    const { session } = this;
    if (!session?.ticket || authorization !== `Bearer ${session.ticket}`) return false;
    session.ticket = null;
    return true;
  }

  connect(connection) {
    const { session } = this;
    session.connection?.close(4001, "superseded");
    session.connection = connection;
    connection.listen(frame => {
      if (session.connection !== connection) return;
      session.received++;
      if (frame.type === "end") session.held.push("end");
      else if (frame.type === "flush") {
        session.ended += session.held.filter(item => item === "end").length;
        session.held = [];
      } else if (frame.type === "pause" || frame.type === "resume") session.paused = frame.type === "pause";
      else { connection.close(1002, "unknown command"); return; }
      this.pass();
      this.tell();
    });
    connection.listenBinary(message => {
      if (session.connection !== connection) return;
      const packets = [];
      for (let at = 0; at < message.length; at += 2 + message.readUInt16BE(at)) packets.push(message.subarray(at + 2, at + 2 + message.readUInt16BE(at)));
      const fault = packets.map(packetFault).find(Boolean);
      if (fault) { connection.close(1002, fault); return; }
      session.received += packets.length;
      session.held.push(...packets);
      this.wake();
    });
    const telling = setInterval(() => this.tell(), 1000);
    telling.unref();
    connection.socket.on("close", () => {
      clearInterval(telling);
      if (session.connection === connection) session.connection = null;
    });
    this.tell();
    this.wake();
  }

  /** Says how much waits to be played, and what was taken. */
  tell() {
    const { session } = this;
    const waiting = session?.held.filter(item => item !== "end").length;
    session?.connection?.send({ type: "buffer", ms: waiting * packetMs, received: session.received, ended: session.ended });
    this.wake();
  }

  /** Goes past the ends that nothing waits before. */
  pass() {
    const { session } = this;
    while (session.held[0] === "end") {
      session.held.shift();
      session.ended++;
      session.connection?.send({ type: "drained", ended: session.ended });
    }
  }

  wake() { for (const waiter of this.waiters) waiter(); }

  /** Resolves once `test` holds; false when it does not within two seconds. */
  until(test) {
    if (test()) return Promise.resolve(true);
    return new Promise(resolve => {
      const settle = value => { this.waiters.delete(look); clearTimeout(timer); resolve(value); };
      const look = () => { if (test()) settle(true); };
      const timer = setTimeout(() => settle(false), 2000);
      this.waiters.add(look);
    });
  }

  /** Plays for `ms`, waiting for the bot where it has more to give. Resolves with how much was played. */
  async advance(ms) {
    let left = Math.floor(ms / packetMs);
    let played = 0;
    while (left > 0) {
      const { session } = this;
      const ended = session?.ended;
      const more = () => this.session !== session || session.held.length > 0 || session.paused || session.ended > ended;
      if (!session || !(await this.until(more)) || this.session !== session || session.paused) break;
      let count = 0;
      while (left > 0 && session.held.length && session.held[0] !== "end") {
        this.packets.push(session.held.shift());
        count++;
        left--;
      }
      played += count;
      this.pass();
      this.tell();
      if (session.ended > ended && session.held.length === 0) break;
      // The bot reads on once it has heard that there is room.
      if (count > 0) await new Promise(resolve => setImmediate(resolve));
    }
    return played * packetMs;
  }

  /** What a test sees and does. */
  face() {
    const room = this;
    return Object.freeze({
      channelId: room.channelId,
      get packets() { return room.packets.map(packet => new Uint8Array(packet)); },
      get joined() { return room.session !== null; },
      get nowPlaying() { return room.session?.nowPlaying ?? null; },
      get paused() { return room.session?.paused ?? false; },
      advance: ms => room.advance(ms),
      listen(count) {
        room.listeners = count;
        if (room.session) room.state();
      },
      mute(muted) {
        room.muted = muted;
        if (room.session) room.state();
      },
      remove(reason = "kicked") { if (room.session) room.end(reason); },
      refuse(code) { room.refusals.push(code); },
      disconnect() { room.session?.connection?.drop(); }
    });
  }
}
