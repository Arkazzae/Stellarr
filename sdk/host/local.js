import { detectDevice } from "/_stellarr/sdk/v1.js";
import { frameAttributes } from "./frame.js";
import { createGifFixtures } from "./gif-fixtures.js";
import { bindMediaHost } from "./media-host.js";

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
  if (!response.ok) throw Object.assign(new Error(await response.text()), { status: response.status });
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
        if (nonce && result.embedHosts) result.embedHosts = result.embedHosts.filter(host => "https://" + host !== location.origin);
      }
      port.postMessage({ id: data.id, value: result });
    } catch (error) { port.postMessage({ id: data.id, error: error.message, status: error.status }); }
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
bindMediaHost({ frame, origin: config.origin, nonce, embedHosts: config.embedHosts, title: config.name, permissions: config.permissions,
  controls: document.querySelector("#devices"), volume: slider, language: () => navigator.language, tile: action => call("tile", action),
  fixtures: true, gifs });
if (config.opaque) {
  console.info("Stellarr preview: the activity runs as on a default instance, in a frame with an opaque origin. " +
    "There localStorage, sessionStorage, IndexedDB, the Cache API, the origin private file system and cookies throw, " +
    "and service and shared workers are refused. Keep saves in session.progress. " +
    "Run stellarr dev --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has storage of its own.");
}
if (!config.devices || config.devices.includes(detectDevice())) frame.src = config.frame + (nonce ? "#stellarr=" + nonce : "");
else frame.replaceWith(document.createTextNode("Available on: " + config.devices.join(", ")));
