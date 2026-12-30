# Large activity assets

> [!NOTE]
> **Stage 1 implemented** in `0.6.0`, and stage 3's Cockpit switch (§4.4) since; the rest of stages 2–4 **Proposed**. A design for [contract](../../sdk/CONTRACT.md#5-open-platform-questions-open) §5 question 2: keeping an activity's large files on players' devices between sessions. Sections and table rows marked *Implemented in stage 1* describe how Stellarr works now; the rest is the design. The measurements come from headless Chrome 158 on macOS. Code references name functions in branch `feat/activity-asset-delivery` at `20490d74a`, including the frame-header work in progress there (`activities/frame.rs`, `sdk/host/frame.js`).

Status markers follow the contract: **Implemented** describes how Stellarr works today, **Proposed** describes this design, and **Open** marks a decision for the owner.

---

## 1. What happens today (*Implemented*)

| Mode | Frame address | Caching | Result |
| --- | --- | --- | --- |
| Default (no `STELLARR_ACTIVITY_DOMAIN`) | `/_activity/{key}/…` on the instance. `launch()` makes a new `asset_key` for every lease, so no two launches share a URL. | `Cache-Control: no-store` (`sandbox_asset()`, `opaque_headers()`). The opaque-origin frame has no storage. | Every player downloads every file on every launch. |
| Dedicated origin | `https://{asset_label}.{domain}/…`. `asset_label()` is the first 24 bytes of SHA-256 of `"{install}/{digest}"`, set in `Live::new`. It is the same for every room, launch and user of one installed release, and it changes on every Update (new digest) and on reinstall (new install id). | `no-store` (`asset()`, `dedicated_headers()`). The frame has storage of its own. | The URLs are stable, but nothing is cached unless the activity caches files itself. |

At 50 Mbit/s a 64 MiB pack takes about 11 s for each player on each launch. Six players starting a round pull 384 MiB through the instance's uplink.

On the server, files are BLOBs in `ActivityFiles (Install, Digest, Path, Content)` inside the SQLite database, so every `.zip` backup includes them. `read_asset()` reads the requested range, which for a whole-file GET is the whole file. An Update adds a new `ActivityVersions` row and keeps the old ones until Uninstall.

---

## 2. Measurements

The harness serves the shell, the opaque frame and the dedicated frame with the production headers transcribed from the functions named above, adds the routes each option would need, and drives headless Chrome over the DevTools protocol on real profile directories, restarting the browser on the same profile. It ran three times over `http://localhost` (a secure context) and repeated M1–M3 over HTTPS with a certificate Chrome trusts through `--ignore-certificate-errors-spki-list`. Ranges cover the three runs.

