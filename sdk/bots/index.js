// @stellarr/sdk/bots: the server-side end of sdk/BOT-CONTRACT.md, sections 5 and 6.
import { checkBotManifest, directPermission, mentionPermission } from "../dev/bot-manifest.js";
import { gatewayAddress, subprotocol } from "./address.js";
import { diagnose } from "./diagnose.js";
import { Outbox, sendFeature } from "./outbox.js";
import { conversationFeature, Reader, ReadError } from "./reading.js";
import { answerUnits, messageUnits, trimmed } from "./text.js";
import { createDialer } from "./transport.js";
import { voiceFeature, voicePath, voiceProtocol, Voices } from "./voice.js";

export { SendError } from "./outbox.js";
export { ReadError } from "./reading.js";
export { escapeText, splitText } from "./text.js";
export { VoiceError } from "./voice.js";

const defaultFrameBytes = 32 * 1024;
const defaultPingIntervalMs = 20000;
const declineUnits = 200;
const controls = /[\u0000-\u001f\u007f-\u009f]/;
const now = () => performance.now();

class Decline {
  constructor(reason) { this.reason = reason; }
}

/** What a handler returns, instead of text, to end the invocation without a reply. */
export function decline(reason) {
  return new Decline(reason);
}

function manifestsOf(input) {
  if (input === undefined) return null;
  if (!Array.isArray(input)) throw new Error("connectBot: `manifests` must be a list of parsed stellarr.bot.json files.");
  const found = [];
  input.forEach((item, at) => {
    let text;
    try { text = typeof item === "string" ? item : item instanceof Uint8Array ? Buffer.from(item) : JSON.stringify(item); }
    catch { throw new Error(`connectBot: manifests[${at}] cannot be read as JSON.`); }
    if (typeof text !== "string" && !Buffer.isBuffer(text)) throw new Error(`connectBot: manifests[${at}] must be a parsed manifest.`);
    const problems = checkBotManifest(text);
    if (problems.length) throw new Error(`connectBot: manifests[${at}] is not a valid bot manifest:\n  ${problems.join("\n  ")}`);
    found.push(JSON.parse(typeof text === "string" ? text : text.toString("utf8")));
  });
  return found;
}

function logging(hook) {
  const target = hook ?? console;
  const write = level => (...parts) => {
    try { (target[level] ?? target.log ?? (() => {})).call(target, "[stellarr bots]", ...parts); }
    catch { /* a broken logger must not stop the worker */ }
  };
  return { info: write("info"), warn: write("warn"), error: write("error") };
}

const describe = error => (error instanceof Error ? error.stack ?? error.message : String(error));

class Worker {
  constructor({ address, token, commands, onCall, manifests, dialer, log, timing, ca, onDestinations, onState }) {
    this.address = address;
    this.token = token;
    this.commands = commands;
    this.onCall = onCall;
    this.versions = manifests ? new Set(manifests.map(manifest => manifest.version)) : null;
    this.posts = manifests?.some(manifest => manifest.permissions.includes(sendFeature)) ?? false;
    this.plays = manifests?.some(manifest => manifest.permissions.includes(voiceFeature)) ?? false;
    this.dialer = dialer;
    this.log = log;
    this.timing = timing;
    this.link = null;
    this.timer = null;
    this.failures = 0;
    this.stopped = false;
    this.ca = ca;
    this.explained = { at: -Infinity, why: null };
    this.info = { maxFrameBytes: defaultFrameBytes };
    this.state = "connecting";
    this.features = Object.freeze([]);
    this.onState = onState;
    this.onDestinations = onDestinations;
    this.outbox = new Outbox({
      write: text => (this.link?.ready ? this.sendText(this.link, text, [sendFeature]) : false),
      changed: () => this.tell(),
      receiptMs: timing.receiptMs
    });
    this.voices = new Voices({
      send: frame => (this.link?.ready ? this.send(this.link, frame, [voiceFeature]) : false),
      dial: ticket => dialer.open(new URL(voicePath, address.url), { Authorization: `Bearer ${ticket}` }, [voiceProtocol]),
      log, timing
    });
    // interactionId -> { deadline, frame: JSON text of the answer once computed, retry: timer,
    // lapsed: set when prune() removed the entry before any answer was computed,
    // sent: set once the answer's text has been written to a socket,
    // ended: the AbortController of the handler's signal, over: the timer that aborts it }
    this.interactions = new Map();
    this.closed = new Promise(resolve => { this.finishClosed = resolve; });
    this.opened = new Promise(resolve => { this.finishOpened = resolve; });
  }

