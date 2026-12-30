import { lstat, readdir, readFile, realpath } from "node:fs/promises";
import { extname, relative, resolve, sep } from "node:path";
import { embedFrameScript, frameHeaders, framePermissions, sdkHeaders } from "../host/frame.js";
import { fail, record } from "./room.js";

export const sdkPath = "/_stellarr/sdk/v1.js";
const modules = new Map([
  [sdkPath, new URL("../client.js", import.meta.url)],
  ["/_stellarr/sdk/media.js", new URL("../media.js", import.meta.url)],
]);
export const isSdkPath = path => modules.has(path);
export const roomOptions = ({ authority, seats, permissions }) => ({ authority, seats, permissions });
/**
 * The type each file is served with, by its extension in any case. The server
 * serves the same (`MEDIA_TYPES` in api/crates/server/src/activities/live.rs;
 * sdk/test/fixtures/media-types.json holds both to it), and any other file as
 * application/octet-stream, which `nosniff` keeps from running as a script or
 * a style sheet.
 */
export const mediaTypes = {
  html: "text/html; charset=utf-8", css: "text/css", js: "text/javascript", mjs: "text/javascript",
  json: "application/json", txt: "text/plain", wasm: "application/wasm", svg: "image/svg+xml", png: "image/png",
  jpg: "image/jpeg", jpeg: "image/jpeg", webp: "image/webp", gif: "image/gif", ico: "image/x-icon",
  avif: "image/avif", woff: "font/woff", woff2: "font/woff2", ttf: "font/ttf", otf: "font/otf",
  mp3: "audio/mpeg", opus: "audio/ogg", ogg: "audio/ogg", wav: "audio/wav", mp4: "video/mp4", webm: "video/webm",
  gltf: "model/gltf+json", glb: "model/gltf-binary", bin: "application/octet-stream", data: "application/octet-stream",
};
const binary = "application/octet-stream";
const maxBytes = 16 * 1024 * 1024;
/** Match the target instance. Paired previews have their own smaller limit. */
export function releaseLimitMiB() {
  const value = process.env.STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB?.trim() || "256";
  if (!/^[0-9]+$/.test(value) || Number(value) < 1 || Number(value) > 768)
    throw new Error("STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB must be a whole number between 1 and 768.");
  return Number(value);
}
export const uploadLimit = Math.ceil(maxBytes * 1.4) + 262144;
const artworkLimits = { icon: 512 * 1024, cover: 2 * 1024 * 1024 };
const pngMagic = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const jpegMagic = Buffer.from([0xff, 0xd8, 0xff]);
const riffMagic = Buffer.from("RIFF");
const webpMagic = Buffer.from("WEBP");
const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const maximumVersionNumber = "18446744073709551615";
const versionPattern = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const optionalFields = ["icon", "cover", "devices", "seats", "authority", "author", "categories", "minPlayers"];
const manifestFields = new Set(["protocol", "id", "name", "description", "version", "permissions", "connects",
  "launchModes", ...optionalFields]);
const connectFields = new Set(["host", "why"]);
const authorFields = new Set(["name", "url"]);
/**
 * What a manifest may ask for, as the server accepts (`PERMISSIONS` in
 * api/crates/server/src/activities/mod.rs). The frame permissions change the
 * frame itself (see `../host/frame.js`); `storage.shared` opens
 * `session.storage`, and with `input.keyboardLock` the page locks the keyboard
 * in full screen (`../host/keyboard.js`).
 */
export const permissionNames = ["media.microphoneLevel", "media.cameraTile", "media.gifs", "storage.shared", "input.keyboardLock",
  ...framePermissions];
/** What an activity may say it is, as the server accepts and the clients name. */
export const categories = ["games", "party", "drawing", "media", "quiz", "tools"];

const reservedNames = ["node_modules", "_stellarr", "package.json", "package-lock.json"];