| # | Measured | Result | Conclusion |
| --- | --- | --- | --- |
| M1 | **Opaque frame**, stable key-independent URL, `public` or `private, max-age=31536000, immutable`, `ACAO: *`. 1, 16 and 64 MiB by `fetch()` (also `cache: "force-cache"`) and a 1 MiB `<img>`. Loaded (a) again in the same frame, (b) in a new frame with a new key, (c) after reloading the shell, and (d) after restarting the browser. | All 45 loads reached the server, the second load in the same document included. Same over HTTP and HTTPS. | A stable URL does nothing for the default mode in Chrome. |
| M2 | The same URLs loaded by the **shell**, and by the **dedicated frame** from its own origin and cross-origin from the instance. | One request each, then cache hits through (a)–(d), restart included, up to 64 MiB. | Origins that are not opaque get the HTTP cache. |
| M3 | Partitioning: the shell loads a URL first, then each frame loads it. | Each frame downloads it again, and the opaque frame does so every time. | The shell cannot warm a frame's cache. |
| M4 | A service worker in the shell origin (scope `/`) watching fetches while the opaque frame loads files. | It saw the shell's requests only: none of the frame's fetches, images or its navigation. | A service worker cannot serve the frame. |
| M5 | Shell Cache Storage → `MessageChannel` → opaque frame, 64 MiB, as a transferred `ArrayBuffer`, a `Blob` or a transferred `ReadableStream`. | Arrives in 53–86, 0.5–3 and 0.5–0.8 ms. All bytes read in 53–86, 19–47 and 34–149 ms; a stream's first bytes arrive at 1.1–1.8 ms. SHA-256 matched in every case. The dedicated frame gives the same picture (Blob 15–35 ms). | The Blob is the cheapest hand-over in both modes. |
| M6 | Memory, from CDP `Runtime.getHeapUsage` including ArrayBuffer backing stores, after GC. | A 64 MiB Blob handle adds 0 MiB to the frame until it is read. `slice()` of 1 MiB takes 0.6–3.9 ms, and `blob.stream()` gives its first chunk in 0.1–0.9 ms. During a stream the shell read ahead and held 37–42 MiB while the frame peaked at 88–90 MiB. `arrayBuffer()` makes a whole copy on the side that calls it (the shell held 64 MiB in M10). | Hand over Blobs, never ArrayBuffers. |
| M7 | What the frame can do with each form under the production CSP. | **Both frames, every form:** `createImageBitmap` of a 2048² PNG with the right pixel; `<audio>` from a blob URL with metadata and a seek to 90 s (120 s MP3 and 66 MiB WAV); `WebAssembly.instantiateStreaming(new Response(blob \| stream \| buffer))`; a Blob read inside a blob-URL worker. **Opaque frame only (not run in the dedicated one):** `play()` after a real click, and `compileStreaming(new Response(blob.stream()))`. **Blocked in both:** `fetch()` and XHR of a `blob:` URL and `fetch()` of a `data:` URL (`connect-src`), and `import()` of a blob URL (`script-src`). | The API hands out Blobs and blob URLs. Loaders that `fetch(url)` need `blob:` in `connect-src` (§7 Q4). |
| M8 | First download: shell `fetch()` → progress → `tee()` into Cache Storage and to the frame, 64 MiB throttled to 32 MiB/s. | Streamed: first byte in the frame at 3–5 ms, last at 1995–2016 ms, cache entry complete at 2018–2210 ms. Stored first, then handed over as a Blob: bytes in the frame at 2034–2621 ms. Both sent 38–39 progress events, one every 50 ms. With the frame removed after 700 ms, the entry was still written whole. | Streaming pays off on the first download, and the cache write does not depend on the frame. |
| M9 | Warm read after a browser restart on the same profile. | Every entry was there. A 64 MiB Blob read in 17–47 ms, a stream in 34–66 ms and an ArrayBuffer in 37–91 ms; all intact. | Files survive across sessions. |
| M10 | One-shot `crypto.subtle.digest("SHA-256")` in the shell. It is also available in the opaque frame, which is a secure context. | 0.5–3, 6.8–13 and 31–66 ms for 1, 16 and 64 MiB (29–45 ms for 64 MiB in the frame). The whole file has to be one ArrayBuffer. | Checking a per-file hash is affordable. |
| M11 | A Blob held by the frame while storage changes. | After the shell's `cache.delete()` or `caches.delete()` it still reads. After a browser-level clear (`Storage.clearDataForOrigin`, standing in for eviction or "clear site data") it throws `NotReadableError`. | The shell can clean up during a session; an eviction can break a Blob nobody has read yet. |
| M12 | Quota and persistence in the shell origin, fresh profile. | `estimate().quota` reports 10 GiB (capped); CDP's `Storage.getUsageAndQuota` reports 276 GiB, 60 % of the 460 GiB disk. Nothing wrote past 10 GiB: the only limit exercised was a 32 MiB override. With quota forced to 32 MiB, a 64 MiB `cache.put()` threw `QuotaExceededError` and left no partial entry. `persist()` returns `false`, and `true` once the `durableStorage` permission is granted, which Chrome does for engaged or installed sites. An off-the-record context also reports 10 GiB, and 64 MiB fit. | Keep a budget in the shell, do not trust `estimate()`, and survive quota errors. |
| M13 | Storage Buckets in the shell. | `navigator.storageBuckets` exists with `caches`, `indexedDB`, `getDirectory` and `setExpires`. A bucket's Cache Storage is invisible from the default bucket, and `storageBuckets.delete()` removes it whole. | Assets can live apart from messages and keys (Chrome). |
| M14 | Dedicated origin across an Update (label `l1` → `l2`). | 16 MiB written under `l1` is invisible to `l2` and still on disk when `l1` loads again. A hidden frame to `l1` answering `Clear-Site-Data: "cache", "storage"` (a harness route) removed it. | The dedicated mode leaves one storage area behind per release, and the shell can purge it only through a new route. |

