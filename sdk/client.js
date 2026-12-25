import { connectPort, createMedia } from "./media.js";

const pollInterval = 200;
// Room presence expires after five seconds without a call.
const heartbeatInterval = 2000;
const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
// A refusal that names its reason (`code`, from shared storage) is final.
const transient = error => error.code === undefined && (!error.status || error.status >= 500);
const clone = value => structuredClone(value);

function embeddedTransport() {
  const channel = new MessageChannel();
  const pending = new Map();
  let serial = 0;
  channel.port1.onmessage = ({ data }) => {
    if (data?.update) { send.onUpdate?.(data.update); return; }
    if (data?.shell) { send.onShell?.(data.shell); return; }
    const call = pending.get(data?.id);
    if (!call) return;
    if (typeof data.error === "string") {
      const message = data.error || `Activity request failed (HTTP ${data.status}).`;
      call.reject(Object.assign(new Error(message), { status: data.status, ...(typeof data.code === "string" ? { code: data.code } : {}) }));
    } else call.resolve(data.value);
  };
  connectPort("stellarr:dev-connect:v1", channel.port2);
  const send = input => new Promise((resolve, reject) => {
    const id = ++serial;
    const finish = fn => value => {
      clearTimeout(timer);
      pending.delete(id);
      fn(value);
    };
    const timer = setTimeout(() => {
      pending.delete(id);
      reject(new Error("The Stellarr session did not respond."));
    }, 12000);
    pending.set(id, { resolve: finish(resolve), reject: finish(reject) });
    channel.port1.postMessage({ id, input });
  });
  send.close = () => {
    channel.port1.close();
    for (const call of pending.values()) call.reject(new Error("The Stellarr session closed."));
  };
  return send;
}

// Errors the activity throws, kept from the moment this module loads until a
// session opens. A host that shows them, as stellarr dev does, says
// `devIssues: true` in `open`; then they go to it, at most ten a second.
// Anywhere else nobody listens any more and the kept ones are dropped.
const issueLimits = { kept: 20, perSecond: 10, message: 512, source: 512, stack: 2048 };
const keptIssues = [];
let issueSink = null;
const clipped = (value, length) => {
  if (value === undefined || value === null) return undefined;
  let text;
  try { text = String(value); } catch { return undefined; }
  return text.length > length ? text.slice(0, length - 1) + "…" : text;
};
const whole = value => Number.isSafeInteger(value) && value >= 0 ? value : undefined;
function describeThrown(value) {
  if (value instanceof Error) return { message: (value.name && value.name !== "Error" ? value.name + ": " : "") + value.message, stack: value.stack };
  let message;
  try { message = typeof value === "string" ? value : JSON.stringify(value) ?? String(value); }
  catch { message = Object.prototype.toString.call(value); }
  return { message };
}
function heardIssue(issue) {
  if (issueSink) issueSink(issue);
  else if (keptIssues.length < issueLimits.kept) keptIssues.push(issue);
}
function onThrown(event) {
  // Only script errors reach the window: a resource that fails to load does not bubble.
  if (typeof ErrorEvent === "function" && !(event instanceof ErrorEvent)) return;
  const thrown = event.error === undefined || event.error === null ? { message: event.message } : describeThrown(event.error);
  heardIssue({ kind: "error", message: clipped(thrown.message || event.message || "Script error.", issueLimits.message),
    source: clipped(event.filename || undefined, issueLimits.source), line: whole(event.lineno), column: whole(event.colno),
    stack: clipped(thrown.stack, issueLimits.stack) });
}
function onRejected(event) {
  const thrown = describeThrown(event.reason);
  heardIssue({ kind: "rejection", message: clipped(thrown.message || "A promise was rejected.", issueLimits.message),
    stack: clipped(thrown.stack, issueLimits.stack) });
}
const listensForIssues = typeof globalThis.addEventListener === "function";
if (listensForIssues) {
  globalThis.addEventListener("error", onThrown);
  globalThis.addEventListener("unhandledrejection", onRejected);
}
/** After `open`: sends what was kept and what comes next through `send`, or stops listening. */
function reportIssues(shown, send) {
  if (!shown) {
    if (listensForIssues) {
      globalThis.removeEventListener("error", onThrown);
      globalThis.removeEventListener("unhandledrejection", onRejected);
    }
    keptIssues.length = 0;
    return;
  }
  const sent = [];
  issueSink = issue => {
    const now = Date.now();
    while (sent.length && sent[0] <= now - 1000) sent.shift();
    if (sent.length >= issueLimits.perSecond) return;
    sent.push(now);
    send(issue);
  };
  for (const issue of keptIssues.splice(0)) issueSink(issue);
}

