// What the simulator page works out for its tools, kept apart from the page
// so it can be tested: settings, themes, older hosts, frame sizes, issues and
// the room as the page sees it in the answers it relays.

const settingKey = (name, id) => "stellarr.preview." + name + "." + id;

/** A setting the page keeps for the activity `id`, or `fallback` when none valid is kept. */
export function readSetting(storage, id, name, fallback, valid = () => true) {
  try {
    const text = storage?.getItem(settingKey(name, id));
    if (text !== null && text !== undefined) {
      const value = JSON.parse(text);
      if (valid(value)) return value;
    }
  } catch { /* The default. */ }
  return fallback;
}

/** Keeps a setting for the activity `id`. */
export function keepSetting(storage, id, name, value) {
  try { storage?.setItem(settingKey(name, id), JSON.stringify(value)); }
  catch { /* For this page only. */ }
}

/**
 * The theme the frame hears, in the shape and colours `connect()` falls back
 * to (`deviceTheme` in client.js), with another accent when one is chosen.
 */
export function themeFor(mode, accent) {
  const colors = mode === "dark"
    ? { background: "#17191d", surface: "#24272d", text: "#f2f3f5", muted: "#b1b7c2", accent: "#90b8ff", border: "#474c55" }
    : { background: "#ffffff", surface: "#f4f5f7", text: "#20242a", muted: "#596371", accent: "#285baf", border: "#c8ced6" };
  return { mode: mode === "dark" ? "dark" : "light", colors: { ...colors, ...(accent ? { accent } : {}) } };
}

/** Accents the Look panel offers besides the theme's own. */
export const accents = ["#6f65d1", "#3b8fd9", "#2fae74", "#d9534f"];

/**
 * Flags of the `open` answer by the SDK version whose host first sent them,
 * after the "since" markers of CONTRACT.md. A host older than a flag leaves
 * it out, and the frame offers less.
 */
export const hostFlags = { assets: "0.6.0", storage: "0.6.1", storageFiles: "0.6.1", storageMine: "0.6.2", storageWatch: "0.6.2",
  devIssues: "0.6.3", "shell.keyboard": "0.6.4" };
/** The hosts the simulator can stand in for, newest first. */
export const hostVersions = ["0.6.4", "0.6.3", "0.6.2", "0.6.1", "0.6.0"];

const newer = (a, b) => {
  const [x, y] = [a, b].map(version => version.split(".").map(Number));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] > y[i];
  return false;
};

/** Takes out of an `open` answer what a host of `version` did not send. */
export function asOfVersion(answer, version) {
  for (const [flag, since] of Object.entries(hostFlags)) {
    if (!newer(since, version)) continue;
    const path = flag.split(".");
    const last = path.pop();
    const owner = path.reduce((value, name) => value?.[name], answer);
    if (owner) delete owner[last];
  }
  return answer;
}

/** The frame sizes of the devices the Look panel stands in for; a desktop takes the page. */
export const deviceSizes = { phone: { width: 390, height: 844 }, tablet: { width: 820, height: 1180 } };

/** How far a frame of `size` shrinks to fit in `box` with `margin` around it; never grown. */
export function fitScale(box, size, margin = 16) {
  const scale = Math.min(1, (box.width - 2 * margin) / size.width, (box.height - 2 * margin) / size.height);
  return Math.max(0.1, Number.isFinite(scale) ? scale : 1);
}

/** The most issues the page keeps. */
export const issueLimit = 200;

/**
 * Adds `issue` (`{ kind, op, status, code, message, where, time }`) at the
 * top of `items`. One that repeats an issue already listed moves it to the top
 * and counts it again; past `issueLimit`, the oldest go.
 */
export function addIssue(items, issue) {
  const key = JSON.stringify([issue.kind, issue.op, issue.status, issue.code, issue.message, issue.where]);
  const index = items.findIndex(item => item.key === key);
  if (index >= 0) {
    const [item] = items.splice(index, 1);
    items.unshift({ ...item, count: item.count + 1, time: issue.time });
  } else {
    items.unshift({ ...issue, key, count: 1 });
    if (items.length > issueLimit) items.length = issueLimit;
  }
  return items;
}

