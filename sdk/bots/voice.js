// Playing in a voice channel (section 5, "Playing in a voice channel", of sdk/BOT-CONTRACT.md): the sessions the
// worker has, the connection the sound of each goes over, and the sources it is read from.
//
// The instance keeps the time. The worker hands it what it reads, up to eight seconds ahead, and every packet and
// command it hands over stays in a list until the instance says that it was taken. When the connection of the sound
// breaks, another is opened and goes on with the first that was not, so that nothing is played twice or left out.
import { isOgg, OggReader, packetFault, packetMs } from "./opus.js";
import { trimmed } from "./text.js";

/** The permission a manifest asks for, and the entry of `ready.features` of an instance that has voice for bots. */
export const voiceFeature = "voice.play";
export const voicePath = "/hubs/bots/voice";
export const voiceProtocol = "stellarr.bot.voice.v1";

const nowPlayingUnits = 128;
const maxAhead = 8000 / packetMs;
const messagePackets = 50; // of the largest size they fit the 64 KiB of a message
const packetAllowance = 640; // bytes: 256 kbit/s
const mostSaved = 100 * packetAllowance;
const now = () => performance.now();
const [end, flush, pause, resume] = ["end", "flush", "pause", "resume"].map(type => JSON.stringify({ type }));

const reasons = {
  not_in_voice: "whoever called the bot sits in no voice channel of the server",
  not_permitted: `the bot may not play there: the manifest its server accepted has no "${voiceFeature}", the installation waits for the server's owner, or whoever called it could not join that channel themselves`,
  busy: "another bot plays in that channel, or this one plays in another channel of the server",
  unknown_interaction: "the interaction ended more than a minute ago, or was declined",
  unavailable: "the instance has no voice right now",
  rate_limited: "the bot has asked to join too often",
  unsupported: "this instance is older than bots that play in voice channels",
  timeout: "the instance did not answer",
  closed: "the bot is closed"
};

/** Why the bot did not get into a voice channel (`joinVoice`), or why a source cannot be played (`play`). */
export class VoiceError extends Error {
  constructor(code, { retryAfterMs, detail, cause } = {}) {
    super(`${detail ?? reasons[code] ?? "the instance refused"} (${code}).`, cause === undefined ? undefined : { cause });
    this.name = "VoiceError";
    this.code = code;
    if (retryAfterMs !== undefined) this.retryAfterMs = retryAfterMs;
  }
}

const unplayable = (detail, cause) => new VoiceError("invalid_sound", { detail: "play: " + detail, cause });

/** The pieces of a source, and how to let go of it at any moment, also while it is waited for. */
function pieces(source) {
  const quietly = promise => { Promise.resolve(promise).catch(() => {}); };
  if (source instanceof Uint8Array) source = [source];
  if (typeof source?.getReader === "function") {
    const reader = source.getReader();
    return { next: () => reader.read(), drop: () => quietly(reader.cancel()) };
  }
  const iterator = source?.[Symbol.asyncIterator]?.() ?? (typeof source === "object" ? source?.[Symbol.iterator]?.() : undefined);
  if (!iterator) throw unplayable("the source must be a ReadableStream, an async iterable or a Uint8Array");
  return {
    next: async () => iterator.next(),
    drop: () => {
      if (typeof source.destroy === "function") source.destroy(); // a Node stream, whose iterator would wait for it
      else quietly(iterator.return?.());
    }
  };
}

/** What a room is shown that the bot plays: one line of up to 128 UTF-16 units, or null for nothing. */
function shown(text) {
  if (text === undefined || text === null) return null;
  if (typeof text !== "string") throw new TypeError("`nowPlaying` must be text or null.");
  let line = trimmed(text.replace(/[\u0000-\u001f\u007f-\u009f]+/g, " "));
  if (line.length > nowPlayingUnits) line = line.slice(0, nowPlayingUnits - 1).replace(/[\ud800-\udbff]$/, "").trimEnd() + "…";
  return line === "" ? null : line.toWellFormed();
}

