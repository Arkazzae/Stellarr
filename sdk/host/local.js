import { detectDevice } from "/_stellarr/sdk/v1.js";
import { frameAttributes } from "./frame.js";
import { createGifFixtures } from "./gif-fixtures.js";
import { bindMediaHost } from "./media-host.js";
import { openAssetRelease, retainAssets, wipeAssetStore } from "./assets.js";
import { httpFiles } from "./shared-files.js";

const config = await (await fetch("/_stellarr/config")).json();
const frame = document.querySelector("#activity");
const slider = document.querySelector("#volume");
document.title = config.name + " · Stellarr";
document.querySelector("#name").textContent = config.name;
frame.title = config.name;
// The frame the web client makes: on a default instance an opaque origin with a
// handshake nonce for each launch, or a dedicated origin.
const nonce = config.opaque ? crypto.randomUUID() : undefined;
const { sandbox, allow } = frameAttributes({ opaque: config.opaque, permissions: config.permissions });
frame.setAttribute("sandbox", sandbox);
frame.setAttribute("allow", allow);
frame.referrerPolicy = "no-referrer";
const key = "stellarr.preview.player";
const resume = performance.getEntriesByType("navigation")[0]?.type === "reload";
const token = resume && sessionStorage.getItem(key) || crypto.randomUUID();
sessionStorage.setItem(key, token);
async function call(route, action, keepalive = false) {
  const response = await fetch("/_stellarr/dev/" + route, { method: "POST", keepalive,
    headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token, action }) });
  if (!response.ok) {
    const code = response.headers.get("X-Stellarr-Code");
    throw Object.assign(new Error(await response.text()), { status: response.status, ...(code ? { code } : {}) });
  }
  return response.json();
}
let connected, frameId;
function disconnect() {
  if (frameId) void call("room", { op: "disconnect", frame: frameId }, true).catch(() => {});
  frameId = undefined;
  connected?.close();
}
window.addEventListener("pagehide", disconnect);
window.addEventListener("message", event => {
  if (event.source !== frame.contentWindow || event.origin !== config.origin || !event.ports[0]) return;
  // An opaque frame connects once, with its launch's nonce.
  if (nonce ? connected || event.data?.type !== "stellarr:dev-connect:v1" || event.data?.nonce !== nonce
            : event.data !== "stellarr:dev-connect:v1") return;
  disconnect();
  const id = frameId = crypto.randomUUID();
  const port = connected = event.ports[0];
  port.onmessage = async ({ data }) => {
    if (!data || !Number.isSafeInteger(data.id) || !data.input) return;
    try {
      const result = await call("room", { ...data.input, frame: id });
      if (data.input.op === "read" || data.input.op === "open") {
        result.locale = navigator.language;
        result.device = detectDevice();
      }
      if (data.input.op === "open") {
        Object.assign(result, { standalone: true, volume: Number(slider.value)/100, hostedEmbeds: Boolean(nonce) });
        if (assets) result.assets = true;
        if (files && result.storage === true) result.storageFiles = true;
        if (nonce && result.embedHosts) result.embedHosts = result.embedHosts.filter(host => "https://" + host !== location.origin);
      }
      port.postMessage({ id: data.id, value: result });
    } catch (error) {
      port.postMessage({ id: data.id, error: error.message, status: error.status, ...(error.code ? { code: error.code } : {}) });
    }
  };
});
// The offline GIF set, and what this player's GIPHY settings would say.
let gifs;
if (config.permissions.includes("media.gifs")) {
  const mode = document.createElement("select");
  mode.append(new Option("On", "on"), new Option("Off for this player", "declined"), new Option("Off on the instance", "unavailable"));
  const label = document.createElement("label");
  label.append("GIFs ", mode);
  slider.closest("label").after(label);
  gifs = createGifFixtures({ mode: () => mode.value });
}
// Shared storage lives beside the preview's saves until it is cleared here, as
// Cockpit's "Delete data" clears it on an instance. This page sends and
// fetches the bytes of files for the frame, with the player's token and the
// frame's id, as the web client does with the account's session.
let files;
if (config.permissions.includes("storage.shared")) {
  const framed = () => {
    if (!frameId) throw Object.assign(new Error("The activity is not connected."), { code: "unavailable" });
    return frameId;
  };
  files = httpFiles({
    put: ({ scope, name, type }) => ({
      url: "/_stellarr/dev/storage/files?" + new URLSearchParams({ scope, name, type }),
      headers: { "X-Stellarr-Token": token, "X-Stellarr-Frame": framed() },
    }),
    get: ({ scope, file }) => ({
      url: "/_stellarr/dev/storage/file", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token, action: { call: "fileGet", scope, file, frame: framed() } }),
    }),
  });
  const clear = document.createElement("button");
  clear.type = "button";
  clear.textContent = "Clear shared data";
  clear.title = "Delete the records, boards and files session.storage keeps for this preview";
  clear.onclick = async () => {
    if (!confirm("Delete every record, board entry and file this preview keeps, in every scope?")) return;
    const response = await fetch("/_stellarr/dev/storage/clear", { method: "POST" });
    clear.textContent = response.ok ? "Shared data cleared" : "Could not clear";
    setTimeout(() => { clear.textContent = "Clear shared data"; }, 2000);
  };
  slider.closest("label").after(clear);
}
// `session.assets` as a default instance offers it: this page keeps the
// folder's files in its own Cache Storage, keyed by a digest of their
// contents, so an edit is a new release and the old copies go, as after an
// Update. A dedicated origin gets no copies, as on an instance in stage 1.
const assetModes = { cached: "Cached", cold: "Cold every launch", slow: "Slow network (4 MiB/s)" };
let assetMode = "cached";
try { assetMode = Object.hasOwn(assetModes, localStorage.getItem("stellarr.preview.assets")) ? localStorage.getItem("stellarr.preview.assets") : "cached"; }
catch { /* The default. */ }
let assets;
if (config.opaque) {
  const menu = document.createElement("select");
  for (const [value, text] of Object.entries(assetModes)) menu.append(new Option(text, value, false, value === assetMode));
  menu.onchange = () => { try { localStorage.setItem("stellarr.preview.assets", menu.value); } catch { /* For this page only. */ } location.reload(); };
  const forget = document.createElement("button");
  forget.type = "button";
  forget.textContent = "Forget files";
  forget.title = "Delete the copies this preview keeps, as signing out of Stellarr does";
  forget.onclick = async () => { await wipeAssetStore(); location.reload(); };
  const label = document.createElement("label");
  label.append("Assets ", menu, forget);
  slider.closest("label").after(label);
  if (assetMode !== "cached") await wipeAssetStore();
  const index = await fetch("/_stellarr/dev/assets").then(response => response.ok ? response.json() : null, () => null);
  if (index && typeof index.install === "string" && typeof index.digest === "string") {
    const release = { install: index.install, digest: index.digest };
    void retainAssets({ keep: [release], account: "preview" });
    assets = openAssetRelease({ base: new URL("./", new URL(config.frame, location.href)).href, release, account: "preview",
      index: async () => index, fetch: assetMode === "slow" ? throttled(4 * 1024 * 1024) : undefined });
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
bindMediaHost({ frame, origin: config.origin, nonce, embedHosts: config.embedHosts, title: config.name, permissions: config.permissions,
  controls: document.querySelector("#devices"), volume: slider, language: () => navigator.language, tile: action => call("tile", action),
  fixtures: true, gifs, assets, files });
if (config.opaque) {
  console.info("Stellarr preview: the activity runs as on a default instance, in a frame with an opaque origin. " +
    "There localStorage, sessionStorage, IndexedDB, the Cache API, the origin private file system and cookies throw, " +
    "and service and shared workers are refused. Keep saves in session.progress. " +
    "Run stellarr dev --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has storage of its own.");
}
if (!config.devices || config.devices.includes(detectDevice())) frame.src = config.frame + (nonce ? "#stellarr=" + nonce : "");
else frame.replaceWith(document.createTextNode("Available on: " + config.devices.join(", ")));