const storageMethods = {
  recordGet: "records.get", recordSet: "records.set", recordDelete: "records.delete", recordList: "records.list",
  boardSave: "board().save", boardTop: "board().top", boardGet: "board().get", boardRemove: "board().remove",
  fileInfo: "files.info", fileList: "files.list", fileDelete: "files.delete", filePut: "files.put", fileGet: "files.get",
};
const sessionMethods = {
  open: "connect", read: "connect", write: "session.state.set", send: "session.send", submit: "session.commands.submit",
  decide: "session.commands.handle", seat: "session.seats", transfer: "session.host.transfer", checkpoint: "session.assignments.checkpoint",
  loadProgress: "session.progress.load", saveProgress: "session.progress.save", watch: "records.watch", sync: "session.state",
};

/** What an activity called to send `input`, as its code names it. */
export function callName(input) {
  if (input?.op === "storage") {
    const scope = input.scope === "channel" ? "storage.channel." : input.scope === "mine" ? "storage.mine." : "storage.";
    return "session." + scope + (storageMethods[input.call] ?? input.call);
  }
  return sessionMethods[input?.op] ?? String(input?.op);
}

/** UTF-8 bytes of `value` as JSON. */
export const jsonBytes = value => value === undefined ? 0 : new TextEncoder().encode(JSON.stringify(value)).length;

/**
 * The room as one frame's page sees it in the answers it relays: the limits
 * and you from `open`; the version, host, epoch, people, seats and your
 * assignment from each full view; the state from each change; and the
 * writes and messages the room took from you in the last second.
 */
export function createRoomWatch(now = Date.now) {
  const room = { open: false, sessionId: null, authority: null, limits: null, me: null, version: -1, epoch: null, host: null,
    participants: [], seats: [], assignment: null, revision: -1, state: undefined, writes: [], sends: [], away: new Map() };
  const recent = times => {
    const time = now();
    while (times.length && times[0] <= time - 1000) times.shift();
    return times.length;
  };
  return {
    room,
    /** Takes in an answer the room gave to `input`. */
    observe(input, value) {
      if (!value || typeof value !== "object") return;
      const time = now();
      if (input.op === "open") {
        Object.assign(room, { open: true, sessionId: value.sessionId ?? null, authority: value.authority ?? null,
          limits: value.limits ?? null, me: value.me ?? null, version: -1, revision: -1, state: undefined, writes: [], sends: [] });
        room.away.clear();
      }
      if (Array.isArray(value.participants) && value.version >= room.version) {
        Object.assign(room, { version: value.version, epoch: value.epoch, host: value.host ?? null, participants: value.participants,
          seats: Array.isArray(value.seats) ? value.seats : [], assignment: value.assignment ?? null });
        for (const person of value.participants) {
          if (person.connected) room.away.delete(person.id);
          else if (!room.away.has(person.id)) room.away.set(person.id, time);
        }
      }
      for (const change of Array.isArray(value.changes) ? value.changes : []) {
        if (change.revision >= room.revision) Object.assign(room, { revision: change.revision, state: change.state });
      }
      if (typeof value.revision === "number" && value.revision > room.revision && !value.changes) room.revision = value.revision;
      if ((input.op === "write" && !value.conflict) || input.op === "saveProgress" || (input.op === "decide" && !value.conflict)) room.writes.push(time);
      if (input.op === "send") room.sends.push(time);
    },
    /** Writes and messages the room took from you in the last second. */
    rates: () => ({ writes: recent(room.writes), sends: recent(room.sends) }),
    /** Whether you may give the host's role to `id` now. */
    canHandOver(id) {
      const person = room.participants.find(item => item.id === id);
      return room.authority === "host" && room.me !== null && room.host === room.me.id && id !== room.me.id &&
        Boolean(person?.connected) && room.seats.includes(id) && typeof room.epoch === "number";
    },
  };
}