/** One source being played. */
class Track {
  constructor(nowPlaying) {
    this.nowPlaying = nowPlaying;
    this.packets = 0; // handed over
    this.from = null; // the place of its first packet among all the worker has handed over
    this.end = null; // which of the ends it handed over is this one's
    this.fault = null; // what its source ended with
    this.over = false;
    this.done = Promise.withResolvers(); // with whether all of it was played
    this.stopped = Promise.withResolvers();
  }
}

/** The bot in one voice channel. The bot's code has `session.face` of it. */
class Session {
  constructor(voices, frame) {
    this.voices = voices;
    this.id = frame.sessionId;
    this.installationId = frame.installationId;
    this.channelId = frame.channelId;
    this.listeners = frame.listeners;
    this.muted = false;
    this.left = null;
    this.handlers = new Map();
    this.nowPlaying = null;
    this.paused = false;
    this.track = null;
    // Packets, and the texts of commands, that the instance has not said it took. `base` is the place of the first
    // one among all there were, and `sent` how many of these are written to the connection there is.
    this.items = [];
    this.base = 0;
    this.sent = 0;
    this.ends = 0;
    this.refused = 0; // how many of the items were there when the instance refused one of them
    this.known = false; // whether the instance has said how much it was given
    this.level = { at: now(), queued: 0 }; // how many packets waited to be played, and when that was
    this.saved = mostSaved;
    this.room = null; // for whoever waits until there is some
    this.flushing = null;
    this.ws = null;
    this.ready = false; // the instance has said on this connection what it has
    this.silence = null;
    this.retry = null;
    this.failures = 0;
    this.gone = Promise.withResolvers();
    this.leaving = false;
    this.face = Object.freeze(this.#face());
  }

  #face() {
    const session = this;
    return {
      installationId: this.installationId,
      get channelId() { return session.channelId; },
      get active() { return session.left === null; },
      get listeners() { return session.listeners; },
      get muted() { return session.muted; },
      get paused() { return session.paused; },
      get position() { return session.position(); },
      play: (source, options) => {
        const played = session.play(source, options);
        // For a bot that does not wait for the end: a source that broke is no reason for the worker to stop.
        played.catch(error => { session.voices.log.warn(error?.message ?? error); });
        return played;
      },
      pause: () => session.pause(true),
      resume: () => session.pause(false),
      stop: () => session.stop(),
      setNowPlaying: text => session.show(shown(text)),
      leave: () => session.leave(),
      on: (event, handler) => session.on(event, handler)
    };
  }

  on(event, handler) {
    if (!["left", "listeners", "drained"].includes(event) || typeof handler !== "function")
      throw new TypeError('on: the events are "left", "listeners" and "drained", each with a function.');
    const handlers = this.handlers.get(event) ?? new Set();
    this.handlers.set(event, handlers.add(handler));
    return () => { handlers.delete(handler); };
  }

  emit(event, ...values) {
    for (const handler of this.handlers.get(event) ?? []) queueMicrotask(async () => {
      try { await handler(...values); }
      catch (error) { this.voices.log.error(`a voice session's "${event}" handler failed:`, error); }
    });
  }

  // --- the sound --------------------------------------------------------------------------

