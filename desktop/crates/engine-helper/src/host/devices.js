// The devices behind the SDK's media host. The helper serves this file as the
// module `media-host.js` imports for them (`sdk/host/devices.js`), since here
// the app asks the person, opens the device and measures it. This page only
// passes on what the activity may have. Nothing here calls getUserMedia, which
// the engine refuses to every page.
//
// A question has a number of its own. The app hears `ask`, `open` and `close`
// with it and answers through `deliver`, so no request waits on the person.
import { bridge } from "../../bridge.js";

/** What the app's next word on a question or a device settles, by its number. */
const waiting = new Map();
/** The question the person said yes to, by device, until the device opens. */
const allowed = new Map();
let asked = 0;
/** Where the microphone's level goes while the activity has it. */
let level = null;

const tell = (op, device, id) => bridge({ kind: "device", op, device, id });
const close = (device, id) => void tell("close", device, id).catch(() => undefined);

/** Asks the person with the app's own card. An aborted question is withdrawn. */
export function ask(device, signal) {
  const id = ++asked;
  return new Promise(resolve => {
    const settle = yes => {
      waiting.delete(id);
      if (yes) allowed.set(device, id);
      resolve(yes);
    };
    waiting.set(id, word => settle(word.allowed === true));
    // The media host aborts a settled question too. After a yes it opens the
    // device in the same turn; a yes it no longer takes is let go.
    signal.addEventListener("abort", () => {
      if (waiting.has(id)) {
        settle(false);
        close(device, id);
      } else queueMicrotask(() => {
        if (allowed.get(device) !== id) return;
        allowed.delete(device);
        close(device, id);
      });
    }, { once: true });
    tell("ask", device, id).catch(() => settle(false));
  });
}

/** Opens a device the person allowed, for as long as `signal` lets it. */
export async function capture(device, { send, ended, signal }) {
  const id = allowed.get(device);
  allowed.delete(device);
  if (id === undefined) throw new Error("Permission denied.");
  let open = true;
  const stop = () => {
    if (!open) return;
    open = false;
    waiting.delete(id);
    if (level?.id === id) level = null;
    close(device, id);
  };
  signal.addEventListener("abort", stop, { once: true });
  try {
    await new Promise((resolve, reject) => {
      signal.addEventListener("abort", () => reject(new Error("Device request closed.")), { once: true });
      waiting.set(id, word => (word.opened === true ? resolve() : reject(new Error("Device unavailable."))));
      tell("open", device, id).catch(reject);
    });
  } catch (error) {
    stop();
    throw error;
  }
  // Open, the only word left is that the device went.
  waiting.set(id, word => {
    if (word.ended === true) ended();
  });
  if (device === "microphoneLevel") level = { id, send };
  return stop;
}

/** What the app says of the devices. */
export function deliver(message) {
  if (Number.isFinite(message?.level)) level?.send({ op: "level", value: message.level });
  const word = message?.device;
  if (word && typeof word === "object") waiting.get(word.id)?.(word);
}
