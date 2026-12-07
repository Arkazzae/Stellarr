/** The parent owns device access and camera pixels. This side only handles SDK events and layout. */
// The instance serves this module at a reserved URL. In a same-host
// sandbox the parent gives each launch a separate handshake nonce.
export function connectPort(type, port) {
  const nonce = globalThis.origin === "null" && /^#stellarr=([0-9a-f-]{36})$/i.exec(location.hash)?.[1];
  if (nonce) window.parent.postMessage({ type, nonce }, new URL(import.meta.url).origin, [port]);
  else window.parent.postMessage(type, "*", [port]);
}

// A provider speaks its own postMessage protocol. Keep its window and origin paired.
export function embedUrl(input, hosts) {
  const url = new URL(input);
  if (url.protocol !== "https:" || url.port || url.username || url.password || !hosts.includes(url.hostname))
    throw new Error("Expected an HTTPS embed URL from a host declared in connects.");
  return url;
}

export function attachEmbed(container, url, { title = url.hostname, onLoad, onMessage }) {
  const doc = container.ownerDocument;
  const win = doc.defaultView;
  const frame = doc.createElement("iframe");
  frame.title = title;
  frame.allow = "autoplay; encrypted-media; fullscreen; picture-in-picture; camera 'none'; microphone 'none'; display-capture 'none'";
  frame.setAttribute("sandbox", "allow-scripts allow-same-origin allow-forms allow-presentation");
  frame.referrerPolicy = "strict-origin";
  frame.style.cssText = "display:block;width:100%;height:100%;border:0";
  frame.onload = () => onLoad?.();
  function receive(event) {
    if (event.source === frame.contentWindow && event.origin === url.origin) onMessage?.(event.data);
  }
  win.addEventListener("message", receive);
  frame.src = url.href;
  container.append(frame);
  return {
    setVisible(visible) { frame.style.visibility = visible ? "visible" : "hidden"; },
    postMessage(data) { frame.contentWindow?.postMessage(data, url.origin); },
    destroy() { win.removeEventListener("message", receive); frame.onload = null; frame.remove(); },
  };
}

// Every rejection of `media.gifs` carries one of these as `error.code`.
const gifCodes = ["permission", "unavailable", "declined", "rateLimited", "notFound", "failed"];
const gifError = (code, message) => Object.assign(new Error(message), { code });

