import { detectDevice } from "/_stellarr/sdk/v1.js";
import { createGifFixtures } from "./gif-fixtures.js";
import { openAssetRelease, retainAssets, wipeAssetStore } from "./assets.js";
import { mountDevTools } from "./dev-tools.js";
import { confirmClose, createKeyboardLock } from "./keyboard.js";
import { createPlayer, playerToken } from "./player.js";
import { accents, addIssue, asOfVersion, callName, createDock, deviceSizes, fitScale, hostVersions, keepSetting, readSetting, themeFor,
  thrownWhere } from "./simulator.js";

const config = await (await fetch("/_stellarr/config")).json();
const first = document.querySelector("#activity");
const stage = first.closest(".stage");
document.title = config.name + " · Stellarr";
first.title = config.name;
let storage;
try { storage = localStorage; }
catch { /* Nothing is kept. */ }
// `session.assets` as a default instance offers it: this page keeps the
// folder's files in its own Cache Storage, keyed by a digest of their
// contents, so an edit is a new release and the old copies go, as after an
// Update. A dedicated origin gets no copies, as on an instance in stage 1.
const assetModes = ["cached", "cold", "slow"];
let assetMode = "cached";
try { assetMode = assetModes.find(mode => mode === storage?.getItem("stellarr.preview.assets")) ?? "cached"; }
catch { /* The default. */ }

// What the frame hears of the page around it, kept for each activity.
const choices = {
  theme: ["dark", "light", "system"], accent: [null, ...accents], locale: [null, "en", "pl", "de"],
  device: [null, "desktop", "tablet", "phone"], features: hostVersions, watch: [true, false],
};
const defaults = { theme: "system", features: hostVersions[0], watch: true };
const settings = Object.fromEntries(Object.entries(choices).map(([name, values]) =>
  [name, readSetting(storage, config.id, name, defaults[name] ?? null, value => values.includes(value))]));
// A frame follows its own window's colours until the page tells it a theme,
// and keeps that theme after; from the first choice here on, it always hears one.
let themeTold = settings.theme !== "system" || settings.accent !== null;
const scheme = matchMedia("(prefers-color-scheme: dark)");
const mode = () => settings.theme === "system" ? (scheme.matches ? "dark" : "light") : settings.theme;
const device = () => settings.device ?? detectDevice();
const locale = () => settings.locale ?? navigator.language;
// How the page's link to the room behaves; never kept, so a reload is online.
const network = { delay: 0, offline: false, loss: false };
const issues = [];
// The page's players: the first, and up to three beside it, each in a slot of
// the stage with a frame, a token and a media host of its own. The tools act
// on the one selected.
const maxPlayers = 4;
const slots = [];
let selected;
let launched = false;
// Files that stand in for the devices, and the mute, for every player of the page.
const fixtures = { files: new Map(), muted: false };
// Each player's devices that run, for the chips beside the pill.
const running = new Map();
// This page, so it knows its own end of a session when it hears of it.
const pageId = crypto.randomUUID();
let activity;