  // --- connecting -------------------------------------------------------------------------

  /** Says so when the connection is in another state than before. */
  become(state) {
    if (state === this.state) return;
    this.state = state;
    // Later than the code that is changing it, in the order of the changes.
    if (this.onState) queueMicrotask(async () => {
      try { await this.onState(state); }
      catch (error) { this.log.error("onState failed:", describe(error)); }
    });
  }

  connect() {
    if (this.stopped) return;
    this.timer = null;
    const link = { ws: null, opened: false, ready: false, ended: false, features: new Set(), pingIntervalMs: defaultPingIntervalMs, upgrade: null, silence: null };
    this.link = link;
    try {
      link.ws = this.dialer.open(this.address.url, { Authorization: `Bearer ${this.token}` });
    } catch (error) {
      this.log.error("could not open the connection:", describe(error));
      this.lose(link);
      return;
    }
    link.upgrade = setTimeout(() => {
      this.explain();
      this.lose(link, "the instance did not answer the upgrade in time");
    }, this.timing.upgradeTimeoutMs);
    const ws = link.ws;
    ws.addEventListener("open", () => {
      if (link.ended) return;
      link.opened = true;
      clearTimeout(link.upgrade);
      this.listen(link);
    });
    // An error before `open` ends the attempt by itself: Node 22 sends no `close` after a refused upgrade.
    ws.addEventListener("error", () => {
      if (!link.opened && !link.ended) this.explain();
      this.lose(link, link.opened ? "the connection failed" : "the connection could not be opened (refused upgrade, certificate or network)");
    });
    ws.addEventListener("close", event => this.closedBy(link, event.code, event.reason));
    ws.addEventListener("message", event => {
      if (link.ended) return;
      this.listen(link);
      this.receive(link, event.data);
    });
  }

  /** Says why connections cannot be opened: at most once a minute, and the same cause once until a connection is ready. */
  explain() {
    if (now() - this.explained.at < this.timing.explainEveryMs) return;
    this.explained.at = now();
    diagnose(this.address, { request: this.dialer.request, ca: this.ca, timeoutMs: this.timing.upgradeTimeoutMs }).then(why => {
      if (this.stopped || this.link?.ready || why === this.explained.why) return;
      this.explained.why = why;
      this.log.warn("why it could not be opened: " + why);
    });
  }

  /** Nothing has to arrive for twice the ping interval before a connection counts as lost. */
  listen(link) {
    clearTimeout(link.silence);
    link.silence = setTimeout(() => this.lose(link, "nothing arrived for twice the ping interval"), 2 * link.pingIntervalMs);
  }

  /** Ends `link` once; false when it had ended already. */
  end(link) {
    if (link.ended) return false;
    link.ended = true;
    clearTimeout(link.upgrade);
    clearTimeout(link.silence);
    if (this.link === link) this.link = null;
    this.outbox.down();
    try { link.ws?.close(1000); } catch { /* already closing */ }
    return true;
  }

  lose(link, why) {
    if (!this.end(link)) return;
    const delay = this.backoff();
    if (why) this.log.warn(why + "; reconnecting in " + Math.round(delay) + " ms.");
    this.later(delay);
  }

  later(delay, state = "connecting") {
    if (this.stopped) return;
    this.become(state);
    clearTimeout(this.timer);
    this.timer = setTimeout(() => this.connect(), delay);
  }

  backoff() {
    const { baseMs, maxMs, random } = this.timing;
    const ceiling = Math.min(maxMs, baseMs * 2 ** Math.min(this.failures, 30));
    this.failures++;
    return ceiling / 2 + (random() * ceiling) / 2;
  }

  closedBy(link, code, reason) {
    if (!this.end(link)) return;
    const said = reason ? ` (${reason})` : "";
    switch (code) {
      case 4001:
        this.stop(4001, "this connection was superseded by a newer one with the same credential (4001). Run one worker per credential. Not reconnecting.", true);
        return;
      case 4401:
        this.stop(4401, "the instance does not accept this token (4401): it is unknown, revoked or rotated, or the bot's operator changed. The operator needs a new token. Not reconnecting.", true);
        return;
      case 4403:
        this.log.warn(`the bot is disabled on the instance (4403); trying again in ${Math.round(this.timing.disabledRetryMs / 1000)} s.`);
        this.finishOpened(); // a worker should not wait for ever on a disabled bot
        this.later(this.timing.disabledRetryMs, "disabled");
        return;
      case 1001:
        this.log.info("the instance closed the connection after hearing nothing from this worker (1001); reconnecting.");
        this.later(this.timing.baseMs / 2 + (this.timing.random() * this.timing.baseMs) / 2);
        return;
      case 1002:
      case 1009:
        this.log.warn(`the instance closed the connection with ${code}${said}: it could not read a frame this worker sent.`);
        break;
      default:
        this.log.info(`the connection closed with ${code}${said}; reconnecting.`);
    }
    this.later(this.backoff());
  }