function notify(listener, ...values) {
  try { listener(...values); }
  catch (error) { globalThis.reportError?.(error); }
}

function observable(initial) {
  let current = initial;
  const listeners = new Set();
  return {
    api: {
      get: () => clone(current),
      subscribe(listener) {
        listeners.add(listener);
        notify(listener, clone(current));
        return () => listeners.delete(listener);
      },
    },
    update(value) {
      if (JSON.stringify(current) === JSON.stringify(value)) return;
      current = value;
      for (const listener of listeners) notify(listener, clone(value));
    },
  };
}

/** Classify the primary pointer and the physical screen, even inside a narrow frame. */
export function detectDevice() {
  if (!window.matchMedia?.("(pointer: coarse)").matches) return "desktop";
  return Math.min(window.screen.width, window.screen.height) >= 600 ? "tablet" : "phone";
}

/** The dock as the frame hears it; anything else the host says is dropped. */
function dockState(value) {
  const height = Number(value?.height);
  return { fullscreen: value?.fullscreen === true, visible: value?.visible === true, held: value?.held === true,
    height: Number.isFinite(height) && height > 0 ? Math.round(height) : 0 };
}

/** The keyboard in full screen as the frame hears it. */
const keyboardState = value => ({ locked: value?.locked === true });

/** What a page asks of its host while anyone in the frame holds it: `ask` hears the first hold and the last release. */
function counted(ask) {
  let holds = 0;
  return () => {
    let holding = true;
    if (++holds === 1) ask("hold");
    return {
      release() {
        if (!holding) return;
        holding = false;
        if (--holds === 0) ask("release");
      },
    };
  };
}

// What editing text needs, in a field the player types in.
const editingKeys = new Set(["a", "b", "c", "i", "u", "v", "x", "y", "z", "arrowleft", "arrowright", "arrowup", "arrowdown",
  "backspace", "delete", "end", "enter", "home", "insert"]);
const typesText = target => target?.isContentEditable === true || /^(?:input|select|textarea)$/i.test(target?.tagName ?? "");
/**
 * Whether a key is a browser shortcut a page may keep: a combination with
 * Ctrl, Alt or Cmd, or a function key. Full screen (F11) and the developer
 * tools (F12) stay the browser's. In a text field so does everything that
 * edits or types: AltGr is Ctrl+Alt on Windows, and Option writes letters on a Mac.
 * Ctrl and Cmd alone do nothing in a browser; Alt alone opens Firefox's menu.
 */
function browserShortcut({ key = "", ctrlKey, altKey, metaKey }, target) {
  if (key === "Control" || key === "Meta") return false;
  if (/^F\d{1,2}$/.test(key)) return key !== "F11" && key !== "F12";
  if (!typesText(target)) return ctrlKey || altKey || metaKey;
  return (ctrlKey || metaKey) && !altKey && !editingKeys.has(key.toLowerCase());
}
/** The path starts in the field itself, where `target` names only the component whose shadow tree holds it. */
function keepShortcut(event) { if (browserShortcut(event, event.composedPath()[0])) event.preventDefault(); }
// An object, as removeEventListener in Node 22 and 24 reads no boolean, and would keep the listener.
const whileCapturing = { capture: true };

function deviceTheme(dark) {
  return { mode: dark ? "dark" : "light", colors: dark
    ? { background: "#17191d", surface: "#24272d", text: "#f2f3f5", muted: "#b1b7c2", accent: "#90b8ff", border: "#474c55" }
    : { background: "#ffffff", surface: "#f4f5f7", text: "#20242a", muted: "#596371", accent: "#285baf", border: "#c8ced6" } };
}

function encodeMessage(data) {
  if (data instanceof ArrayBuffer || ArrayBuffer.isView(data)) {
    const bytes = data instanceof ArrayBuffer ? new Uint8Array(data) : new Uint8Array(data.buffer, data.byteOffset, data.byteLength);
    let parts = "";
    for (let i = 0; i < bytes.length; i += 8192) parts += String.fromCharCode(...bytes.subarray(i, i + 8192));
    return { data: btoa(parts), binary: true, bytes: bytes.byteLength };
  }
  const json = JSON.stringify(data);
  if (json === undefined) throw new Error("Expected JSON data or bytes.");
  return { data: JSON.parse(json), binary: false, bytes: new TextEncoder().encode(json).length };
}