const page = {
  player: () => selected,
  players: () => slots.map(entry => entry.player),
  /** The player's name as the room gave it, or its place on the page. */
  nameOf: player => player.me?.name ?? "Player " + (slots.findIndex(entry => entry.player === player) + 1),
  select(player) {
    if (!slots.some(entry => entry.player === player) || selected === player) return;
    selected = player;
    drawSlots();
    tools.refresh();
  },
  canAdd: () => slots.length < maxPlayers,
  /** Another player beside this one, in a slot of its own. */
  async beside() {
    if (!page.canAdd()) return;
    const used = new Set(slots.map(entry => entry.index));
    const index = [1, 2, 3].find(item => !used.has(item));
    const entry = addSlot(index, false);
    keepBeside();
    fit();
    selected = entry.player;
    drawSlots();
    // A chip that runs now names its player.
    drawDevices();
    tools.refresh();
    await entry.player.launch();
  },
  /** Closes a player beside the first: its frame leaves the room as a closed tab does. */
  close(player) {
    const at = slots.findIndex(entry => entry.player === player);
    if (at <= 0) return;
    const [entry] = slots.splice(at, 1);
    entry.player.dispose();
    running.delete(entry.player);
    entry.slot.remove();
    if (selected === player) selected = slots[0].player;
    keepBeside();
    fit();
    drawSlots();
    drawDevices();
    tools.refresh();
  },
  fixture: kind => fixtures.files.get(kind),
  setFixture(kind, file) {
    if (file) fixtures.files.set(kind, file);
    else fixtures.files.delete(kind);
    // A device that runs on the old file ends, as on a device that changed.
    for (const player of page.players()) player.stop(kind, "device-changed");
    tools.refresh();
  },
  get muted() { return fixtures.muted; },
  setMuted(value) {
    fixtures.muted = value;
    tools.refresh();
  },
  get fullscreen() { return document.fullscreenElement !== null; },
  toggleFullscreen() {
    if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    else void document.documentElement.requestFullscreen(lock?.options()).catch(() => {});
  },
  issues,
  network,
  settings,
  assetMode,
  mode,
  locale,
  device,
  setNetwork(name, value) {
    network[name] = value;
    tools.refresh();
  },
  set(name, value) {
    if (!choices[name]?.includes(value) || settings[name] === value) return;
    settings[name] = value;
    keepSetting(storage, config.id, name, value);
    if (name === "theme" || name === "accent") themeTold = true;
    if (name === "device") fit();
    // The frame meets the older host from its next launch.
    if (name === "features") void reloadAll();
    tools.refresh();
  },
  clearIssues() {
    issues.length = 0;
    tools.refresh();
  },
  // A refusal lands in Issues through `onAnswer`.
  transfer: id => page.player()?.transfer(id).catch(() => {}),
  // The manifest and the release, asked once until the folder changes.
  activity: () => activity ??= page.player().call("activity", {}).catch(error => ({ error: error.message })),
  save: () => page.player().call("progress", { op: "view" }),
  async deleteSave() {
    const player = page.player();
    if (!confirm("Delete the save of " + (player.me?.name ?? "this player") + "? The activity loads again without it.")) return null;
    try { await player.call("progress", { op: "delete" }); }
    catch { return false; }
    await player.reload();
    return true;
  },
  browse: () => page.player().call("storage/browse", {}),
  remove: id => page.player()?.call("revoke", { id }).catch(() => {}).finally(() => tools.refresh()),
  async endSession() {
    if (!confirm("End the session for everyone in it? The room starts again, empty, and every page loads its frames again.")) return;
    try { await page.player().call("end", { page: pageId }); }
    catch { return; }
    await reloadAll();
  },
  reload: () => reloadAll(),
  setAssetMode(next) {
    if (next === assetMode) return;
    try { storage?.setItem("stellarr.preview.assets", next); } catch { /* For this page only. */ }
    location.reload();
  },
  async forget() { await wipeAssetStore(); location.reload(); },
  // Shared storage lives beside the preview's saves until it is cleared here,
  // as Cockpit's "Delete data" clears it on an instance.
  async clearShared() {
    if (!confirm("Delete every record, board entry and file this preview keeps, in every scope?")) return null;
    const response = await fetch("/_stellarr/dev/storage/clear", { method: "POST" }).catch(() => null);
    return Boolean(response?.ok);
  },
};
const reloadAll = () => Promise.all(page.players().map(player => player.reload()));

// The dock over the page in full screen, as the web client draws it; every
// frame hears it, and any frame may hold its edge.
const touch = matchMedia("(hover: none)");
const dock = createDock({ touch: () => touch.matches, inUse: () => tools.dockInUse(),
  onChange: state => {
    tools.drawDock(state);
    tellPlayers();
  } });
page.dock = dock;
// The keyboard, for an activity that declares it, as on an instance: locked
// while the page has the screen, and a confirmation before the tab closes
// while any frame holds the keys.
const lock = config.permissions.includes("input.keyboardLock") ? createKeyboardLock({ onChange: () => tellPlayers() }) : undefined;
const holdingKeys = new Set();
let endConfirm;
const keyboard = lock && {
  state: () => ({ locked: lock.locked }),
  request(player, asked) {
    if (asked === "hold") holdingKeys.add(player);
    else holdingKeys.delete(player);
    if (holdingKeys.size) endConfirm ??= confirmClose();
    else {
      endConfirm?.();
      endConfirm = undefined;
    }
  },
};
function tellPlayers() { for (const player of page.players()) player.tellShell(); }
document.addEventListener("fullscreenchange", () => {
  lock?.fullscreen(document.fullscreenElement !== null);
  dock.setFullscreen(document.fullscreenElement !== null);
  tools.refresh();
});

