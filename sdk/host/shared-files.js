// The parent's half of `session.storage.files`: the web client and `stellarr
// dev` send and fetch a file's bytes with the account's session and hand them
// to the frame as Blobs over the media port. The frame never names an address
// of the instance, and what it asks for is checked again by the room on the
// server before a byte moves.

import { fileCodes, fileError } from "../media.js";

/** What one frame may have under way. CONTRACT.md §4 lists them. */
export const fileTransferLimits = {
  /** Uploads and downloads one frame runs at a time, and transfers it may have waiting. */
  concurrent: 4, queued: 32,
  /** Progress reaches the frame at most this often. */
  progressMs: 50,
  /** The largest file the server keeps. */
  fileBytes: 16 * 1024 * 1024,
};

const codeOf = error => fileCodes.includes(error?.code) ? error.code : "failed";
const scopes = ["instance", "channel", "mine"];
const fileFields = ["id", "name", "type", "size", "author", "createdAt"];

/** Only what the server says about a file reaches the frame. */
function shownFile(file) {
  if (typeof file?.id !== "string") throw fileError("failed", "The file was not kept.");
  return Object.fromEntries(fileFields.map(field => [field, file[field] ?? null]));
}

/**
 * What one frame may ask of `files` (an adapter as `httpFiles` returns),
 * enforced before the adapter is called: `concurrent` transfers at a time and
 * `queued` waiting; a frame that asks for more hears `rateLimited`.
 */
export function createFileBridge(files) {
  const requests = new Map();
  const waiting = [];
  let running = 0;

  function slot(signal) {
    if (signal.aborted) return Promise.reject(fileError("aborted", "The transfer was aborted."));
    if (running < fileTransferLimits.concurrent) { running++; return Promise.resolve(); }
    return new Promise((resolve, reject) => {
      const entry = { resolve };
      waiting.push(entry);
      signal.addEventListener("abort", () => {
        const index = waiting.indexOf(entry);
        if (index >= 0) { waiting.splice(index, 1); reject(fileError("aborted", "The transfer was aborted.")); }
      }, { once: true });
    });
  }
  function free() {
    const next = waiting.shift();
    if (next) next.resolve();
    else running--;
  }

  async function answer(data, signal, progress) {
    if (!files) throw fileError("unavailable", "This host keeps no shared files.");
    if (!scopes.includes(data.scope)) throw fileError("failed", "Unknown storage scope.");
    const onProgress = ({ loaded, total }) => progress(loaded, total);
    if (data.op === "filePut") {
      const { blob, name, type } = data;
      if (!(blob instanceof Blob) || typeof name !== "string" || typeof type !== "string") throw fileError("failed", "Expected a file.");
      if (blob.size > fileTransferLimits.fileBytes) throw fileError("tooLarge", "The file is larger than 16 MiB.");
      await slot(signal);
      try {
        const file = shownFile(await files.put({ scope: data.scope, blob, name, type }, { signal, onProgress }));
        progress(blob.size, blob.size, true);
        return { file };
      } finally { free(); }
    }
    if (typeof data.file !== "string") throw fileError("notFound", "No such file.");
    await slot(signal);
    try {
      const blob = await files.get({ scope: data.scope, file: data.file }, { signal, onProgress });
      if (!(blob instanceof Blob)) throw fileError("failed", "The file did not load.");
      progress(blob.size, blob.size, true);
      return { blob };
    } finally { free(); }
  }

  return {
    /** Answers one request; `send` posts to the frame and is not called after a cancel or reset. */
    request(data, send) {
      if (!Number.isSafeInteger(data?.id) || requests.has(data.id)) return;
      if (requests.size >= fileTransferLimits.concurrent + fileTransferLimits.queued) {
        send({ op: "reply", id: data.id, error: "Too many files are being sent or fetched.", code: "rateLimited" });
        return;
      }
      const controller = new AbortController();
      requests.set(data.id, controller);
      let shown = 0;
      const progress = (loaded, total, last = false) => {
        if (controller.signal.aborted || (!last && Date.now() - shown < fileTransferLimits.progressMs)) return;
        shown = Date.now();
        send({ op: "fileProgress", id: data.id, loaded, total });
      };
      answer(data, controller.signal, progress).then(
        value => ({ op: "reply", id: data.id, value }),
        error => ({ op: "reply", id: data.id, error: typeof error?.message === "string" && error.message || "The transfer failed.",
          code: controller.signal.aborted ? "aborted" : codeOf(error) }),
      ).then(message => {
        if (requests.get(data.id) !== controller) return;
        requests.delete(data.id);
        if (!controller.signal.aborted) send(message);
      });
    },
    cancel(id) {
      requests.get(id)?.abort(fileError("aborted", "The transfer was aborted."));
      requests.delete(id);
    },
    /** The frame went away: every transfer of it ends. */
    reset() {
      for (const controller of requests.values()) controller.abort(fileError("aborted", "The frame closed."));
      requests.clear();
    },
  };
}

