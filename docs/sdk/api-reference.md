# API and CLI reference

Complete technical reference for `@stellarr/sdk` (`0.7.1`), `/_stellarr/sdk/v1.js`, `stellarr.json`, the `stellarr` CLI, and the `@stellarr/sdk/bots` entry point for bot workers.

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
| `capabilities` | `ActivityCapability[]` | Supported host features (e.g. `"context"`, `"state"`, `"theme"`, `"participants"`, `"messages"`, `"clock"`, `"seats"`, `"progress"`, `"storage"` when the manifest's `"storage.shared"` is granted and the host keeps shared storage, plus `"host"`, `"commands"`, `"assignments"` when `authority === "host"`, `"shell.dock"` where the page draws a dock, `"shell.keyboard"` where it offers the keyboard to a release with `"input.keyboardLock"` (*since `0.6.4`*), `"assets"` where the page keeps the release's files on the device, `"storage.files"` where it also carries the bytes of shared files, `"storage.mine"` where it keeps an account's own scope and `"storage.watch"` where `records.watch` hears of other frames' writes, both *since `0.6.2`*, and granted `permissions`). A granted `"input.pointerLock"`, `"clipboard.write"` or `"display.wakeLock"` means the frame may call `requestPointerLock()`, `navigator.clipboard.writeText()` / `write()` or `navigator.wakeLock.request("screen")` (the first two in a click). |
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

`GifPage` is `{ items: GifItem[]; offset: number; total: number }`, with `GifItem` = `{ id, alt?, width, height }`; an empty query lists trending GIFs. `GifImage` is `{ url, type, width, height, alt?, release() }`: `url` is a `blob:` URL the SDK makes inside the frame from bytes the host sends, `type` is `image/gif` or `image/webp` (`image/svg+xml` in `stellarr dev`), and `release()` revokes the URL (closing the session revokes the rest). The frame never contacts a GIF provider: the page answers from the instance's provider, GIPHY or a custom one, without saying which. An `id` is an opaque string of at most 66 characters from `A-Z a-z 0-9 . _ -`. Rejections are `GifError`s whose `code` is `"permission"`, `"unavailable"` (no GIFs on the instance), `"declined"` (GIPHY only: the player turned GIPHY off), `"rateLimited"`, `"notFound"` or `"failed"`. The `GifError`, `GifErrorCode`, `GifImage`, `GifItem` and `GifPage` types are exported from `@stellarr/sdk`. The GIF search section of [Media, manifest, and publishing](media-and-publishing.md) has the limits and an example.

`EmbedOptions` accepts `title?: string`, `onLoad?(): void`, and `onMessage?(data: unknown): void`. `EmbedHandle` provides `setVisible(visible: boolean)`, `postMessage(data: unknown)`, and `destroy()`. `onMessage` receives messages from the mounted provider window and origin. `CameraTileMount` is callable to unmount the tile and has a `setVisible(visible: boolean)` method. Both visibility controls apply to the local viewer.

`DeviceHandle` exposes `stop(): void` and `onEnded(listener: (reason: string) => void): () => void`.

### Files of the release (`session.assets`)

*Since `0.6.0`.* The activity's own files by package-relative path, for data that is large or used again: meshes, textures, audio, WASM, level packs. Where `capabilities` includes `"assets"`, Stellarr's page keeps them in its own storage on the player's device between sessions and hands each to the frame as a `Blob`; the frame never names an installation, a release or a URL, and the page fetches only files of the frame's own release. Anywhere else (`--dedicated-origin`, the paired preview, older instances) the same calls fetch the file from the package each time and keep nothing. Code and pages still load from relative URLs: scripts made from `blob:` URLs are refused by the frame's `script-src`.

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

A full device is not an error: the file arrives without being kept, and `status()` says `cached: false`. Copies are deleted when the player signs out, when another account signs in on the same browser profile, when the owner disables, uninstalls or updates the activity (once the player's Stellarr page next lists activities), after `30` days unused, and least recently used first beyond `2 GiB` for all activities together. Different installations never share a copy. Where the owner keeps an activity's files off players' devices (**Keep files on players' devices** in its **Details**, off at first for an activity installed from a file), `status()` says `persistent: false`, `preload` keeps nothing and `get` downloads the file each time, so hold on to the `Blob` while you need it. `AssetError`, `AssetErrorCode`, `AssetFile`, `AssetOptions`, `AssetProgress`, `AssetStatus`, `AssetUrl` and `ActivityAssets` are exported from `@stellarr/sdk`. An SDK from before this API has no `session.assets`: test `"assets" in session`.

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

