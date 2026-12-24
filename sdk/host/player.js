import { frameAttributes } from "./frame.js";
import { bindMediaHost } from "./media-host.js";
import { httpFiles } from "./shared-files.js";
import { createRoomWatch, devIssueOf } from "./simulator.js";

/** Where a page keeps its players' tokens: the first under the name it always had. */
const tokenKey = index => "stellarr.preview.player" + (index ? "." + index : "");

/**
 * The token of the page's `index`th player: the one it had when the page is
 * reloaded (`resume`), else a new one. Either is kept in `storage`, the tab's
 * sessionStorage, so a reload keeps the player and a new tab is somebody else.
 */
export function playerToken({ storage, index = 0, resume = false, uuid = () => crypto.randomUUID() } = {}) {
  const key = tokenKey(index);
  let token = null;
  try { if (resume) token = storage?.getItem(key) ?? null; }
  catch { /* A new player. */ }
  if (typeof token !== "string" || !/^[a-f0-9-]{36}$/.test(token)) token = uuid();
  try { storage?.setItem(key, token); }
  catch { /* For this page only. */ }
  return token;
}

/**
 * One player of the simulator page. The player keeps its token; each launch
 * of the activity has a frame element, a nonce on an opaque origin, a frame
 * id, a port and a media host of its own. A reload is a new launch in a new
 * frame element, as in the web client, since changing only the hash of a
 * frame's address would not load it again; the room keeps its state.
 *
 * `frame` is the element of the first launch. `volume` is the page's Game
 * audio slider and `controls` the element the media host draws its device
 * controls in. `assets` opens the release's files for a launch, or is absent.
 * `device`, `language` and `theme` say what the frame hears in `open` and
 * `read`; `features` takes out of `open` what an older host did not send.
 * `network` says how the page's link to the room behaves: `{ delay, offline,
 * loss }`. `onAnswer` hears each call the frame made and how it ended, and
 * `onIssue` each error the frame reported. `fixtures` are the files that
 * stand in for devices (see `bindMediaHost`). `shell` is the page's dock:
 * `dock()` says its state, and `request(player, asked)` hears what the frame
 * asks of it. `shell.keyboard` is the page's keyboard lock, for an activity
 * that declares `input.keyboardLock`: `state()` and `request` in the same way.
 */
