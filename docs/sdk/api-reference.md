# API and CLI reference

Complete technical reference for `@stellarr/sdk` (`0.5.0`), `/_stellarr/sdk/v1.js`, `stellarr.json`, and the `stellarr` CLI.

---

## Entry points

```ts
// With a bundler (Vite, Rollup, esbuild):
import { connect, detectDevice } from "@stellarr/sdk";

// Without a bundler (served automatically on the activity origin):
import { connect, detectDevice } from "/_stellarr/sdk/v1.js";
```

| Function | Signature | Description |
| --- | --- | --- |
| `connect<S>` | `connect<S extends ActivityState>(options?: { initialState?: S }): Promise<DevSession<S>>` | Connects the activity iframe to the surrounding Stellarr host (or `stellarr dev` shell). Initializes room state to `initialState` (`{}` default) once if the room is new. Throws if opened outside Stellarr / `stellarr dev` or if the handshake times out (`12 s`). |
| `detectDevice` | `detectDevice(): "desktop" \| "tablet" \| "phone"` | Classifies the physical device from primary pointer precision and `window.screen` dimensions (`desktop` = fine pointer; `tablet` = coarse pointer with `min(width, height) ≥ 600`; `phone` = smaller coarse touchscreen). |

---

## `DevSession<S>` interface

### Properties and lifecycle