// The tools are drawn now, hidden, before any frame loads.
const tools = mountDevTools({ config, storage, page });
scheme.addEventListener("change", () => tools.refresh());

// Each frame takes the size of the device it is told of, shrunk to fit its slot.
function fit() {
  const size = deviceSizes[device()];
  stage.dataset.count = String(slots.length);
  for (const { slot } of slots) {
    if (size) {
      slot.dataset.device = device();
      slot.style.setProperty("--width", size.width + "px");
      slot.style.setProperty("--height", size.height + "px");
      slot.style.setProperty("--scale", String(fitScale(slot.getBoundingClientRect(), size)));
    } else delete slot.dataset.device;
  }
  // A device the activity does not run on shows the note instead, and back.
  // A player that has not launched yet is fitted when it does.
  if (launched) for (const player of page.players()) if (player.launched && player.fits() !== player.shown) void player.reload();
}
new ResizeObserver(() => fit()).observe(stage);

/** Where the players beside the first sit, kept for the tab, so the page brings them back. */
const besideKey = "stellarr.preview.beside";
function keepBeside() {
  try { sessionStorage.setItem(besideKey, JSON.stringify(slots.slice(1).map(entry => entry.index))); }
  catch { /* For this page only. */ }
}
function keptBeside() {
  try {
    const kept = JSON.parse(sessionStorage.getItem(besideKey) ?? "[]");
    return Array.isArray(kept) ? [...new Set(kept.filter(index => [1, 2, 3].includes(index)))] : [];
  } catch { return []; }
}

/** Names each slot's player over its frame, marks the selected one, and offers Close beside the first. */
function drawSlots() {
  for (const entry of slots) {
    entry.name.textContent = page.nameOf(entry.player);
    entry.slot.toggleAttribute("data-selected", entry.player === selected);
    entry.name.setAttribute("aria-pressed", String(entry.player === selected));
  }
}
function drawDevices() {
  tools.devices([...running].flatMap(([player, kinds]) => kinds.map(kind =>
    ({ kind, who: slots.length > 1 ? page.nameOf(player) : null, stop: () => player.stop(kind) }))));
}

// The offline GIF set, and what this player's GIPHY settings would say.
const gifs = config.permissions.includes("media.gifs") ? createGifFixtures({ mode: tools.gifMode }) : undefined;
let assets;
if (config.opaque) {
  if (assetMode !== "cached") await wipeAssetStore();
  // Each launch opens the release the folder holds then, so an edit is a new
  // release and the old copies go, as after an Update. Cold and slow start
  // every launch without copies; the first finds the store emptied above.
  let opened = false;
  assets = async () => {
    const index = await fetch("/_stellarr/dev/assets").then(response => response.ok ? response.json() : null, () => null);
    if (!index || typeof index.install !== "string" || typeof index.digest !== "string") return undefined;
    const release = { install: index.install, digest: index.digest };
    void retainAssets({ keep: [release], account: "preview" });
    if (opened && assetMode !== "cached") await wipeAssetStore();
    opened = true;
    return openAssetRelease({ base: new URL("./", new URL(config.frame, location.href)).href, release, account: "preview",
      index: async () => index, fetch: assetMode === "slow" ? throttled(4 * 1024 * 1024) : undefined });
  };
}
/** `fetch` whose bodies arrive at about `rate` bytes a second. */
function throttled(rate) {
  return async (url, init) => {
    const response = await fetch(url, init);
    if (!response.body) return response;
    let started;
    let sent = 0;
    const body = response.body.pipeThrough(new TransformStream({
      async transform(chunk, sink) {
        started ??= performance.now();
        for (let at = 0; at < chunk.byteLength; at += 65536) {
          const part = chunk.subarray(at, at + 65536);
          sent += part.byteLength;
          const wait = started + sent / rate * 1000 - performance.now();
          if (wait > 0) await new Promise(resolve => setTimeout(resolve, wait));
          sink.enqueue(part);
        }
      },
    }));
    return new Response(body, { status: response.status, statusText: response.statusText, headers: response.headers });
  };
}

