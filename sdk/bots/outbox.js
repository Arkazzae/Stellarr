// What the bot posts on its own (section 5, "Messages of its own", of sdk/BOT-CONTRACT.md): the sends that wait for
// a receipt, and the list of places the instance lets the bot post in.
import { randomUUID } from "node:crypto";
import { messageUnits, trimmed } from "./text.js";

/** The permission a manifest asks for, and the entry of `ready.features` of an instance that takes `message.send`. */
export const sendFeature = "messages.send";

const defaultTimeoutMs = 120000;
const longestTimeoutMs = 2 ** 31 - 1; // what a timer can hold
const now = () => performance.now();

const reasons = {
  invalid_message: "the instance refused the text or the key",
  unknown_installation: "this is not an installation of the bot, or not any more",
  not_permitted: `the bot may not post for this installation: the manifest its server accepted has no "${sendFeature}", or the installation waits for the server's owner`,
  channel_not_allowed: "the server's owner has not let the bot post in this channel, or the channel is gone",
  conflict: "the key was used in this channel for another text within the last 24 hours",
  rate_limited: "the installation has posted as much as it may for now, and the wait would go past `timeoutMs`",
  unsupported: "this instance is older than messages a bot sends on its own",
  closed: "the bot is closed"
};

/** Why `bot.send` did not end with a receipt. */
export class SendError extends Error {
  constructor(code, { key, retryAfterMs, uncertain = false, detail } = {}) {
    super(`bot.send: ${detail ?? reasons[code] ?? "the instance refused the message"} (${code}).${uncertain ? " An earlier attempt had no answer, so the message may be there." : ""}`);
    this.name = "SendError";
    this.code = code;
    this.key = key;
    if (retryAfterMs !== undefined) this.retryAfterMs = retryAfterMs;
    this.uncertain = uncertain;
  }
}

const filled = value => typeof value === "string" && value !== "";

/** What is wrong with the options of a send, or undefined. */
function fault({ installationId, channelId, text, key, timeoutMs }) {
  if (!filled(channelId)) return "`channelId` must be the id of a channel, as `bot.destinations` lists them";
  if (installationId !== undefined && !filled(installationId)) return "`installationId` must be an id, or left out";
  if (typeof text !== "string") return `\`text\` must be a string, found ${text === null ? "null" : typeof text}`;
  const units = trimmed(text).length;
  if (units < 1) return "`text` must not be blank";
  if (units > messageUnits) return `\`text\` must be at most ${messageUnits} UTF-16 units, found ${units}; splitText cuts a long text into messages`;
  if (typeof key !== "string" || !/^[\x21-\x7e]{1,64}$/.test(key)) return "`key` must be 1 to 64 visible ASCII characters with no spaces";
  if (!Number.isFinite(timeoutMs) || timeoutMs <= 0 || timeoutMs > longestTimeoutMs) return "`timeoutMs` must be a number of milliseconds above 0";
  return undefined;
}

/**
 * One message of an installation is under way at a time, so messages arrive in the order of the calls and one wait
 * for the rate serves all of them. `write` puts a frame on the live connection and says whether it did; `changed` is
 * called with the list of destinations when it is another one, and the first time.
 */
export class Outbox {
  constructor({ write, changed, receiptMs }) {
    this.write = write;
    this.changed = changed;
    this.receiptMs = receiptMs;
    this.queues = new Map(); // installationId -> entries; the first is the one under way
    this.unplaced = []; // entries without an installationId, sent before the first list came
    this.supported = null; // whether the instance takes messages; null while there is no connection to it
    this.stopped = false;
    this.places = null; // installationId -> channelIds, once the first list came
    this.whole = true; // whether the next list is all of it, or what changed
    this.arriving = []; // the entries of a list of which more is to come
    this.destinations = Object.freeze([]);
    this.told = null;
  }

  // --- where the bot may post -------------------------------------------------------------

  /** Takes a `destinations.changed` frame; true once the whole list is known. */
  listed(frame) {
    if (Array.isArray(frame.installations)) this.arriving.push(...frame.installations);
    if (frame.more === true) return false;
    const places = new Map(this.whole ? [] : this.places);
    for (const entry of this.arriving) {
      if (!filled(entry?.installationId)) continue;
      const channels = Array.isArray(entry.channelIds) ? entry.channelIds.filter(filled) : [];
      if (channels.length) places.set(entry.installationId, channels);
      else places.delete(entry.installationId);
    }
    this.arriving = [];
    this.whole = false;
    this.settleOn(places);
    for (const entry of this.unplaced.splice(0)) this.enqueue(entry);
    return true;
  }

  settleOn(places) {
    this.places = places;
    const list = [...places].flatMap(([installationId, channels]) => channels.map(channelId => Object.freeze({ installationId, channelId })));
    const said = JSON.stringify(list);
    if (said === this.told) return;
    this.told = said;
    this.destinations = Object.freeze(list);
    this.changed(this.destinations);
  }

  // --- the connection ---------------------------------------------------------------------

  /** A connection is ready, to an instance that takes messages or to one that does not. */
  up(supported) {
    this.supported = supported;
    this.whole = true;
    this.arriving = [];
    if (supported) {
      for (const id of [...this.queues.keys()]) this.pump(id);
      return;
    }
    if (this.places?.size) this.settleOn(new Map());
    this.places = null;
    this.rejectAll("unsupported");
  }