M1 fits how Chromium's partitioned cache treats requests from opaque origins (a transient network isolation key, never written to the cache). That is an explanation of the result, not something the harness measured. §8 lists what was not tested.

---

## 3. Options

| | A. Stable content-addressed route | B. Shell-side cache through the SDK bridge | C. Dedicated-origin mode |
| --- | --- | --- | --- |
| Default mode, Chrome | No effect (M1). | Works (M5–M9). | Not applicable. |
| Dedicated mode | Works (M2). | Works (M5, M7). | Works (M2), but each release starts empty (M14). |
| Simulator | Needs the route. | Same host code. | `--dedicated-origin` only. |
| Who can fetch files from the server | Anyone who knows a hash, for as long as the route serves it. | Unchanged: signed-in, seated, lease alive. | Unchanged. |
| What stays on the device | The browser HTTP cache. The shell cannot list it or delete single entries. | A store the shell controls: listed, budgeted and purged. | Frame storage that the shell cannot reach, one area per release. |
| Server work | Route, CSP, `Enabled` checks. | `digest` in the launch response and a file index; later a route by hash. | `Cache-Control` only. |
| Operator work | None. | None. | Wildcard DNS and TLS for a second domain. |

**A. A stable route with immutable caching and no bridge.** It would be `GET /_stellarr/files/{sha256}` with `public, max-age=31536000, immutable` and `ACAO: *`, added to the frame's `connect-src`, `img-src` and `media-src`. It has to be unauthenticated: the opaque frame sends no cookies (its origin is `null`, and nginx strips cookies under `/_activity/`), and a per-launch token in the URL would break the cache key. In Chrome's default mode, which is the case that matters, it does nothing (M1). **Rejected.**

**B. A shell-side cache, with bytes handed over by the SDK.** The web client downloads the activity's files through a lease-checked route, keeps them in Cache Storage and answers `session.assets` over the media port the SDK already opens, the way `media.gifs` sends GIF bytes. It works in both modes and in the simulator. Server access does not change; device retention does (§4.3). **Recommended.**

**C. Relying on the dedicated-origin mode.** It works only where the operator has set up a second domain. Every Update downloads everything again, because the label hashes the release digest, and leaves the previous release's storage behind (M14). Either the server relaxes `no-store` in `asset()` or each author writes a cache. Responses served from the HTTP cache skip the cookie check. The shell cannot read or delete the frame origin's storage, and after an Uninstall `asset()` answers 403 for a label with no live room, so a `Clear-Site-Data` purge would need a new route and a record of old labels. **Keep the mode as it is; it is not the answer.**

**D. A shell service worker that answers the frame's requests.** It never sees them (M4). The shell's `stellarr-worker.js` also passes `/api`, `/_activity` and `/_stellarr` straight to the network (`API_PATH`). **Rejected.**

**Hybrids considered:**

- **B in the default mode, A in the dedicated mode.** This means two lifecycles and A's exposure, for nothing B lacks.
- **B on top of the HTTP cache.** A stable authenticated URL with `private, immutable` and `fetch(…, { cache: "force-cache" })` in the shell is simpler and works (M2). But the shell can neither size nor delete one activity's entries, so purging on sign-out or Uninstall takes `Clear-Site-Data: "cache"` for the whole origin.

**The recommendation is B with an explicit store:** Cache Storage in a bucket of its own where Storage Buckets exist, keyed by release digest and path at first and by per-file SHA-256 from stage 2.

---

## 4. Security and lifecycle

### 4.1 Who can read an installed activity's files today (*Implemented*)

| Check | Default mode (`sandbox_asset()`) | Dedicated mode (`asset()`) |
| --- | --- | --- |
| Credential | The launch URL itself. The key is a capability, and nginx's `location ~ ^/(?:_activity/\|_stellarr/sdk/)` removes cookies. Anyone holding the URL can read while the checks below hold. | A one-time ticket, then a partitioned `__Host-stellarr-act-…` cookie whose value is per launch. |
| Lease | Touched within 60 s (`LEASE_LIFETIME`), kept alive by the SDK or by the parent's `available()` heartbeat. | Same. |
| Seat | `seated()`: a voice connection in the channel, or the account itself for a personal room. | Same. |
| Account | `verify_asset_session()`: the account session that launched is still signed in at its current version. | Same. |
| Installation | `read_asset()` requires `ActivityInstalls.Enabled = 1`. | Same. |