  stop(code, why, failed = false) {
    if (this.stopped) return;
    this.stopped = true;
    this.become("closed");
    clearTimeout(this.timer);
    this.voices.stop();
    const ws = this.link?.ws;
    if (this.link) this.end(this.link);
    for (const entry of this.interactions.values()) {
      clearTimeout(entry.retry);
      clearTimeout(entry.over);
      if (entry.frame === null) entry.ended.abort(new ReadError("closed"));
    }
    this.interactions.clear();
    this.outbox.stop();
    if (why) (failed ? this.log.error : this.log.info)(why);
    this.finishOpened();
    const done = () => { this.dialer.close(); this.finishClosed(code); };
    // `closed` settles when the connection is closed, so `await bot.close(); process.exit()` does not cut the
    // closing handshake short. A server that never answers it is waited for a second at most.
    if (!ws || ws.readyState === 3) { done(); return; }
    const timer = setTimeout(done, this.timing.closeWaitMs);
    ws.addEventListener("close", () => { clearTimeout(timer); done(); }, { once: true });
  }

  // --- receiving --------------------------------------------------------------------------

  receive(link, data) {
    if (typeof data !== "string") return; // the protocol speaks text frames only
    let frame;
    try { frame = JSON.parse(data); } catch { return; }
    if (frame === null || typeof frame !== "object" || Array.isArray(frame) || typeof frame.type !== "string") return;
    // A receipt settles the entry it names itself: the prune before it must not call that entry unanswered.
    this.prune(frame.type === "interaction.result" || frame.type === "interaction.error" ? frame.interactionId : undefined);
    switch (frame.type) {
      case "ready": this.ready(link, frame); break;
      case "revisions.changed":
        this.info.revisions = { current: frame.current, pinned: frame.pinned };
        this.revisions(frame);
        break;
      case "ping": this.send(link, { type: "pong" }); break;
      case "command.invoke":
      case "message.invoke": this.invoke(frame).catch(error => this.log.error("could not handle an invocation:", describe(error))); break;
      case "interaction.result": this.interactions.delete(frame.interactionId); break;
      case "interaction.error": this.refused(frame); break;
      case "message.result":
      case "message.error": this.outbox.answered(frame); break;
      case "destinations.changed":
        if (link.features.has(sendFeature) && this.outbox.listed(frame)) this.finishOpened();
        break;
      case "voice.joined":
      case "voice.error":
      case "voice.ticket":
      case "voice.state":
      case "voice.left": this.voices.receive(frame); break;
      default: break; // a frame type this version does not know: ignored, as section 5 says
    }
  }

  ready(link, frame) {
    link.ready = true;
    this.failures = 0;
    this.explained = { at: -Infinity, why: null };
    const positive = value => typeof value === "number" && Number.isFinite(value) && value > 0;
    link.pingIntervalMs = positive(frame.pingIntervalMs) ? frame.pingIntervalMs : defaultPingIntervalMs;
    link.features = new Set(Array.isArray(frame.features) ? frame.features.filter(name => typeof name === "string") : []);
    this.info = {
      maxFrameBytes: positive(frame.maxFrameBytes) ? frame.maxFrameBytes : defaultFrameBytes,
      revisionGraceDays: frame.revisionGraceDays,
      revisions: frame.revisions
    };
    this.features = Object.freeze([...link.features]);
    this.become("ready");
    this.listen(link);
    this.revisions(frame.revisions);
    const sends = link.features.has(sendFeature);
    if (this.posts && !sends)
      this.log.warn("this instance is older than messages a bot sends on its own: bot.send() is refused with \"unsupported\" until it is updated.");
    if (this.onCall && !link.features.has(conversationFeature))
      this.log.warn("this instance is older than bots people can talk to: a message calls nobody there until it is updated.");
    if (this.plays && !link.features.has(voiceFeature))
      this.log.warn("this instance is older than bots that play in voice channels: joinVoice() is refused with \"unsupported\" until it is updated.");
    this.outbox.up(sends);
    if (link.features.has(voiceFeature)) this.voices.up();
    // Where the bot may post follows at once, and the worker counts as connected when it knows.
    if (!sends) this.finishOpened();
    // A reply computed before the connection dropped goes out again, with the same text.
    for (const [id, entry] of this.interactions) {
      if (entry.frame !== null) this.transmit(link, id, entry);
    }
  }