// Every rejection of `session.assets` carries one of these as `error.code`.
export const assetCodes = ["notFound", "unavailable", "ended", "rateLimited", "aborted", "integrity", "failed"];
export const assetError = (code, message) => Object.assign(new Error(message), { name: "AssetError", code });
// Every rejection of a transfer of `session.storage` files carries one of these as `error.code`.
export const fileCodes = ["permission", "readOnly", "notFound", "tooLarge", "quota", "rateLimited", "unavailable", "aborted", "failed"];
export const fileError = (code, message) => Object.assign(new Error(message), { name: "StorageError", code });
const encoder = new TextEncoder();
// Names a server never publishes or that would mean something else in a URL:
// `%` (an escape that could spell `..`), `?`, `#`, `:`, `\`, control
// characters, empty segments, names starting with a dot and Stellarr's own
// `_stellarr` and `node_modules`.
const unsafePath = /[%?#:\\\p{Cc}]/u;

/**
 * The package-relative path of a file of the release as `session.assets` takes
 * it, or null. The parent applies the same rules before it fetches anything.
 */
export function assetPath(value) {
  if (typeof value !== "string" || !value || !value.isWellFormed() || unsafePath.test(value) ||
      encoder.encode(value).length > 512) return null;
  const parts = value.split("/");
  if (parts.some(part => !part || part.startsWith(".") || part === "_stellarr" || part === "node_modules")) return null;
  return value;
}

/**
 * The address of a package file below `base` (which ends with `/`): each
 * segment escaped, so a name can never leave the base or add a query. Null
 * when the result is not below the base.
 */
export function assetUrl(base, path) {
  if (assetPath(path) === null || typeof base !== "string" || !base.endsWith("/")) return null;
  const url = new URL(path.split("/").map(encodeURIComponent).join("/"), base);
  return url.href.startsWith(base) && !url.search && !url.hash ? url.href : null;
}

/** Where the package's own files are: `/_activity/<key>/` in the default frame, the origin's root on a dedicated one. */
function packageRoot() {
  const key = /^\/_activity\/[^/]+\//.exec(location.pathname)?.[0] ?? "/";
  return new URL(key, location.href).href;
}

const assetCode = status => status === 404 ? "notFound" : [401, 403, 410].includes(status) ? "ended" : "failed";

/** A file read straight from the package, where the host keeps no copies. */
async function fetchAsset(path, { signal, onProgress } = {}) {
  const url = assetUrl(packageRoot(), path);
  if (!url) throw assetError("notFound", "This activity has no such file.");
  let response;
  try { response = await fetch(url, { signal }); }
  catch { throw signal?.aborted ? assetError("aborted", "The request was aborted.") : assetError("failed", "The file did not load."); }
  if (!response.ok) throw assetError(assetCode(response.status), "The file did not load.");
  const type = response.headers.get("content-type") ?? "";
  const length = Number(response.headers.get("content-length"));
  const chunks = [];
  let loaded = 0, shown = 0;
  const report = done => {
    const total = Number.isSafeInteger(length) && length >= loaded ? length : loaded;
    try { onProgress?.({ loaded, total, files: { done: done ? 1 : 0, total: 1 } }); }
    catch (error) { globalThis.reportError?.(error); }
  };
  try {
    if (response.body) {
      const reader = response.body.getReader();
      for (;;) {
        const { done, value } = await reader.read();
        if (done) break;
        chunks.push(value);
        loaded += value.byteLength;
        if (Date.now() - shown >= 50) { shown = Date.now(); report(false); }
      }
    }
  } catch { throw signal?.aborted ? assetError("aborted", "The request was aborted.") : assetError("failed", "The file did not load."); }
  report(true);
  return new Blob(chunks, { type });
}

/** What `status()` and `preload()` say where the host keeps no copies. */
const uncached = paths => ({ supported: false, persistent: false, files: paths.map(path => ({ path, bytes: null, cached: false })),
  cachedBytes: 0, totalBytes: null });

function assetPaths(paths) {
  if (!Array.isArray(paths)) throw new TypeError("Expected a list of file paths.");
  const unique = [...new Set(paths)];
  if (unique.length > 8192 || unique.some(path => assetPath(path) === null))
    throw assetError("notFound", "This activity has no such file.");
  return unique;
}

export function createMedia({ context, permissions = [], volume: initialVolume = 1, embedHosts = [], hostedEmbeds = false, assets: hostedAssets = false,
  files: hostedFiles = false }) {
  const channel = new MessageChannel();
  const port = channel.port1;
  const pending = new Map();
  const devices = new Map();
  const mounts = new Set();
  const listeners = new Set();
  let volume = initialVolume ?? 1;
  const embeds = new Map();
  const images = new Set();
  const assetUrls = new Set();
  const progress = new Map();
  // Requests whose rejection names a code, which a closing session ends with `unavailable`.
  const codedReplies = new WeakSet();
  const fileUrls = new Set();
  let closed = false;
  let sequence = 0;
  const post = data => { if (!closed) port.postMessage(data); };

  port.onmessage = ({ data }) => {
    if (!data) return;
    if (data.op === "volume" && Number.isFinite(data.value)) {
      volume = Math.max(0, Math.min(1, data.value));
      for (const fn of listeners) fn(volume);
    } else if (data.op === "embedLoaded") {
      embeds.get(data.id)?.onLoad?.();
    } else if (data.op === "embedMessage") {
      embeds.get(data.id)?.onMessage?.(data.value);
    } else if (data.op === "level") {
      devices.get("microphoneLevel")?.update(data.value);
    } else if (data.op === "ended") {
      devices.get(data.kind)?.end(data.reason);
    } else if (data.op === "assetProgress") {
      const listener = progress.get(data.id);
      const count = value => Number.isSafeInteger(value) && value >= 0 ? value : 0;
      try { listener?.({ loaded: count(data.loaded), total: count(data.total), files: { done: count(data.done), total: count(data.files) } }); }
      catch (error) { globalThis.reportError?.(error); }
    } else if (data.op === "fileProgress") {
      const listener = progress.get(data.id);
      const count = value => Number.isSafeInteger(value) && value >= 0 ? value : 0;
      try { listener?.({ loaded: count(data.loaded), total: count(data.total) }); }
      catch (error) { globalThis.reportError?.(error); }
    } else if (data.op === "reply") {
      pending.get(data.id)?.(data.error, data);
    }
  };
  if (window.parent !== window)
    connectPort("stellarr:media:v1", channel.port2);

  async function open(kind) {
    if (closed || window.parent === window || !permissions.includes("media." + kind))
      throw new Error("This activity cannot use " + kind + ".");
    if (devices.has(kind)) return devices.get(kind).handle;
    const id = ++sequence;
    await new Promise((resolve, reject) => {
      const finish = error => {
        pending.delete(id);
        clearTimeout(timer);
        if (error) reject(new Error(error));
        else resolve();
      };
      const timer = setTimeout(() => { post({ op: "cancel", id }); finish("Device request timed out."); }, 60000);
      pending.set(id, finish);
      post({ op: "open", kind, id });
    });
    if (closed) throw new Error("Session closed.");
    if (devices.has(kind)) return devices.get(kind).handle;
    const levels = new Set(), endings = new Set();
    const end = reason => {
      if (!devices.delete(kind)) return;
      for (const fn of endings) fn(reason);
      levels.clear();
      endings.clear();
    };
    const handle = {
      stop() { if (devices.get(kind)?.handle === handle) { post({ op: "stop", kind }); end("stopped"); } },
      onEnded(fn) { endings.add(fn); return () => endings.delete(fn); },
    };
    if (kind === "microphoneLevel") handle.subscribe = fn => { levels.add(fn); return () => levels.delete(fn); };
    devices.set(kind, { handle, end, update(value) { for (const fn of levels) fn(value); } });
    return handle;
  }
  function trackBounds(element, report) {
    let previous, raf;
    let visible = true, stopped = false;
    function position() {
      const r = visible && element.isConnected ? element.getBoundingClientRect() : null;
      const bounds = [r?.left ?? 0, r?.top ?? 0, r?.width ?? 0, r?.height ?? 0, innerWidth, innerHeight];
      const key = bounds.join(",");
      if (key !== previous) {
        report(bounds);
        previous = key;
      }
      if (visible) raf = requestAnimationFrame(position);
    }
    position();
    return {
      setVisible(value) {
        if (stopped || visible === value) return;
        visible = value;
        cancelAnimationFrame(raf);
        position();
      },
      stop() { stopped = true; cancelAnimationFrame(raf); },
    };
  }
  function mount(participant, element) {
    if (closed || !permissions.includes("media.cameraTile") || !(element instanceof Element))
      return Object.assign(() => {}, { setVisible() {} });
    const id = ++sequence;
    const layout = trackBounds(element, bounds => post({ op: "mount", id, participant, bounds }));
    const remove = () => { layout.stop(); post({ op: "unmount", id }); mounts.delete(remove); };
    mounts.add(remove);
    return Object.assign(remove, { setVisible: layout.setVisible });
  }
  function mountEmbed(input, element, options = {}) {
    if (closed || !(element instanceof Element)) throw new Error("Expected an active session and an embed slot.");
    const url = embedUrl(input, embedHosts);
    const id = ++sequence;
    let handle;
    if (hostedEmbeds) {
      post({ op: "embedOpen", id, url: url.href, title: options.title ?? url.hostname });
      const layout = trackBounds(element, bounds => post({ op: "embedLayout", id, bounds }));
      handle = {
        setVisible: layout.setVisible,
        postMessage: value => post({ op: "embedPost", id, value }),
        destroy() { layout.stop(); post({ op: "embedClose", id }); },
      };
    } else {
      handle = attachEmbed(element, url, options);
    }
    function destroy() {
      if (embeds.delete(id)) handle.destroy();
    }
    embeds.set(id, { onMessage: options.onMessage, onLoad: options.onLoad, destroy });
    return { setVisible: handle.setVisible, postMessage: handle.postMessage, destroy };
  }
  // The parent asks GIPHY and sends the bytes; this frame never contacts it.
  // A host that does not know the request leaves it to the timeout.
  function askGifs(message, timeout) {
    if (!permissions.includes("media.gifs")) return Promise.reject(gifError("permission", "This activity cannot use gifs."));
    if (closed || window.parent === window) return Promise.reject(gifError("unavailable", "GIFs need an open Stellarr session."));
    const id = ++sequence;
    return new Promise((resolve, reject) => {
      const finish = (error, data) => {
        pending.delete(id);
        clearTimeout(timer);
        if (typeof error === "string") reject(gifError(gifCodes.includes(data?.code) ? data.code : "failed", error));
        else resolve(data.value);
      };
      const timer = setTimeout(() => { post({ op: "cancel", id }); finish("GIF request timed out."); }, timeout);
      pending.set(id, finish);
      post({ ...message, id });
    });
  }
  const gifs = {
    async search(query = "", { offset = 0, limit = 12 } = {}) {
      if (typeof query !== "string") throw new TypeError("Expected a search string.");
      return askGifs({ op: "gifSearch", query, offset, limit }, 30000);
    },
    async load(gif, size = "preview") {
      if (typeof gif !== "string" || !["preview", "full"].includes(size))
        throw new TypeError('Expected a GIF id and the size "preview" or "full".');
      const image = await askGifs({ op: "gifLoad", gif, size }, 60000);
      if (closed) throw gifError("failed", "Session closed.");
      const url = URL.createObjectURL(new Blob([image.bytes], { type: image.type }));
      images.add(url);
      return { url, type: image.type, width: image.width, height: image.height,
        ...(image.alt === undefined ? {} : { alt: image.alt }),
        release() { if (images.delete(url)) URL.revokeObjectURL(url); } };
    },
  };
  // The parent keeps the release's files on the device and sends each as a
  // Blob; it fetches only paths of this frame's own release. Without a host
  // that offers this, the files come straight from the package, uncached.
  function askAssets(message, { signal, onProgress } = {}) {
    if (closed || window.parent === window) return Promise.reject(assetError("unavailable", "Files need an open Stellarr session."));
    if (signal?.aborted) return Promise.reject(assetError("aborted", "The request was aborted."));
    const id = ++sequence;
    return new Promise((resolve, reject) => {
      const abort = () => { post({ op: "cancel", id }); finish("The request was aborted.", { code: "aborted" }); };
      const finish = (error, data) => {
        pending.delete(id);
        progress.delete(id);
        signal?.removeEventListener("abort", abort);
        if (typeof error === "string") reject(assetError(assetCodes.includes(data?.code) ? data.code : "failed", error));
        else resolve(data.value);
      };
      codedReplies.add(finish);
      signal?.addEventListener("abort", abort, { once: true });
      pending.set(id, finish);
      if (typeof onProgress === "function") progress.set(id, onProgress);
      post({ ...message, id });
    });
  }
  function onePath(path) {
    if (typeof path !== "string") throw new TypeError("Expected a file path.");
    if (assetPath(path) === null) throw assetError("notFound", "This activity has no such file.");
    return path;
  }
  async function getAsset(path, options = {}) {
    onePath(path);
    if (!hostedAssets) return fetchAsset(path, options);
    const value = await askAssets({ op: "assetGet", path }, options);
    if (!(value?.blob instanceof Blob)) throw assetError("failed", "The file did not load.");
    return value.blob;
  }
  const assets = {
    get: getAsset,
    async url(path, options) {
      const blob = await getAsset(path, options);
      if (closed) throw assetError("unavailable", "The Stellarr session closed.");
      const url = URL.createObjectURL(blob);
      assetUrls.add(url);
      return { url, type: blob.type, size: blob.size, release() { if (assetUrls.delete(url)) URL.revokeObjectURL(url); } };
    },
    async preload(paths, options) {
      const unique = assetPaths(paths);
      return hostedAssets ? askAssets({ op: "assetPreload", paths: unique }, options) : uncached(unique);
    },
    async status(paths) {
      const unique = paths === undefined ? undefined : assetPaths(paths);
      return hostedAssets ? askAssets({ op: "assetStatus", paths: unique }) : uncached(unique ?? []);
    },
  };
  // Shared files: the parent sends and fetches their bytes with the
  // account's session and hands them over as Blobs, so this frame never names
  // an address of the instance. Only the transfers pass here; the rest of
  // `session.storage.files` goes through the room.
  function askFiles(message, { signal, onProgress } = {}) {
    if (closed || window.parent === window || !hostedFiles) return Promise.reject(fileError("unavailable", "This host keeps no shared files."));
    if (signal?.aborted) return Promise.reject(fileError("aborted", "The transfer was aborted."));
    const id = ++sequence;
    return new Promise((resolve, reject) => {
      const abort = () => { post({ op: "cancel", id }); finish("The transfer was aborted.", { code: "aborted" }); };
      const finish = (error, data) => {
        pending.delete(id);
        progress.delete(id);
        signal?.removeEventListener("abort", abort);
        if (typeof error === "string") reject(fileError(fileCodes.includes(data?.code) ? data.code : "failed", error));
        else resolve(data.value);
      };
      codedReplies.add(finish);
      signal?.addEventListener("abort", abort, { once: true });
      pending.set(id, finish);
      if (typeof onProgress === "function") progress.set(id, onProgress);
      post({ ...message, id });
    });
  }
  async function getFile(scope, file, options) {
    const value = await askFiles({ op: "fileGet", scope, file }, options);
    if (!(value?.blob instanceof Blob)) throw fileError("failed", "The file did not load.");
    return value.blob;
  }
  const fileTransfers = {
    async put(scope, blob, { name, type }, options) {
      const value = await askFiles({ op: "filePut", scope, blob, name, type }, options);
      if (typeof value?.file?.id !== "string") throw fileError("failed", "The file was not kept.");
      return value.file;
    },
    get: getFile,
    async url(scope, file, options) {
      const blob = await getFile(scope, file, options);
      if (closed) throw fileError("unavailable", "The Stellarr session closed.");
      const url = URL.createObjectURL(blob);
      fileUrls.add(url);
      return { url, type: blob.type, size: blob.size, release() { if (fileUrls.delete(url)) URL.revokeObjectURL(url); } };
    },
  };
  return {
    volume: { get: () => volume, subscribe(fn) { listeners.add(fn); return () => listeners.delete(fn); } },
    embed: { mount: mountEmbed },
    microphoneLevel: { open: () => open("microphoneLevel") },
    cameraTile: { open: () => open("cameraTile"), mount },
    gifs,
    assets,
    fileTransfers,
    dispose() {
      if (closed) return;
      for (const embed of embeds.values()) embed.destroy();
      for (const remove of mounts) remove();
      for (const device of devices.values()) device.handle.stop();
      for (const finish of pending.values())
        finish("Session closed.", codedReplies.has(finish) ? { code: "unavailable" } : undefined);
      for (const url of images) URL.revokeObjectURL(url);
      images.clear();
      for (const url of assetUrls) URL.revokeObjectURL(url);
      assetUrls.clear();
      for (const url of fileUrls) URL.revokeObjectURL(url);
      fileUrls.clear();
      post({ op: "dispose" });
      closed = true;
      port.close();
      listeners.clear();
    },
  };
}
