// The parent's half of `session.assets`: the web client and `stellarr dev`
// keep an activity's files in the page's own Cache Storage and hand them to
// the frame as Blobs over the media port (docs/sdk/large-assets.md §5).
//
// The frame is not trusted, and neither are the names in the release: its
// author chose both. So the parent fetches only a path that passes
// `assetPath()` and appears verbatim in the release's file index, escapes
// every segment, keeps the URL below the launch's package address, sends no
// credentials, refuses redirects and checks each file's length. The frame
// never names an installation or a release: each launch has an adapter of its
// own, keyed by installation, release digest and path.

import { assetCodes, assetError, assetPath, assetUrl } from "../media.js";
import { ASSET_STORE, assetStore, wipeAssetStore } from "./asset-store.js";

export { ASSET_STORE, assetPath, assetUrl, wipeAssetStore };

/** What one frame and one device may ask of the store. CONTRACT.md §4 lists them. */
export const assetLimits = {
  /** Downloads one frame runs at a time, and requests it may have waiting. */
  concurrent: 4, queued: 64,
  /** A download that receives nothing for this long fails. */
  stallMs: 30_000,
  /** Progress reaches the frame at most this often. */
  progressMs: 50,
  /** A release holds at most this many files. */
  files: 8192,
  /** Every activity's files together, per browser profile. */
  deviceBytes: 2 * 1024 ** 3,
  /** A release nobody used for this long is deleted at the next clean-up. */
  idleMs: 30 * 24 * 60 * 60 * 1000,
};

const failure = (code, message) => assetError(code, message);
const codeOf = error => assetCodes.includes(error?.code) ? error.code : "failed";

// ---------------------------------------------------------------------------
// The store: one cache, a ledger in it, and the releases this tab uses.

/** Releases an open frame of this tab uses, which no clean-up or eviction deletes. */
const inUse = new Map();
/** Downloads under way in this tab, by cache key, shared by every frame that asks. */
const downloads = new Map();
let opened;
let claimed;
/** What each store kept at its last clean-up in this tab, so an unchanged list costs nothing. */
const lastKept = new WeakMap();
let chain = Promise.resolve();

/** Runs `work` alone: the ledger is read, changed and written by one at a time. */
function exclusive(work) {
  const result = chain.then(work);
  chain = result.catch(() => {});
  return result;
}

const scopeOf = scope => scope ?? (globalThis.location?.origin ?? "http://localhost") + "/_stellarr/activity-assets/";
const releaseOf = ({ install, digest }) => encodeURIComponent(install) + "/" + encodeURIComponent(digest);
const keyOf = (scope, release, path) => scope + releaseOf(release) + "/" + path.split("/").map(encodeURIComponent).join("/");
const ledgerKey = scope => scope + "ledger";

/** The release a stored entry belongs to, or null for the ledger and anything else. */
function releaseOfKey(scope, url) {
  if (!url.startsWith(scope)) return null;
  const [install, digest, ...path] = url.slice(scope.length).split("/");
  return digest !== undefined && path.length ? install + "/" + digest : null;
}

function open(storage) {
  const generation = assetStore.generation;
  if (opened?.storage !== storage || opened.generation !== generation) {
    const cache = Promise.resolve().then(() => storage.open(ASSET_STORE));
    opened = { storage, generation, cache };
    cache.catch(() => { if (opened?.cache === cache) opened = undefined; });
  }
  return opened.cache.then(cache => ({ cache, generation }));
}

async function readLedger(cache, scope) {
  try {
    const ledger = await (await cache.match(ledgerKey(scope)))?.json();
    if (ledger && typeof ledger.owner === "string" && ledger.releases && typeof ledger.releases === "object") return ledger;
  } catch {
    // An unreadable ledger is a missing one.
  }
  return null;
}

const writeLedger = (cache, scope, ledger) =>
  cache.put(ledgerKey(scope), new Response(JSON.stringify(ledger), { headers: { "Content-Type": "application/json" } }));

