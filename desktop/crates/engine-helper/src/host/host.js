// The desktop app's host page. It frames the activity as the web page does,
// with the attributes the SDK describes, and relays every call of the frame
// to the app through the helper. It holds no session of its own: the app
// performs each call with its signed-in client, and sends and fetches the
// bytes of shared files and GIFs for the frame.
import { frameAttributes } from "./sdk/host/frame.js";
import { ask, deliver as deliverDevice } from "./sdk/host/devices.js";
import { bindMediaHost } from "./sdk/host/media-host.js";
import { fileTransferLimits } from "./sdk/host/shared-files.js";
import { fileCodes, fileError } from "./sdk/media.js";
import { bridge } from "./bridge.js";
import { cameraTiles } from "./tiles.js";

// Failures of this page reach the app's log through the console.
addEventListener("error", event => console.error("host: " + event.message));
addEventListener("unhandledrejection", event => console.error("host: " + (event.reason?.message ?? event.reason)));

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

// To the app this page is there once its document loaded, which can be before
// the answer to "hello". What the app pushes until then waits here.
const waiting = [];
window.__stellarrHost = { deliver: message => waiting.push(message) };

const config = await bridge({ kind: "hello" });
const target = new URL(config.src);
// An activity on the instance's address has an opaque origin, so a word that
// only its page was given tells it from others. One with an origin of its own
// is known by that, also when its page loads again and connects anew.
const own = config.own === true;
const origin = own ? target.origin : "null";
const nonce = own ? undefined : crypto.randomUUID();
if (nonce) target.hash = "stellarr=" + nonce;
const portraits = own ? origin + "/" : target.href;
const permissions = Array.isArray(config.permissions) ? config.permissions : [];
const embedHosts = Array.isArray(config.embedHosts) ? config.embedHosts : [];
let volume = Number.isFinite(config.volume) ? config.volume : 1;
document.documentElement.lang = config.locale || "en";

const frame = document.createElement("iframe");
const attributes = frameAttributes({ opaque: !own, permissions });
frame.setAttribute("sandbox", attributes.sandbox);
frame.setAttribute("allow", attributes.allow);
frame.referrerPolicy = "no-referrer";
frame.title = config.title || "";
frame.src = target.href;
document.body.append(frame);

// The app gives the activity the keyboard without a press. Given to a frame
// whose page is not there yet, it does not go over to the page, so it is
// given again once the page is.
let loaded = false, early = false;
function giveKeys() {
  frame.focus();
  early = !loaded;
}
frame.addEventListener("load", () => {
  loaded = true;
  if (!early) return;
  early = false;
  frame.blur();
  frame.focus();
});

// The id this page gives the frame that connected, which the app's calls
// for it carry, its shared files among them.
let frameId;

// Shared files: the app sends and fetches the bytes, here in base64.
const offersFiles = config.files === true && permissions.includes("storage.shared");

/** A refusal the app reported, with the code `shared-files.js` reads. */
function fileRefusal(error) {
  const status = Number(error?.status) || 0;
  const code = fileCodes.includes(error?.code) ? error.code
    : status === 404 ? "notFound" : status === 413 ? "tooLarge" : status === 429 ? "rateLimited"
      : status === 507 ? "quota" : [401, 403, 410].includes(status) ? "unavailable" : "failed";
  return Object.assign(fileError(code, typeof error?.message === "string" && error.message || "The transfer failed."),
    { reason: code, status });
}

function connectedFrame() {
  if (frameId === undefined) throw fileError("unavailable", "The activity is not connected.");
  return frameId;
}

const files = {
  async put({ scope, blob, name, type }, { signal } = {}) {
    if (blob.size > fileTransferLimits.fileBytes) throw fileError("tooLarge", "The file is larger than 16 MiB.");
    const id = connectedFrame();
    const data = new Uint8Array(await blob.arrayBuffer()).toBase64();
    try {
      return await bridge({ kind: "filePut", scope, name, type, frame: id, data }, signal);
    } catch (error) {
      throw fileRefusal(error);
    }
  },
  async get({ scope, file }, { signal } = {}) {
    const id = connectedFrame();
    let value;
    try {
      value = await bridge({ kind: "fileGet", scope, file, frame: id }, signal);
    } catch (error) {
      throw fileRefusal(error);
    }
    if (typeof value?.data !== "string") throw fileError("failed", "The file did not load.");
    const bytes = Uint8Array.fromBase64(value.data);
    if (bytes.byteLength > fileTransferLimits.fileBytes) throw fileError("failed", "The file is larger than the server keeps.");
    return new Blob([bytes], { type: typeof value.type === "string" ? value.type : "" });
  },
};