  /** Plays the source in place of what is played now. Resolves with whether all of it was. */
  async play(source, { nowPlaying, signal } = {}) {
    const line = shown(nowPlaying);
    const from = pieces(source);
    if (this.left !== null || signal?.aborted) { from.drop(); return false; }
    const before = this.track;
    this.stop();
    this.pause(false);
    const track = this.track = new Track(line);
    const abort = () => { if (this.track === track) this.stop(); };
    signal?.addEventListener("abort", abort, { once: true });
    if (line !== null || before?.nowPlaying) this.show(line);
    this.#read(track, from).catch(error => { track.fault = error; }).then(() => {
      if (track.over) return;
      if (track.packets === 0) { this.finishTrack(track, true); return; }
      track.end = ++this.ends;
      this.push(end);
    });
    try { return await track.done.promise; }
    finally {
      signal?.removeEventListener("abort", abort);
      // Later, so that a bot that plays the next one at once shows only that.
      if (line !== null) setImmediate(() => { if (this.track === null && this.nowPlaying === line) this.show(null); });
    }
  }

  async #read(track, from) {
    const cut = Symbol();
    const stopped = track.stopped.promise.then(() => cut);
    const until = promise => { promise.catch(() => {}); return Promise.race([promise, stopped]); };
    let ogg = null;
    let first = true;
    try {
      for (;;) {
        const piece = await until(from.next());
        if (piece === cut) return;
        if (piece.done) break;
        const bytes = piece.value;
        if (!(bytes instanceof Uint8Array)) throw unplayable("the source must give Uint8Arrays");
        if (first && bytes.length === 0) continue;
        if (first && isOgg(bytes)) ogg = new OggReader();
        first = false;
        let packets;
        try { packets = ogg ? ogg.push(bytes) : [Buffer.from(bytes)]; }
        catch (error) { throw unplayable(error.message, error); }
        for (const packet of packets) {
          const fault = packetFault(packet) ?? this.#loud(packet);
          if (fault) throw unplayable(fault);
          while (this.ahead() >= maxAhead) if (await until(this.wait()) === cut) return;
          if (track.over) return;
          track.from ??= this.base + this.items.length;
          track.packets++;
          this.push(packet);
        }
      }
      try { ogg?.end(); }
      catch (error) { throw unplayable(error.message, error); }
    } finally { from.drop(); }
  }

  /** Keeps the bit rate as the instance does: over the sound, with two seconds of the highest saved up. */
  #loud(packet) {
    const saved = Math.min(mostSaved, this.saved + packetAllowance) - packet.length;
    if (saved < 0) return "the sound has more than 256 kbit/s";
    this.saved = saved;
    return undefined;
  }

  /** How many packets the instance and the connection to it hold, at most. */
  ahead() {
    return this.level.queued + this.items.filter(item => typeof item !== "string").length;
  }

  wait() {
    this.room ??= Promise.withResolvers();
    return this.room.promise;
  }

  push(item) {
    if (this.left !== null) return;
    this.items.push(item);
    // What is pushed in one go is sent in one go.
    this.flushing ??= setImmediate(() => { this.flushing = null; this.flush(); });
  }

  /** Writes what the connection has not been given: packets together, commands by themselves. */
  flush() {
    while (this.ready && this.sent < this.items.length) {
      const item = this.items[this.sent];
      let count = 1;
      let message = item;
      if (typeof item !== "string") {
        while (count < messagePackets && this.sent + count < this.items.length && typeof this.items[this.sent + count] !== "string") count++;
        message = Buffer.concat(this.items.slice(this.sent, this.sent + count).flatMap(packet => [Buffer.from([packet.length >> 8, packet.length & 255]), packet]));
      }
      this.sent += count;
      this.ws.send(message);
    }
  }

  pause(paused) {
    if (this.left !== null || paused === this.paused) return;
    this.level = { at: now(), queued: this.queued() };
    this.paused = paused;
    this.push(paused ? pause : resume);
  }

  /** Drops what is played and what waits to be. The bot stays. */
  stop() {
    const track = this.track;
    if (track === null) return;
    if (track.packets > 0 || track.end !== null) this.push(flush);
    this.pause(false);
    this.finishTrack(track, false);
  }

  finishTrack(track, whole) {
    if (track.over) return;
    track.over = true;
    if (this.track === track) this.track = null;
    track.stopped.resolve();
    if (whole && track.fault) track.done.reject(track.fault);
    else track.done.resolve(whole);
  }

  /** How much of the source that is played has been, in milliseconds. */
  position() {
    const track = this.track;
    if (track === null || track.from === null) return 0;
    const taken = Math.max(0, Math.min(track.packets, this.base - track.from));
    return Math.round(Math.max(0, taken - this.queued()) * packetMs);
  }

  /** How many packets wait to be played by now, going by what the instance said last. */
  queued() {
    const since = this.paused ? 0 : (now() - this.level.at) / packetMs;
    return Math.max(0, this.level.queued - since);
  }

  // --- the connection of the sound --------------------------------------------------------

  open(ticket) {
    clearTimeout(this.retry);
    this.retry = null;
    const old = this.ws;
    this.ready = false;
    let ws;
    try { ws = this.voices.dial(ticket); }
    catch (error) { this.voices.log.error("could not open the connection of a voice session:", error); return; }
    this.ws = ws;
    try { old?.close(1000); } catch { /* already closing */ }
    const mine = () => this.ws === ws;
    this.#listen();
    ws.addEventListener("message", event => {
      if (!mine() || typeof event.data !== "string") return;
      this.#listen();
      let told;
      try { told = JSON.parse(event.data); } catch { return; }
      if (told?.type === "buffer") this.#buffer(told);
      else if (told?.type === "drained") this.#ended(told.ended);
    });
    ws.addEventListener("error", () => { if (mine()) this.lose(); });
    ws.addEventListener("close", event => {
      if (!mine()) return;
      if (event.code === 4000) { this.over(event.reason || "error"); return; }
      if (event.code === 1002) this.#refused(event.reason);
      this.lose();
    });
  }

  /** The instance did not take what it was sent, and would not a second time. */
  #refused(reason) {
    this.refused = this.items.length;
    if (this.track === null) return;
    this.track.fault = unplayable(`the instance refused the sound: ${reason}`);
    this.finishTrack(this.track, true);
  }

  /** The instance says something once a second. */
  #listen() {
    clearTimeout(this.silence);
    this.silence = setTimeout(() => this.lose(), this.voices.timing.voiceSilenceMs);
  }

  /** The connection is gone, and another is asked for. */
  lose() {
    const ws = this.ws;
    this.ws = null;
    this.ready = false;
    clearTimeout(this.silence);
    try { ws?.close(1000); } catch { /* already closing */ }
    if (this.left !== null || this.retry !== null) return;
    this.retry = setTimeout(() => {
      this.retry = null;
      this.resume();
    }, Math.min(5000, 200 * 2 ** Math.min(this.failures++, 10)));
  }

  /** Asks for a ticket to another connection. Without one to the gateway, `Voices.up` does it later. */
  resume() {
    if (this.left !== null || this.ws !== null || this.retry !== null) return;
    if (this.voices.send({ type: "voice.resume", sessionId: this.id }))
      this.retry = setTimeout(() => { this.retry = null; this.resume(); }, this.voices.timing.voiceSilenceMs);
  }

  #buffer({ ms, received, ended }) {
    if (![ms, received, ended].every(Number.isFinite)) return;
    if (!this.known && received > 0) {
      // From before the bot was started again, with sound this worker knows nothing of.
      this.voices.leave(this.id);
      this.over("error");
      return;
    }
    this.known = true;
    this.level = { at: now(), queued: Math.round(ms / packetMs) };
    const taken = Math.max(0, Math.min(received - this.base, this.items.length));
    if (!this.ready && this.refused > 0) this.#drop(taken);
    this.items.splice(0, taken);
    this.base += taken;
    if (this.ready) this.sent = Math.max(0, this.sent - taken);
    else {
      // The first on this connection: it goes on with what was not taken from the last.
      this.base = received;
      this.sent = 0;
      this.ready = true;
      this.failures = 0;
      this.flush();
    }
    this.#ended(ended);
    if (this.room && this.ahead() < maxAhead) {
      this.room.resolve();
      this.room = null;
    }
  }

  /** Puts a flush in place of what the instance refused, and of all that was handed over after it. */
  #drop(taken) {
    const dropped = this.items.splice(taken, Math.max(0, this.refused - taken), flush);
    const ends = dropped.filter(item => item === end).length;
    this.refused = 0;
    this.ends -= ends;
    if (this.track === null) return;
    if (this.track.from !== null) this.track.from += 1 - dropped.length;
    if (this.track.end !== null) this.track.end -= ends;
  }

  #ended(ended) {
    const track = this.track;
    if (track?.end == null || ended < track.end) return;
    this.finishTrack(track, true);
    this.emit("drained");
  }

  // --- the session ------------------------------------------------------------------------

  show(line) {
    if (line === this.nowPlaying) return;
    this.nowPlaying = line;
    this.tellNow();
  }

  tellNow() {
    if (this.left === null) this.voices.send({ type: "voice.now", sessionId: this.id, text: this.nowPlaying });
  }

  state(frame) {
    this.channelId = frame.channelId;
    this.muted = frame.muted === true;
    if (frame.listeners === this.listeners) return;
    this.listeners = frame.listeners;
    this.emit("listeners", this.listeners);
  }

  /** Leaves the channel. Resolves when the instance has said so, or the bot is no longer connected. */
  async leave() {
    if (this.left === null && !this.voices.send({ type: "voice.leave", sessionId: this.id })) this.leaving = true;
    const timer = setTimeout(() => this.over("left"), this.voices.timing.voiceAnswerMs);
    await this.gone.promise;
    clearTimeout(timer);
  }

  /** The session has ended, for this reason. Said once. */
  over(reason) {
    if (this.left !== null) return;
    this.left = reason;
    this.voices.sessions.delete(this.id);
    for (const timer of [this.silence, this.retry]) clearTimeout(timer);
    const ws = this.ws;
    this.ws = null;
    this.ready = false;
    try { ws?.close(1000); } catch { /* already closing */ }
    this.items = [];
    if (this.track) this.finishTrack(this.track, false);
    this.room?.resolve();
    this.emit("left", reason);
    this.gone.resolve();
  }
}