/**
 * Makes the store this account's before anything reads or writes it: a store
 * that belongs to another account, or that has no ledger, is emptied first.
 * Resolves to the open cache, or null where the page has no Cache Storage.
 */
export function claimAssets({ account, storage = globalThis.caches, scope } = {}) {
  if (!storage || typeof account !== "string" || !account) return Promise.resolve(null);
  scope = scopeOf(scope);
  const generation = assetStore.generation;
  if (claimed?.storage === storage && claimed.account === account && claimed.scope === scope && claimed.generation === generation)
    return claimed.ready;
  const ready = exclusive(async () => {
    // A wipe after this was asked for wins: the store stays deleted.
    if (assetStore.generation !== generation) return null;
    let store = await open(storage);
    const ledger = await readLedger(store.cache, scope);
    if (ledger?.owner === account) return store;
    if (ledger !== null || (await store.cache.keys()).length) {
      await wipeAssetStore(storage);
      store = await open(storage);
    }
    await writeLedger(store.cache, scope, { owner: account, releases: {} });
    return store;
  });
  claimed = { storage, account, scope, generation: assetStore.generation, ready };
  ready.then(store => { if (claimed?.ready === ready && store) claimed.generation = store.generation; },
    () => { if (claimed?.ready === ready) claimed = undefined; });
  return ready.catch(() => null);
}

async function deleteReleases(cache, scope, releases) {
  if (!releases.size) return;
  for (const request of await cache.keys()) {
    const release = releaseOfKey(scope, request.url);
    if (release !== null && releases.has(release)) await cache.delete(request);
  }
}

/**
 * Deletes what the device may no longer keep: every release not in `keep`
 * (the activity list's `installed`) and not used by a frame of this tab, and
 * every release nobody used for `idleMs`. A list without `installed` is not
 * an empty one: nothing is deleted then. Does nothing when `keep` is the same
 * as at the last clean-up in this tab.
 */
export async function retainAssets({ keep, account, storage = globalThis.caches, scope, now = Date.now(), idleMs = assetLimits.idleMs } = {}) {
  if (!Array.isArray(keep) || !storage) return false;
  scope = scopeOf(scope);
  const kept = new Set(keep.filter(entry => typeof entry?.install === "string" && typeof entry?.digest === "string").map(releaseOf));
  // A release a frame let go of since is looked at again.
  const signature = [scope, account, assetStore.generation, [...kept].sort().join(","), [...inUse.keys()].sort().join(",")].join("|");
  if (lastKept.get(storage) === signature) return false;
  const store = account ? await claimAssets({ account, storage, scope }) : await open(storage).catch(() => null);
  if (!store) return false;
  return exclusive(async () => {
    const { cache, generation } = store;
    if (generation !== assetStore.generation) return false;
    const ledger = await readLedger(cache, scope);
    // A store nobody claimed yet is left to the claim, which empties it.
    if (!ledger) return false;
    const stored = new Map();
    for (const request of await cache.keys()) {
      const release = releaseOfKey(scope, request.url);
      if (release !== null) stored.set(release, (stored.get(release) ?? 0) + 1);
    }
    const doomed = new Set();
    for (const release of new Set([...stored.keys(), ...Object.keys(ledger.releases)])) {
      if (inUse.has(release)) continue;
      const record = ledger.releases[release];
      if (!kept.has(release) || (record && now - record.used > idleMs)) doomed.add(release);
      // Files a lost ledger write left without a record count from now.
      else if (!record) ledger.releases[release] = { used: now, bytes: 0 };
    }
    await deleteReleases(cache, scope, doomed);
    for (const release of doomed) delete ledger.releases[release];
    await writeLedger(cache, scope, ledger);
    lastKept.set(storage, signature);
    return true;
  });
}

// ---------------------------------------------------------------------------
// One launch's files.

/**
 * The store of one launch, as `bindMediaHost({ assets })` uses it.
 *
 * `base` is the launch's package address (`<origin>/_activity/<key>/`, below
 * the page's own origin); `index()` answers the release's file index
 * (`{ digest, files: [{ path, bytes }] }`). Without `storage`, or where it
 * fails, files are fetched for the frame and not kept.
 */