/** The code and words of a refusal: a problem's JSON `code`, or the preview's `X-Stellarr-Code` header. */
function refusal(status, text, header) {
  let code = header, message = text;
  try {
    const problem = JSON.parse(text);
    if (typeof problem?.code === "string") code = problem.code;
    message = problem?.detail || problem?.title || text;
  } catch { /* Plain text. */ }
  const known = fileCodes.includes(code) ? code
    : status === 404 ? "notFound" : status === 413 ? "tooLarge" : status === 429 ? "rateLimited"
      : status === 507 ? "quota" : [401, 403, 410].includes(status) ? "unavailable" : "failed";
  return fileError(known, typeof message === "string" && message ? message.slice(0, 512) : "The transfer failed.");
}

/**
 * Sends a body with upload progress; resolves the answer's text. The body goes
 * as plain bytes whatever type the frame gave its Blob.
 */
function upload(url, { headers, body, signal, onProgress }) {
  return new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    request.open("POST", url);
    request.setRequestHeader("Content-Type", "application/octet-stream");
    for (const [name, value] of Object.entries(headers)) request.setRequestHeader(name, value);
    request.upload.onprogress = event => onProgress?.({ loaded: event.loaded, total: body.size });
    request.onload = () => request.status >= 200 && request.status < 300
      ? resolve(request.responseText)
      : reject(refusal(request.status, request.responseText, request.getResponseHeader("X-Stellarr-Code")));
    request.onerror = () => reject(fileError("failed", "The file was not sent."));
    request.onabort = () => reject(fileError("aborted", "The transfer was aborted."));
    signal?.addEventListener("abort", () => request.abort(), { once: true });
    request.send(body);
  });
}

/**
 * Files through HTTP, for `bindMediaHost({ files })`. `put` and `get` say where
 * and how to send each request; the bytes go out with `upload` (XHR, for its
 * progress) and come back as a Blob typed by `X-Stellarr-File-Type`, which
 * the server sends beside the inert bytes.
 */
export function httpFiles({ put, get, fetch: fetching = globalThis.fetch }) {
  return {
    async put({ scope, blob, name, type }, { signal, onProgress } = {}) {
      const { url, headers = {} } = put({ scope, name, type, size: blob.size });
      return JSON.parse(await upload(url, { headers, body: blob, signal, onProgress }));
    },
    async get({ scope, file }, { signal, onProgress } = {}) {
      const { url, headers = {}, body } = get({ scope, file });
      let response;
      try { response = await fetching(url, { method: "POST", headers, body, signal, credentials: "same-origin", redirect: "error" }); }
      catch { throw signal?.aborted ? fileError("aborted", "The transfer was aborted.") : fileError("failed", "The file did not load."); }
      if (!response.ok) throw refusal(response.status, await response.text().catch(() => ""), response.headers.get("X-Stellarr-Code"));
      const total = Number(response.headers.get("content-length")) || 0;
      const type = response.headers.get("X-Stellarr-File-Type") ?? "";
      const chunks = [];
      let loaded = 0;
      try {
        if (response.body) {
          const reader = response.body.getReader();
          for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            chunks.push(value);
            loaded += value.byteLength;
            if (loaded > fileTransferLimits.fileBytes) throw fileError("failed", "The file is larger than the server keeps.");
            onProgress?.({ loaded, total: Math.max(total, loaded) });
          }
        }
      } catch (error) {
        if (signal?.aborted) throw fileError("aborted", "The transfer was aborted.");
        throw error?.name === "StorageError" ? error : fileError("failed", "The file did not load.");
      }
      return new Blob(chunks, { type });
    },
  };
}