/** The voice sessions of a worker. `send` writes a frame to the gateway, or answers false when there is no connection. */
export class Voices {
  constructor({ send, dial, log, timing }) {
    this.send = send;
    this.dial = dial;
    this.log = log;
    this.timing = timing;
    this.sessions = new Map();
    this.joins = new Map(); // interactionId -> { promise, resolve, reject, timer } of whoever waits
    this.stopped = false;
  }

  /** The bot joins the channel of whoever called it, or is there already. */
  join({ interactionId, installationId, voice }, supported) {
    for (const session of this.sessions.values())
      if (session.installationId === installationId && session.channelId === voice?.channelId) return Promise.resolve(session.face);
    if (this.stopped) return Promise.reject(new VoiceError("closed"));
    if (!supported) return Promise.reject(new VoiceError("unsupported"));
    const asked = this.joins.get(interactionId);
    if (asked) return asked.promise;
    const join = Promise.withResolvers();
    join.timer = setTimeout(() => this.settle(interactionId, new VoiceError("timeout")), this.timing.voiceAnswerMs);
    this.joins.set(interactionId, join);
    this.send({ type: "voice.join", interactionId }); // without a connection `up` does it
    return join.promise;
  }

  settle(interactionId, outcome) {
    const join = this.joins.get(interactionId);
    if (!join) return false;
    this.joins.delete(interactionId);
    clearTimeout(join.timer);
    if (outcome instanceof Error) join.reject(outcome);
    else join.resolve(outcome);
    return true;
  }

