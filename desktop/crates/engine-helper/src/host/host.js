// The desktop app's host page. It frames the activity as the web page does,
// with the attributes the SDK describes, and relays every call of the frame
// to the app through the helper. It holds no session of its own: the app
// performs each call with its signed-in client.
import { frameAttributes } from "./sdk/host/frame.js";
import { bindMediaHost } from "./sdk/host/media-host.js";

// Failures of this page reach the app's log through the console.
addEventListener("error", event => console.error("host: " + event.message));
addEventListener("unhandledrejection", event => console.error("host: " + (event.reason?.message ?? event.reason)));

async function bridge(message) {
  const response = await fetch("/_stellarr/host/bridge", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify(message),
  });
  const value = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw Object.assign(new Error(typeof value.error === "string" ? value.error : "Activity request failed."),
      { status: Number(value.status) || 0, ...(typeof value.code === "string" ? { code: value.code } : {}) });
  }
  return value;
}

function framePortrait(person, base) {
  return typeof person?.avatar === "string" && person.avatar.startsWith("/_stellarr/avatars/")
    ? { ...person, avatar: new URL(person.avatar.slice(1), base).href } : person;
}

function storedPortraits(value, base) {
  const portrait = row => {
    if (row && typeof row === "object" && row.person && typeof row.person === "object") row.person = framePortrait(row.person, base);
  };
  if (Array.isArray(value.items)) value.items.forEach(portrait);
  portrait(value.entry);
}

const config = await bridge({ kind: "hello" });
const nonce = crypto.randomUUID();
const target = new URL(config.src);
target.hash = "stellarr=" + nonce;
const permissions = Array.isArray(config.permissions) ? config.permissions : [];
const embedHosts = Array.isArray(config.embedHosts) ? config.embedHosts : [];
let volume = Number.isFinite(config.volume) ? config.volume : 1;
document.documentElement.lang = config.locale || "en";

const frame = document.createElement("iframe");
const attributes = frameAttributes({ opaque: true, permissions });
frame.setAttribute("sandbox", attributes.sandbox);
frame.setAttribute("allow", attributes.allow);
frame.title = config.title || "";
frame.src = target.href;
document.body.append(frame);

let media;
try {
  media = bindMediaHost({ frame, origin: "null", nonce, embedHosts, title: config.title, permissions, volume,
    language: () => config.locale, muted: () => false, overlay: document.body });
} catch (error) {
  console.error("media host: " + (error?.message ?? error));
}

// The call dock over a full-screen activity, which the app draws and tells
// this page about.
const offersDock = config.dock === true;
let dock = { fullscreen: false, visible: false, held: false, height: 0 };

let connected;
function bind(event) {
  if (event.source !== frame.contentWindow || event.origin !== "null" || !event.ports[0]) return;
  if (connected || event.data?.type !== "stellarr:dev-connect:v1" || event.data?.nonce !== nonce) return;
  connected = event.ports[0];
  const port = connected;
  const id = crypto.randomUUID();
  port.onmessage = async ({ data }) => {
    if (!data || !Number.isSafeInteger(data.id) || !data.input) return;
    const op = data.input.op;
    try {
      if (op === "shell") {
        const asked = data.input.dock;
        if (!offersDock || !["hold", "release", "peek"].includes(asked)) {
          throw Object.assign(new Error("Unknown session operation."), { status: 400 });
        }
        port.postMessage({ id: data.id, value: await bridge({ kind: "shell", dock: asked }) });
        return;
      }
      const value = await bridge({ kind: "call", input: { ...data.input, frame: id } });
      if (op === "open" || op === "read") {
        value.locale = config.locale;
        value.device = "desktop";
      }
      if (Array.isArray(value.participants)) value.participants = value.participants.map(person => framePortrait(person, target.href));
      if (value.me) value.me = framePortrait(value.me, target.href);
      if (op === "storage") storedPortraits(value, target.href);
      if (op === "open") {
        value.roomEvents = false;
        value.volume = volume;
        value.embedHosts = embedHosts.filter(host => "https://" + host !== location.origin);
        value.hostedEmbeds = true;
        if (offersDock) value.shell = { dock };
      }
      port.postMessage({ id: data.id, value });
    } catch (error) {
      const status = Number(error?.status) || 0;
      port.postMessage({ id: data.id, error: error?.message ?? "Activity request failed.", status,
        ...(typeof error?.code === "string" ? { code: error.code } : {}) });
    }
  };
}
window.addEventListener("message", bind);

// What the app pushes: room updates for the frame, the listener's volume and
// the dock's state.
window.__stellarrHost = {
  deliver(message) {
    if (message?.update && connected) connected.postMessage({ update: message.update });
    if (Number.isFinite(message?.volume)) {
      volume = Math.min(1, Math.max(0, message.volume));
      media?.setVolume(volume);
    }
    const next = message?.shell?.dock;
    if (offersDock && next && typeof next === "object") {
      dock = { fullscreen: next.fullscreen === true, visible: next.visible === true, held: next.held === true,
        height: Number.isFinite(next.height) ? Math.max(0, next.height) : 0 };
      connected?.postMessage({ shell: { dock } });
    }
  },
};