| Member | Type | Description |
| --- | --- | --- |
| `context` | `ActivityContext` | `{ standalone, launchMode, sessionId, me, place, locale, device }`. `place` is `{ id: string }` in `"voice"` mode and `null` in `"personal"` mode; `standalone` is `true` in `stellarr dev` and `false` on a Stellarr instance. |
| `limits` | `ActivityLimits` | Active room limits (`stateBytes`, `messageBytes`, `writesPerSecond`, `messagesPerSecond`, `graceSeconds`, `emptySeconds`, `maxParticipants`). |
| `capabilities` | `ActivityCapability[]` | Supported host features (e.g. `"context"`, `"state"`, `"theme"`, `"participants"`, `"messages"`, `"clock"`, `"seats"`, `"progress"`, plus `"host"`, `"commands"`, `"assignments"` when `authority === "host"`, `"shell.dock"` where the page draws a dock, `"assets"` where the page keeps the release's files on the device, and granted `permissions`). A granted `"input.pointerLock"`, `"clipboard.write"` or `"display.wakeLock"` means the frame may call `requestPointerLock()`, `navigator.clipboard.writeText()` / `write()` or `navigator.wakeLock.request("screen")` (the first two in a click). |
| `now()` | `() => number` | Estimated server timestamp in milliseconds (continuously RTT-compensated). |
| `close()` | `() => Promise<void>` | Leaves the session immediately, disposes active media handles/mounts, and sets `connection` to `"closed"`. |

### Observables (`Observable<T>`)

Every `Observable<T>` provides `get(): T` (returns a `structuredClone` snapshot) and `subscribe(listener: (value: T) => void): () => void` (invokes `listener` synchronously on registration with the current value, then whenever the value changes).

| Observable | Value type | Description |
| --- | --- | --- |
| `connection` | `"connected" \| "reconnecting" \| "closed"` | Transport state (`401`/`403`/`404`/`410` transitions permanently to `"closed"`). |
| `theme` | `ActivityTheme` | `{ mode: "light" \| "dark", colors: { background, surface, text, muted, accent, border } }`. |
| `locale` | `string` | Active Stellarr UI locale (`"en"`, `"pl"`, or browser BCP 47 tag in local preview). |
| `device` | `DeviceClass` | `"desktop" \| "tablet" \| "phone"`. |
| `participants` | `Participant[]` | Ordered roster: `{ id, name, username?, avatar: string \| null, connected }`. |
| `seats` | `Observable<string[]> & { claim(): Promise<void>; release(): Promise<void> }` | IDs of seated players (`claim()` takes a free seat or rejects `409`; `release()` steps down to spectator and clears the caller's secret assignment). |
| `host` | `Observable<string \| null> & { transfer(id: string): Promise<void> }` | Current host ID (`null` under `"shared"` authority). `transfer(id)` hands host control to another connected seated player. |
| `assignments` | `Observable<JsonValue> & { checkpoint(): Promise<{ revision: number; state: S; assignments: Record<string, JsonValue> }> }` | The player sees their own assignment (`null` if none or spectator). The current host can read every assignment through `checkpoint()`, including after a host transfer. |

### State, commands, messages, and progress

| API | Signature | Behavior |
| --- | --- | --- |
| `state.get` | `() => S` | Deep-cloned latest confirmed room state. |
| `state.subscribe` | `(listener: (state: S, revision: number) => void) => Unsubscribe` | Fires immediately, then in strictly increasing `revision` order. |
| `state.set` *(patch)* | `(patch: Partial<S>) => Promise<number>` | Replaces specified top-level keys and resolves to the new `revision` (requires a seat, and host role if `authority === "host"`). |
| `state.set` *(fn)* | `(change: (current: S) => Partial<S> \| void) => Promise<number \| undefined>` | Pure optimistic transaction: retries automatically on revision conflict; returning `undefined` cancels without writing. |
| `commands.handle` | `(kind: string, handler: (data, meta: { id, from }, state: S, priv: { assignments }) => CommandDecision<S> \| void \| Promise<...>) => Unsubscribe` | Registers a host command processor returning `{ patch?, result?, assignments? }` (`assignments[id] = null` deletes a secret). Throwing rejects the caller's `submit()` with `error.message` (`≤ 512` chars). |
| `commands.submit` | `(kind: string, data: JsonValue, options?: { id?: string }) => Promise<JsonValue \| undefined>` | Submits a command from a seated player (`authority: "host"`). Syncs local `state` to the decided revision before resolving. Passing `options.id` (`1–128` chars) makes retries idempotent. |
| `send` | `(kind: string, data: JsonValue \| ArrayBuffer \| ArrayBufferView, options?: { to?: string; latest?: boolean }) => boolean` | Queues a transient message (`kind` `1–128` chars; `32`-slot outbox). Returns `false` if disconnected, full, or `> messageBytes`. |
| `on` | `(kind: string, listener: (data: JsonValue \| Uint8Array, meta: { from: string }) => void) => Unsubscribe` | Subscribes to transient messages of `kind` (binary payloads arrive as `Uint8Array`). |
| `progress.load` | `() => Promise<{ revision: number; data: ActivityState \| null }>` | Loads the signed-in account's private save (`{ revision: 0, data: null }` before first save). |
| `progress.save` | `(data: ActivityState, expectedRevision: number) => Promise<number>` | Atomically replaces the account's save (`≤ 64 KiB` JSON object) when `expectedRevision` matches, returning the new revision (`409` on conflict). |

### Media (`session.media`)

| API | Signature | Requires permission / host |
| --- | --- | --- |
| `media.volume` | `{ get(): number; subscribe(fn: (v: number) => void): () => void }` | None (`0..1` float) |
| `media.embed.mount` | `(url: string, element: Element, options?: EmbedOptions) => EmbedHandle` | HTTPS embed URL on a host in `connects`. |
| `media.microphoneLevel.open` | `() => Promise<DeviceHandle & { subscribe(fn: (level: number) => void): () => void }>` | `"media.microphoneLevel"` (`60 s` prompt timeout) |
| `media.cameraTile.open` | `() => Promise<DeviceHandle>` | `"media.cameraTile"` (`60 s` prompt timeout) |
| `media.cameraTile.mount` | `(participantId: string, element: Element) => CameraTileMount` | `"media.cameraTile"` |
| `media.gifs.search` | `(query?: string, options?: { offset?: number; limit?: number }) => Promise<GifPage>` | `"media.gifs"` (`30 s` timeout; `limit` `1–24`, default `12`) |
| `media.gifs.load` | `(id: string, size?: "preview" \| "full") => Promise<GifImage>` | `"media.gifs"` (`60 s` timeout; `"preview"` default) |

`GifPage` is `{ items: GifItem[]; offset: number; total: number }`, with `GifItem` = `{ id, alt?, width, height }`; an empty query lists trending GIFs. `GifImage` is `{ url, type, width, height, alt?, release() }`: `url` is a `blob:` URL the SDK makes inside the frame from bytes the host sends, `type` is `image/gif` or `image/webp` (`image/svg+xml` in `stellarr dev`), and `release()` revokes the URL (closing the session revokes the rest). The frame never contacts GIPHY. Rejections are `GifError`s whose `code` is `"permission"`, `"unavailable"` (no GIFs on the instance), `"declined"` (the player turned GIPHY off), `"rateLimited"`, `"notFound"` or `"failed"`. The `GifError`, `GifErrorCode`, `GifImage`, `GifItem` and `GifPage` types are exported from `@stellarr/sdk`. The GIF search section of [Media, manifest, and publishing](media-and-publishing.md) has the limits and an example.

`EmbedOptions` accepts `title?: string`, `onLoad?(): void`, and `onMessage?(data: unknown): void`. `EmbedHandle` provides `setVisible(visible: boolean)`, `postMessage(data: unknown)`, and `destroy()`. `onMessage` receives messages from the mounted provider window and origin. `CameraTileMount` is callable to unmount the tile and has a `setVisible(visible: boolean)` method. Both visibility controls apply to the local viewer.

`DeviceHandle` exposes `stop(): void` and `onEnded(listener: (reason: string) => void): () => void`.

### Files of the release (`session.assets`)

*Implemented after `0.5.0`, unreleased.* The activity's own files by package-relative path, for data that is large or used again: meshes, textures, audio, WASM, level packs. Where `capabilities` includes `"assets"`, Stellarr's page keeps them in its own storage on the player's device between sessions and hands each to the frame as a `Blob`; the frame never names an installation, a release or a URL, and the page fetches only files of the frame's own release. Anywhere else (`--dedicated-origin`, the paired preview, older instances) the same calls fetch the file from the package each time and keep nothing. Code and pages still load from relative URLs: scripts made from `blob:` URLs are refused by the frame's `script-src`.

| API | Signature | Behavior |
| --- | --- | --- |
| `assets.get` | `(path: string, options?: AssetOptions) => Promise<Blob>` | The file, typed by its extension, from the device when kept. Concurrent calls for one file share one download. |
| `assets.url` | `(path: string, options?: AssetOptions) => Promise<AssetUrl>` | `{ url, type, size, release() }`: a `blob:` URL made in the frame, for `<img>`, `<audio>`, `<video>`, a `Worker`, `createImageBitmap` or `fetch(url)` (`blob:` is in the frame's `connect-src`). `release()` revokes it; closing the session revokes the rest. |
| `assets.preload` | `(paths: string[], options?: AssetOptions) => Promise<AssetStatus>` | Puts the files on the device without bringing their bytes into the frame, for a loading screen. Resolves at once, keeping nothing, where the host keeps no files. |
| `assets.status` | `(paths?: string[]) => Promise<AssetStatus>` | `{ supported, persistent, files: [{ path, bytes, cached }], cachedBytes, totalBytes }`, for the whole release without `paths`. Where the host keeps no files: `supported: false`, `bytes` and `totalBytes` `null`, nothing cached. |

`AssetOptions` is `{ signal?: AbortSignal; onProgress?(progress: AssetProgress): void }`, and `AssetProgress` is `{ loaded, total, files: { done, total } }` in bytes, at most every `50 ms` and once at the end. A path follows the release's own names (`"packs/world.bin"`, no leading `/` or `./`) and is refused with `notFound` when it has `%`, `?`, `#`, `:`, `\`, a control character, an empty segment, a name starting with a dot, a `_stellarr` or `node_modules` segment, or more than `512` bytes, or when the release has no such file. Rejections are `AssetError`s whose `code` is one of:

| `error.code` | Meaning |
| --- | --- |
| `notFound` | The release has no such file, or the path breaks the rules above. |
| `unavailable` | No open session: it closed, or the activity runs outside Stellarr. |
| `ended` | The launch's lease ended (`403`/`410`): the player left, the host ended the session, or the owner disabled the activity. |
| `rateLimited` | More than `64` requests waiting in this frame. |
| `aborted` | The caller's `signal` aborted. |
| `integrity` | Reserved for per-file hashes (a later release). |
| `failed` | Network or storage failure: a stall of `30 s`, a file whose length differs from the release's index, or a second network error. |

A full device is not an error: the file arrives without being kept, and `status()` says `cached: false`. Copies are deleted when the player signs out, when another account signs in on the same browser profile, when the owner disables, uninstalls or updates the activity (once the player's Stellarr page next lists activities), after `30` days unused, and least recently used first beyond `2 GiB` for all activities together. Different installations never share a copy. `AssetError`, `AssetErrorCode`, `AssetFile`, `AssetOptions`, `AssetProgress`, `AssetStatus`, `AssetUrl` and `ActivityAssets` are exported from `@stellarr/sdk`. An SDK from before this API has no `session.assets`: test `"assets" in session`.

```ts
const { assets } = session;
await assets.preload(["packs/world.bin", "audio/theme.ogg"], {
  onProgress: ({ loaded, total }) => { bar.value = loaded / total; },
});
const world = await assets.get("packs/world.bin");      // a Blob
const theme = await assets.url("audio/theme.ogg");      // a blob: URL
music.src = theme.url;
const mesh = await loader.loadAsync((await assets.url("models/ship.glb")).url); // loaders that fetch(url) work
```

The design and its later stages (per-file hashes, the dedicated origin, streaming) are in [Large activity assets](large-assets.md).

### The page around the activity (`session.shell`)

In full screen Stellarr keeps a small dock at the bottom edge: it shows for a moment on the way in, comes up when the pointer reaches the edge, and drops when the pointer leaves it. A game that uses that edge itself (edge scrolling, a bottom HUD) can hold it.

| API | Signature | Behavior |
| --- | --- | --- |
| `shell.dock` | `Observable<DockState>` | `{ fullscreen, visible, held, height }`: whether the activity has the screen, whether the dock is showing, whether a hold is in force, and the CSS pixels the visible dock takes from the bottom of the frame (`0` while hidden). |
| `shell.dock.hold` | `() => { release(): void }` | While full screen, the edge no longer brings the dock up and it does not show on the way in. Holds count; the last `release()` ends it, and it also ends when the frame reloads or reconnects. The player keeps a small handle at the bottom edge, the keyboard and Esc, and may refuse holds altogether in the activity's settings. |
| `shell.dock.peek` | `() => void` | Shows the dock for about 2.5 s, for example after a round. At most once every 10 s. |

Where the page draws no dock (`stellarr dev`, older instances) `capabilities` lacks `"shell.dock"`, the dock stays `{ fullscreen: false, visible: false, held: false, height: 0 }` and `hold()` and `peek()` do nothing.

```ts
const round = session.shell.dock.hold();
session.shell.dock.subscribe(({ visible, height }) => {
  hud.style.bottom = visible ? `${height}px` : "0";
});
// When the round is over:
round.release();
session.shell.dock.peek();
```

---

## CLI reference (`stellarr`)

```sh
# Local multi-tab simulator (default port 4174, --port 0 for ephemeral port)
stellarr dev [--dir <folder>] [--port <port>] [--mode voice|personal] [--dedicated-origin]

# Live instance voice-channel preview (Cockpit pairing code)
stellarr dev [--dir <folder>] --instance <origin> [--pair | --stop <tester-invite>]

# Validate published manifest, artwork magic bytes, and asset limits
stellarr validate [--dir <folder>]

# Build deterministic release ZIP(s) + stellarr-release.json (default --out .stellarr-release)
stellarr pack [--dir <folder> ...] [--out <release-folder>]
```

- `stellarr pack` accepts `1` to `64` `--dir` flags when packaging multiple activities into one release index (requires `zip` on Linux/macOS or PowerShell on Windows).
- Automation can pipe a single-line pairing code into `stellarr dev --instance <origin> --pair`.
- `stellarr dev` frames the activity as a default instance does: under `/_activity/<key>/` on the simulator's own address, with an opaque origin, the instance's `sandbox`, `allow`, CSP and headers, and a console notice that browser storage is unavailable there. `--dedicated-origin` frames it on `game-<hash>.localhost` instead, as an instance with `STELLARR_ACTIVITY_DOMAIN` does (that variant does not check the instance's per-launch cookie, so a `fetch` with `credentials: "omit"` succeeds there and gets `403` on an instance). `stellarr dev --instance` previews always use a dedicated preview origin.
- `stellarr validate`, `stellarr pack` and `stellarr dev --instance` print each file or folder they leave out with the reason, and the published files whose extension has no type of its own.

---

## Allowed static files, errors, and limits

### Packaged files, types and ranges (`sdk/dev/files.js`)

Every regular file of the published folder is packaged and served, except dotfiles, `node_modules`, `_stellarr`, `package.json`, `package-lock.json`, `stellarr-release.json`, symbolic links, the `--out` folder, a folder holding a `stellarr-release.json`, and paths over `512` bytes or with `\`, `:` or control characters. `UTF-8` `stellarr.json` and `index.html` are required at the root.

| Category | Extensions (any case) | Served as |
| --- | --- | --- |
| **Documents & code** | `.html`, `.css`, `.js`, `.mjs`, `.json`, `.txt`, `.wasm`, and a root `LICENSE` | `text/html; charset=utf-8`, `text/css`, `text/javascript`, `application/json`, `text/plain`, `application/wasm` |
| **Images** | `.svg`, `.png`, `.jpg`, `.jpeg`, `.webp`, `.gif`, `.ico`, `.avif` | their image types; `icon` (`≤ 512 KiB`) and `cover` (`≤ 2 MiB`) must be PNG/JPEG/WebP |
| **Audio & video** | `.mp3`, `.opus`, `.ogg`, `.wav`, `.mp4`, `.webm` | `audio/mpeg`, `audio/ogg`, `audio/wav`, `video/mp4`, `video/webm` |
| **Fonts & 3D** | `.woff`, `.woff2`, `.ttf`, `.otf`, `.gltf`, `.glb` | `font/*`, `model/gltf+json`, `model/gltf-binary` |
| **Anything else** | `.bin`, `.data`, `.ktx2`, `.gz`, … | `application/octet-stream`; `X-Content-Type-Options: nosniff` keeps it from running as a script, worker or style sheet |

Every file answers a single `Range` with `206 Partial Content` and `Content-Range`, an unsatisfiable one with `416`, and several ranges or an `If-Range` with the whole file. `Accept-Ranges: bytes` is always sent, and the default frame can read `Content-Range` and `Accept-Ranges` across origins. From that frame only `bytes=N-M` and `bytes=N-` avoid a CORS preflight, which the package routes refuse; read the length from `Content-Range` or a `HEAD` request instead of asking for a suffix (`bytes=-N`). Files are served with `Cache-Control: no-store`.

### Error status codes (`error.status`)

| Status | Meaning |
| --- | --- |
| `400` | Invalid JSON object, malformed `id`/`kind`, non-seated assignment target, or writing state directly under `"host"` authority. |
| `403` | Retired frame (`This frame is no longer active.`), spectator attempting a player write (`A playing seat is required.`), or revoked room access. |
| `404` | Session or command not found. |
| `409` | `progress.save` revision conflict, all seats taken on `seats.claim()`, stale host epoch, or duplicate command `id` with mismatched payload. |
| `410` | Session ended (`connection` transitions to `"closed"`). |
| `413` | Payload exceeds `stateBytes` (`256 KiB`), `messageBytes` (`64 KiB`), `progress` (`64 KiB`), preview (`16 MiB`), or release (`256 MiB`). |
| `429` | Rate limit reached (`32` writes/s or `96` msgs/s), room at `maxParticipants` (`128`), or `128` pending undecided host commands. |

*(Transient `5xx` and network errors are retried automatically with `200 ms`–`2,000 ms` exponential backoff by `connect()` operations.)*