### Shared storage (`session.storage`)

*Since `0.6.1`.* Needs `"storage.shared"` in the manifest's `permissions`. `session.storage` is shared by every launch of the activity on the instance; `session.storage.channel` has the same calls for the voice channel or call the session runs in, and is `null` in a solo launch. *Since `0.6.2`*, `session.storage.mine` has the `records` and `files` of the calling account alone, and `records.watch` hears of other frames' writes. The guide, with who may write and what it is not, is in [Rooms, state, and saves](rooms-and-state.md#shared-storage-session-storage).

| API | Signature | Behavior |
| --- | --- | --- |
| `records.get` | `(key: string) => Promise<StoredRecord \| null>` | `{ key, revision, value, author, updatedAt }`; `author` is null once that account is gone. |
| `records.set` *(value)* | `(key: string, value: JsonValue, options?: { expected?: number }) => Promise<number>` | Writes the record (`≤ 64 KiB` JSON) and resolves its new revision. With `expected` it is a compare-and-set (`0`: must not exist), refused with `conflict`. A write replayed after a lost answer succeeds once. |
| `records.set` *(fn)* | `(key: string, change: (current, record) => JsonValue \| undefined) => Promise<number \| undefined>` | Runs `change` on the current value (`undefined` when none) and again on every conflict; returning `undefined` cancels. |
| `records.delete` | `(key: string, options?: { expected?: number }) => Promise<void>` | Deletes it; a missing record is no error. |
| `records.list` | `(options?: { prefix?: string; after?: string \| null; limit?: number }) => Promise<{ items, next }>` | Up to `limit` (`1–100`, default `50`) records in UTF-8 byte order of keys, fewer once a page holds about `1 MiB` of values; each item adds `bytes`. Pass `next` as `after`; `null` at the end. |
| `records.watch` | `(listener: (change: RecordChange) => void, options?: { prefix?: string }) => Unsubscribe` | *Since `0.6.2`.* Hears of the records of this scope under `prefix` that other frames change, wherever they run the activity: `{ key, revision, deleted, author, updatedAt }` without the value, one per key however often it changed; never this frame's own writes. `{ missed: true }` comes first, once the listener is live, and again after the frame was away or more than `64` notices waited: read again what you show. Throws `unavailable` where `capabilities` lacks `"storage.watch"`. |
| `board(name)` | `(name: string) => StoredBoard` | A board named with `1–64` of `a-z`, `0-9`, `.`, `_`, `-`. One entry per account. |
| `board.save` | `(entry: { score: number; data?: JsonValue }, options?: { keep?: "higher" \| "lower"; for?: string }) => Promise<{ saved, score, data, updatedAt }>` | Saves your entry (`data` `≤ 4 KiB`). `keep` keeps the better score atomically; `saved: false` when the old one stayed. `for` is the host's, under host authority. |
| `board.top` | `(options?: { order?: "desc" \| "asc"; limit?: number; offset?: number }) => Promise<{ items, total }>` | Best first (`desc`, the default, puts the highest first); `limit` `1–100`, default `10`. Items are `{ rank, person: { id, name, avatar }, score, data, updatedAt }`; equal scores rank by who got there first. |
| `board.get` | `(person?: string \| null, options?: { order?: "desc" \| "asc" }) => Promise<BoardEntry \| null>` | Your entry, or that person's, with its rank in that order. |
| `board.remove` | `(options?: { for?: string }) => Promise<void>` | Removes your entry, or under host authority anybody's in the session. |
| `files.put` | `(blob: Blob, options?: { name?: string; type?: string; signal?: AbortSignal; onProgress?(p: { loaded, total }): void }) => Promise<StoredFile>` | Keeps a file of up to `16 MiB` and resolves `{ id, name, type, size, author, createdAt }`. `name` (`1–256` bytes) defaults to a `File`'s own name, else `"file"`; `type` defaults to the Blob's media type without parameters, else `application/octet-stream`, and is a label only. |
| `files.get` | `(id: string, options?: { signal?: AbortSignal; onProgress?(p: { loaded, total }): void }) => Promise<Blob>` | The file's bytes as a `Blob` typed as it was kept. |
| `files.url` | `(id: string, options?: { signal?: AbortSignal; onProgress?(p: { loaded, total }): void }) => Promise<{ url, type, size, release() }>` | A `blob:` URL made in the frame. `release()` revokes it; closing the session revokes the rest. |
| `files.info` | `(id: string) => Promise<StoredFile \| null>` | The file's description, or `null`. |
| `files.list` | `(options?: { after?: string \| null; limit?: number }) => Promise<{ items, next }>` | Up to `limit` (`1–100`, default `50`) files in id order. Pass `next` as `after`; `null` at the end. |
| `files.delete` | `(id: string) => Promise<void>` | Deletes it: its author may, whatever their seat, and under host authority the host may delete any file. A missing file is no error. |
| `mine` | `OwnStorage` (`{ records, files }`) | *Since `0.6.2`.* The calling account's own records and files, which nobody else reads, lists or downloads; it writes them whatever its seat and whoever hosts. No boards. Refused with `unavailable` where `capabilities` lacks `"storage.mine"`. |

Rejections are `StorageError`s whose `code` is one of `permission`, `readOnly`, `conflict`, `notFound`, `tooLarge`, `quota`, `rateLimited`, `unavailable`, `aborted` (a file transfer whose `signal` aborted) or `failed`. A key is `1–256` bytes of UTF-8 without control characters or lone surrogates. An activity keeps at most `10,000` records (`32 MiB` of values) and `64` boards of `100,000` entries across both scopes, one channel at most `2,000` records and `16` boards, and each account at most `2,000` records of its own. Files count against `64 MiB` per player and `128 MiB` per channel, and `512 MiB` and `10,000` files for the activity in both scopes; a frame has `4` file transfers under way and `32` waiting, and a player uploads at most `60` files a minute, counted apart from chat uploads. Each player makes at most `16` storage calls a second. The Stellarr page sends and fetches a file's bytes and hands them to the frame, which never knows an address of the instance; where `capabilities` lacks `"storage.files"`, every `files` call is refused with `unavailable`. `StorageError`, `StorageErrorCode`, `StoredRecord`, `StoredRecords`, `StoredBoard`, `BoardEntry`, `BoardPerson`, `StoredFile`, `StoredFiles`, `FileTransferOptions`, `StorageScope`, `SharedStorage`, `OwnStorage` and `RecordChange` are exported from `@stellarr/sdk`.

```ts
const best = session.storage.board("high-score");
await best.save({ score: points }, { keep: "higher" });
const { items } = await best.top({ limit: 5 });
```

### The page around the activity (`session.shell`)

In full screen Stellarr keeps a small dock at the bottom edge: it shows for a moment on the way in, comes up when the pointer reaches the edge, and drops when the pointer leaves it. A game that uses that edge itself (edge scrolling, a bottom HUD) can hold it.

| API | Signature | Behavior |
| --- | --- | --- |
| `shell.dock` | `Observable<DockState>` | `{ fullscreen, visible, held, height }`: whether the activity has the screen, whether the dock is showing, whether a hold is in force, and the CSS pixels the visible dock takes from the bottom of the frame (`0` while hidden). |
| `shell.dock.hold` | `() => { release(): void }` | While full screen, the edge no longer brings the dock up and it does not show on the way in. Holds count; the last `release()` ends it, and it also ends when the frame reloads or reconnects. The player keeps a small handle at the bottom edge, the keyboard and Esc, and may refuse holds altogether in the activity's settings. |
| `shell.dock.peek` | `() => void` | Shows the dock for about 2.5 s, for example after a round. At most once every 10 s. |

| `shell.keyboard` | `Observable<{ locked: boolean }>` | *Since `0.6.4`*, with `input.keyboardLock` in the manifest. `true` while the activity has the screen and the browser gives it every key, Esc and browser shortcuts included. The player then holds Esc to leave full screen. |
| `shell.keyboard.hold` | `() => { release(): void }` | *Since `0.6.4`.* Keeps the keys for the game while it is played, in a window too: browser shortcuts (Ctrl, Alt and Cmd combinations, function keys but F11 and F12) no longer act where the browser lets a page keep them, and the browser asks before the tab closes or reloads. Your `keydown` listeners still hear every key. Holds count, and end when the frame reloads or reconnects. |

Where the page draws no dock (older instances, and `stellarr dev` before `0.6.3`) `capabilities` lacks `"shell.dock"`, the dock stays `{ fullscreen: false, visible: false, held: false, height: 0 }` and `hold()` and `peek()` do nothing. *Since `0.6.3`*, `stellarr dev` draws the dock as Stellarr does, in full screen from its tools' menu.

`"shell.keyboard"` in `capabilities` says the page offers the keyboard. Without it (no `input.keyboardLock`, an older instance or desktop app, or the paired preview) `locked` stays `false` and `hold()` does nothing. The desktop app locks the keyboard in full screen as a browser does; it has no browser shortcuts, so `hold()` changes nothing there. See [the keyboard in games](media-and-publishing.md#the-keyboard-in-a-game).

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

# Check a bot manifest (stellarr.bot.json) and name every fault
stellarr bot validate <file>
```

- `stellarr pack` accepts `1` to `64` `--dir` flags when packaging multiple activities into one release index (requires `zip` on Linux/macOS or PowerShell on Windows).
- Automation can pipe a single-line pairing code into `stellarr dev --instance <origin> --pair`.
- *Since `0.6.3`*, `stellarr dev` puts its tools behind a pill in a corner of the page. They list issues (refused calls, thrown errors, manifest changes), the room and its limits, players (up to four side by side in one tab, **Make host**, **Remove**), the look the frame hears (theme, accent, language, device size), the network (delay, offline, lost messages), devices, the save, shared storage and assets, the manifest and package, full screen with the dock, and the host version the frame meets. An edit to the folder reloads every frame as you save; a changed `stellarr.json` needs a restart.
- *Since `0.6.3`*, `connect()` listens for errors the activity throws and promise rejections nobody handles, from the moment the SDK loads. Where the host asks for them (an `open` reply with `devIssues: true`, which `stellarr dev` sends and Stellarr instances do not), it sends each to the host for the Issues panel: kind, message (up to `512` characters), file, line, column and stack (up to `2 KiB`), at most `10` a second, and up to `20` thrown before the session opened. Elsewhere it keeps and sends nothing. It never changes how the activity runs and never rejects into it.
- `stellarr dev` frames the activity as a default instance does: under `/_activity/<key>/` on the simulator's own address, with an opaque origin, the instance's `sandbox`, `allow`, CSP and headers, and a console notice that browser storage is unavailable there. `--dedicated-origin` frames it on `game-<hash>.localhost` instead, as an instance with `STELLARR_ACTIVITY_DOMAIN` does (that variant does not check the instance's per-launch cookie, so a `fetch` with `credentials: "omit"` succeeds there and gets `403` on an instance). `stellarr dev --instance` previews always use a dedicated preview origin.
- `stellarr bot validate <file>` takes exactly one file and no other option. A valid manifest prints `<id> <version> · <n> command(s)`, followed by what else it asks for (`answers mentions and replies`, `reads recent messages when it is called`, `plays in the voice channel it is called from`, `posts messages of its own`), and exits `0`. Each fault prints to stderr as `<file>: <path>: <problem>` and the exit status is `1`, as it is for a file that cannot be read or a wrong command line. The rules are in [Writing a bot](bots.md#the-manifest).
- `stellarr validate`, `stellarr pack` and `stellarr dev --instance` print each file or folder they leave out with the reason, and the published files whose extension has no type of its own.

---

## Bot SDK (`@stellarr/sdk/bots`)

The server-side entry point for [bot workers](bots.md). It needs Node.js `22+`, runs in a program of yours and not in a browser, and has no dependencies.

```ts
import { connectBot, decline, escapeText, ReadError, SendError, splitText, VoiceError } from "@stellarr/sdk/bots";
import type {
  Bot, BotArgument, BotLogger, BotManifest, BotState, Call, CallHandler, ChannelMessage, CommandContext, CommandHandler,
  ConnectBotOptions, Decline, Destination, HistoryPage, Joining, LeftReason, MessageAttachment, MessageAuthor, PlayOptions,
  ReadErrorCode, Reading, SendErrorCode, SendOptions, SentMessage, Sound, VoiceErrorCode, VoiceSession,
} from "@stellarr/sdk/bots";
```

For private messages with `direct.respond`, [see the bot guide](./bots#private-messages). The call has `trigger: "direct"`, a `conversationId` and a null `channelId`.

What is marked **new** in this section needs `0.6.4` or later. What belongs to conversations (`onCall`, `Call`, `Reading`, `ReadError`, `say`) and to playing in a voice channel (`Joining`, `VoiceSession`, `VoiceError`, `instance.voice`) needs `0.7.1`, and an instance of version `0.8.1` or later.

| Function | Signature | Description |
| --- | --- | --- |
| `connectBot` | `connectBot(options: ConnectBotOptions): Promise<Bot>` | Connects to the instance's bot gateway (`/hubs/bots`) and serves `options.commands` and `options.onCall`. Rejects, before any request, for an address or an option the SDK refuses. Otherwise resolves after the first connection has settled: after `ready`, or when the instance refused the credential (`4401`) or reported the bot disabled (`4403`). While the instance cannot be reached it does not settle and retries until `signal` aborts. |
| `decline` | `decline(reason?: string): Decline` | Returned by a handler instead of text: ends the invocation with no message. `reason`: up to `200` UTF-16 units without control characters, shown to the member who called the bot alone; otherwise it is dropped with a warning. |
| `splitText` | `splitText(text: string, limit?: number): string[]` | **New.** Cuts a text into parts of at most `limit` UTF-16 units (`2,000` by default): at a line end when that leaves a part at least half full, then at white space, never inside a character. Parts are trimmed and never blank; a blank text has none. |
| `escapeText` | `escapeText(text: string): string` | **New.** Puts a backslash before every character that would format `text`, so that a message shows it as it is. Use it before `splitText`. |
| `SendError` | `class SendError extends Error` | **New.** What `bot.send` rejects with. See [Sending a message](#sending-a-message). |
| `ReadError` | `class ReadError extends Error` | What `history` and `attachment` reject with. See [Calls and reading](#calls-and-reading). |
| `VoiceError` | `class VoiceError extends Error` | What `joinVoice` rejects with, and `play` for a source that is no such sound. See [Playing in a voice channel](#playing-in-a-voice-channel). |

### `ConnectBotOptions`

| Option | Type | Description |
| --- | --- | --- |
| `instance` | `string` | The instance's origin, `https://` or `wss://`. `http://` and `ws://` only with `allowPlaintext: true` and a loopback address, a private address (`10/8`, `172.16/12`, `192.168/16`, `169.254/16`, `::1`, `fc00::/7`, `fe80::/10`) or a host name of one label. No path, query, fragment or credentials. |
| `token` | `string` | The bot's credential: non-empty, without white space. Sent in `Authorization: Bearer` to this origin only; a redirect is never followed. |
| `commands?` | `Record<string, CommandHandler>` | Handlers by command name, across every revision the worker serves. Optional (**new**): a bot may have none. |
| `onCall?` | `CallHandler` | Answers a member who mentioned the bot or replied to it. Needs the permission `mentions.respond`. |
| `manifests?` | `(BotManifest \| string \| Uint8Array)[]` | The manifests the worker serves. Rejects before connecting when one is invalid (the rules of `stellarr bot validate`), declares a command with no handler or asks for `mentions.respond` with no `onCall`, and logs each revision in `ready.revisions.pinned` it has no manifest for. |
| `allowPlaintext?` | `boolean` | Default `false`. |
| `ca?` | `string \| Uint8Array \| (string \| Uint8Array)[]` | PEM certificate or authority for an instance whose certificate no public authority signed. The instance is then verified against it alone, and no option turns verification off. It relies on Node's global `WebSocket` using the plain `Agent` dispatcher (Node 22 and 24, as measured); where that does not hold, `connectBot` rejects instead of connecting unverified. |
| `logger?` | `BotLogger` | `{ info?, warn?, error?, log? }`, each taking `(...parts)`. `log` is used for a level the logger has no method for. Default `console`. |
| `signal?` | `AbortSignal` | Stops the worker. Aborting before `connectBot` resolves rejects it with the signal's reason; aborting afterwards closes the bot as `close()` does. |
| `stopOnSignals?` | `boolean` | **New.** Closes the bot on the first `SIGTERM` or `SIGINT`, as `close()` does, also before `connectBot` has resolved. Default `false`. |
| `onState?` | `(state: BotState) => void \| Promise<void>` | **New.** Called with each state after the first, `connecting`, from before `connectBot` resolves. An error it throws is logged. |
| `onDestinations?` | `(destinations: readonly Destination[]) => void \| Promise<void>` | **New.** Called with the list once the instance has sent it, and each time it changes. An error it throws is logged. |

### `Bot`

| Member | Type | Description |
| --- | --- | --- |
| `closed` | `Promise<number>` | Resolves with the close code when the SDK stops for good: `4001` (superseded), `4401` (credential refused), or `1000` after `close()`. |
| `close()` | `() => Promise<number>` | Stops the worker (no reconnection, no more retries) and resolves like `closed`. |
| `state` | `BotState` | **New.** `"connecting"`, `"ready"`, `"disabled"` (`4403`, tried again once a minute) or `"closed"` (for good). |
| `features` | `readonly string[]` | **New.** What the instance of the last connection lists in `ready.features`. Has `"messages.send"` where `send` works, `"conversations"` where members can call the bot and it can read, and `"voice.play"` where it can play in voice channels. Empty before the first connection is ready. |
| `destinations` | `readonly Destination[]` | **New.** `{ installationId, channelId }` of every channel the bot may post in now. A new list each time it changes. |
| `send(options)` | `(options: SendOptions) => Promise<SentMessage>` | **New.** Posts a message no command asked for. Needs the permission `messages.send` and a channel the server's owner has chosen for it. |

### Sending a message

**New.** `bot.send(options)`. The guide is [Messages of its own](bots.md#messages-of-its-own).

| `SendOptions` field | Type | Description |
| --- | --- | --- |
| `channelId` | `string` | One of `destinations`. |
| `installationId?` | `string` | Looked up in `destinations` when it is left out. |
| `text` | `string` | `1` to `2,000` UTF-16 units after trimming white space from both ends, not blank. |
| `key?` | `string` | `1` to `64` visible ASCII characters without spaces, belonging to the channel. The same key with the same text within `24 h` posts once and returns the first receipt. Default: a random one. |
| `timeoutMs?` | `number` | How long to wait for the receipt, through reconnections and the rate limit. Default `120,000`. |

It resolves with `SentMessage`, `{ messageId, installationId, channelId, key }`, once the message is stored. Messages of one installation go out one at a time, in the order of the calls. It always rejects with a `SendError`:

| `SendError` field | Type | Description |
| --- | --- | --- |
| `code` | `SendErrorCode` | From the instance: `invalid_message`, `unknown_installation`, `not_permitted`, `channel_not_allowed`, `conflict`, `rate_limited`. From the SDK: `invalid_message` too, `unsupported` (the instance has no `messages.send`), `timeout`, `closed`. [What each asks for](bots.md#when-a-message-is-not-posted). |
| `key` | `string` | The key of the message, the random one included. |
| `retryAfterMs?` | `number` | With `rate_limited`: how long the instance asks to wait. |
| `uncertain` | `boolean` | `true` when the message may have been stored although no receipt came. Send it again with the same key. |

### `CommandHandler` and `CommandContext`

```ts
type CommandHandler = (context: CommandContext) => string | Decline | Promise<string | Decline>;
```

A handler returns the reply (`1` to `2,000` UTF-16 units after trimming white space from both ends, not blank), a `decline(...)`, or a promise of either. A thrown error or a rejection declines with no reason and is logged. Any other value, and a reply that is blank or too long, declines and is logged.

| `CommandContext` field | Type | Description |
| --- | --- | --- |
| `interactionId` | `string` | The id of the invocation. |
| `installationId` | `string` | One bot on one server. |
| `serverId`, `channelId` | `string` | The instance's own ids. |
| `actorId` | `string` | Opaque and stable within one installation. Never an account id. |
| `manifestVersion` | `string` | The revision the installation is on: the exact shape of `args`. |
| `name` | `string` | The command's name. |
| `args` | `Record<string, BotArgument>` | `BotArgument` is `string \| number \| boolean`, validated by the instance. An omitted optional option is absent. |
| `expiresAt` | `string` | UTC, RFC 3339. End of the window: `15 s`, or `5 min` for a bot with `history.read`. |
| `ttlMs` | `number` | Milliseconds left when the instance wrote the frame. |
| `signal`, `history`, `attachment` | `Reading` | What the bot may read while it answers, with the permission `history.read`. See [Calls and reading](#calls-and-reading). |
| `voice`, `joinVoice` | `Joining` | The voice channel of whoever called the bot, with the permission `voice.play`. See [Playing in a voice channel](#playing-in-a-voice-channel). |
| `[field: string]` | `unknown` | A field a later version of the instance adds appears here too. |

### Calls and reading

```ts
type CallHandler = (call: Call) => string | Decline | Promise<string | Decline>;
```

As a `CommandHandler`, except that the answer may have `20,000` UTF-16 units, and up to `100,000` when what is over that is fenced code. The guide is [Conversations](bots.md#conversations).

A `Call` has `interactionId`, `installationId`, `serverId`, `channelId`, `actorId`, `manifestVersion`, `expiresAt` and `ttlMs` as a `CommandContext` does, and

| `Call` field | Type | Description |
| --- | --- | --- |
| `messageId` | `string` | The message that called the bot. The answer replies to it. |
| `trigger` | `"mention" \| "reply" \| string` | Whether the message names the bot or only replies to it. |
| `message` | `ChannelMessage \| null` | The message that called the bot, once `history` has read the first page. |
| `repliedTo` | `ChannelMessage \| null` | The message that one replies to, once `history` has read the first page. |

Both contexts have `Reading`:

| `Reading` member | Type | Description |
| --- | --- | --- |
| `history(options?)` | `({ limit?, before? }) => Promise<HistoryPage>` | The messages of the channel back from the call, oldest first: `{ messages, more, repliedTo, channel: { name }, server: { name } }`. `limit` is `1` to `100`, by default `50`; `before` is the id of the oldest message read so far. |
| `attachment(file, options?)` | `(MessageAttachment \| string, { preview? }) => Promise<{ bytes: Uint8Array; type: string }>` | The bytes of a file of a message that `history` has shown. `preview: true` gives a smaller picture or a still when the instance has one. |
| `signal` | `AbortSignal` | Aborts when the interaction can no longer be answered or the bot was closed. |

`ChannelMessage` is `{ id, author, text, createdAt, editedAt, replyTo, attachments }`, `MessageAuthor` is `{ id, kind: "member" | "bot" | "self" | "webhook", name, handle }`, and `MessageAttachment` is `{ id, name, type, size, width, height }`.

Both reads always reject with a `ReadError`, whose `code` is `interaction_ended`, `not_permitted`, `not_found`, `attachment_limit`, `rate_limited` (with `retryAfterMs`), `invalid_request`, `unauthorized`, `bot_disabled`, `unsupported`, `failed` or `closed`. [What each means](bots.md#reading).

`BotManifest` is the parsed `stellarr.bot.json`: `{ protocol: 1; id; version; name; description; author: { name; url }; permissions: string[]; commands: { name; description; options: { name; description; type: "string" | "integer" | "boolean"; required: boolean }[] }[] }`.

### Playing in a voice channel

The guide is [Playing in a voice channel](bots.md#playing-in-a-voice-channel). A `CommandContext` and a `Call` have `Joining`:

| `Joining` member | Type | Description |
| --- | --- | --- |
| `voice?` | `{ channelId: string } \| null` | The voice channel of this server the member sat in when they called. Absent when the bot may not play there. |
| `joinVoice()` | `() => Promise<VoiceSession>` | Joins the voice channel they sit in now, until a minute after the answer. The same session when the bot is there already. Always rejects with a `VoiceError`. |

| `VoiceSession` member | Type | Description |
| --- | --- | --- |
| `play(source, options?)` | `(source: Sound, options?: PlayOptions) => Promise<boolean>` | Plays a source in place of the one that is played now. `true` when all of it was played, `false` when it was cut short. Rejects with the source's error, or with a `VoiceError` of code `invalid_sound`. `PlayOptions` is `{ nowPlaying?: string \| null; signal?: AbortSignal }`. |
| `pause()`, `resume()`, `stop()` | `() => void` | Stops and starts the clock; drops what is played. |
| `setNowPlaying(text)` | `(text: string \| null) => void` | One line for the channel, cut to `128` UTF-16 units. |
| `leave()` | `() => Promise<void>` | Leaves the channel. |
| `installationId`, `channelId` | `string` | Where the bot is. A moderator may move it. |
| `active`, `muted`, `paused` | `boolean` | Whether the bot is still there, whether a moderator has muted it for everybody, and whether it is paused. |
| `listeners`, `position` | `number` | How many people are in the channel, and how many milliseconds of the source have been played. |
| `on(event, listener)` | `() => void` | `"left"` (`LeftReason`: `left`, `kicked`, `empty`, `revoked`, `error`), `"listeners"` (`number`) or `"drained"`. Returns what takes the listener away. |

`Sound` is `AsyncIterable<Uint8Array> | Iterable<Uint8Array> | ReadableStream<Uint8Array> | Uint8Array`: an Ogg Opus file or stream in pieces of any size, or one Opus packet in each piece. Packets of one frame of `20 ms`, mono or stereo, at most `1,275` bytes each and `256 kbit/s`.

`VoiceError` has a `code`: `not_in_voice`, `not_permitted`, `busy`, `unknown_interaction`, `rate_limited` (with `retryAfterMs`), `unavailable`, `unsupported`, `timeout`, `closed` or `invalid_sound`. [What each means](bots.md#joining).

### Behavior and limits

| Behavior | Value |
| --- | --- |
| Frame size | Up to `maxFrameBytes` in `ready`: `640 KiB`, or `32 KiB` before `0.8.1`. A reply that does not fit is declined and logged. |
| Time to answer | `15 s` from acceptance for a command, `5 min` for a mention, a reply and any call of a bot with `history.read`. A reply computed after the window is not sent. |
| Reading | `200` messages and `100 MiB` of files for one interaction, and `600` requests a minute for each bot. The SDK waits the rate out within the window. |
| Playing | A source is read `8 s` ahead. A connection of the sound that breaks is opened again and goes on where it was. The bot leaves after `2 min` without a listener, and `30 s` after its program was lost. |
| Reconnection | Exponential backoff with jitter from about `500 ms` to `30 s`, reset by `ready`. A connection attempt gives up after `10 s`. |
| Liveness | The SDK answers the instance's `{"type":"ping"}` with `{"type":"pong"}` and treats a connection silent for twice `pingIntervalMs` (`20 s` by default) as lost. |
| `4001`, `4401` | Terminal: `closed` resolves and nothing reconnects. |
| `4403` | Retried once a minute. |
| Any other close code | Reconnects with backoff. |
| A message of its own | **New.** Sent again with its key over a new connection, or when no answer came within `15 s`, until the instance answers or `timeoutMs` ends. The limit of the instance is `30` a minute per installation; the SDK waits it out within `timeoutMs`. |
| A reply retry | The computed text is sent again over a new connection, without calling the handler again, until the instance acknowledges it, answers a code other than `rate_limited`, or the window ends. |

Close codes in full are in [Writing a bot](bots.md#close-codes). The instance's side of the protocol, with every frame and error code, is the [bot contract](../../sdk/BOT-CONTRACT.md).

### Testing (`@stellarr/sdk/bots/testing`)

**New.** `startTestInstance({ manifest, channels? }): Promise<TestInstance>` starts an instance for a bot's tests in the test's own process, on a free loopback port, with the bot installed. It keeps the rules of the protocol and has no rate limit of its own and no storage.

| `TestInstance` member | Type | Description |
| --- | --- | --- |
| `connection` | `{ instance, token, allowPlaintext: true }` | Spread it into the options of `connectBot`. |
| `installationId`, `channelIds` | `string`, `string[]` | The installation, and the channels the bot may post in: `channels` of them, `1` by default. |
| `messages` | `TestMessage[]` | What the bot has posted with `send`, oldest first: `{ messageId, installationId, channelId, key, text }`. |
| `invoke(name, args?, { voice? })` | `Promise<{ text } \| { declined: true, reason? }>` | Runs a command as a member would, one who sits in the voice channel with `voice: true`. Rejects for a command or arguments the manifest does not have. |
| `say({ text?, author?, attachments?, replyTo?, voice? })` | `Promise<{ text, messageId } \| { declined: true, reason? } \| null>` | Says something in the channel as a member. Resolves with the bot's answer when the message calls it, and with `null` when it does not. |
| `transcript` | `TestChannelMessage[]` | Everything said in the channel, oldest first: `{ messageId, author, text, replyTo }`. |
| `allow(channelIds)` | `void` | Makes these the channels the bot may post in, and tells it. |
| `refuse(code, retryAfterMs?)` | `void` | Refuses the next message with that code. |
| `voice` | `TestVoice` | The voice channel. `advance(ms)` plays on for so long and resolves with how much there was to play; `packets` are the Opus packets played so far; `channelId`, `joined`, `nowPlaying` and `paused` say what is there. `listen(count)`, `mute(muted)`, `remove(reason?)`, `refuse(code)` and `disconnect()` do what people, moderators, the instance and the network do. |
| `disconnect()` | `void` | Cuts the connection. The bot connects again by itself. |
| `close()` | `Promise<void>` | Stops the instance. |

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
| `413` | Payload exceeds `stateBytes` (`256 KiB`), `messageBytes` (`64 KiB`), `progress` (`64 KiB`), preview (`16 MiB`), or release (instance limit, 256 MiB by default). |
| `429` | Rate limit reached (`32` writes/s or `96` msgs/s), room at `maxParticipants` (`128`), or `128` pending undecided host commands. |

`session.storage` refuses with a `StorageError`: read its `code` rather than its `status`.

*(Transient `5xx` and network errors are retried automatically with `200 ms`–`2,000 ms` exponential backoff by `connect()` operations.)*