export function openAssetRelease({ base, release, account, index, storage = globalThis.caches, scope, fetch = globalThis.fetch,
  budget = assetLimits.deviceBytes, stallMs = assetLimits.stallMs, now = Date.now, keep = true }) {
  if (typeof base !== "string" || !base.endsWith("/") || typeof release?.install !== "string" || typeof release?.digest !== "string")
    throw new TypeError("Expected the launch's package address and release.");
  scope = scopeOf(scope);
  const name = releaseOf(release);
  const persistent = Boolean(storage && keep);
  inUse.set(name, (inUse.get(name) ?? 0) + 1);
  let disposed = false, touched = false, listing;

  // Asked once per launch, without a caller's signal: every caller waits for it.
  function files() {
    listing ??= Promise.resolve().then(() => index()).then(answer => {
      if (answer?.digest !== undefined && answer.digest !== release.digest) throw failure("failed", "The release changed.");
      const list = Array.isArray(answer?.files) ? answer.files : [];
      const map = new Map();
      for (const file of list.slice(0, assetLimits.files)) {
        // A name the frame could not ask for is left out, whatever the server holds.
        if (assetPath(file?.path) !== null && Number.isSafeInteger(file.bytes) && file.bytes >= 0) map.set(file.path, file.bytes);
      }
      return map;
    }, error => {
      throw assetCodes.includes(error?.code) ? error
        : failure([401, 403, 404, 410].includes(error?.status) ? "ended" : "failed", "The file index did not load.");
    });
    listing.catch(error => { if (error?.code !== "ended") listing = undefined; });
    return listing;
  }

  const ready = () => persistent && !disposed ? claimAssets({ account, storage, scope }) : Promise.resolve(null);
  const stale = store => store.generation !== assetStore.generation;

  async function touch(store) {
    if (touched) return;
    touched = true;
    await exclusive(async () => {
      if (stale(store)) return;
      const ledger = await readLedger(store.cache, scope);
      if (!ledger) return;
      ledger.releases[name] = { bytes: 0, ...ledger.releases[name], used: now() };
      await writeLedger(store.cache, scope, ledger);
    }).catch(() => {});
  }

  /**
   * Room for `bytes` more, made by deleting the releases used longest ago
   * that no frame of this tab uses. False when it does not fit at all.
   */
  function admit(store, bytes) {
    return exclusive(async () => {
      if (stale(store) || bytes > budget) return false;
      const ledger = await readLedger(store.cache, scope);
      if (!ledger) return false;
      const total = () => Object.values(ledger.releases).reduce((sum, record) => sum + (record.bytes || 0), 0);
      const doomed = new Set();
      const older = Object.entries(ledger.releases).filter(([key]) => key !== name && !inUse.has(key)).sort((a, b) => a[1].used - b[1].used);
      while (total() + bytes > budget && older.length) {
        const [key] = older.shift();
        doomed.add(key);
        delete ledger.releases[key];
      }
      if (total() + bytes > budget) return false;
      await deleteReleases(store.cache, scope, doomed);
      const record = ledger.releases[name] ?? { bytes: 0 };
      ledger.releases[name] = { used: now(), bytes: (record.bytes || 0) + bytes };
      touched = true;
      await writeLedger(store.cache, scope, ledger);
      return true;
    });
  }

  /** Takes back what `admit` counted for a file that was not kept after all. */
  function unreserve(store, bytes) {
    return exclusive(async () => {
      if (stale(store)) return;
      const ledger = await readLedger(store.cache, scope);
      const record = ledger?.releases[name];
      if (!record) return;
      record.bytes = Math.max(0, (record.bytes || 0) - bytes);
      await writeLedger(store.cache, scope, ledger);
    }).catch(() => {});
  }

  /**
   * The kept copy of a file, checked: its length, and that it can still be
   * read. A copy that fails either is deleted, and with `forget` no longer
   * counted.
   */
  async function lookup(store, path, bytes, forget = true) {
    const key = keyOf(scope, release, path);
    try {
      const response = await store.cache.match(key);
      if (!response) return null;
      const blob = await response.blob();
      // An evicted or cleared entry can leave a handle that throws on read.
      if (blob.size === bytes && (bytes === 0 || (await blob.slice(0, 1).arrayBuffer()).byteLength === 1)) return blob;
    } catch {
      // Unreadable: deleted below.
    }
    await store.cache.delete(key).catch(() => {});
    if (forget) await unreserve(store, bytes);
    return null;
  }

  /** The response for one attempt at a file, with the rules of §4.3, and its body counted against the index. */
  async function attempt(url, bytes, controller, arm, report) {
    const response = await fetch(url, { credentials: "omit", redirect: "error", cache: "no-store", mode: "same-origin",
      referrerPolicy: "no-referrer", signal: controller.signal });
    arm();
    if (response.status !== 200)
      throw failure(response.status === 404 ? "notFound" : [401, 403, 410].includes(response.status) ? "ended" : "failed", "The file did not load.");
    if (response.redirected || (response.url && response.url !== url)) throw failure("failed", "The file did not load.");
    // A proxy that compresses sends the compressed length; the counted body is checked either way.
    const length = response.headers.get("content-length");
    const encoded = (response.headers.get("content-encoding") ?? "identity").toLowerCase() !== "identity";
    if (length !== null && !encoded && Number(length) !== bytes) throw failure("failed", "The file's length does not match the release.");
    let loaded = 0;
    const body = (response.body ?? new Blob([]).stream()).pipeThrough(new TransformStream({
      transform(chunk, sink) {
        loaded += chunk.byteLength;
        if (loaded > bytes) throw failure("failed", "The file is longer than the release says.");
        arm();
        report(loaded);
        sink.enqueue(chunk);
      },
      flush() {
        if (loaded !== bytes) throw failure("failed", "The file is shorter than the release says.");
      },
    }), { signal: controller.signal });
    return { body, type: response.headers.get("content-type") || "application/octet-stream" };
  }

  /** Downloads a file, into the store when it has room: `{ blob, kept }`. */
  async function download(path, url, bytes, store, entry) {
    const { controller } = entry;
    const key = keyOf(scope, release, path);
    const report = loaded => { for (const waiter of entry.waiters) waiter.onProgress?.({ loaded, total: bytes }); };
    let kept = Boolean(store) && !stale(store) && await admit(store, bytes).catch(() => false);
    try {
      for (let tries = 0; ; tries++) {
        let timer;
        const arm = () => { clearTimeout(timer); timer = setTimeout(() => controller.abort(failure("failed", "The download stalled.")), stallMs); };
        arm();
        try {
          const { body, type } = await attempt(url, bytes, controller, arm, report);
          if (kept && !stale(store)) {
            try {
              await store.cache.put(key, new Response(body, { headers: { "Content-Type": type, "Content-Length": String(bytes) } }));
            } catch (error) {
              if (controller.signal.aborted || error?.name !== "QuotaExceededError") throw error;
              // A full device is not an error: the file arrives uncached.
              await unreserve(store, bytes);
              kept = false;
              continue;
            }
            const blob = !stale(store) && await lookup(store, path, bytes, false);
            if (!blob) throw failure(stale(store) ? "unavailable" : "failed", "The file was not kept.");
            return { blob, kept: true };
          }
          const blob = await new Response(body).blob();
          return { blob: blob.type === type.toLowerCase() ? blob : blob.slice(0, blob.size, type), kept: false };
        } catch (error) {
          if (kept) await store.cache.delete(key).catch(() => {});
          // A network failure is tried once more; a refusal, a stall or a cancel is not.
          if (tries === 0 && !controller.signal.aborted && error instanceof TypeError) continue;
          const reason = controller.signal.aborted ? controller.signal.reason : error;
          if (assetCodes.includes(reason?.code)) throw reason;
          throw failure(controller.signal.aborted ? "unavailable" : "failed", "The file did not load.");
        } finally {
          clearTimeout(timer);
        }
      }
    } catch (error) {
      if (kept) await unreserve(store, bytes);
      throw error;
    }
  }

  /**
   * The file from the device when kept, else downloaded: `{ blob, kept }`.
   * Concurrent calls for one file share a download, which stops once every
   * caller has gone.
   */
  async function load(path, { signal, onProgress } = {}) {
    if (disposed) throw failure("unavailable", "The launch ended.");
    const bytes = (await files()).get(path);
    const url = assetUrl(base, path);
    if (bytes === undefined || url === null) throw failure("notFound", "This activity has no such file.");
    const store = await ready();
    if (store && !stale(store)) {
      const blob = await lookup(store, path, bytes);
      if (blob) {
        void touch(store);
        onProgress?.({ loaded: bytes, total: bytes });
        return { blob, kept: true };
      }
    }
    const key = keyOf(scope, release, path) + "#" + assetStore.generation + (store ? "" : "#uncached");
    let entry = downloads.get(key);
    if (!entry) {
      const controller = new AbortController();
      entry = { controller, waiters: new Set() };
      assetStore.downloads.add(controller);
      const started = entry;
      entry.done = download(path, url, bytes, store, entry).finally(() => {
        assetStore.downloads.delete(controller);
        if (downloads.get(key) === started) downloads.delete(key);
      });
      entry.done.catch(() => {});
      downloads.set(key, entry);
    }
    const shared = entry;
    const waiter = { onProgress };
    shared.waiters.add(waiter);
    return new Promise((resolve, reject) => {
      const leave = () => {
        shared.waiters.delete(waiter);
        if (!shared.waiters.size) shared.controller.abort(failure("aborted", "The request was aborted."));
        reject(failure("aborted", "The request was aborted."));
      };
      if (signal?.aborted) return leave();
      signal?.addEventListener("abort", leave, { once: true });
      const settle = fn => value => {
        signal?.removeEventListener("abort", leave);
        shared.waiters.delete(waiter);
        fn(value);
      };
      shared.done.then(settle(resolve), settle(reject));
    });
  }

  return {
    persistent,
    files,
    /** The file as a Blob, from the device when kept. */
    get: async (path, options) => (await load(path, options)).blob,
    /** Puts the file on the device without handing it over; true once it is kept. */
    async preload(path, options = {}) {
      if (!persistent) return false;
      return (await load(path, options)).kept;
    },
    /** The paths of this release that the device keeps. */
    async cached() {
      const store = await ready();
      const kept = new Set();
      if (!store || stale(store)) return kept;
      const prefix = scope + name + "/";
      for (const request of await store.cache.keys()) {
        if (request.url.startsWith(prefix)) kept.add(request.url.slice(prefix.length).split("/").map(decodeURIComponent).join("/"));
      }
      return kept;
    },
    dispose() {
      if (disposed) return;
      disposed = true;
      const count = (inUse.get(name) ?? 1) - 1;
      if (count > 0) inUse.set(name, count);
      else inUse.delete(name);
    },
  };
}