Access ends when the player leaves or the host ends the session (`depart()`), within 60 s of the heartbeat stopping, when the player leaves the voice channel, at once on Disable or Uninstall (`manage()` → `Sessions::remove()`), and at sign-out. Because files are `no-store`, nothing stays on the device after the frame closes, apart from whatever an activity writes into its own storage in the dedicated mode.

### 4.2 What option A would expose

- **To whom:** anyone on the network who can reach the instance, with no account, seat or lease. Anyone can compute the hashes of a public GitHub release from its ZIP. That lets a stranger check which activities an instance has installed and use the instance as a free download mirror.
- **For how long:** until the route stops serving the hash. Unchanged files keep their hash across Updates, so the files are never revoked short of Uninstall, unless every request also checks `Enabled`.
- **On devices:** copies sit in the HTTP cache, where the shell cannot list or remove them one at a time.

### 4.3 What option B keeps on a device (*Implemented in stage 1*)

Server access stays as in §4.1, provided the bridge follows the rules below. The shell downloads through the same checks; what changes is retention.

**The bridge is a new trust boundary.** The shell builds a request on the instance origin from a path sent by an untrusted frame, then returns the body to that frame. A path that escaped `/_activity/{key}/` would become a request to `/api/…` made by the signed-in shell. The host therefore:

1. Fetches only a path that appears verbatim in the release's file index (§5.5 server step 2). The manifest's path rules already refuse `.` segments, `%`, `?`, `#` and `\`. *(Stage 1 correction: a release's path rules refuse dot-led segments and `\`, but not `%`, `?`, `#` or `:`, and the author writes the index as well as the frame; `%2e%2e/` resolves as `../`. So the bridge refuses those characters itself, in the frame and in the page (`assetPath()` in `sdk/media.js`), escapes every segment, and compares the resolved URL with the base.)*
2. Resolves the URL against the launch's base and refuses it unless it still starts with that base.
3. Fetches with `credentials: "omit"`, `redirect: "error"` and `cache: "no-store"`.
4. Never lets the frame name an installation, a digest or a hash.

| Event | Server | Device copy under B |
| --- | --- | --- |
| Session ends | Access ends. | **Kept.** That is the point. |
| Update | New sessions get the new digest; running sessions keep theirs (`pinned_digest()`). | Stage 1 deletes the old release's entries at the next clean-up. Stage 2 keeps files whose hash did not change and deletes the rest. Files a running session still uses are kept until it ends. |
| Disable | Sessions end and files answer 403. | Deleted at the next clean-up (§7 Q2). |
| Uninstall | Files deleted. | Deleted at the next clean-up. |
| Sign-out: `logout()`, and `endSession()` in the ended-elsewhere effect of `SessionProvider.tsx` | Session revoked. | **The whole store is deleted**, alongside the message store, translations and keys. |
| A different account signs in on the same browser profile | — | The store carries the owner's account id; on a mismatch it is wiped before any use. |
| The person never comes back (removed, banned or lost device) | — | **Stays** until the browser evicts it, the user clears site data, or the bucket expires (Chrome, documented). Stellarr cannot reach it. |
| Eviction or "clear site data" | — | Gone. The next `get()` downloads again. A Blob nobody has read yet can throw `NotReadableError` (M11); `get()` retries once. |

The shell cleans up when it learns what is installed: after the activity list, and at launch. The list in `available()` covers only enabled activities of the current launch mode, so it needs a field of its own: `installed: [{ install, digest }]` for every enabled installation. A device that never asks again cleans nothing.