// Every rejection of `session.storage` carries one of these as `error.code`.
const storageCodes = ["permission", "readOnly", "conflict", "notFound", "tooLarge", "quota", "rateLimited", "unavailable", "failed"];
const storageError = (code, message) => Object.assign(new Error(message), { name: "StorageError", code });
// The server checks the same (sdk/dev/room.js); checking here first saves a
// round trip and names the fault before anything is sent.
const unsafeKey = /[\u0000-\u001f\u007f-\u009f]|[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
const byteLength = text => new TextEncoder().encode(text).length;
function recordKey(key, field = "key") {
  if (typeof key !== "string" || !key || unsafeKey.test(key))
    throw new TypeError(`Expected a record ${field}: a nonempty string without control characters.`);
  if (byteLength(key) > 256) throw storageError("tooLarge", `The record ${field} is longer than 256 bytes.`);
  return key;
}
/** The exact JSON once, so a later change by the caller cannot alter a retry. */
function storedJson(value, limit, what) {
  const text = JSON.stringify(value);
  if (text === undefined) throw new TypeError(`Expected JSON ${what}.`);
  if (byteLength(text) > limit) throw storageError("tooLarge", `The ${what} is larger than ${limit / 1024} KiB.`);
  return JSON.parse(text);
}
function revisionOf(expected) {
  if (expected !== undefined && (!Number.isSafeInteger(expected) || expected < 0))
    throw new TypeError("Expected a revision: a whole number from 0.");
  return expected;
}
function pageSize(value, low, high, what) {
  if (value !== undefined && (!Number.isSafeInteger(value) || value < low || value > high))
    throw new RangeError(`Expected ${what} from ${low} to ${high}.`);
  return value;
}
function orderOf(order) {
  if (order !== undefined && order !== "desc" && order !== "asc") throw new TypeError('Expected the order "desc" or "asc".');
  return order;
}
function personOf(person, what) {
  if (person !== undefined && (typeof person !== "string" || !person)) throw new TypeError(`Expected ${what} as a participant id.`);
  return person;
}
// The server names each file, and keeps a plain media type as metadata.
const fileId = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const mediaType = /^[a-z0-9][a-z0-9!#$&^_.+-]{0,63}\/[a-z0-9][a-z0-9!#$&^_.+-]{0,63}$/;
const fileBytes = 16 * 1024 * 1024;
function fileIdOf(id, what = "file id") {
  if (typeof id !== "string") throw new TypeError(`Expected a ${what}.`);
  if (!fileId.test(id)) throw storageError("notFound", "No such file.");
  return id;
}
/** The name and media type a file is kept under: given, or the File's own. */
function fileMeta(blob, name, type) {
  if (!(blob instanceof Blob)) throw new TypeError("Expected a Blob or a File.");
  if (blob.size > fileBytes) throw storageError("tooLarge", "The file is larger than 16 MiB.");
  const named = name ?? (typeof blob.name === "string" && blob.name ? blob.name : "file");
  if (typeof named !== "string" || !named || unsafeKey.test(named))
    throw new TypeError("Expected a file name: a nonempty string without control characters.");
  if (byteLength(named) > 256) throw storageError("tooLarge", "The file name is longer than 256 bytes.");
  if (type !== undefined) {
    if (typeof type !== "string" || !mediaType.test(type)) throw new TypeError("Expected a media type such as image/png, without parameters.");
    return { name: named, type };
  }
  const own = blob.type.split(";")[0].trim().toLowerCase();
  return { name: named, type: mediaType.test(own) ? own : "application/octet-stream" };
}

/** Join the activity running in the surrounding Stellarr page or local development room. */
export async function connect({ initialState = {} } = {}) {
  if (window.parent === window) throw new Error("Open this activity through Stellarr or run stellarr dev.");
  const transport = embeddedTransport();
  const frame = crypto.randomUUID();
  const request = input => transport({ ...input, frame });
  const started = performance.now();
  let opened;
  try { opened = await request({ op: "open", initialState, roomEvents: true }); }
  catch (error) { transport.close?.(); throw error; }
  // The host's answer to an issue never reaches the activity.
  reportIssues(opened.devIssues === true, issue => void request({ op: "devIssue", ...issue }).catch(() => {}));
  const launchMode = opened.launchMode === "personal" ? "personal" : "voice";
  const context = { standalone: opened.standalone ?? false, me: opened.me, sessionId: opened.sessionId,
    launchMode, place: launchMode === "personal" ? null : opened.place ?? null,
    locale: opened.locale ?? navigator.language, device: opened.device ?? detectDevice() };
  const locale = observable(context.locale);
  const device = observable(context.device);
  const { limits, permissions = [] } = opened;
  const hosted = opened.authority === "host";
  const me = context.me.id;
  let clockOffset = opened.now - (started + performance.now()) / 2;
  let { state, revision } = opened.changes[0];
  let { version, epoch } = opened;
  const participants = observable(opened.participants);
  const seats = observable(opened.seats);
  const host = observable(opened.host);
  const assignment = observable(opened.assignment);
  const connection = observable("connected");
  // A host that draws a dock says so when the frame opens; anywhere else the
  // dock stays hidden and holding it does nothing.
  const shellHost = opened.shell?.dock !== undefined;
  const dock = observable(dockState(opened.shell?.dock));
  // The same for the keyboard, which the page offers a release that declares `input.keyboardLock`.
  const keyboardHost = opened.shell?.keyboard !== undefined;
  const keyboard = observable(keyboardState(opened.shell?.keyboard));
  const scheme = window.matchMedia?.("(prefers-color-scheme: dark)");
  let explicitTheme = opened.theme;
  const theme = observable(explicitTheme ?? deviceTheme(scheme?.matches));
  const onScheme = () => { if (!explicitTheme) theme.update(deviceTheme(scheme?.matches)); };
  scheme?.addEventListener("change", onScheme);
  const stateListeners = new Set();
  const subscriptions = new Map();
  const handlers = new Map();
  const outbox = [];
  let timer;
  let closed = false;
  let reading = false;
  let immediateRead = false;
  let readAgain = false;
  const settlements = new Set();
  let sendsInFlight = 0;
  let deciding = false;
  let sequence = 0;
  let writes = Promise.resolve();
  let media;

  function apply(result) {
    if (closed) return;
    if (result.version >= version && Array.isArray(result.participants)) {
      version = result.version;
      epoch = result.epoch;
      context.me = result.participants.find(person => person.id === me) ?? context.me;
      participants.update(result.participants);
      seats.update(result.seats);
      assignment.update(result.assignment);
      host.update(result.host);
    }
    if (result.theme) { explicitTheme = result.theme; theme.update(result.theme); }
    for (const item of result.changes ?? []) {
      if (item.revision <= revision) continue;
      state = item.state;
      revision = item.revision;
      for (const listener of stateListeners) notify(listener, clone(state), revision);
    }
  }

  function finish() {
    if (closed) return;
    closed = true;
    issueSink = null;
    clearTimeout(timer);
    for (const notify of settlements) notify();
    window.removeEventListener("pagehide", onHide);
    window.removeEventListener("keydown", keepShortcut, whileCapturing);
    scheme?.removeEventListener("change", onScheme);
    media?.dispose?.();
    connection.update("closed");
    outbox.length = 0;
  }

  function depart(op) {
    if (closed) return Promise.resolve();
    const reply = request({ op });
    finish();
    return reply.then(() => {}).finally(() => transport.close?.());
  }
  function onHide(event) { if (!event.persisted) void depart("disconnect").catch(() => {}); }
  window.addEventListener("pagehide", onHide);
  function assertOpen() { if (closed) throw new Error("The Stellarr session closed."); }

  async function retry(input) {
    let backoff = pollInterval;
    for (;;) {
      assertOpen();
      try { return await request(input); }
      catch (error) {
        if (!transient(error) || closed) throw error;
        await delay(backoff);
        backoff = Math.min(2000, 2 * backoff);
      }
    }
  }

  async function processCommand(packet) {
    if (deciding || !packet.command || packet.commandRevision !== revision || packet.epoch !== epoch) return;
    deciding = true;
    let answered = false;
    const { from, id, kind, data } = packet.command;
    const input = { op: "decide", from, id, epoch, version: packet.version, expected: revision };
    try {
      let decision;
      try {
        const handler = handlers.get(kind);
        if (!handler) throw new Error("Unknown command: " + kind);
        const value = await handler(clone(data), { from, id }, clone(state), { assignments: clone(packet.checkpoint) });
        decision = { patch: value?.patch, result: value?.result, assignments: value?.assignments };
      } catch (error) { decision = { error: String(error?.message ?? error).slice(0, 512) }; }
      try { apply(await retry({ ...input, ...decision })); answered = true; }
      catch (error) {
        if ([400, 413].includes(error.status)) {
          apply(await retry({ ...input, error: error.message.slice(0, 512) }));
          answered = true;
        }
      }
    } finally {
      deciding = false;
      if (answered && opened.roomEvents) wakeRead();
    }
  }

  function deliver(message) {
    const value = message.binary ? Uint8Array.from(atob(message.data), char => char.charCodeAt(0)) : message.data;
    for (const listener of subscriptions.get(message.kind) ?? []) notify(listener, clone(value), { from: message.from });
  }

  function wakeRead() {
    if (closed) return;
    if (reading) { readAgain = true; return; }
    if (immediateRead) return;
    immediateRead = true;
    clearTimeout(timer);
    timer = setTimeout(poll, 0);
  }
  transport.onShell = shell => {
    if (closed) return;
    if (shellHost) dock.update(dockState(shell.dock));
    if (keyboardHost) keyboard.update(keyboardState(shell.keyboard));
  };
  const askShell = asked => { if (!closed) void request({ op: "shell", ...asked }).catch(() => {}); };
  const held = (offered, hold) => () => closed || !offered ? { release() {} } : hold();
  const holdDock = held(shellHost, counted(asked => askShell({ dock: asked })));
  const holdKeyboard = held(keyboardHost, counted(asked => {
    if (asked === "hold") window.addEventListener("keydown", keepShortcut, whileCapturing);
    else window.removeEventListener("keydown", keepShortcut, whileCapturing);
    askShell({ keyboard: asked });
  }));

  transport.onUpdate = update => {
    if (closed || !opened.roomEvents) return;
    if (update.message) { deliver(update.message); return; }
    if (update.settled) for (const notify of settlements) notify(update.settled);
    wakeRead();
  };

  async function poll() {
    reading = true;
    immediateRead = false;
    const began = performance.now();
    try {
      const packet = await request({ op: "read", after: revision, version, roomEvents: !!opened.roomEvents });
      if (closed) return;
      clockOffset = packet.now - (began + performance.now()) / 2;
      connection.update("connected");
      context.locale = packet.locale ?? opened.locale ?? navigator.language;
      context.device = packet.device ?? detectDevice();
      locale.update(context.locale);
      device.update(context.device);
      apply(packet);
      for (const message of packet.messages ?? []) deliver(message);
      hear(packet);
      void processCommand(packet).catch(() => {});
    } catch (error) {
      if (closed) return;
      if ([401, 403, 404, 410].includes(error.status)) { finish(); transport.close?.(); }
      else connection.update("reconnecting");
    } finally {
      reading = false;
      const interval = opened.roomEvents ? heartbeatInterval : pollInterval;
      immediateRead = readAgain;
      if (!closed) timer = setTimeout(poll, readAgain ? 0 : interval);
      readAgain = false;
    }
  }

  async function commit(change, writeEpoch) {
    const writeId = ++sequence;
    for (;;) {
      assertOpen();
      const after = revision;
      const functional = typeof change === "function";
      const patch = functional ? change(clone(state)) : change;
      if (patch === undefined && functional) return;
      const result = await retry({ op: "write", after, patch, sequence: writeId,
        expected: functional ? after : undefined, epoch: hosted ? writeEpoch : undefined });
      apply(result);
      if (!result.conflict) return result.revision;
    }
  }

  function flushMessages() {
    // Hub calls run in wire order. Keep a small window so RTT does not limit
    // the send rate to a single message per network round trip.
    const windowSize = opened.roomEvents ? 4 : 1;
    while (!closed && outbox.length && sendsInFlight < windowSize) {
      const packet = outbox.shift();
      sendsInFlight++;
      void request(packet).catch(() => {}).finally(() => {
        sendsInFlight--;
        flushMessages();
      });
    }
  }

  function send(kind, data, { to, latest = false } = {}) {
    if (closed || connection.api.get() !== "connected" || typeof kind !== "string" || !kind || kind.length > 128 ||
        (to !== undefined && (typeof to !== "string" || !to || to.length > 128))) return false;
    let payload;
    try { payload = encodeMessage(data); } catch { return false; }
    if (payload.bytes > limits.messageBytes) return false;
    const packet = { op: "send", kind, data: payload.data, binary: payload.binary, latest, to,
      epoch: hosted && host.api.get() === me ? epoch : undefined };
    const index = latest ? outbox.findIndex(item => item.latest && item.kind === kind && item.to === to) : -1;
    if (index >= 0) outbox[index] = packet;
    else {
      if (outbox.length >= 32) return false;
      outbox.push(packet);
    }
    void flushMessages();
    return true;
  }

  function on(kind, listener) {
    const listeners = subscriptions.get(kind) ?? new Set();
    subscriptions.set(kind, listeners);
    listeners.add(listener);
    return () => { listeners.delete(listener); if (!listeners.size) subscriptions.delete(kind); };
  }

  async function updateSeat(claim) {
    assertOpen();
    apply(await request({ op: "seat", claim }));
  }
  async function submit(kind, data, { id = crypto.randomUUID() } = {}) {
    const input = { op: "submit", kind, data: clone(data), id };
    let wake;
    let settled = false;
    function onSettlement(commandId) {
      if (commandId === undefined || commandId === id) { settled = true; wake?.(); }
    }
    if (opened.roomEvents) settlements.add(onSettlement);
    try {
      for (;;) {
        settled = false;
        const reply = await retry(input);
        if (reply.error !== undefined) throw new Error(reply.error);
        if (!reply.pending) {
          if (revision < reply.revision) apply(await retry({ op: "sync", after: revision }));
          return reply.result;
        }
        if (opened.roomEvents && !settled) {
          // The result survives a dropped notification or a socket reconnect.
          await new Promise(resolve => {
            const timeout = setTimeout(resolve, heartbeatInterval);
            wake = () => { clearTimeout(timeout); resolve(); };
          });
          wake = undefined;
        } else if (!opened.roomEvents) await delay(pollInterval);
      }
    } finally { settlements.delete(onSettlement); }
  }

  // Shared storage: granted with the release, and kept by hosts that say so.
  // An account's own scope and notices of changes came later: hosts that
  // keep them say so apart.
  const storageGranted = permissions.includes("storage.shared");
  const storageHost = opened.storage === true;
  const mineHost = storageHost && opened.storageMine === true;
  const watchHost = storageHost && opened.storageWatch === true;
  function storageGate(scope) {
    if (!storageGranted) throw storageError("permission", "This activity did not ask for shared storage (storage.shared).");
    if (!storageHost) throw storageError("unavailable", "This host keeps no shared storage.");
    if (scope === "mine" && !mineHost) throw storageError("unavailable", "This host keeps no storage of your own.");
  }
  async function store(scope, call, args) {
    storageGate(scope);
    try { return await retry({ op: "storage", scope, call, ...args }); }
    catch (error) {
      if (storageCodes.includes(error?.code)) throw storageError(error.code, error.message);
      throw storageError(closed ? "unavailable" : "failed", error?.message || "Shared storage did not answer.");
    }
  }
  // Who hears of changes to records, by scope. The room is told which scopes
  // this frame watches, and a read brings their notices. A listener goes live
  // once the room watches its scope for it, and first hears `{ missed: true }`.
  const watchScopes = ["instance", "channel", "mine"];
  const watchers = new Map(watchScopes.map(scope => [scope, new Set()]));
  let watchedScopes = "";
  let watchSync = Promise.resolve();
  function tell(scope, change) {
    for (const watcher of watchers.get(scope) ?? []) {
      if (watcher.live && (change.missed || change.key.startsWith(watcher.prefix))) notify(watcher.listener, { ...change });
    }
  }
  function hear(packet) {
    if (packet.storedMissed) for (const scope of watchScopes) tell(scope, { missed: true });
    for (const notice of Array.isArray(packet.stored) ? packet.stored : []) {
      if (!watchScopes.includes(notice?.scope) || typeof notice.key !== "string") continue;
      tell(notice.scope, { key: notice.key, revision: notice.revision, deleted: notice.deleted === true,
        author: notice.author ?? null, updatedAt: notice.updatedAt });
    }
  }
  function syncWatch() {
    watchSync = watchSync.then(async () => {
      if (closed) return;
      const scopes = watchScopes.filter(scope => watchers.get(scope).size);
      if (scopes.join() !== watchedScopes) {
        try { await retry({ op: "watch", scopes }); }
        catch (error) {
          // Too many storage calls this second: ask again in a moment. After
          // any other refusal, a later change of watchers asks again.
          if (error?.status === 429 && !closed) setTimeout(syncWatch, 1000);
          return;
        }
        watchedScopes = scopes.join();
      }
      for (const scope of scopes) for (const watcher of watchers.get(scope)) {
        if (watcher.live) continue;
        watcher.live = true;
        notify(watcher.listener, { missed: true });
      }
    });
  }
  function watch(scope, listener, { prefix } = {}) {
    if (typeof listener !== "function") throw new TypeError("Expected a listener function.");
    const start = prefix === undefined || prefix === "" ? "" : recordKey(prefix, "prefix");
    storageGate(scope);
    if (!watchHost) throw storageError("unavailable", "This host tells of no changes to shared storage.");
    assertOpen();
    const watcher = { listener, prefix: start, live: false };
    watchers.get(scope).add(watcher);
    syncWatch();
    return () => {
      if (!watchers.get(scope).delete(watcher)) return;
      syncWatch();
    };
  }
  function records(scope) {
    const get = async key => (await store(scope, "recordGet", { key: recordKey(key) })).record ?? null;
    return {
      get,
      watch: (listener, options) => watch(scope, listener, options),
      async set(key, change, { expected } = {}) {
        recordKey(key);
        if (typeof change !== "function") {
          const value = storedJson(change, 64 * 1024, "record value");
          return (await store(scope, "recordSet", { key, value, expected: revisionOf(expected) })).revision;
        }
        if (expected !== undefined) throw new TypeError("A function reads the record itself: leave out expected.");
        for (;;) {
          const current = await get(key);
          const next = change(current === null ? undefined : current.value, current);
          if (next === undefined) return undefined;
          const value = storedJson(next, 64 * 1024, "record value");
          try { return (await store(scope, "recordSet", { key, value, expected: current?.revision ?? 0 })).revision; }
          catch (error) { if (error.code !== "conflict") throw error; }
        }
      },
      async delete(key, { expected } = {}) {
        await store(scope, "recordDelete", { key: recordKey(key), expected: revisionOf(expected) });
      },
      async list({ prefix, after, limit } = {}) {
        return store(scope, "recordList", { prefix: prefix === undefined || prefix === "" ? undefined : recordKey(prefix, "prefix"),
          after: after === undefined || after === null ? undefined : recordKey(after, "cursor"), limit: pageSize(limit, 1, 100, "a page size") });
      },
    };
  }
  function board(scope, name) {
    if (typeof name !== "string" || !/^[a-z0-9._-]{1,64}$/.test(name))
      throw new TypeError("A board name is 1 to 64 characters of a-z, 0-9, '.', '_' and '-'.");
    return {
      name,
      async save({ score, data } = {}, { keep, for: person } = {}) {
        if (typeof score !== "number" || !Number.isFinite(score)) throw new TypeError("Expected a finite score.");
        if (keep !== undefined && keep !== "higher" && keep !== "lower") throw new TypeError('Expected keep "higher" or "lower".');
        return store(scope, "boardSave", { board: name, score, keep, for: personOf(person, "for"),
          data: data === undefined ? undefined : storedJson(data, 4 * 1024, "entry data") });
      },
      async top({ order, limit, offset } = {}) {
        return store(scope, "boardTop", { board: name, order: orderOf(order), limit: pageSize(limit, 1, 100, "a page size"),
          offset: pageSize(offset, 0, 99999, "an offset") });
      },
      async get(person, { order } = {}) {
        const reply = await store(scope, "boardGet", { board: name, person: personOf(person ?? undefined, "a person"), order: orderOf(order) });
        return reply.entry ?? null;
      },
      async remove({ for: person } = {}) {
        await store(scope, "boardRemove", { board: name, for: personOf(person, "for") });
      },
    };
  }
  // A file's bytes travel between the parent page and the instance, and reach
  // this frame over the media port; its other calls go through the room.
  const filesHost = opened.storageFiles === true;
  function checkFiles(scope) {
    if (!storageGranted) throw storageError("permission", "This activity did not ask for shared storage (storage.shared).");
    if (!filesHost) throw storageError("unavailable", "This host keeps no shared files.");
    if (scope === "mine" && !mineHost) throw storageError("unavailable", "This host keeps no storage of your own.");
  }
  function files(scope) {
    const fileGate = () => checkFiles(scope);
    return {
      async put(blob, { name, type, signal, onProgress } = {}) {
        fileGate();
        return media.fileTransfers.put(scope, blob, fileMeta(blob, name, type), { signal, onProgress });
      },
      async get(id, { signal, onProgress } = {}) {
        fileGate();
        return media.fileTransfers.get(scope, fileIdOf(id), { signal, onProgress });
      },
      async url(id, { signal, onProgress } = {}) {
        fileGate();
        return media.fileTransfers.url(scope, fileIdOf(id), { signal, onProgress });
      },
      async info(id) {
        fileGate();
        return (await store(scope, "fileInfo", { file: fileIdOf(id) })).file ?? null;
      },
      async list({ after, limit } = {}) {
        fileGate();
        return store(scope, "fileList", { after: after === undefined || after === null ? undefined : fileIdOf(after, "cursor"),
          limit: pageSize(limit, 1, 100, "a page size") });
      },
      async delete(id) {
        fileGate();
        await store(scope, "fileDelete", { file: fileIdOf(id) });
      },
    };
  }
  const scoped = scope => ({ records: records(scope), board: name => board(scope, name), files: files(scope) });

  const session = {
    context, limits, capabilities: ["context", "state", "theme", "participants", "messages", "clock", "seats",
      ...(opened.progress ? ["progress"] : []), ...(storageGranted && storageHost ? ["storage"] : []),
      ...(storageGranted && storageHost && filesHost ? ["storage.files"] : []),
      ...(storageGranted && mineHost ? ["storage.mine"] : []), ...(storageGranted && watchHost ? ["storage.watch"] : []),
      ...(hosted ? ["host", "commands", "assignments"] : []),
      ...(shellHost ? ["shell.dock"] : []), ...(keyboardHost ? ["shell.keyboard"] : []), ...(opened.assets === true ? ["assets"] : []), ...permissions],
    locale: locale.api, device: device.api,
    progress: {
      load() { return retry({ op: "loadProgress" }); },
      async save(data, expectedRevision) {
        // Capture the exact JSON once. A serialization error must reach the caller before network retries.
        const snapshot = JSON.parse(JSON.stringify(data));
        const reply = await retry({ op: "saveProgress", data: snapshot, expected: expectedRevision });
        return reply.revision;
      },
    },
    // Data every launch of this activity on the instance shares, and, in a
    // voice channel or call, data of that channel alone; and this account's
    // own records and files, which nobody else reads.
    storage: { ...scoped("instance"), channel: context.place === null ? null : scoped("channel"),
      mine: { records: records("mine"), files: files("mine") } },
    now: () => performance.now() + clockOffset, send, on,
    shell: { dock: { ...dock.api, hold: holdDock, peek: () => { if (shellHost) askShell({ dock: "peek" }); } },
      keyboard: { ...keyboard.api, hold: holdKeyboard } },
    close: () => depart("close"), connection: connection.api, theme: theme.api, participants: participants.api,
    seats: { ...seats.api, claim: () => updateSeat(true), release: () => updateSeat(false) },
    assignments: { ...assignment.api, checkpoint() { assertOpen(); return request({ op: "checkpoint", epoch }); } },
    host: { ...host.api, async transfer(to) { assertOpen(); apply(await request({ op: "transfer", to, epoch })); } },
    commands: {
      handle(kind, handler) {
        handlers.set(kind, handler);
        return () => { if (handlers.get(kind) === handler) handlers.delete(kind); };
      }, submit,
    },
    state: {
      get: () => clone(state),
      subscribe(listener) {
        stateListeners.add(listener);
        notify(listener, clone(state), revision);
        return () => stateListeners.delete(listener);
      },
      set(change) {
        const writeEpoch = epoch;
        const captured = typeof change === "function" ? change : clone(change);
        const result = writes.then(() => commit(captured, writeEpoch));
        writes = result.catch(() => {});
        return result;
      },
    },
  };
  try {
    media = createMedia({ context, permissions, volume: opened.volume, embedHosts: opened.embedHosts, hostedEmbeds: opened.hostedEmbeds,
      assets: opened.assets === true, files: storageGranted && storageHost && filesHost });
    // The transfers of shared files are `session.storage`'s, not the activity's to call.
    const { fileTransfers: _transfers, ...exposed } = media;
    session.media = exposed;
    // The release's own files, kept on the device by a host that says so in
    // `capabilities` ("assets"), and fetched from the package anywhere else.
    session.assets = media.assets;
  } catch (error) { await depart("close").catch(() => {}); throw error; }
  timer = setTimeout(poll, opened.roomEvents ? 0 : pollInterval);
  return session;
}
