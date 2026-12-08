import { createServer } from "node:http";
import { createHash, randomUUID } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync, rmSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { previewProgress } from "./progress.js";
import { createSharedStore } from "./storage.js";
import { readFile, realpath } from "node:fs/promises";
import { createRoom, fail } from "./room.js";
import { isSdkPath, localManifest, releaseFiles, roomOptions, serveAsset, servedAsset, serveSdk } from "./files.js";
import { json, problem, readBytes, readJson } from "./http.js";
import { createTileRelay } from "./tiles.js";
import { embedDocument } from "../host/frame.js";

const parentFiles = new Map([
  ["/", "local.html"], ["/_stellarr/host/local.js", "local.js"], ["/_stellarr/host/player.js", "player.js"],
  ["/_stellarr/host/dev-tools.js", "dev-tools.js"], ["/_stellarr/host/simulator.js", "simulator.js"], ["/_stellarr/host/dev-tools.css", "dev-tools.css"],
  ["/_stellarr/host/media-host.js", "media-host.js"], ["/_stellarr/host/devices.js", "devices.js"],
  ["/_stellarr/host/gif-fixtures.js", "gif-fixtures.js"], ["/_stellarr/host/frame.js", "frame.js"],
  ["/_stellarr/host/assets.js", "assets.js"], ["/_stellarr/host/asset-store.js", "asset-store.js"],
  ["/_stellarr/host/shared-files.js", "shared-files.js"],
  ["/_stellarr/media.js", "../media.js"],
]);
const maxPersonalRooms = 128;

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
  const shared = launchMode === "voice" ? createScope() : undefined;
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
        const { assets } = await releaseFiles(root);
        const files = [...assets].map(([name, bytes]) => ({ path: name, bytes: bytes.length,
          sha256: createHash("sha256").update(bytes).digest("hex") }));
        const digest = createHash("sha256").update(JSON.stringify(files.map(file => [file.path, file.sha256]))).digest("hex");
        return json(res, { install: "preview-" + project.slice(0, 24), digest, files: files.map(({ path: name, bytes }) => ({ path: name, bytes })) });
      }
      // Clears this preview's shared storage, as Cockpit's "Delete data" does on an instance.
      if (path === "/_stellarr/dev/storage/clear") {
        if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
        const store = sharedStore(listenPort);
        store.wipe();
        return json(res, store.usage());
      }
      if (read && path === "/_stellarr/config") return json(res, { id: manifest.id, name: manifest.name, permissions: manifest.permissions ?? [], devices: manifest.devices,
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
      if (!["/_stellarr/dev/room", "/_stellarr/dev/tile"].includes(path)) fail(404, "File not found.");
      if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
      const { token, action } = await readJson(req);
      const id = player(token);
      const tile = path.endsWith("/tile");
      const opening = !tile && action?.op === "open";
      if (tile && !manifest.permissions?.includes("media.cameraTile")) fail(403, "Camera not declared.");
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
        // Each listener owns its port. Keep saves outside the published project directory.
        const folder = join(progressDir, project, String(listenPort));
        const file = join(folder, id + ".json");
        let stored;
        try { stored = JSON.parse(readFileSync(file, "utf8")); }
        catch (error) { if (error.code !== "ENOENT") throw error; }
        return json(res, previewProgress(stored, action, next => {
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
  return { server, origin: "http://127.0.0.1:" + server.address().port, manifest };
}
