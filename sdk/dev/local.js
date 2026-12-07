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
import { json, problem, readJson } from "./http.js";
import { createTileRelay } from "./tiles.js";
import { embedDocument } from "../host/frame.js";

const parentFiles = new Map([
  ["/", "local.html"], ["/_stellarr/host/local.js", "local.js"],
  ["/_stellarr/host/media-host.js", "media-host.js"], ["/_stellarr/host/devices.js", "devices.js"],
  ["/_stellarr/host/gif-fixtures.js", "gif-fixtures.js"], ["/_stellarr/host/frame.js", "frame.js"],
  ["/_stellarr/host/assets.js", "assets.js"], ["/_stellarr/host/asset-store.js", "asset-store.js"],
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
  let kept;
  function sharedStore(listenPort) {
    if (kept?.port === listenPort) return kept.store;
    const folder = join(storageDir, project, String(listenPort));
    const file = join(folder, "shared.json");
    let data;
    try { data = JSON.parse(readFileSync(file, "utf8")); }
    catch (error) { if (error.code !== "ENOENT") throw error; }
    const store = createSharedStore({ data, clock, person: id => ({ id, name: "Player " + id.slice(0, 4), avatar: null }),
      changed: () => {
        mkdirSync(folder, { recursive: true, mode: 0o700 });
        const temp = join(folder, randomUUID() + ".tmp");
        try {
          writeFileSync(temp, JSON.stringify(store.snapshot()), { flag: "wx", mode: 0o600 });
          renameSync(temp, file);
        } finally { rmSync(temp, { force: true }); }
      } });
    kept = { port: listenPort, store };
    return store;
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
        const bytes = await readFile(new URL("../host/" + parentFiles.get(path), import.meta.url));
        res.writeHead(200, { "Content-Type": path === "/" ? "text/html" : "text/javascript",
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
      if (read && path === "/_stellarr/config") return json(res, { name: manifest.name, permissions: manifest.permissions ?? [], devices: manifest.devices,
        frame: dedicated ? ownOrigin + "/index.html" : files + "index.html", origin: dedicated ? ownOrigin : "null", opaque: !dedicated,
        embedHosts: (manifest.connects ?? []).map(entry => entry.host) });
      if (!["/_stellarr/dev/room", "/_stellarr/dev/tile"].includes(path)) fail(404, "File not found.");
      if (req.method !== "POST" || req.headers.origin !== origin) fail(403, "Unexpected origin.");
      const { token, action } = await readJson(req);
      if (typeof token !== "string" || !/^[a-f0-9-]{36}$/.test(token)) fail(400, "Invalid player token.");
      const id = createHash("sha256").update(project + token).digest("hex").slice(0,24);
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
      if (action.op === "storage") return json(res, sharedStore(listenPort).run(response, channel));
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
