import { detectDevice } from "/_stellarr/sdk/v1.js";
import { createGifFixtures } from "./gif-fixtures.js";
import { openAssetRelease, retainAssets, wipeAssetStore } from "./assets.js";
import { mountDevTools } from "./dev-tools.js";
import { createPlayer, playerToken } from "./player.js";
import { accents, addIssue, asOfVersion, callName, deviceSizes, fitScale, hostVersions, keepSetting, readSetting, themeFor } from "./simulator.js";

const config = await (await fetch("/_stellarr/config")).json();
const frame = document.querySelector("#activity");
const slot = frame.parentElement;
document.title = config.name + " · Stellarr";
frame.title = config.name;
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
const players = [];
let launched = false;
// This page, so it knows its own end of a session when it hears of it.
const pageId = crypto.randomUUID();
let activity;

const page = {
  player: () => players[0],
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
const reloadAll = () => Promise.all(players.map(player => player.reload()));

// The tools are drawn now, hidden, so the media host finds its controls.
const tools = mountDevTools({ config, storage, page });
scheme.addEventListener("change", () => tools.refresh());

// The frame takes the size of the device it is told of, shrunk to fit the window.
function fit() {
  const size = deviceSizes[device()];
  if (size) {
    slot.dataset.device = device();
    slot.style.setProperty("--width", size.width + "px");
    slot.style.setProperty("--height", size.height + "px");
    slot.style.setProperty("--scale", String(fitScale(slot.getBoundingClientRect(), size)));
  } else delete slot.dataset.device;
  // A device the activity does not run on shows the note instead, and back.
  if (launched) for (const player of players) if (player.fits() !== player.shown) void player.reload();
}
new ResizeObserver(() => fit()).observe(slot);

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

/** Lists what the room refused: a call that failed with a status. */
function heard(player, input, { error }) {
  if (!error || typeof error.status !== "number") return;
  addIssue(issues, { kind: "refused", op: input.op, status: error.status, code: error.code ?? null, message: error.message,
    where: callName(input) + ", refused by the room (" + error.status + (error.code ? ", " + error.code : "") + ")", time: Date.now() });
}

const resume = performance.getEntriesByType("navigation")[0]?.type === "reload";
// The page's players, each in a frame of its own. Today there is one.
const player = createPlayer({ config, token: playerToken({ storage: sessionStorage, resume }), frame, volume: tools.volume,
  controls: tools.controls, gifs, assets, device, language: locale,
  theme: () => themeTold ? themeFor(mode(), settings.accent) : undefined,
  features: answer => asOfVersion(answer, settings.features),
  network: () => network,
  onAnswer: heard,
  onDevices: kinds => tools.devices(kinds.map(kind => ({ kind, stop: () => player.stop(kind) }))),
  onChange: () => tools.refresh() });
players.push(player);
if (config.opaque) {
  console.info("Stellarr preview: the activity runs as on a default instance, in a frame with an opaque origin. " +
    "There localStorage, sessionStorage, IndexedDB, the Cache API, the origin private file system and cookies throw, " +
    "and service and shared workers are refused. Keep saves in session.progress. " +
    "Run stellarr dev --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has storage of its own.");
}
// What changes while the page is open: the folder's files, its manifest,
// and a session another page ended.
const events = new EventSource("/_stellarr/dev/events?" + new URLSearchParams({ token: players[0].token }));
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
for (const each of players) await each.launch();