export function createPlayer({ config, token, frame, volume, controls, fixtures = true, gifs, assets, device, language, theme, features, network,
  shell, onAnswer, onIssue, onDevices, onChange, window: page = globalThis.window, fetch: fetching = globalThis.fetch, bind = bindMediaHost,
  uuid = () => crypto.randomUUID(), random = Math.random, now = Date.now }) {
  const look = { id: frame.id, className: frame.className, title: frame.title };
  let node = frame;
  let current;
  // The room as this player's answers show it.
  let watch = createRoomWatch(now);
  const pageState = () => ({ dock: shell.dock(), ...(shell.keyboard ? { keyboard: shell.keyboard.state() } : {}) });
  /** The page's last frame is gone, and what it held goes with it. */
  function resetShell() {
    shell?.request(player, "reset");
    shell?.keyboard?.request(player, "reset");
  }

  async function call(route, action, keepalive = false) {
    const response = await fetching("/_stellarr/dev/" + route, { method: "POST", keepalive,
      headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token, action }) });
    if (!response.ok) {
      const code = response.headers.get("X-Stellarr-Code");
      throw Object.assign(new Error(await response.text()), { status: response.status, ...(code ? { code } : {}) });
    }
    return response.json();
  }

  // Shared storage: this page sends and fetches the bytes of files for the
  // frame, with the player's token and the frame's id, as the web client does
  // with the account's session.
  const files = config.permissions.includes("storage.shared") ? httpFiles({
    put: ({ scope, name, type }) => ({
      url: "/_stellarr/dev/storage/files?" + new URLSearchParams({ scope, name, type }),
      headers: { "X-Stellarr-Token": token, "X-Stellarr-Frame": framed() },
    }),
    get: ({ scope, file }) => ({
      url: "/_stellarr/dev/storage/file", headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ token, action: { call: "fileGet", scope, file, frame: framed() } }),
    }),
    fetch: fetching,
  }) : undefined;
  function framed() {
    if (!current?.id) throw Object.assign(new Error("The activity is not connected."), { code: "unavailable" });
    return current.id;
  }

  /** Lets go of a launch's connection: the room hears the frame left. */
  function leave(launch) {
    if (launch.id) void call("room", { op: "disconnect", frame: launch.id }, true).catch(() => {});
    launch.id = undefined;
    launch.port?.close();
    launch.port = undefined;
  }

  function connect(event) {
    const launch = current;
    if (!launch || event.source !== launch.frame.contentWindow || event.origin !== config.origin || !event.ports?.[0]) return;
    // An opaque frame connects once, with its launch's nonce.
    if (launch.nonce ? launch.port || event.data?.type !== "stellarr:dev-connect:v1" || event.data?.nonce !== launch.nonce
                     : event.data !== "stellarr:dev-connect:v1") return;
    leave(launch);
    const id = launch.id = uuid();
    const port = launch.port = event.ports[0];
    port.onmessage = ({ data }) => answer(launch, id, port, data);
    // A frame that connects again starts without what its last page held.
    resetShell();
    onChange?.(player);
  }

  const pause = ms => new Promise(resolve => setTimeout(resolve, ms));

  async function answer(launch, id, port, data) {
    if (!data || !Number.isSafeInteger(data.id) || !data.input) return;
    const { input } = data;
    // The page answers these itself, before the network and the room: an
    // error report is never delayed or lost, and the dock is the page's.
    if (input.op === "devIssue") {
      port.postMessage({ id: data.id, value: {} });
      const issue = devIssueOf(input);
      if (issue) onIssue?.(player, issue);
      return;
    }
    if (input.op === "shell") {
      if (shell?.keyboard && ["hold", "release"].includes(input.keyboard)) shell.keyboard.request(player, input.keyboard);
      else if (shell && ["hold", "release", "peek"].includes(input.dock)) shell.request(player, input.dock);
      else return port.postMessage({ id: data.id, error: "Unknown session operation.", status: 400 });
      return port.postMessage({ id: data.id, value: {} });
    }
    try {
      const { delay = 0, offline = false, loss = false } = network?.() ?? {};
      if (delay > 0) await pause(delay);
      // Offline, a call fails as a lost connection does: without a status,
      // so the activity shows it is reconnecting and keeps trying.
      if (offline || network?.().offline) throw new Error("The network is offline.");
      // A lost message is gone without a word, as on a poor connection.
      if (loss && input.op === "send" && random() < 0.1) return port.postMessage({ id: data.id, value: { accepted: true } });
      const result = await call("room", { ...input, frame: id });
      if (input.op === "read" || input.op === "open") {
        result.locale = language();
        result.device = device();
        const shown = theme?.();
        if (shown) result.theme = shown;
      }
      if (input.op === "open") {
        Object.assign(result, { standalone: true, volume: Number(volume.value) / 100, hostedEmbeds: Boolean(launch.nonce), devIssues: true });
        if (shell) result.shell = pageState();
        if (launch.store) result.assets = true;
        if (files && result.storage === true) result.storageFiles = true;
        if (launch.nonce && result.embedHosts) result.embedHosts = result.embedHosts.filter(host => "https://" + host !== page.location?.origin);
        features?.(result);
        player.me = result.me ?? null;
        player.launchMode = result.launchMode ?? null;
      }
      if (current === launch) watch.observe(input, result);
      onAnswer?.(player, input, { value: result });
      port.postMessage({ id: data.id, value: result });
    } catch (error) {
      onAnswer?.(player, input, { error });
      port.postMessage({ id: data.id, error: error.message, status: error.status, ...(error.code ? { code: error.code } : {}) });
    }
    onChange?.(player);
  }

  /** Loads the activity in `element`, a frame that has not loaded it yet. */
  async function start(element) {
    const launch = current = { frame: element, nonce: config.opaque ? uuid() : undefined };
    watch = createRoomWatch(now);
    player.me = null;
    if (!fits()) {
      const note = element.ownerDocument.createElement("p");
      note.className = "unavailable";
      note.textContent = "Available on: " + config.devices.join(", ");
      element.replaceWith(note);
      node = note;
      launch.unavailable = true;
      onChange?.(player);
      return;
    }
    // The frame the web client makes: on a default instance an opaque origin
    // with a handshake nonce for each launch, or a dedicated origin.
    const { sandbox, allow } = frameAttributes({ opaque: config.opaque, permissions: config.permissions });
    element.setAttribute("sandbox", sandbox);
    element.setAttribute("allow", allow);
    element.referrerPolicy = "no-referrer";
    const store = await assets?.();
    if (current !== launch) return void store?.dispose?.();
    launch.store = store;
    launch.media = bind({ frame: element, origin: config.origin, nonce: launch.nonce, embedHosts: config.embedHosts, title: config.name,
      permissions: config.permissions, controls, volume, language, tile: action => call("tile", action),
      fixtures, gifs, assets: store, files, onDevices });
    element.src = config.frame + (launch.nonce ? "#stellarr=" + launch.nonce : "");
  }

  function teardown() {
    const launch = current;
    current = undefined;
    if (!launch) return;
    leave(launch);
    try { launch.media?.dispose(); }
    finally {
      // A disposed media host reports nothing more, so its devices end here.
      if (launch.media) onDevices?.([]);
      resetShell();
      onChange?.(player);
    }
  }

  /** Whether the activity runs on the device the frame is told of. */
  const fits = () => !config.devices || config.devices.includes(device());

  const departed = () => { if (current) leave(current); };
  page.addEventListener("message", connect);
  page.addEventListener("pagehide", departed);

  const player = {
    token,
    /** What the room said of this player in the last `open`. */
    me: null,
    launchMode: null,
    get frameId() { return current?.id; },
    get connected() { return Boolean(current?.port); },
    /** The room as this player's frame last heard of it, and its rates. */
    get room() { return watch.room; },
    rates: () => watch.rates(),
    canHandOver: id => watch.canHandOver(id),
    /** Whether the player has a launch: until its first, there is nothing to reload. */
    get launched() { return Boolean(current); },
    /** Whether the frame shows the activity, or a note that it does not run on this device. */
    get shown() { return Boolean(current) && !current.unavailable; },
    /** Whether a launch now would show the activity; when it differs from `shown`, reload. */
    fits,
    call,
    /** Gives the host's role to `to`, as the frame would with `session.host.transfer`. */
    async transfer(to) {
      const input = { op: "transfer", to, epoch: watch.room.epoch };
      try {
        if (!current?.id) throw Object.assign(new Error("The activity is not connected."), { code: "unavailable" });
        const result = await call("room", { ...input, frame: current.id });
        watch.observe(input, result);
        onAnswer?.(player, input, { value: result });
      } catch (error) {
        onAnswer?.(player, input, { error });
        throw error;
      } finally { onChange?.(player); }
    },
    /** Loads the activity in the frame the player was made with. */
    launch: () => start(frame),
    /** Loads the activity again in a new frame, as the same player. */
    async reload() {
      teardown();
      const next = node.ownerDocument.createElement("iframe");
      if (look.id) next.id = look.id;
      if (look.className) next.className = look.className;
      next.title = look.title;
      node.replaceWith(next);
      node = next;
      await start(next);
    },
    /** Ends a device the activity has open; `reason` is `device-changed` when its file changed. */
    stop(kind, reason) { current?.media?.stop(kind, reason); },
    /** Tells the frame the state of the dock and the keyboard, as the web client does when either changes. */
    tellShell() { current?.port?.postMessage({ shell: pageState() }); },
    dispose() {
      teardown();
      page.removeEventListener("message", connect);
      page.removeEventListener("pagehide", departed);
    },
  };
  return player;
}