/** Why a path is never published, or nothing when it may be. */
function unpublished(path) {
  if (typeof path !== "string" || !path || !path.isWellFormed() || Buffer.byteLength(path) > 512 ||
      /[\\:\p{Cc}]/u.test(path) || path.split("/").some(part => !part))
    return "the path is longer than 512 bytes or has a backslash, a colon or a control character";
  const parts = path.split("/");
  if (parts.some(part => part.startsWith("."))) return "the name starts with a dot";
  if (parts.some(part => reservedNames.includes(part))) return "the name is reserved";
}

const portablePath = path => unpublished(path) === undefined;

/** The type a file is served with, by its name alone. */
export function mediaType(path) {
  if (path === "LICENSE") return "text/plain";
  const extension = extname(path).slice(1).toLowerCase();
  return Object.hasOwn(mediaTypes, extension) ? mediaTypes[extension] : binary;
}

/** Whether the table names its type; any other file is served as binary data. */
const knownType = path => path === "LICENSE" || Object.hasOwn(mediaTypes, extname(path).slice(1).toLowerCase());

export function assetType(path) {
  if (portablePath(path)) return mediaType(path);
}

function artworkType(path, kind) {
  if (!portablePath(path) || /[?#%]/.test(path)) fail(400, `The ${kind} must be a relative file in the activity.`);
  const type = assetType(path);
  if (!["image/png", "image/jpeg", "image/webp"].includes(type))
    fail(400, `Use a PNG, JPEG or WebP file for the ${kind}.`);
  return type;
}

function artworkError(kind) {
  fail(400, `The ${kind} must match its image extension and fit within ${artworkLimits[kind] / 1024} KiB.`);
}

function checkArtwork(manifest, assets, published = false) {
  if (published && manifest.icon === undefined)
    fail(400, "Add an icon path to stellarr.json and include the PNG, JPEG or WebP file in the activity.");
  for (const kind of Object.keys(artworkLimits)) {
    const path = manifest[kind];
    if (path === undefined) continue;
    const bytes = assets.get(path);
    if (!bytes) fail(400, `The declared ${kind} is missing from the activity: ${path}`);
    const type = artworkType(path, kind);
    const matches = type === "image/png" ? bytes.subarray(0, 8).equals(pngMagic) :
      type === "image/jpeg" ? bytes.subarray(0, 3).equals(jpegMagic) :
        bytes.subarray(0, 4).equals(riffMagic) && bytes.subarray(8, 12).equals(webpMagic);
    if (!matches || bytes.length > artworkLimits[kind]) artworkError(kind);
  }
}

function nonblankText(text, maximum) {
  return typeof text === "string" && text.isWellFormed() && Buffer.byteLength(text) <= maximum && /\P{White_Space}/u.test(text);
}

function hostname(host) {
  return typeof host === "string" && host.length <= 253 && host.includes(".") &&
    host.split(".").every(label => label.length >= 1 && label.length <= 63 &&
      !label.startsWith("-") && !label.endsWith("-") && !/[^a-z0-9-]/.test(label));
}

/** An author's page: `https://`, a host as `connects` names one, and printable ASCII after it. */
export function authorUrl(url) {
  if (typeof url !== "string" || Buffer.byteLength(url) > 2048 || !url.startsWith("https://")) return false;
  const rest = url.slice("https://".length);
  const end = rest.search(/[/?#]/);
  return hostname(end === -1 ? rest : rest.slice(0, end)) && /^[\x21-\x7e]*$/.test(rest);
}

export function semver(version) {
  const match = typeof version === "string" && versionPattern.exec(version);
  return match && match[0] === version && !match[4]?.split(".").some(part => /^0\d+$/.test(part)) &&
    match.slice(1, 4).every(part => part.length < 20 || (part.length === 20 && part <= maximumVersionNumber));
}

function afterWhitespace(source, index) {
  while (index < source.length && " \t\r\n".includes(source[index])) index++;
  return index;
}

// JSON.parse checks the grammar first. Walk the original field names because
// its result keeps only the last value, while Serde rejects duplicate known fields.
function checkDuplicateFields(source) {
  const scopes = [];
  const manifest = new Set();
  const connects = Symbol();
  let connectsAt = -1;
  let authorAt = -1;
  const authors = new WeakSet();
  for (let index = 0; index < source.length; index++) {
    switch (source[index]) {
      case "{":
        if (index === authorAt) {
          const author = new Set();
          authors.add(author);
          scopes.push(author);
        } else scopes.push(scopes.length === 0 ? manifest : scopes.at(-1) === connects ? new Set() : null);
        break;
      case "[":
        scopes.push(index === connectsAt ? connects : null);
        break;
      case "}":
      case "]":
        scopes.pop();
        break;
      case '"': {
        const start = index++;
        while (source[index] !== '"') index += source[index] === "\\" ? 2 : 1;
        const scope = scopes.at(-1);
        if (!(scope instanceof Set)) break;
        const colon = afterWhitespace(source, index + 1);
        if (source[colon] !== ":") break;
        const key = JSON.parse(source.slice(start, index + 1));
        const known = scope === manifest ? manifestFields : authors.has(scope) ? authorFields : connectFields;
        if (!known.has(key)) break;
        const prefix = scope === manifest ? "" : authors.has(scope) ? "author." : "connects.";
        if (scope.has(key)) fail(400, `Duplicate manifest field: ${prefix + key}.`);
        scope.add(key);
        if (scope === manifest && key === "connects") connectsAt = afterWhitespace(source, colon + 1);
        if (scope === manifest && key === "author") authorAt = afterWhitespace(source, colon + 1);
        break;
      }
    }
  }
}

export function manifestOf(bytes) {
  let source;
  let value;
  const nonInteger = { protocol: new WeakSet(), seats: new WeakSet(), minPlayers: new WeakSet() };
  try {
    source = typeof bytes === "string" ? bytes : utf8.decode(bytes);
    value = JSON.parse(source, function (key, field, context) {
      // Rust's unsigned manifest fields accept integer JSON tokens only.
      if ((key === "protocol" || key === "seats" || key === "minPlayers") && typeof field === "number" && !/^\d+$/.test(context.source))
        nonInteger[key].add(this);
      return field;
    });
  } catch { fail(400, "Invalid stellarr.json."); }
  if (record(value)) checkDuplicateFields(source);
  if (!record(value) || value.protocol !== 1 || nonInteger.protocol.has(value))
    fail(400, "Unsupported protocol. This SDK supports protocol 1.");
  if (typeof value.id !== "string" || !value.id || value.id.length > 100 || /[^a-z0-9-]/.test(value.id) ||
      !nonblankText(value.name, 240) || !nonblankText(value.description, 4000))
    fail(400, "Expected an activity ID, a name of up to 240 bytes and a description of up to 4000 bytes.");
  if (!semver(value.version)) fail(400, "Expected a SemVer release version.");
  // Match Rust's Option fields. Explicit null is equivalent to omission for these fields.
  for (const key of optionalFields) if (value[key] === null) delete value[key];
  if (value.authority !== undefined && !["host", "shared"].includes(value.authority)) fail(400, "Invalid authority.");
  if (value.seats !== undefined && (!Number.isInteger(value.seats) || nonInteger.seats.has(value) || value.seats < 1 || value.seats > 128))
    fail(400, "Expected 1 to 128 seats.");
  const permissions = value.permissions === undefined ? [] : value.permissions;
  if (!Array.isArray(permissions) || permissions.some(permission => typeof permission !== "string"))
    fail(400, "Expected a list of permission names.");
  for (const permission of permissions)
    if (!permissionNames.includes(permission)) fail(400, "Unsupported permission: " + permission);
  if (new Set(permissions).size !== permissions.length) fail(400, "Permission names must be unique.");
  if (value.devices !== undefined && (!Array.isArray(value.devices) || !value.devices.length ||
      value.devices.some(device => !["desktop", "tablet", "phone"].includes(device)))) fail(400, "Invalid supported devices.");
  if (value.launchModes !== undefined && (!Array.isArray(value.launchModes) || !value.launchModes.length ||
      new Set(value.launchModes).size !== value.launchModes.length ||
      value.launchModes.some(mode => !["voice", "personal"].includes(mode))))
    fail(400, "Expected launchModes to list voice, personal, or both without duplicates.");
  if (value.categories !== undefined && (!Array.isArray(value.categories) || value.categories.length < 1 ||
      value.categories.length > 3 || new Set(value.categories).size !== value.categories.length ||
      value.categories.some(category => !categories.includes(category))))
    fail(400, "Expected categories to list 1 to 3 of " + categories.join(", ") + ", without duplicates.");
  if (value.minPlayers !== undefined && (!Number.isInteger(value.minPlayers) || nonInteger.minPlayers.has(value) ||
      value.minPlayers < 1 || value.minPlayers > 128 || (value.seats !== undefined && value.minPlayers > value.seats)))
    fail(400, "Expected minPlayers from 1 to 128, and no more than seats.");
  if (value.author !== undefined) {
    const author = value.author;
    if (author !== null && record(author) && author.url === null) delete author.url;
    if (!record(author) || !nonblankText(author.name, 64) || (author.url !== undefined && !authorUrl(author.url)))
      fail(400, "Expected an author with a name of up to 64 bytes and, if it has one, an https url.");
  }
  for (const kind of Object.keys(artworkLimits)) if (value[kind] !== undefined) artworkType(value[kind], kind);
  const connects = value.connects === undefined ? [] : value.connects;
  if (!Array.isArray(connects) || connects.length > 64 || connects.some(entry =>
    !record(entry) || !hostname(entry.host) || !nonblankText(entry.why, 1024)))
    fail(400, "Expected up to 64 external hosts with lowercase DNS names and reasons of up to 1024 bytes.");
  return value;
}

const blank = /^[ \t]+|[ \t]+$/g;
const token = /^[A-Za-z0-9!#$%&'*+\-.^_`|~]+$/;
const largestNumber = 2n ** 63n - 1n;

// `bytes=0-99`, `bytes=100-` and `bytes=-500`, read as the server reads them
// (`parse_range` in api/crates/server/src/http/file.rs): any word as the unit,
// spaces and tabs around the parts, and each number within 63 bits.
function parseRange(text) {
  const equals = text.indexOf("=");
  const unit = text.slice(0, equals).replace(blank, "");
  const spec = text.slice(equals + 1);
  const dash = spec.indexOf("-");
  if (equals < 0 || !token.test(unit) || dash < 0) return;
  const number = part => {
    part = part.replace(blank, "");
    if (!part) return null;
    if (part.length > 19 || !/^\d+$/.test(part) || BigInt(part) > largestNumber) return;
    return BigInt(part);
  };
  const from = number(spec.slice(0, dash));
  const to = number(spec.slice(dash + 1));
  if (from === undefined || to === undefined || (from === null && to === null) ||
      (from !== null && to !== null && from > to)) return;
  return { from, to };
}

/**
 * The one range a request asks for, as the server answers it: several ranges,
 * an `If-Range` (these files have no validator to compare it with) and
 * anything that does not read as a range get the whole file.
 */
export function rangeOf(headers, length) {
  const header = headers?.range;
  if (!length || typeof header !== "string" || header.includes(",") || headers["if-range"] !== undefined) return { whole: true };
  const parsed = parseRange(header);
  if (!parsed) return { whole: true };
  const size = BigInt(length);
  const { from, to } = parsed;
  if (from !== null) {
    if (from >= size) return { unsatisfiable: true };
    return { first: Number(from), last: Number(to === null || to > size - 1n ? size - 1n : to) };
  }
  if (to === 0n) return { unsatisfiable: true };
  return { first: Number(to >= size ? 0n : size - to), last: length - 1 };
}

/**
 * Answers for a file of the frame, with the headers the instance sends.
 * `files` is the package address of the default, opaque frame
 * (`<parent>/_activity/<key>/`); without it the file is answered as from a
 * dedicated origin.
 */
export async function serveAsset(res, path, bytes, manifest, parent, request, files) {
  if (isSdkPath(path)) bytes = await readFile(modules.get(path));
  const headers = {
    "Content-Type": isSdkPath(path) ? "text/javascript" : mediaType(path),
    ...frameHeaders({ origin: parent, files, connects: manifest.connects, permissions: manifest.permissions }),
  };
  let status = 200;
  const range = rangeOf(request?.headers, bytes.length);
  if (range.unsatisfiable) {
    status = 416;
    headers["Content-Range"] = "bytes */" + bytes.length;
    bytes = Buffer.alloc(0);
  } else if (!range.whole) {
    status = 206;
    headers["Content-Range"] = "bytes " + range.first + "-" + range.last + "/" + bytes.length;
    bytes = bytes.subarray(range.first, range.last + 1);
  }
  res.writeHead(status, { ...headers, "Accept-Ranges": "bytes", "Content-Length": bytes.length });
  res.end(request?.method === "HEAD" ? undefined : bytes);
}

/** The SDK modules on the instance's own address, which the opaque frame imports across origins. */
export async function serveSdk(res, path, request) {
  const name = path.slice("/_stellarr/sdk/".length);
  const source = name === "embed-frame.js" ? Buffer.from(embedFrameScript) :
    isSdkPath(path) ? await readFile(modules.get(path)) : fail(404, "File not found.");
  res.writeHead(200, { ...sdkHeaders, "Content-Length": source.length });
  res.end(request?.method === "HEAD" ? undefined : source);
}

export async function localAsset(root, path) {
  if (!assetType(path)) fail(404, "File not found.");
  const file = resolve(root, path);
  const fromRoot = relative(root, file);
  if (!fromRoot || fromRoot === ".." || fromRoot.startsWith(".." + sep) ||
      await realpath(file).catch(() => null) !== file ||
      !(await lstat(file)).isFile()) fail(404, "File not found.");
  return readFile(file);
}

const releaseIndex = "stellarr-release.json";
const holdsRelease = (root, folder) => lstat(resolve(root, folder, releaseIndex)).then(file => file.isFile(), () => false);

/**
 * A file of the folder as the simulator serves it: only what a release of the
 * folder would hold, so nothing works in `stellarr dev` that is missing once
 * installed.
 */
export async function servedAsset(root, path) {
  if (!assetType(path)) fail(404, "File not found.");
  const parts = path.split("/");
  if (parts.at(-1) === releaseIndex) fail(404, "File not found.");
  for (let depth = 1; depth < parts.length; depth++)
    if (await holdsRelease(root, parts.slice(0, depth).join("/"))) fail(404, "File not found.");
  return localAsset(root, path);
}

export async function localManifest(root) {
  const manifest = manifestOf(await localAsset(root, "stellarr.json"));
  const assets = new Map();
  await localAsset(root, "index.html");
  for (const kind of Object.keys(artworkLimits)) {
    const path = manifest[kind];
    if (path === undefined) continue;
    const size = await lstat(resolve(root, path)).catch(error => {
      if (error.code !== "ENOENT" && error.code !== "ENOTDIR") throw error;
      fail(400, `The declared ${kind} is missing from the activity: ${path}`);
    });
    if (size.size > artworkLimits[kind]) artworkError(kind);
    try {
      assets.set(path, await localAsset(root, path));
    } catch (error) {
      if (error.status !== 404) throw error;
      fail(400, `The declared ${kind} must be a file inside the activity: ${path}`);
    }
  }
  checkArtwork(manifest, assets);
  return manifest;
}

function finishAssets(assets, published) {
  if (!assets.has("index.html") || !assets.has("stellarr.json")) fail(400, "Missing index.html or stellarr.json.");
  const manifest = manifestOf(assets.get("stellarr.json"));
  checkArtwork(manifest, assets, published);
  return { manifest, assets };
}

/**
 * Every file of the folder that is published, `skipped` with what is left out
 * and why (a folder once, not each file in it), and `untyped` with the
 * published files whose extension has no type of its own, which are served
 * as application/octet-stream.
 */
async function collectAssets(root, published, omitDirectory, needsIcon = published) {
  root = await realpath(root);
  const assets = new Map();
  const skipped = [];
  const untyped = [];
  const filesLimit = published ? 8192 : 1024;
  const bytesLimit = published ? releaseLimitMiB() * 1024 * 1024 : maxBytes;
  const exceedsLimit = () => fail(413, published ? `Release exceeds ${bytesLimit / 1024 / 1024} MiB or 8192 files.` : "Preview exceeds 16 MiB or 1024 files.");
  let total = 0;
  async function visit(prefix) {
    const entries = await readdir(resolve(root, prefix), { withFileTypes: true });
    entries.sort((first, second) => first.name < second.name ? -1 : first.name > second.name ? 1 : 0);
    for (const entry of entries) {
      const path = prefix + entry.name;
      const shown = entry.isDirectory() ? path + "/" : path;
      const reason = unpublished(path) ?? (entry.name === releaseIndex ? "it is a release index" : undefined);
      if (reason) skipped.push({ path: shown, reason });
      else if (entry.isDirectory()) {
        if (resolve(root, path) === omitDirectory) skipped.push({ path: shown, reason: "it is the release output folder" });
        // Its archives would otherwise ship inside the next release.
        else if (await holdsRelease(root, path)) skipped.push({ path: shown, reason: "it holds a release (stellarr-release.json)" });
        else await visit(path + "/");
      } else if (entry.isFile()) {
        if (assets.size >= filesLimit || total + (await lstat(resolve(root, path))).size > bytesLimit) exceedsLimit();
        const bytes = await localAsset(root, path);
        total += bytes.length;
        if (total > bytesLimit) exceedsLimit();
        assets.set(path, bytes);
        if (!knownType(path)) untyped.push(path);
      } else skipped.push({ path: shown, reason: "it is a symbolic link or not a regular file" });
    }
  }
  await visit("");
  return { ...finishAssets(assets, needsIcon), skipped, untyped };
}

export const readRelease = (root, omitDirectory) => collectAssets(root, true, omitDirectory);
/** The files a release of the folder would hold, under the release's limits, for `stellarr dev` (no icon needed yet). */
export const releaseFiles = root => collectAssets(root, true, undefined, false);

/** What `validate`, `pack` and a paired upload say about the files they leave out or serve as binary data. */
export function describeFiles({ skipped = [], untyped = [] }) {
  const lines = skipped.map(({ path, reason }) => `Not published: ${path} (${reason}).`);
  const byExtension = new Map();
  for (const path of untyped) {
    const extension = extname(path).toLowerCase() || "(no extension)";
    byExtension.set(extension, [...byExtension.get(extension) ?? [], path]);
  }
  for (const [extension, paths] of byExtension) {
    const named = paths.slice(0, 5).join(", ") + (paths.length > 5 ? ` and ${paths.length - 5} more` : "");
    lines.push(`Served as application/octet-stream, ${extension} has no type of its own: ${named}.`);
  }
  return lines;
}

// Private previews carry the same files as JSON instead of ZIP.
export async function pack(root, { report } = {}) {
  const { assets, skipped, untyped } = await collectAssets(root, false);
  report?.({ skipped, untyped });
  return Object.fromEntries([...assets].map(([path, data]) => [path, data.toString("base64")]));
}

export function unpack(files) {
  if (!record(files)) fail(400, "Missing index.html or stellarr.json.");
  const assets = new Map();
  let total = 0;
  for (const [path, value] of Object.entries(files)) {
    if (!assetType(path) || typeof value !== "string") fail(400, "Invalid activity file.");
    const bytes = Buffer.from(value, "base64");
    total += bytes.length;
    if (total > maxBytes || assets.size >= 1024) fail(413, "Preview exceeds 16 MiB or 1024 files.");
    assets.set(path, bytes);
  }
  return finishAssets(assets, false);
}