  /** Tells the bot's own code where it may post, once `connectBot` has handed the bot over. */
  tell() {
    if (!this.onDestinations || !this.handedOver) return;
    const list = this.outbox.destinations;
    // Later than the code that awaits connectBot, so that the callback can use the bot.
    setImmediate(async () => {
      if (this.stopped) return;
      try { await this.onDestinations(list); }
      catch (error) { this.log.error("onDestinations failed:", describe(error)); }
    });
  }

  handOver() {
    this.handedOver = true;
    if (this.outbox.told !== null) this.tell();
  }

  revisions(source) {
    const pinned = source?.pinned;
    if (!this.versions || !Array.isArray(pinned)) return;
    for (const version of pinned) {
      if (typeof version === "string" && !this.versions.has(version))
        this.log.warn(`the instance has installations pinned to revision ${version}, and no manifest for it was given: no check covers its handlers.`);
    }
  }

  refused(frame) {
    const entry = this.interactions.get(frame.interactionId);
    if (!entry) return;
    if (frame.code === "rate_limited" && Number.isFinite(frame.retryAfterMs) && frame.retryAfterMs > 0 && entry.frame !== null &&
        now() + frame.retryAfterMs < entry.deadline) {
      clearTimeout(entry.retry);
      entry.retry = setTimeout(() => {
        const link = this.link;
        if (link?.ready && this.interactions.get(frame.interactionId) === entry) this.transmit(link, frame.interactionId, entry);
      }, frame.retryAfterMs);
      return;
    }
    // Every other code says a retry cannot help: expired, access_revoked, conflict, invalid_reply, unknown_interaction.
    this.log.warn(`the instance refused the answer to interaction ${frame.interactionId}: ${frame.code}.`);
    clearTimeout(entry.retry);
    this.interactions.delete(frame.interactionId);
    // The interaction still waits for an answer the instance can take. The caller should not wait with it.
    if (frame.code === "invalid_reply" && entry.call && this.link?.ready)
      this.send(this.link, { type: "interaction.decline", interactionId: frame.interactionId });
  }

  prune(except) {
    const at = now();
    for (const [id, entry] of this.interactions) {
      if (id !== except && entry.deadline <= at) {
        // The handler may still be running: the entry goes, but answer() must still say its reply came late.
        if (entry.frame === null) entry.lapsed = true;
        this.expire(id, entry);
      }
    }
  }

  /** Drops an entry whose window ended; an answer that was computed but not acknowledged is said so, once. */
  expire(id, entry) {
    clearTimeout(entry.retry);
    this.interactions.delete(id);
    if (entry.frame === null) return; // no answer yet: answer() says so if one still comes
    this.log.warn(entry.sent
      ? `no receipt came for the answer to interaction ${id} before its window ended; the instance may or may not have taken it.`
      : `the answer to interaction ${id} could not be sent before its window ended; not sent.`);
  }

  // --- handlers ---------------------------------------------------------------------------

