import { detectDevice } from "/_stellarr/sdk/v1.js";
import { createGifFixtures } from "./gif-fixtures.js";
import { openAssetRelease, retainAssets, wipeAssetStore } from "./assets.js";
import { mountDevTools } from "./dev-tools.js";
import { createPlayer, playerToken } from "./player.js";

const config = await (await fetch("/_stellarr/config")).json();
const frame = document.querySelector("#activity");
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
const players = [];
// The tools are drawn now, hidden, so the media host finds its controls.
const tools = mountDevTools({ config, storage, assetMode,
  onReload: () => Promise.all(players.map(player => player.reload())),
  onAssetMode: mode => {
    if (mode === assetMode) return;
    try { storage?.setItem("stellarr.preview.assets", mode); } catch { /* For this page only. */ }
    location.reload();
  },
  onForget: async () => { await wipeAssetStore(); location.reload(); },
  // Shared storage lives beside the preview's saves until it is cleared here,
  // as Cockpit's "Delete data" clears it on an instance.
  onClear: async () => {
    if (!confirm("Delete every record, board entry and file this preview keeps, in every scope?")) return null;
    const response = await fetch("/_stellarr/dev/storage/clear", { method: "POST" }).catch(() => null);
    return Boolean(response?.ok);
  } });
// The offline GIF set, and what this player's GIPHY settings would say.
const gifs = config.permissions.includes("media.gifs") ? createGifFixtures({ mode: tools.gifMode }) : undefined;
let assets;
if (config.opaque) {
  if (assetMode !== "cached") await wipeAssetStore();
  const index = await fetch("/_stellarr/dev/assets").then(response => response.ok ? response.json() : null, () => null);
  if (index && typeof index.install === "string" && typeof index.digest === "string") {
    const release = { install: index.install, digest: index.digest };
    void retainAssets({ keep: [release], account: "preview" });
    // Each launch opens the release again. Cold and slow start every launch
    // without copies; the first finds the store emptied above.
    let launched = false;
    assets = async () => {
      if (launched && assetMode !== "cached") await wipeAssetStore();
      launched = true;
      return openAssetRelease({ base: new URL("./", new URL(config.frame, location.href)).href, release, account: "preview",
        index: async () => index, fetch: assetMode === "slow" ? throttled(4 * 1024 * 1024) : undefined });
    };
  }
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
const resume = performance.getEntriesByType("navigation")[0]?.type === "reload";
// The page's players, each in a frame of its own. Today there is one.
const player = createPlayer({ config, token: playerToken({ storage: sessionStorage, resume }), frame, volume: tools.volume,
  controls: tools.controls, gifs, assets, device: detectDevice, language: () => navigator.language,
  onDevices: kinds => tools.devices(kinds.map(kind => ({ kind, stop: () => player.stop(kind) }))),
  onChange: () => tools.player(player) });
players.push(player);
if (config.opaque) {
  console.info("Stellarr preview: the activity runs as on a default instance, in a frame with an opaque origin. " +
    "There localStorage, sessionStorage, IndexedDB, the Cache API, the origin private file system and cookies throw, " +
    "and service and shared workers are refused. Keep saves in session.progress. " +
    "Run stellarr dev --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has storage of its own.");
}
for (const each of players) await each.launch();
