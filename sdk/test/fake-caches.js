// Cache Storage for tests, as a browser keeps it: a deleted cache's object
// still answers, but nothing opened later sees what is written to it. `quota`
// makes a put of a file larger than it fail whole, as Chrome's
// QuotaExceededError does.

const urlOf = request => typeof request === "string" ? request : request.url;

export function fakeCaches({ quota = Infinity } = {}) {
  const named = new Map();
  const puts = [];
  class FakeCache {
    entries = new Map();
    async match(request) {
      const entry = this.entries.get(urlOf(request));
      return entry && new Response(entry.body.slice(0), { headers: entry.headers });
    }
    async put(request, response) {
      // Bytes, not a Blob, so that it also works where the Blob is jsdom's.
      const body = await response.arrayBuffer();
      if (body.byteLength > quota && !urlOf(request).endsWith("/ledger")) throw new DOMException("The quota was exceeded.", "QuotaExceededError");
      puts.push(urlOf(request));
      this.entries.set(urlOf(request), { body, headers: [...response.headers] });
    }
    async delete(request) { return this.entries.delete(urlOf(request)); }
    async keys() { return [...this.entries.keys()].map(url => new Request(url)); }
  }
  const storage = {
    async open(name) {
      if (!named.has(name)) named.set(name, new FakeCache());
      return named.get(name);
    },
    async delete(name) { return named.delete(name); },
    async has(name) { return named.has(name); },
    async keys() { return [...named.keys()]; },
  };
  /** The URLs the named cache holds now, ledger included. */
  const stored = name => [...(named.get(name)?.entries.keys() ?? [])];
  return { storage, stored, puts };
}

/**
 * A server for the files of one release, below `base`: `fetch` as the host
 * calls it, with every call kept. `answer(url)` may replace a response.
 */
export function fileServer(base, files, { answer } = {}) {
  const calls = [];
  const fetch = async (url, init = {}) => {
    calls.push({ url, init });
    if (init.signal?.aborted) throw init.signal.reason ?? new DOMException("Aborted", "AbortError");
    const replaced = await answer?.(url, init);
    if (replaced) return replaced;
    const path = url.startsWith(base) ? url.slice(base.length).split("/").map(decodeURIComponent).join("/") : null;
    const bytes = path === null ? undefined : files[path];
    if (bytes === undefined) return new Response("File not found.", { status: 404 });
    return new Response(bytes, { headers: { "Content-Type": path.endsWith(".png") ? "image/png" : "application/octet-stream",
      "Content-Length": String(bytes.byteLength) } });
  };
  return { fetch, calls };
}