  /** Runs the handler of a command, or `onCall` for a message that called the bot. */
  async invoke(frame) {
    const call = frame.type === "message.invoke";
    const id = frame.interactionId;
    if (typeof id !== "string" || id === "" || (!call && typeof frame.name !== "string")) {
      this.log.warn(`ignored a ${frame.type} without an interactionId${call ? "" : " and a name"}.`);
      return;
    }
    if (this.interactions.has(id)) return; // an interaction is handled once
    const left = Number.isFinite(frame.ttlMs) ? frame.ttlMs : Date.parse(frame.expiresAt) - Date.now();
    const deadline = now() + (Number.isFinite(left) ? left : defaultPingIntervalMs - 5000);
    const entry = { deadline, call, frame: null, retry: null, lapsed: false, sent: false, ended: new AbortController(), over: null };
    this.interactions.set(id, entry);

    const name = call ? "onCall" : frame.name;
    const handler = call ? this.onCall : Object.hasOwn(this.commands, name) ? this.commands[name] : undefined;
    if (typeof handler !== "function") {
      this.log.error(call
        ? `a message called the bot, and there is no \`onCall\` (interaction ${id}); declined.`
        : `no handler for the command "${name}" (interaction ${id}); declined.`);
      this.answer(id, entry, { type: "interaction.decline", interactionId: id });
      return;
    }
    entry.over = setTimeout(() => entry.ended.abort(new ReadError("interaction_ended")), deadline - now());
    let outcome;
    try { outcome = await handler(this.contextOf(frame, entry)); }
    catch (error) {
      const late = entry.lapsed || now() >= entry.deadline; // answer() then logs that nothing was sent
      this.log.error(`the handler of "${name}" threw (interaction ${id})${late ? "" : "; declined"}:`, describe(error));
      this.answer(id, entry, { type: "interaction.decline", interactionId: id });
      return;
    } finally { clearTimeout(entry.over); }
    this.answer(id, entry, this.frameFor(id, name, outcome, call ? answerUnits : messageUnits));
  }

  /** What a handler is given: the fields of the frame, and what it can read while it answers. */
  contextOf({ type, ...fields }, entry) {
    const reader = new Reader({
      origin: this.address.origin, token: this.token, id: fields.interactionId, messageId: fields.messageId, ended: entry.ended,
      request: (url, options) => this.dialer.request(url, options),
      supported: () => this.features.includes(conversationFeature),
      left: () => entry.deadline - now()
    });
    const context = {
      ...fields,
      signal: entry.ended.signal,
      history: options => reader.history(options),
      attachment: (file, options) => reader.attachment(file, options),
      joinVoice: () => this.voices.join(fields, this.features.includes(voiceFeature))
    };
    if (entry.call) Object.defineProperties(context, {
      message: { enumerable: true, get: () => reader.message },
      repliedTo: { enumerable: true, get: () => reader.repliedTo }
    });
    return context;
  }

  /** The frame a handler's outcome becomes: only ones the instance accepts. */
  frameFor(id, name, outcome, units) {
    const bare = { type: "interaction.decline", interactionId: id };
    if (outcome instanceof Decline) {
      const reason = outcome.reason;
      if (reason === undefined || reason === null) return bare;
      if (typeof reason === "string" && reason.length > 0 && reason.length <= declineUnits && !controls.test(reason))
        return { ...bare, reason: reason.toWellFormed() };
      this.log.warn(`the decline reason of "${name}" was dropped: it must be up to ${declineUnits} characters without control characters.`);
      return bare;
    }
    if (typeof outcome === "string") {
      const measured = trimmed(outcome).length;
      if (measured >= 1 && measured <= units) {
        // Half of a character that was cut in two would make the whole frame unreadable to the instance.
        const reply = { type: "interaction.reply", interactionId: id, text: outcome.toWellFormed() };
        if (Buffer.byteLength(JSON.stringify(reply)) <= this.info.maxFrameBytes) return reply;
        this.log.error(`the reply of "${name}" does not fit the instance's frame limit of ${this.info.maxFrameBytes} bytes; declined.`);
        return bare;
      }
      this.log.error(`the reply of "${name}" must be 1 to ${units} UTF-16 units after white space is trimmed from both ends, and not blank (it was ${measured}); declined.`);
      return bare;
    }
    this.log.warn(`the handler of "${name}" returned ${outcome === undefined || outcome === null ? "nothing" : typeof outcome}, not text or decline(); declined.`);
    return bare;
  }

  answer(id, entry, frame) {
    if (this.stopped) return;
    if (entry.lapsed) {
      this.log.warn(`the answer to interaction ${id} came after its window; not sent.`);
      return;
    }
    if (this.interactions.get(id) !== entry) return;
    if (now() >= entry.deadline) {
      this.log.warn(`the answer to interaction ${id} came after its window; not sent.`);
      this.interactions.delete(id);
      return;
    }
    entry.frame = JSON.stringify(frame);
    if (this.link?.ready) this.transmit(this.link, id, entry);
  }

  transmit(link, id, entry) {
    if (entry.deadline <= now()) { this.expire(id, entry); return; }
    if (this.sendText(link, entry.frame)) entry.sent = true;
  }

  // --- sending ----------------------------------------------------------------------------

  /** `requires` names the `ready.features` entries a frame or field needs. */
  send(link, frame, requires = []) {
    return this.sendText(link, JSON.stringify(frame), requires);
  }