/** Whose issue it is, when the page has more than one player. */
const whose = player => slots.length > 1 ? " · " + page.nameOf(player) : "";
/** Lists what the room refused: a call that failed with a status. */
function heard(player, input, { error }) {
  if (!error || typeof error.status !== "number") return;
  addIssue(issues, { kind: "refused", op: input.op, status: error.status, code: error.code ?? null, message: error.message,
    where: callName(input) + ", refused by the room (" + error.status + (error.code ? ", " + error.code : "") + ")" + whose(player), time: Date.now() });
}
/** Lists an error the activity threw, as its frame reported it. */
function thrown(player, issue) {
  addIssue(issues, { kind: "thrown", op: issue.kind, message: issue.message, where: thrownWhere(issue) + whose(player), stack: issue.stack,
    time: Date.now() });
  tools.refresh();
}

const resume = performance.getEntriesByType("navigation")[0]?.type === "reload";
/** A player in a slot of the stage: the first in the page's own frame, the others in new ones. */
function addSlot(index, restoring) {
  let frame = index === 0 ? first : undefined;
  let slot = frame?.parentElement;
  if (!frame) {
    frame = Object.assign(document.createElement("iframe"), { className: "activity", title: config.name });
    frame.setAttribute("sandbox", "");
    slot = document.createElement("div");
    slot.className = "slot";
    slot.append(frame);
    stage.append(slot);
  }
  // Over the frame when the page has more than one player: its name, which
  // selects it for the tools, and Close beside the first.
  const name = Object.assign(document.createElement("button"), { type: "button", className: "st-slot-name",
    title: "Use the tools as this player" });
  const label = document.createElement("div");
  label.className = "st-slot-label";
  label.append(name);
  if (index > 0) {
    const close = Object.assign(document.createElement("button"), { type: "button", className: "st-slot-close", textContent: "×" });
    close.setAttribute("aria-label", "Close this player");
    close.title = "Close this player";
    label.append(close);
    close.addEventListener("click", () => page.close(player));
  }
  slot.prepend(label);
  const player = createPlayer({ config, token: playerToken({ storage: sessionStorage, index, resume: index === 0 ? resume : restoring }),
    frame, volume: tools.volume, gifs, assets, device, language: locale,
    fixtures: { file: kind => fixtures.files.get(kind), muted: () => fixtures.muted },
    theme: () => themeTold ? themeFor(mode(), settings.accent) : undefined,
    features: answer => asOfVersion(answer, settings.features),
    network: () => network,
    shell: { dock: () => dock.state, request: (who, asked) => dock.request(who, asked), keyboard },
    onAnswer: heard,
    onIssue: thrown,
    onDevices: kinds => {
      if (kinds.length) running.set(player, kinds);
      else running.delete(player);
      drawDevices();
    },
    onChange: () => {
      drawSlots();
      tools.refresh();
    } });
  name.addEventListener("click", () => page.select(player));
  const entry = { player, index, slot, name };
  slots.push(entry);
  return entry;
}
selected = addSlot(0).player;
// The players beside come back with the page; as the same players only on a
// reload, so a tab opened as a copy of this one brings new players.
for (const index of keptBeside()) addSlot(index, resume);
drawSlots();
if (config.opaque) {
  console.info("Stellarr preview: the activity runs as on a default instance, in a frame with an opaque origin. " +
    "There localStorage, sessionStorage, IndexedDB, the Cache API, the origin private file system and cookies throw, " +
    "and service and shared workers are refused. Keep saves in session.progress. " +
    "Run stellarr dev --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has storage of its own.");
}
// What changes while the page is open: the folder's files, its manifest,
// and a session another page ended.
const events = new EventSource("/_stellarr/dev/events?" + new URLSearchParams({ token: slots[0].player.token }));
events.addEventListener("message", ({ data }) => {
  let event;
  try { event = JSON.parse(data); } catch { return; }
  if (event.type === "files") {
    activity = undefined;
    if (settings.watch) void reloadAll();
  } else if (event.type === "manifest") {
    activity = undefined;
    addIssue(issues, { kind: "manifest", message: "stellarr.json changed", where: "Restart stellarr dev to use it.", time: Date.now() });
  } else if (event.type === "invalid") {
    activity = undefined;
    addIssue(issues, { kind: "invalid", message: event.message, where: "stellarr validate refuses the folder as it is now.", time: Date.now() });
  } else if (event.type === "ended" && event.page !== pageId) void reloadAll();
  tools.refresh();
});

fit();
launched = true;
for (const each of page.players()) await each.launch();
