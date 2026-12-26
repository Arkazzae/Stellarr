// The channel of the test instance, and the private conversations members have with the bot: what was said there, who a
// message calls, and what the bot may read of it while it answers (section 5, "Conversations" and "In private", of
// sdk/BOT-CONTRACT.md).
import { randomUUID } from "node:crypto";

const mostMessages = 200;
const mostBytes = 100 * 1024 * 1024;
/** What a bot reads: the interaction, what of it, and which file. */
export const readPath = /^\/api\/bot\/interactions\/([^/]+)\/(messages|attachments)(?:\/([^/]+))?$/;
const code = /```[\s\S]*?(?:```|$)|`[^`\n]*`/g;

/** Whether `text` names the bot. Simpler than the instance's reader of mentions, which knows more ways to write code. */
export function names(text, slug) {
  return [...text.replace(code, " ").matchAll(/(?<![\w@./-])@([\w.-]+)/g)].some(([, name]) => name.replace(/\.+$/, "").toLowerCase() === slug);
}

/** Whether an answer is as long as an instance takes one: 20,000 units, and up to 100,000 with fenced code. */
export function answerFits(text) {
  return text.length >= 1 && text.length <= 100000 && (text.length <= 20000 || text.replace(/```[\s\S]*?(?:```|$)/g, "").length <= 20000);
}

/** The people of the instance and its bot, who are the same ones in every chat. */
export class People {
  constructor({ slug, name }) {
    this.self = { id: randomUUID(), kind: "self", name, handle: slug };
    this.members = new Map(); // name -> author
  }

  member(name) {
    if (!this.members.has(name)) this.members.set(name, { id: randomUUID(), kind: "member", name, handle: name.toLowerCase().replace(/[^a-z0-9_.-]+/g, "") });
    return this.members.get(name);
  }
}

export class Chat {
  /** `direct` is a private conversation, which the bot reads whatever its manifest asks for. */
  constructor({ reads, direct = false }) {
    this.id = randomUUID();
    this.direct = direct;
    this.reads = reads || direct;
    this.messages = []; // oldest first; `files` holds the bytes
    this.open = new Map(); // interactionId -> what it may read, while it is pending
  }

  add(author, text, { replyTo = null, attachments = [] } = {}) {
    if (replyTo !== null && !this.find(replyTo)) throw new Error("say: `replyTo` must be the id of a message of this instance.");
    const files = attachments.map(({ name, type, bytes, width = null, height = null }) => {
      if (typeof name !== "string" || typeof type !== "string" || !(bytes instanceof Uint8Array)) throw new Error("say: an attachment has a `name`, a `type` and `bytes` (a Buffer or a Uint8Array).");
      return { bytes, shown: { id: randomUUID(), name, type, size: bytes.length, width, height } };
    });
    const message = { files, shown: { id: randomUUID(), author, text, createdAt: new Date().toISOString(), editedAt: null, replyTo, attachments: files.map(file => file.shown) } };
    this.messages.push(message);
    return message.shown;
  }

  find(id) { return this.messages.find(message => message.shown.id === id); }

  /** An interaction begins. `source` is the id of the message that called the bot; a command has none. */
  begin(interactionId, source) {
    const called = source === undefined ? null : this.find(source);
    const at = called === null || this.direct ? this.messages.length : this.messages.indexOf(called) + 1;
    const parent = called?.shown.replyTo ? this.find(called.shown.replyTo) : null;
    const inReach = (this.reads ? this.messages.slice(0, at) : [parent, called].filter(Boolean)).toReversed();
    // The first page goes back to the calling message, whatever it is asked for.
    const least = inReach.indexOf(called) + 1;
    this.open.set(interactionId, { command: called === null, inReach, least, parent, handed: new Set([called, parent].filter(Boolean)), bytes: 0 });
  }

  end(interactionId) { this.open.set(interactionId, null); }

  /** Answers a read of the bot at `path`, the match of `readPath`: `[status, code or JSON]`, or `[200, { file }]`. */
  read([, id, what, file], query) {
    const reading = this.open.get(id);
    if (reading === undefined || (what === "messages") !== (file === undefined)) return [404];
    if (reading === null) return [410, "interaction_ended"];
    if (reading.command && !this.reads) return [403, "not_permitted"];
    return what === "messages" ? this.page(reading, query) : this.file(reading, file);
  }

  page(reading, query) {
    const limit = Number(query.get("limit") ?? 50);
    const before = query.get("before");
    const from = before === null ? 0 : reading.inReach.findIndex(message => message.shown.id === before) + 1;
    if (!Number.isInteger(limit) || limit < 1 || limit > 100 || (before !== null && from === 0)) return [400];
    const messages = [];
    for (const message of reading.inReach.slice(from, before === null ? Math.max(limit, reading.least) : from + limit)) {
      if (reading.handed.size >= mostMessages && !reading.handed.has(message)) break;
      reading.handed.add(message);
      messages.push(message.shown);
    }
    const next = reading.inReach[from + messages.length];
    return [200, {
      messages, more: next !== undefined && (reading.handed.size < mostMessages || reading.handed.has(next)),
      repliedTo: before === null ? reading.parent?.shown ?? null : null, channel: this.direct ? null : { name: "general" }, server: { name: "Test" }
    }];
  }

  file(reading, id) {
    const file = [...reading.handed].flatMap(message => message.files).find(item => item.shown.id === id);
    if (!file) return [404];
    if (reading.bytes + file.bytes.length > mostBytes) return [413, "attachment_limit"];
    reading.bytes += file.bytes.length;
    return [200, { file }];
  }
}