  sendText(link, text, requires = []) {
    const missing = requires.filter(name => !link.features.has(name));
    if (missing.length) { this.log.warn(`not sent: the instance does not list the feature ${missing.join(", ")}.`); return false; }
    if (Buffer.byteLength(text) > this.info.maxFrameBytes) { this.log.error("not sent: the frame is over the instance's limit."); return false; }
    if (link.ended || link.ws?.readyState !== 1) return false;
    try { link.ws.send(text); return true; }
    catch (error) { this.log.warn("could not send a frame:", describe(error)); return false; }
  }
}

const timingOf = internal => ({
  upgradeTimeoutMs: 10000,
  disabledRetryMs: 60000,
  closeWaitMs: 1000,
  receiptMs: 15000,
  explainEveryMs: 60000,
  voiceAnswerMs: 10000,
  voiceSilenceMs: 5000,
  baseMs: 500,
  maxMs: 30000,
  random: Math.random,
  ...internal
});

/**
 * Connects a worker to an instance's bot gateway and serves `commands` until it is closed or the
 * instance stops it for good (4001, 4401). Resolves once the first connection has settled: after
 * `ready` and the list of where the bot may post, or when the instance has already refused the credential or
 * reported the bot disabled.
 * A connection that cannot be made is retried, with the cause logged, until `signal` aborts.
 */
export async function connectBot(options) {
  if (options === null || typeof options !== "object") throw new Error("connectBot: options are required.");
  const { instance, token, commands = {}, allowPlaintext, ca, logger, signal, onCall, onDestinations, onState, stopOnSignals = false } = options;
  const address = gatewayAddress(instance, { allowPlaintext });
  if (typeof token !== "string" || token === "")
    throw new Error("connectBot: `token` is missing. It is the credential Cockpit showed once for this bot; is the variable you keep it in set?");
  if (!/^[\x21-\x7e]+$/.test(token))
    throw new Error("connectBot: `token` must be the credential exactly as Cockpit showed it, without spaces, line ends or \"Bearer\".");
  if (commands === null || typeof commands !== "object" || Array.isArray(commands) ||
      Object.values(commands).some(handler => typeof handler !== "function"))
    throw new Error("connectBot: `commands` must map each command name to a handler function.");
  for (const [name, callback] of Object.entries({ onCall, onDestinations, onState }))
    if (callback !== undefined && typeof callback !== "function") throw new Error(`connectBot: \`${name}\` must be a function.`);
  const manifests = manifestsOf(options.manifests);
  if (manifests) {
    const missing = [...new Set(manifests.flatMap(manifest => manifest.commands.map(command => command.name)))]
      .filter(name => !Object.hasOwn(commands, name));
    if (missing.length)
      throw new Error(`connectBot: no handler for the declared command${missing.length > 1 ? "s" : ""} ${missing.map(name => `"${name}"`).join(", ")}.`);
    const called = [mentionPermission, directPermission].find(name => manifests.some(manifest => manifest.permissions.includes(name)));
    if (!onCall && called) throw new Error(`connectBot: the manifest asks for "${called}", and there is no \`onCall\` to answer with.`);
  }
  if (signal?.aborted) throw signal.reason;
  const dialer = createDialer({ protocols: [subprotocol], ca });
  const worker = new Worker({ address, token, commands, onCall, manifests, dialer, log: logging(logger), timing: timingOf(options.internals), ca, onDestinations, onState });
  const settled = new Promise((resolve, reject) => {
    worker.opened.then(resolve);
    // Without this a worker that cannot reach the instance would wait, retrying, with no way to give up.
    signal?.addEventListener("abort", () => { worker.stop(1000); reject(signal.reason); }, { once: true });
  });
  if (stopOnSignals) {
    // Once: a second signal does what it does without the SDK, which is to end the process.
    const stop = () => { worker.stop(1000); };
    for (const name of ["SIGTERM", "SIGINT"]) process.once(name, stop);
    worker.closed.then(() => { for (const name of ["SIGTERM", "SIGINT"]) process.removeListener(name, stop); });
  }
  worker.connect();
  await settled;
  worker.handOver();
  return Object.freeze({
    closed: worker.closed,
    get state() { return worker.state; },
    get features() { return worker.features; },
    get destinations() { return worker.outbox.destinations; },
    send: options => worker.outbox.send(options),
    close() {
      worker.stop(1000);
      return worker.closed;
    }
  });
}