// GIFs: the app asks the instance's provider and hands back the bytes.
const offersGifs = config.gifs === true && permissions.includes("media.gifs");
const gifCodes = ["permission", "unavailable", "declined", "rateLimited", "notFound", "failed"];
const gifRefusal = error => Object.assign(new Error(typeof error?.message === "string" && error.message || "GIF request failed."),
  { code: gifCodes.includes(error?.code) ? error.code : "failed" });

const gifs = {
  async search({ query, offset, limit }, signal) {
    try {
      return await bridge({ kind: "gifSearch", query, offset, limit, locale: config.locale }, signal);
    } catch (error) {
      throw gifRefusal(error);
    }
  },
  async load({ gif, size, maxBytes }, signal) {
    let value;
    try {
      value = await bridge({ kind: "gifLoad", gif, size, maxBytes }, signal);
    } catch (error) {
      throw gifRefusal(error);
    }
    if (typeof value?.data !== "string") throw gifRefusal({ message: "The GIF could not be used." });
    const { buffer } = Uint8Array.fromBase64(value.data);
    return { bytes: buffer, type: value.type, width: value.width, height: value.height,
      ...(typeof value.alt === "string" ? { alt: value.alt } : {}) };
  },
};

let media;
try {
  media = bindMediaHost({ frame, origin, nonce, embedHosts, title: config.title, permissions, volume,
    language: () => config.locale, overlay: document.body, ask, camera: cameraTiles,
    files: offersFiles ? files : undefined, gifs: offersGifs ? gifs : undefined });
} catch (error) {
  console.error("media host: " + (error?.message ?? error));
}

// The call dock over a full-screen activity, which the app draws and tells
// this page about, and the keyboard there, for a release that may have it.
const offersDock = config.dock === true;
const offersKeyboard = offersDock && permissions.includes("input.keyboardLock");
let dock = { fullscreen: false, visible: false, held: false, height: 0 };
let keyboard = { locked: false };
const shell = () => ({ dock, ...(offersKeyboard ? { keyboard } : {}) });

const word = "stellarr:dev-connect:v1";
let connected;
function bind(event) {
  if (event.source !== frame.contentWindow || event.origin !== origin || !event.ports[0]) return;
  if (own ? event.data !== word : connected || event.data?.type !== word || event.data?.nonce !== nonce) return;
  if (connected) {
    connected.close();
    // A page that connects again starts without the hold its last one had.
    if (offersDock) bridge({ kind: "shell", dock: "release" }).catch(() => undefined);
  }
  connected = event.ports[0];
  const port = connected;
  const id = frameId = crypto.randomUUID();
  port.onmessage = async ({ data }) => {
    if (!data || !Number.isSafeInteger(data.id) || !data.input) return;
    const op = data.input.op;
    try {
      if (op === "shell") {
        const { dock: asked, keyboard: keys } = data.input;
        // The app has none of a browser's shortcuts and no tab to close, so
        // the keys are the activity's as they are.
        if (offersKeyboard && ["hold", "release"].includes(keys)) {
          port.postMessage({ id: data.id, value: {} });
          return;
        }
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
      if (Array.isArray(value.participants)) value.participants = value.participants.map(person => framePortrait(person, portraits));
      if (value.me) value.me = framePortrait(value.me, portraits);
      if (op === "storage") storedPortraits(value, portraits);
      if (op === "open") {
        value.roomEvents = false;
        value.volume = volume;
        // Its embeds are its own frames where it has an origin, and this page's elsewhere.
        value.embedHosts = own ? embedHosts : embedHosts.filter(host => "https://" + host !== location.origin);
        value.hostedEmbeds = !own;
        if (offersDock) value.shell = shell();
        if (offersFiles && value.storage === true) value.storageFiles = true;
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

// What the app pushes: room updates for the frame, the listener's volume, the
// dock's and the keyboard's state and what became of the devices. A device the
// person stopped is closed in the app already, and here the activity hears why.
window.__stellarrHost = {
  deliver(message) {
    if (message?.update && connected) connected.postMessage({ update: message.update });
    if (Number.isFinite(message?.volume)) {
      volume = Math.min(1, Math.max(0, message.volume));
      media?.setVolume(volume);
    }
    if (message?.keys === true) giveKeys();
    deliverDevice(message);
    const stopped = message?.stop;
    if (stopped?.reason === "camera-off") media?.stopCamera();
    else if (stopped) media?.stop(stopped.device);
    const next = message?.shell?.dock;
    if (offersDock && next && typeof next === "object") {
      dock = { fullscreen: next.fullscreen === true, visible: next.visible === true, held: next.held === true,
        height: Number.isFinite(next.height) ? Math.max(0, next.height) : 0 };
      keyboard = { locked: message.shell.keyboard?.locked === true };
      // Both at once: an activity built with an older SDK takes a missing dock for a hidden one.
      connected?.postMessage({ shell: shell() });
    }
  },
};
for (const message of waiting) window.__stellarrHost.deliver(message);