  receive(frame) {
    const session = this.sessions.get(frame.sessionId);
    switch (frame.type) {
      case "voice.joined": {
        const joined = session ?? new Session(this, frame);
        // Nobody waits for it any more, so nobody would play or leave.
        if (!this.settle(frame.interactionId, joined.face) && !session) { this.leave(frame.sessionId); break; }
        this.sessions.set(joined.id, joined);
        if (joined.ws === null) joined.open(frame.ticket);
        break;
      }
      case "voice.error":
        if (frame.interactionId === null) this.log.warn(`the instance refused a frame of a voice session: ${frame.code}.`);
        else this.settle(frame.interactionId, new VoiceError(frame.code, { retryAfterMs: frame.retryAfterMs }));
        break;
      case "voice.ticket": if (session?.ws === null) session.open(frame.ticket); break;
      case "voice.state":
        if (session) session.state(frame);
        // One of this bot's before it was started again: it would sit there in silence.
        else if (this.joins.size === 0) this.leave(frame.sessionId);
        break;
      case "voice.left": session?.over(frame.reason); break;
      default: break;
    }
  }

  leave(sessionId) { this.send({ type: "voice.leave", sessionId }); }

  /** There is a connection to the gateway again: what was asked of the last one may not have arrived. */
  up() {
    for (const interactionId of this.joins.keys()) this.send({ type: "voice.join", interactionId });
    for (const session of this.sessions.values()) {
      if (session.leaving) { this.leave(session.id); continue; }
      if (session.nowPlaying !== null) session.tellNow();
      session.resume();
    }
  }

  /** The bot stops for good, and does not stay behind in silence. */
  stop() {
    this.stopped = true;
    for (const session of [...this.sessions.values()]) {
      this.leave(session.id);
      session.over("left");
    }
    for (const interactionId of [...this.joins.keys()]) this.settle(interactionId, new VoiceError("closed"));
  }
}