/**
 * An error the frame reported (`op: "devIssue"`), as the page keeps it: the
 * fields client.js sends, held to its limits again, or null for anything else.
 */
export function devIssueOf(input) {
  if (!input || (input.kind !== "error" && input.kind !== "rejection") || typeof input.message !== "string") return null;
  const text = (value, length) => typeof value === "string" && value ? value.slice(0, length) : undefined;
  const whole = value => Number.isSafeInteger(value) && value >= 0 ? value : undefined;
  return { kind: input.kind, message: input.message.slice(0, 512) || "Error", source: text(input.source, 512), line: whole(input.line),
    column: whole(input.column), stack: text(input.stack, 2048) };
}

/** Where an error was thrown, as the Issues panel names it: the file in the release, its line and column. */
export function thrownWhere({ kind, source, line, column }) {
  const what = kind === "rejection" ? "Unhandled rejection" : "Uncaught error";
  if (!source) return what;
  let file = source;
  try {
    const url = new URL(source);
    file = url.pathname.replace(/^\/_activity\/[^/]+\//, "").replace(/^\//, "") || url.href;
  } catch { /* Kept as it came. */ }
  return what + " in " + file + (line ? ":" + line + (column ? ":" + column : "") : "");
}

/** How long the dock shows by itself, lingers, and how often an activity may ask for it, as on the web. */
export const dockTimes = { peek: 2500, linger: 400, peekGap: 10000 };

/**
 * The dock over a full-screen page, as the web client keeps it (ActivityHost):
 * the activity hears `{ fullscreen, visible, held, height }`. A frame that
 * holds the bottom edge (`hold`) takes the dock down unless it is in use;
 * `peek` shows it for a moment, at most once in `peekGap`; a frame that
 * connects again starts without its hold (`reset`). On a touch screen the
 * dock stays up unless held. `inUse()` says whether the pointer or focus is
 * on it, which keeps it up. `onChange` hears each new state.
 */
export function createDock({ touch = () => false, inUse = () => false, onChange, now = Date.now, setTimer = setTimeout, clearTimer = clearTimeout } = {}) {
  let fullscreen = false, shown = false, height = 0, timer, lastPeek = -Infinity, told = "";
  const holding = new Set();
  const state = () => {
    const held = fullscreen && holding.size > 0;
    const visible = fullscreen && (shown || (touch() && !held));
    return { fullscreen, visible, held, height: visible ? height : 0 };
  };
  // The frames heard this in `open`.
  told = JSON.stringify(state());
  function changed() {
    const next = state();
    const key = JSON.stringify(next);
    if (key === told) return;
    told = key;
    onChange?.(next);
  }
  const stopTimer = () => {
    clearTimer(timer);
    timer = undefined;
  };
  function drop() {
    stopTimer();
    if (inUse()) return;
    shown = false;
    changed();
  }
  function show(forMs) {
    stopTimer();
    shown = true;
    if (forMs !== undefined) timer = setTimer(drop, forMs);
    changed();
  }
  return {
    get state() { return state(); },
    show,
    drop,
    dropSoon() {
      stopTimer();
      timer = setTimer(drop, dockTimes.linger);
    },
    /** The page entered or left full screen; on the way in the dock shows for a moment, unless held. */
    setFullscreen(entered) {
      fullscreen = entered;
      stopTimer();
      if (entered && !holding.size) return show(dockTimes.peek);
      shown = false;
      changed();
    },
    /** Pixels the visible dock takes from the bottom of the page. */
    setHeight(pixels) {
      height = Math.max(0, Math.round(pixels));
      changed();
    },
    /** What the frame of `who` asked: `hold`, `release`, `peek` or `reset`. */
    request(who, asked) {
      if (asked === "hold") {
        holding.add(who);
        if (fullscreen) drop();
        changed();
      } else if (asked === "release" || asked === "reset") {
        holding.delete(who);
        changed();
      } else if (asked === "peek") {
        const time = now();
        if (!fullscreen || time - lastPeek < dockTimes.peekGap) return;
        lastPeek = time;
        show(dockTimes.peek);
      }
    },
  };
}
