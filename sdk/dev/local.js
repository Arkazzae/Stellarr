import { createServer } from "node:http";
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync, rmSync, watch } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { previewProgress } from "./progress.js";
import { createSharedStore } from "./storage.js";
import { readFile, realpath } from "node:fs/promises";
import { createRoom, fail } from "./room.js";
import { describeFiles, isSdkPath, localManifest, releaseFiles, roomOptions, serveAsset, servedAsset, serveSdk } from "./files.js";
import { htmlPathWarnings } from "./html-paths.js";
import { json, problem, readBytes, readJson } from "./http.js";
import { createTileRelay } from "./tiles.js";
import { embedDocument } from "../host/frame.js";

const parentFiles = new Map([
  ["/", "local.html"], ["/_stellarr/host/local.js", "local.js"], ["/_stellarr/host/player.js", "player.js"],
  ["/_stellarr/host/dev-tools.js", "dev-tools.js"], ["/_stellarr/host/simulator.js", "simulator.js"], ["/_stellarr/host/dev-tools.css", "dev-tools.css"],
  ["/_stellarr/host/media-host.js", "media-host.js"], ["/_stellarr/host/devices.js", "devices.js"],
  ["/_stellarr/host/gif-fixtures.js", "gif-fixtures.js"], ["/_stellarr/host/frame.js", "frame.js"],
  ["/_stellarr/host/keyboard.js", "keyboard.js"],
  ["/_stellarr/host/assets.js", "assets.js"], ["/_stellarr/host/asset-store.js", "asset-store.js"],
  ["/_stellarr/host/shared-files.js", "shared-files.js"],
  ["/_stellarr/media.js", "../media.js"],
]);
const maxPersonalRooms = 128;
// What session.progress keeps for one player.
const progressBytes = 64 * 1024;

/** A digest of a release's files, so an edit is a new release as an Update is on an instance. */
function releaseIndex(assets) {
  const files = [...assets].map(([name, bytes]) => ({ path: name, bytes: bytes.length,
    sha256: createHash("sha256").update(bytes).digest("hex") }));
  const digest = createHash("sha256").update(JSON.stringify(files.map(file => [file.path, file.sha256]))).digest("hex");
  return { files, digest };
}

/**
 * The simulator frames the activity as an instance does: by default on its own
 * address under /_activity/<key>/ with an opaque origin, or with `dedicated`
 * on an origin of its own (`game-<hash>.localhost`), as an instance with
 * STELLARR_ACTIVITY_DOMAIN does.
 */