// ---------------------------------------------------------------------------
// One frame's requests.

/**
 * What one frame may ask of `assets` (an adapter as `openAssetRelease`
 * returns), enforced before the adapter is called: paths of its release only,
 * `concurrent` downloads at a time and `queued` requests waiting.
 */
export function createAssetBridge(assets) {
  const requests = new Map();
  const waiting = [];
  let running = 0;

  function slot(signal) {
    if (signal.aborted) return Promise.reject(failure("aborted", "The request was aborted."));
    if (running < assetLimits.concurrent) { running++; return Promise.resolve(); }
    return new Promise((resolve, reject) => {
      const entry = { resolve };
      waiting.push(entry);
      signal.addEventListener("abort", () => {
        const index = waiting.indexOf(entry);
        if (index >= 0) { waiting.splice(index, 1); reject(failure("aborted", "The request was aborted.")); }
      }, { once: true });
    });
  }
  function free() {
    const next = waiting.shift();
    if (next) next.resolve();
    else running--;
  }
  async function slotted(signal, work) {
    await slot(signal);
    try { return await work(); } finally { free(); }
  }

  async function status(paths, index) {
    const cached = await assets.cached();
    const files = paths.map(path => ({ path, bytes: index.get(path), cached: cached.has(path) }));
    return { supported: true, persistent: assets.persistent, files,
      cachedBytes: files.reduce((sum, file) => sum + (file.cached ? file.bytes : 0), 0),
      totalBytes: files.reduce((sum, file) => sum + file.bytes, 0) };
  }

  function pathsOf(value, index, all) {
    if (value === undefined && all) return [...index.keys()];
    if (!Array.isArray(value) || value.length > assetLimits.files) throw failure("notFound", "This activity has no such file.");
    const paths = [...new Set(value)];
    if (paths.some(path => assetPath(path) === null || !index.has(path))) throw failure("notFound", "This activity has no such file.");
    return paths;
  }

  async function answer(data, signal, progress) {
    if (!assets) throw failure("unavailable", "This host keeps no files.");
    if (data.op === "assetGet") {
      if (assetPath(data.path) === null) throw failure("notFound", "This activity has no such file.");
      const index = await assets.files();
      const bytes = index.get(data.path);
      if (bytes === undefined) throw failure("notFound", "This activity has no such file.");
      const blob = await slotted(signal, () => assets.get(data.path, { signal, onProgress: ({ loaded }) => progress(loaded, bytes, 0, 1) }));
      progress(bytes, bytes, 1, 1, true);
      return { blob };
    }
    const index = await assets.files();
    const paths = pathsOf(data.paths, index, data.op === "assetStatus");
    if (data.op === "assetStatus") return status(paths, index);
    const total = paths.reduce((sum, path) => sum + index.get(path), 0);
    const loaded = new Map();
    let done = 0;
    const show = last => progress([...loaded.values()].reduce((sum, value) => sum + value, 0), total, done, paths.length, last);
    const queue = [...paths];
    async function worker() {
      for (let path = queue.shift(); path !== undefined; path = queue.shift()) {
        const file = path;
        await slotted(signal, () => assets.preload(file, { signal, onProgress: ({ loaded: bytes }) => { loaded.set(file, bytes); show(false); } }));
        loaded.set(file, index.get(file));
        done++;
        show(false);
      }
    }
    await Promise.all(Array.from({ length: Math.min(assetLimits.concurrent, paths.length) }, worker));
    show(true);
    return status(paths, index);
  }

  return {
    /** Answers one request; `send` posts to the frame and is not called after a cancel or reset. */
    request(data, send) {
      if (!Number.isSafeInteger(data?.id) || requests.has(data.id)) return;
      if (requests.size >= assetLimits.concurrent + assetLimits.queued) {
        send({ op: "reply", id: data.id, error: "Too many files are loading.", code: "rateLimited" });
        return;
      }
      const controller = new AbortController();
      requests.set(data.id, controller);
      let shown = 0;
      const progress = (loaded, total, done, files, last = false) => {
        if (controller.signal.aborted || (!last && Date.now() - shown < assetLimits.progressMs)) return;
        shown = Date.now();
        send({ op: "assetProgress", id: data.id, loaded, total, done, files });
      };
      answer(data, controller.signal, progress).then(
        value => ({ op: "reply", id: data.id, value }),
        error => ({ op: "reply", id: data.id, error: typeof error?.message === "string" && error.message || "The file did not load.",
          code: controller.signal.aborted ? "aborted" : codeOf(error) }),
      ).then(message => {
        if (requests.get(data.id) !== controller) return;
        requests.delete(data.id);
        if (!controller.signal.aborted) send(message);
      });
    },
    cancel(id) {
      requests.get(id)?.abort(failure("aborted", "The request was aborted."));
      requests.delete(id);
    },
    /** The frame went away: every request of it ends. */
    reset() {
      for (const controller of requests.values()) controller.abort(failure("aborted", "The frame closed."));
      requests.clear();
    },
  };
}