| Who can read the device copy | Who cannot |
| --- | --- |
| The Stellarr web client on the instance origin; anyone with access to the browser profile on disk (protected only by the operating system's disk encryption). | Other sites. Other activities: the bridge serves only paths of the frame's own release, and the frame never names an installation or a hash. |

**No sharing between installations.** Entries are keyed per installation (`{install}/{digest}/{path}`, then `{install}/{sha256}`), even when two activities ship an identical file. Otherwise one activity could ship a copy of another's file and learn from `status()`, or from how fast `get()` returns, whether the player has played the other.

This gives no new ability to a determined player, who can already save every file during a session through DevTools. It changes what an ordinary device keeps afterwards: a shared computer, a lost laptop, a former member.

### 4.4 Private sources (*Implemented*)

Cockpit installs public GitHub releases (`releases.rs` `source()` accepts `https://github.com/{owner}/{repo}` and nothing else) and packages the owner sends as a file (`from_file.rs`), which is how an activity from a private repository arrives. Live previews (`stellarr dev --instance`) are served by `sdk/dev/instance.js`, not from `ActivityFiles`. A copy on a device outlives the person's membership. So there is a per-installation Cockpit switch, **Keep files on players' devices**, on by default for a repository and off for a file. When it is off, a launch says `keepFiles: false` and the shell stores nothing, and the activity list leaves the installation out of `installed`, so devices delete the copies they have.

### 4.5 Quotas and eviction

- Chrome reports 10 GiB to scripts and enforces 60 % of the disk (M12). Best-effort storage is evicted one origin at a time under pressure. Everything in the instance origin's default bucket would go together: the message store, the translation cache and the service worker's copy of the shell.
- Users of the installed app are likely to have `persist()` granted (M12). Their default bucket is then never evicted, so the shell must enforce its own budget (§5.3).
- Proposed: on Chrome, a bucket named `stellarr-activity-assets` with `persisted: false`, `durability: "relaxed"` and an expiry moved forward on use. Buckets are evicted on their own; that is documented, not measured. Never call `persist()` for assets.
- Firefox and Safari have no Storage Buckets, so they use a named cache in the default bucket. WebKit deletes script-written storage of sites unused for 7 days of browsing (documented, not measured).
- A quota error is not a failure: `cache.put()` fails whole (M12), the file is delivered uncached, and `status()` reports `cached: false`.

### 4.6 Integrity

- `ActivityFiles` stores only `(Install, Digest, Path, Content)`. `Digest` is the SHA-256 of the release ZIP, which `releases.rs` verifies at install. **A first version can key on (release digest, path):** stored bytes never change under a digest, because an Update inserts a new one, so the pair is immutable. Stage 1 checks only the byte length.
- A **per-file SHA-256**, computed at install and backfilled at start, adds three things:
  - Keys that survive Updates, so only changed files download again.
  - A check after each write (M10: 31–66 ms per 64 MiB, reading the stored Blob back once).
  - Detection of truncated entries.
- Hashes could also let activities share identical files; this design deliberately does not (§4.3).
- It does not protect against a malicious server, because the hash comes from that same server.
- A streamed first download reaches the frame before any check is possible (M8). The shell checks after writing; on a mismatch it deletes the entry and errors the stream with `integrity`. `get()` delivers only checked files.

---

## 5. Recommended design (*Proposed*; stage 1 *Implemented*)

### 5.1 SDK surface

```ts
const session = await connect({ initialState: {} });
const { assets } = session;

// A Blob typed by file extension, from the device when cached.
const world = await assets.get("packs/world.bin", {
  onProgress: ({ loaded, total }) => { bar.value = loaded / total; },
});

// A blob: URL for <img>, <audio>, <video>, Worker or createImageBitmap.
const theme = await assets.url("audio/theme.ogg");
music.src = theme.url; // call theme.release() when done

// Downloads into the device only; no bytes enter the frame.
await assets.preload(["packs/world.bin", "packs/textures.bin"], { onProgress });

const { supported, files, cachedBytes, totalBytes } = await assets.status();
```

| Member | Returns | Notes |
| --- | --- | --- |
| `get(path, { signal?, onProgress? })` | `Promise<Blob>` | `path` is package-relative, with the manifest's path rules. Concurrent calls for one file share one download. |
| `url(path, options?)` | `Promise<{ url, type, size, release() }>` | Closing the session revokes the URLs. `fetch(url)` works only once `blob:` is in `connect-src` (§7 Q4). |
| `preload(paths, { signal?, onProgress? })` | `Promise<AssetStatus>` | For loading screens; keeps frame memory free (M6). |
| `status(paths?)` | `Promise<AssetStatus>` | `{ supported, persistent, files: [{ path, bytes, cached }], cachedBytes, totalBytes }`. No quota figures. |
| `stream(path, options?)` | `Promise<ReadableStream<Uint8Array>>` | Stage 3. Streams the first download while it is stored (M8). Where the browser cannot transfer a `ReadableStream` through `postMessage` (the host tries, then falls back), the host stores the file first and the SDK returns `blob.stream()`. |
| Progress | `{ loaded, total, files: { done, total } }` | At most every 50 ms. |

Code and pages still load from relative URLs, because blob scripts are blocked (M7). `assets` is for data: meshes, textures, audio, WASM, level packs.

**Detection on older instances** (*Implemented in stage 1*). The shell sets `assets: true` in its `open` reply, as it does for `shell`, and the SDK then adds `"assets"` to `capabilities`.

- **Stage 1 in the dedicated mode:** the shell does not announce `assets` there until stage 2, so the SDK takes the fallback below.
- **Host without the feature, SDK that knows it:** `get()` falls back to `fetch(new URL(path, document.baseURI))`. `status()` answers `supported: false` with every file `cached: false`, and `preload()` resolves without caching. An author can call `assets` everywhere.
- **SDK too old to know it** (the instance's own `/_stellarr/sdk/v1.js`, or an older bundled `@stellarr/sdk`): there is no `session.assets`. Test `"assets" in session`.

**Simulator** (*Implemented in stage 1*, with two differences: the store is keyed by a digest of every file's SHA-256, so an edit is an Update and downloads the whole folder again, as stage 1 does on an instance; and `--dedicated-origin` keeps nothing, as an instance's dedicated mode does until stage 2). `stellarr dev` binds the same host code in `sdk/host/local.js`.

- **Files:** served from the local folder through the simulator's `/_activity/<key>/` route, which shares the parent page's origin after the simulator-parity work.
- **Store:** the simulator page's Cache Storage, keyed by path plus a SHA-256 that the dev server computes, so an edit replaces the entry.
- **Controls:** **Assets** in the **Data** panel of the simulator's tools (the menu behind the Stellarr pill, *since `0.6.3`*) offers **Cached**, **Cold every launch** and **Slow network** (4 MiB/s), so authors can test their progress UI.
- **Modes:** `--dedicated-origin` behaves the same, because the bridge does not depend on the mode.
- **Live previews:** `--instance` previews keep their 16 MiB limit.

### 5.2 Bridge (*Implemented in stage 1*)

The bridge follows `media.gifs`:

- **Frame side:** requests travel on the media port (`stellarr:media:v1`), never on the room transport, whose calls time out after 12 s.
- **Parent side:** `bindMediaHost()` checks each path against the release's file index under the rules in §4.3, enforces the limits and calls an `assets` adapter.
- **Web client:** that adapter is `createActivityAssets()` in the web client, and the simulator has its own.
- **Payload:** replies carry a `Blob` (M5, M6), never a transferred `ArrayBuffer`.

### 5.3 Limits (*Implemented in stage 1*, the budget per release used longest ago rather than per file)

| Limit | Value | When exceeded |
| --- | ---: | --- |
| Files reachable | The frame's own release (`≤ 8,192` files, [instance limit](../install/configuration.md) at installation, 256 MiB by default) | `notFound` |
| Requests in flight / waiting, per frame | `4` · `64` | Extra requests wait; past `64`, `rateLimited` |
| Stall | `30 s` without bytes | `failed` |
| Device budget, all activities, per browser profile | `2 GiB` (§7 Q3) | Least recently used files go first. A file larger than the budget is delivered uncached. |
| Idle expiry | `30` days since last use | Deleted at the next clean-up |
| Releases kept per activity | The current one, plus any release a running session uses | Deleted at the next clean-up |

### 5.4 Error codes (*Implemented in stage 1*; `integrity` reserved)

Every rejection carries `error.code`:

| `error.code` | Meaning | What to show |
| --- | --- | --- |
| `notFound` | The release has no such file. | Nothing: fix the path. |
| `unavailable` | No open session: it closed, or the activity runs outside Stellarr. | Reconnect. |
| `ended` | The launch's lease ended (`403` / `410`): the player left, the host ended the session, or the owner disabled the activity. | Stop loading. |
| `rateLimited` | More than `64` requests waiting in this frame. | Wait for earlier requests. |
| `aborted` | The caller's `signal` aborted. | Nothing. |
| `integrity` | The bytes did not match the release's hash, twice (stage 2). | Offer to try again later. |
| `failed` | Network or storage failure after retries. | Offer to try again. |

A full device is not an error: the file arrives uncached.

### 5.5 Changes by component

Server (`api/crates/server/src/activities/`):

1. `live.rs` `launch()`: add `digest` to the response. Add `installed: [{ install, digest }]` to the `available()` response, for clean-up.
2. **Stage 1, file index** (*Implemented*; it answers `{ digest, files: [{ path, bytes }] }`): `GET /api/activities/{channel}/files/{install}` returns `[{ path, bytes }]` for the launch's release. It is checked by session cookie plus the lease token in an `X-Stellarr-Access` header, applies the checks of `sandbox_asset()` and `verify_asset_session()`, and sends `Cache-Control: private, no-store`. The bytes come from `length(Content)`, with no new column. The index gives `status()` its totals and lets the host refuse unknown paths without a download.
3. **Stage 1, file bytes:** the shell downloads from `/_activity/{key}/{path}` on its own origin, under the rules in §4.3. That route already applies §4.1's checks, nginx strips cookies, and `sandbox_asset()` does not look at `Origin`; this is read from source, not tested against an instance. It works in the default mode only, because `sandbox_asset()` refuses requests when `activity_domain` is set.
4. **Stage 2:** the index adds `sha256`, and `GET /api/activities/{channel}/files/{install}/{sha256}` serves one file in both modes, with the same checks as the index and ranges.
5. `schema.sql` and `database/schema.rs`: `ActivityFiles` gains `Sha256` (stage 2). `resolve()` in `mod.rs` fills it at install, and existing rows are backfilled at start.
6. `frame.rs` (`opaque_headers()`, `dedicated_headers()`) and `sdk/host/frame.js`: add `blob:` to `connect-src` if §7 Q4 is accepted.
7. **Stage 4:** content-addressed files outside SQLite with streamed responses, excluded from backups and fetched again from the release source on restore. Then larger packs (§5 question 2).

Web client (`web/src/stellarr/`):

1. New `lib/activities/assets.ts`. It holds:
   - The store: a bucket, or a named cache where buckets are missing.
   - The downloader, with progress and `tee()`, and shared downloads.
   - Clean-up against `installed`, the budget, the account tag and `wipeActivityAssets()`.
2. `containers/ActivityFrame.tsx`: pass `assets: createActivityAssets({ install, digest, files, access })` to `bindMediaHost()` beside `gifs`, and set `value.assets = true` in the `open` reply.
3. `lib/activities/api.ts`: add the new launch and list fields.
4. `state/SessionProvider.tsx`: call `wipeActivityAssets()` in `logout()` and in `endSession()`.
5. `public/stellarr-worker.js`: no change.

SDK (`sdk/`):

1. `media.js`: the `assets` object and its operations on the media port, with the `fetch()` fallback.
2. `client.js`: `session.assets`, and `"assets"` in `capabilities`.
3. `host/media-host.js`: path checks, per-frame limits, the adapter call and Blob replies.
4. `host/local.js`, `dev/local.js`: the simulator adapter, its **Assets** choice and the hashed file index.
5. `client.d.ts`, `media.d.ts`: `AssetError`, `AssetErrorCode`, `AssetProgress`, `AssetStatus`, `AssetUrl`.
6. Documentation once this is built: a §3 row and §4 limits in `CONTRACT.md` with §5 question 2 closed, `docs/sdk/api-reference.md`, and the `docs/README.md` table.

---

## 6. Implementation plan

| Stage | Scope | Tests |
| --- | --- | --- |
| **1. Default mode, keyed by digest and path** (*Implemented* in `0.6.0`) | `digest` in launch, `installed` in list; file index route (`path`, `bytes`); `assets.ts` store and adapter with the bridge rules; `get` / `url` / `preload` / `status`; capability and fallback; sign-out wipe; clean-up on Disable, Uninstall and Update; simulator parity. | `sdk/test`: path checks, including paths that try to leave the launch base and paths missing from the index; limits; `notFound`; fallback without the capability; Blob replies. Web (Vitest): store and fetch; clean-up when the list drops an installation or changes its digest; wipe on both sign-out paths; wipe on account mismatch. `tests/api/activities.rs`: `digest` and `installed` in the responses; the index answers 403 without a lease, a seat or a signed-in session, and after Disable. Browser test against a real instance: a second launch makes no request for a 64 MiB file; Disable, then the list, purges it; sign-out purges everything. |
| **2. Per-file hashes, both modes, integrity** | `Sha256` column with backfill; `sha256` in the index; file route by hash; keys by installation and hash; check after write; dedicated mode through the bridge. | Server: the file route answers 403 without a lease, seat or signed-in session, after Disable and after leaving; ranges. Web: an Update that changes one of three files downloads only that one; an identical file shipped by two installations is stored twice and reported per installation; a corrupted entry is found and fetched again; a dedicated-origin frame gets its files through the bridge. |
| **3. Streaming, buckets, budget, Cockpit switch** (the switch and the budget are *Implemented*) | `assets.stream()` over `tee()`; Storage Bucket with expiry; 2 GiB LRU budget; **Keep files on players' devices**. | On a throttled server, the first byte arrives before the last. A frame removed mid-download still leaves a complete entry (M8). Quota forced low: the file arrives uncached. LRU order is right. With the switch off, nothing is written. |
| **4. Packs outside SQLite** | Files outside SQLite, streamed responses, backup exclusion with re-fetch on restore, higher limits. | A restore from a backup without packs fetches them again. Server memory per request stays bounded. |

---

## 7. Owner decisions

The owner accepted the recommendations for Q1–Q8 on 2026-11-30, together with two rules from §4: device copies are purged on sign-out, account change, Disable, Uninstall and Update, and files are never shared between installations. These are now **Decided**. Q9 stays **Open** until stage 4 is designed.

| # | Question | Decision (Q9: recommendation) |
| --- | --- | --- |
| Q1 | May players' devices keep an activity's files after the session by default? | Yes for public sources, behind a per-installation switch, off by default for private sources, which are packages installed from a file. |
| Q2 | Should Disable delete device copies, as Uninstall does? | Yes. An activity disabled over its content should not stay on devices, and downloading again after Enable is cheap. |
| Q3 | What device budget? | `2 GiB` across all activities per browser profile, least recently used first, plus `30` days idle expiry. |
| Q4 | Add `blob:` to the frame's `connect-src`? | Yes. A frame can only make blob URLs from bytes it already holds, so it opens no way out, and loaders that `fetch(url)` then work with `assets.url()`. |
| Q5 | Should the shell ask for persistent storage for assets? | No. Keep them in a non-persistent bucket the browser may evict. |
| Q6 | Offer option A to dedicated-origin instances? | No. B covers them with one lifecycle. |
| Q7 | Should `assets` need a manifest permission? | No: these are the activity's own files. Cockpit's install and update review states how much each player's device may keep (the release size). |
| Q8 | Ship stage 1 keyed by digest and path, before per-file hashes? | Yes. The key is immutable; hashes only make Updates cheaper. |
| Q9 | Exclude packs from backups once they leave SQLite? | Yes. Keep their hashes and source, and fetch them again on restore. |

---

## 8. Not verified

- **Safari and Firefox:** not tested. Everything said about them, including Storage Buckets, WebKit's 7-day rule and whether a `ReadableStream` can be transferred (stage 3 falls back to a stored Blob where it cannot), is documented behaviour.
- **Other Chrome builds:** not headed Chrome, nor Chrome on Windows, Android or iOS.
- **Real conditions:** not eviction under real disk pressure (`Storage.clearDataForOrigin` stood in for it), nor independent eviction and expiry of buckets, nor real network latency (localhost, plus one run throttled to 32 MiB/s).
- **A real instance:** the shell downloading through `/_activity/{key}/` (§5.5 server step 3) is read from source. The `Clear-Site-Data` purge in M14 used a harness route.
- **Private windows:** off-the-record only showed that 64 MiB fits.