export async function startLocal(root, port = 4174, { mode, dedicated = false, clock = Date.now, progressDir = join(homedir(), ".stellarr-preview", "progress"),
  storageDir = join(homedir(), ".stellarr-preview", "storage") } = {}) {
  root = await realpath(root);
  const manifest = await localManifest(root);
  if (mode !== undefined && !["voice", "personal"].includes(mode))
    throw new Error("Choose --mode personal or --mode voice.");
  const modes = manifest.launchModes ?? ["voice"];
  const launchMode = mode ?? (modes.includes("voice") ? "voice" : "personal");
  if (!modes.includes(launchMode)) throw new Error(`This activity does not declare the ${launchMode} launch mode.`);
  const options = { ...roomOptions(manifest), clock };
  const createScope = () => ({ room: createRoom(options), tiles: createTileRelay(clock) });
  // The voice room; ending the session puts a new one in its place.
  let shared = launchMode === "voice" ? createScope() : undefined;
  const personal = new Map();

  function activePersonalRoom(id) {
    const scope = personal.get(id);
    if (!scope?.room.expired()) return scope;
    personal.delete(id);
  }

  function prunePersonalRooms() {
    for (const id of personal.keys()) activePersonalRoom(id);
  }

  const project = createHash("sha256").update(JSON.stringify([root, manifest.id])).digest("hex");
  // The voice room's channel, as `context.place` names it on an instance; a
  // personal room has none. Shared storage keys its channel scope by it.
  const channel = launchMode === "voice" ? project.slice(0, 8) + "-" + project.slice(8, 12) + "-" + project.slice(12, 16) + "-" +
    project.slice(16, 20) + "-" + project.slice(20, 32) : null;
  // `session.storage`, kept beside the saves and, like them, per listening port.
  let opened;
  function sharedStore(listenPort) {
    if (opened?.port === listenPort) return opened.store;
    const folder = join(storageDir, project, String(listenPort));
    const file = join(folder, "shared.json");
    let data;
    try { data = JSON.parse(readFileSync(file, "utf8")); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
    // A file's bytes, named by the id the store gave it.
    const kept = join(folder, "files");
    const blobs = {
      write(id, bytes) {
        mkdirSync(kept, { recursive: true, mode: 0o700 });
        writeFileSync(join(kept, id), bytes, { mode: 0o600 });
      },
      read(id) {
        try { return readFileSync(join(kept, id)); }
        catch (error) { if (error.code === "ENOENT") return null; throw error; }
      },
      remove(id) { rmSync(join(kept, id), { force: true }); },
    };
    const store = createSharedStore({ data, clock, blobs, person: id => ({ id, name: "Player " + id.slice(0, 4), avatar: null }),
      changed: () => {
        mkdirSync(folder, { recursive: true, mode: 0o700 });
        const temp = join(folder, randomUUID() + ".tmp");
        try {
          writeFileSync(temp, JSON.stringify(store.snapshot()), { flag: "wx", mode: 0o600 });
          renameSync(temp, file);
        } finally { rmSync(temp, { force: true }); }
      } });
    opened = { port: listenPort, store };
    return store;
  }
  /**
   * Tells the rooms of this preview that watch it that a record changed:
   * the instance scope reaches every room, a channel's only the voice room
   * and an account's own only that account. The frame that made the change
   * hears nothing of it.
   */
  function heard(id, verdict, origin) {
    return change => {
      for (const scope of shared ? [shared] : [...personal.values()]) {
        if (verdict.scope === "channel" && scope !== shared) continue;
        scope.room.stored({ scope: verdict.scope, ...change },
          { owner: verdict.scope === "mine" ? id : undefined, skip: scope === origin ? id : undefined });
      }
    };
  }
  /** Where the preview keeps a player's session.progress; each listener owns its port. */
  const progressFile = (listenPort, id) => join(progressDir, project, String(listenPort), id + ".json");
  function readProgress(listenPort, id) {
    try { return JSON.parse(readFileSync(progressFile(listenPort, id), "utf8")); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
  }

  // Pages that listen for what changes: files of the folder, the manifest,
  // and a session that ended.
  const listeners = new Set();
  /** Tells the pages, or only those of the player `only`, of `event`. */
  function tell(event, only) {
    for (const listener of listeners) if (!only || listener.id === only) listener.res.write("data: " + JSON.stringify(event) + "\n\n");
  }
  // The folder is watched once a page listens. A change is told when the
  // release it would publish changed, after a quiet moment.
  let watcher, settle, published, manifestText = JSON.stringify(manifest);
  async function look() {
    let release;
    try { release = await releaseFiles(root); }
    catch (error) { return tell({ type: "invalid", message: error.message }); }
    const text = JSON.stringify(release.manifest);
    if (text !== manifestText) {
      manifestText = text;
      tell({ type: "manifest" });
    }
    const { digest } = releaseIndex(release.assets);
    if (digest !== published) {
      published = digest;
      tell({ type: "files" });
    }
  }
  function startWatching() {
    if (watcher) return;
    void releaseFiles(root).then(release => { published ??= releaseIndex(release.assets).digest; }, () => {});
    watcher = watch(root, { recursive: true }, (_, name) => {
      // Dot folders, such as .git, and node_modules are never published.
      if (name && String(name).split(/[\\/]/).some(part => part.startsWith(".") || part === "node_modules")) return;
      clearTimeout(settle);
      settle = setTimeout(() => void look(), 150);
    });
    watcher.on("error", () => {});
    watcher.unref();
  }

  /**
   * The simulator page's own tools, each asked by a player of the page with
   * its token. `id` is the player, `action` what the page sent.
   */
  const devTools = {
    // The manifest as this preview loaded it, the release the folder would
    // publish, and what validate warns of.
    async activity({ listenPort }) {
      const release = await releaseFiles(root);
      const { files, digest } = releaseIndex(release.assets);
      const origin = "http://127.0.0.1:" + listenPort;
      return { manifest, changed: JSON.stringify(release.manifest) !== JSON.stringify(manifest), launchMode, dedicated,
        frame: dedicated ? "http://" + hostname + ":" + listenPort + "/index.html" : origin + launch + "index.html",
        package: { files: files.length, bytes: files.reduce((sum, file) => sum + file.bytes, 0), digest },
        warnings: [...htmlPathWarnings(release.assets), ...describeFiles(release)] };
    },
    // This player's session.progress: shown, or deleted.
    progress({ id, action, listenPort }) {
      if (action?.op === "delete") {
        rmSync(progressFile(listenPort, id), { force: true });
        return {};
      }
      if (action?.op !== "view") fail(400, "Unknown progress request.");
      const stored = readProgress(listenPort, id) ?? { revision: 0, data: null };
      return { revision: stored.revision, data: stored.data, bytes: stored.data === null ? 0 : Buffer.byteLength(JSON.stringify(stored.data)),
        limit: progressBytes };
    },
    // What each scope of shared storage keeps that this player can reach.
    "storage/browse"({ id, listenPort }) {
      const store = sharedStore(listenPort);
      return { instance: store.browse(""), channel: channel ? store.browse(channel) : null, mine: store.browse("@" + id) };
    },
    // Lets a player of the room go, as removing someone from the channel does.
    revoke({ id, action }) {
      if (typeof action?.id !== "string" || !/^[a-f0-9]{24}$/.test(action.id)) fail(400, "Choose a player.");
      const scope = shared ?? activePersonalRoom(id);
      if (!scope) fail(404, "Open the personal preview first.");
      scope.room.revoke(action.id);
      return {};
    },
    // Ends the session: its frames hear it ended, and the next frame that
    // opens starts a new one. Every page of it loads its frames again.
    end({ id, action }) {
      const page = typeof action?.page === "string" ? action.page.slice(0, 64) : null;
      const scope = shared ?? activePersonalRoom(id);
      if (scope) {
        scope.room.end();
        scope.ended = true;
      }
      tell({ type: "ended", page }, shared ? undefined : id);
      return {};
    },
  };

  /** The player a page's token stands for. */
  function player(token) {
    if (typeof token !== "string" || !/^[a-f0-9-]{36}$/.test(token)) fail(400, "Invalid player token.");
    return createHash("sha256").update(project + token).digest("hex").slice(0,24);
  }
  const hostname = "game-" + createHash("sha256").update(root).digest("hex").slice(0,12) + ".localhost";
  // The package address of a launch, as an instance gives each launch its own key.
  const launch = "/_activity/" + randomUUID() + "/";
  if (!Number.isInteger(port) || port < 0 || port > 65535) throw new Error("Invalid port.");
  const server = createServer(async (req, res) => {
    try {
      const listenPort = server.address().port;
      const origin = "http://127.0.0.1:" + listenPort;
      const ownOrigin = "http://" + hostname + ":" + listenPort;
      const files = origin + launch;
      const host = "http://" + req.headers.host;
      const path = decodeURIComponent(new URL(req.url, origin).pathname);
      const read = req.method === "GET" || req.method === "HEAD";
      if (dedicated && host === ownOrigin) {
        if (!read) fail(405, "Expected GET.");
        const name = isSdkPath(path) ? path : path.slice(1) || "index.html";
        return await serveAsset(res, name, isSdkPath(name) ? null : await servedAsset(root, name), manifest, origin, req);
      }
      if (host !== origin) fail(403, "Unexpected host.");
      if (path.startsWith("/_activity/")) {
        if (!read) fail(405, "Expected GET.");
        // The instance refuses a dedicated deployment's packages here, other
        // launches' keys, and service and shared worker scripts.
        if (dedicated || !path.startsWith(launch) || req.headers["service-worker"] !== undefined ||
            ["serviceworker", "sharedworker"].includes(req.headers["sec-fetch-dest"]))
          fail(403, "Open the activity from the preview.");
        const name = path.slice(launch.length);
        if (name === "_stellarr/embed.html") {
          const { headers, body } = embedDocument({ origin, connects: manifest.connects });
          res.writeHead(200, { ...headers, "Content-Length": Buffer.byteLength(body) });
          return res.end(req.method === "HEAD" ? undefined : body);
        }
        return await serveAsset(res, name, await servedAsset(root, name), manifest, origin, req, files);
      }
      if (read && path.startsWith("/_stellarr/sdk/")) return await serveSdk(res, path, req);
      if (read && parentFiles.has(path)) {
        const file = parentFiles.get(path);
        const bytes = await readFile(new URL("../host/" + file, import.meta.url));
        res.writeHead(200, { "Content-Type": file.endsWith(".html") ? "text/html" : file.endsWith(".css") ? "text/css" : "text/javascript",
          "Content-Security-Policy": "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; media-src blob:; frame-src " + (dedicated ? ownOrigin : "'self'") + "; frame-ancestors 'none'; object-src 'none'",
          "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" });
        return res.end(bytes);
      }
      // The release this folder would publish, for `session.assets`: every
      // published file with its length, and a digest of their contents, so an
      // edit is a new release as an Update is on an instance.
      if (read && path === "/_stellarr/dev/assets") {
        if (dedicated) fail(404, "File not found.");
        const { files, digest } = releaseIndex((await releaseFiles(root)).assets);
        return json(res, { install: "preview-" + project.slice(0, 24), digest, files: files.map(({ path: name, bytes }) => ({ path: name, bytes })) });
      }
      // Clears this preview's shared storage, as Cockpit's "Delete data" does on an instance.
      if (path === "/_stellarr/dev/storage/clear") {
        if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
        const store = sharedStore(listenPort);
        store.wipe();
        return json(res, store.usage());
      }
      if (read && path === "/_stellarr/config") return json(res, { id: manifest.id, name: manifest.name, version: manifest.version,
        permissions: manifest.permissions ?? [], devices: manifest.devices,
        seats: manifest.seats ?? null,
        frame: dedicated ? ownOrigin + "/index.html" : files + "index.html", origin: dedicated ? ownOrigin : "null", opaque: !dedicated,
        embedHosts: (manifest.connects ?? []).map(entry => entry.host) });
      // The bytes of `session.storage.files`, which the page sends and fetches
      // for the frame as an instance's web client does: the room's verdict
      // comes before a byte is read.
      if (path === "/_stellarr/dev/storage/files" || path === "/_stellarr/dev/storage/file") {
        if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
        const upload = path.endsWith("/files");
        let token, action;
        if (upload) {
          token = req.headers["x-stellarr-token"];
          const query = new URL(req.url, origin).searchParams;
          const declared = Number(req.headers["content-length"]);
          if (!req.headers["content-length"] || !Number.isSafeInteger(declared)) fail(411, "Expected a Content-Length.");
          action = { op: "storage", frame: req.headers["x-stellarr-frame"], scope: query.get("scope"), call: "filePut",
            name: query.get("name"), type: query.get("type"), bytes: declared };
        } else {
          ({ token, action } = await readJson(req));
          if (action?.call !== "fileGet") fail(400, "Unknown storage call.");
          action = { ...action, op: "storage" };
        }
        const id = player(token);
        const scope = shared ?? activePersonalRoom(id);
        if (!scope) fail(404, "Open the personal preview first.");
        const verdict = scope.room({ id, name: "Player " + id.slice(0,4) }, action);
        const store = sharedStore(listenPort);
        if (upload) return json(res, store.putFile(verdict, channel, await readBytes(req, verdict.bytes)));
        const { bytes, type } = store.readFile(verdict, channel);
        res.writeHead(200, { "Content-Type": "application/octet-stream", "Content-Length": bytes.length,
          "Content-Disposition": "attachment", "X-Content-Type-Options": "nosniff", "Cache-Control": "no-store", "X-Stellarr-File-Type": type });
        return res.end(bytes);
      }
      // What changes, as server-sent events. An EventSource sends no Origin
      // to its own origin, so the page's token comes in the address, and a
      // request a browser marks as from another site is refused.
      if (path === "/_stellarr/dev/events") {
        if (req.method !== "GET" || (req.headers.origin !== undefined && req.headers.origin !== origin) ||
            (req.headers["sec-fetch-site"] !== undefined && req.headers["sec-fetch-site"] !== "same-origin")) fail(403, "Unexpected origin.");
        const id = player(new URL(req.url, origin).searchParams.get("token"));
        startWatching();
        res.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff" });
        res.write(": listening\n\n");
        const listener = { id, res };
        listeners.add(listener);
        req.on("close", () => listeners.delete(listener));
        return;
      }
      const tool = path.startsWith("/_stellarr/dev/") ? path.slice("/_stellarr/dev/".length) : "";
      if (Object.hasOwn(devTools, tool)) {
        if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
        const { token, action } = await readJson(req);
        return json(res, await devTools[tool]({ id: player(token), action, listenPort }));
      }
      if (!["/_stellarr/dev/room", "/_stellarr/dev/tile"].includes(path)) fail(404, "File not found.");
      if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
      const { token, action } = await readJson(req);
      const id = player(token);
      const tile = path.endsWith("/tile");
      const opening = !tile && action?.op === "open";
      if (tile && !manifest.permissions?.includes("media.cameraTile")) fail(403, "Camera not declared.");
      // A session that ended starts again with the next frame that opens.
      if (opening && (shared ?? activePersonalRoom(id))?.ended) {
        if (shared) shared = createScope();
        else personal.delete(id);
      }
      const existing = shared ?? activePersonalRoom(id);
      if (!existing) {
        if (!opening) fail(404, "Open the personal preview first.");
        if (personal.size >= maxPersonalRooms) prunePersonalRooms();
        if (personal.size >= maxPersonalRooms) fail(429, "The local simulator has too many active personal rooms.");
      }
      const scope = existing ?? createScope();
      if (tile) return json(res, scope.tiles(id, action));
      const response = scope.room({ id, name: "Player " + id.slice(0,4) }, action);
      if (!existing) personal.set(id, scope);
      if (action.op === "storage") return json(res, sharedStore(listenPort).run(response, channel, heard(id, response, scope)));
      if (action.op === "loadProgress" || action.op === "saveProgress") {
        // Keep saves outside the published project directory.
        const file = progressFile(listenPort, id);
        const folder = join(file, "..");
        return json(res, previewProgress(readProgress(listenPort, id), action, next => {
          mkdirSync(folder, { recursive: true, mode: 0o700 });
          const temp = join(folder, randomUUID() + ".tmp");
          try {
            writeFileSync(temp, JSON.stringify(next), { flag: "wx", mode: 0o600 });
            renameSync(temp, file);
          } finally { rmSync(temp, { force: true }); }
        }));
      }
      return json(res, opening ? { ...response, launchMode, place: channel && { id: channel }, progress: true, storage: true,
        storageMine: true, storageWatch: true,
        embedHosts: (manifest.connects ?? []).map(c => c.host) } : response);
    } catch (error) { problem(res, error); }
  });
  await new Promise((resolve, reject) => { server.once("error", reject); server.listen(port, "127.0.0.1", resolve); });
  if (!shared) {
    const timer = setInterval(prunePersonalRooms, 30_000);
    timer.unref();
    server.once("close", () => clearInterval(timer));
  }
  server.once("close", () => {
    watcher?.close();
    clearTimeout(settle);
  });
  return { server, origin: "http://127.0.0.1:" + server.address().port, manifest };
}