  /** The connection is gone. What was under way goes out again on the next one, with its key. */
  down() {
    this.supported = null;
    for (const [entry] of this.queues.values()) if (entry.state === "sent") this.requeue(entry);
  }

  stop() {
    this.stopped = true;
    this.supported = null;
    this.rejectAll("closed");
  }

  rejectAll(code) {
    for (const entry of [...this.unplaced, ...[...this.queues.values()].flat()]) this.fail(entry, code);
  }

  // --- sending ----------------------------------------------------------------------------

  send(options) {
    const wanted = { key: randomUUID(), timeoutMs: defaultTimeoutMs, ...Object.fromEntries(Object.entries(options ?? {}).filter(([, value]) => value !== undefined)) };
    const { installationId, channelId, text, key, timeoutMs } = wanted;
    const detail = fault(wanted);
    if (detail) return Promise.reject(new SendError("invalid_message", { key, detail }));
    if (this.stopped) return Promise.reject(new SendError("closed", { key }));
    if (this.supported === false) return Promise.reject(new SendError("unsupported", { key }));
    return new Promise((resolve, reject) => {
      const entry = {
        // A half of a character that was cut in two would make the whole frame unreadable to the instance.
        installationId, channelId, key, text: trimmed(text).toWellFormed(),
        resolve, reject, deadline: now() + timeoutMs,
        state: "waiting", // "sent" while an answer is awaited, "paused" while the rate is
        timer: null, // resends or resumes
        unanswered: 0 // writes that no answer has come for
      };
      entry.limit = setTimeout(() => this.fail(entry, "timeout", {
        detail: entry.unanswered ? `no receipt came within ${timeoutMs} ms` : `it could not be sent within ${timeoutMs} ms, for want of a connection or behind earlier messages`
      }), timeoutMs);
      this.enqueue(entry);
    });
  }

  enqueue(entry) {
    if (entry.installationId === undefined) {
      if (!this.places) { this.unplaced.push(entry); return; }
      entry.installationId = this.destinations.find(place => place.channelId === entry.channelId)?.installationId;
      if (entry.installationId === undefined) { this.fail(entry, "channel_not_allowed"); return; }
    }
    const queue = this.queues.get(entry.installationId);
    if (queue) queue.push(entry);
    else this.queues.set(entry.installationId, [entry]);
    this.pump(entry.installationId);
  }

  /** Sends the first message of an installation's queue, unless it is on its way or paused. */
  pump(installationId) {
    const entry = this.queues.get(installationId)?.[0];
    if (!entry || !this.supported || entry.state !== "waiting") return;
    const { channelId, key, text } = entry;
    if (!this.write(JSON.stringify({ type: "message.send", installationId, channelId, key, text }))) return;
    entry.unanswered++;
    entry.state = "sent";
    // An instance that could not settle a message says nothing. The same key makes asking again safe.
    entry.timer = setTimeout(() => { this.requeue(entry); this.pump(installationId); }, this.receiptMs);
  }

  requeue(entry) {
    clearTimeout(entry.timer);
    entry.state = "waiting";
  }

  /** Takes `message.result` or `message.error`. */
  answered(frame) {
    const entry = this.queues.get(frame.installationId)?.[0];
    // One that names nothing under way is a second answer to a message sent twice, or came after its time.
    if (entry?.state !== "sent" || entry.channelId !== frame.channelId || entry.key !== frame.key) return;
    entry.unanswered--;
    if (frame.type === "message.result") {
      const { installationId, channelId, key } = entry;
      this.finish(entry);
      entry.resolve(Object.freeze({ messageId: frame.messageId, installationId, channelId, key }));
      return;
    }
    // Both are said once the key was looked up, so no earlier attempt has stored the message.
    if (frame.code === "rate_limited" || frame.code === "conflict") entry.unanswered = 0;
    if (frame.code !== "rate_limited") { this.fail(entry, String(frame.code)); return; }
    const wait = Number.isFinite(frame.retryAfterMs) && frame.retryAfterMs > 0 ? frame.retryAfterMs : 1000;
    if (now() + wait >= entry.deadline) { this.fail(entry, "rate_limited", { retryAfterMs: wait }); return; }
    clearTimeout(entry.timer);
    entry.state = "paused";
    entry.timer = setTimeout(() => { this.requeue(entry); this.pump(entry.installationId); }, wait);
  }

  fail(entry, code, more = {}) {
    this.finish(entry);
    entry.reject(new SendError(code, { key: entry.key, uncertain: entry.unanswered > 0, ...more }));
  }

  /** Takes an entry out, and lets the next one go. */
  finish(entry) {
    clearTimeout(entry.timer);
    clearTimeout(entry.limit);
    this.unplaced = this.unplaced.filter(other => other !== entry);
    const queue = this.queues.get(entry.installationId)?.filter(other => other !== entry);
    if (!queue) return;
    if (queue.length) { this.queues.set(entry.installationId, queue); this.pump(entry.installationId); }
    else this.queues.delete(entry.installationId);
  }
}
