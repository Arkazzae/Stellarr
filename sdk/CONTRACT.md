# Activity Contract

> [!NOTE]
> Formal platform contract between Stellarr instances, `@stellarr/sdk`, and Activity authors. For tutorials, copy-paste recipes, and full TypeScript API signatures, start with the [SDK README](README.md) or the [Activity SDK guides](../docs/sdk/getting-started.md).
>
> Sections carry explicit status markers: **Decided** (enforced rule), **Implemented** (live in `0.7.1`), **Proposed** (active v1 design), or **Open** (pending product decision).

## Terminology

| Term | Definition |
| --- | --- |
| **Instance / Owner** | One Stellarr container + `/data/stellarr` volume, administered by the owner in Cockpit. |
| **Activity** | Static web app (`index.html` + `stellarr.json` + assets) launched in a voice room (`voice`) or solo (`personal`). |
| **Session** | Live activity instance holding participants, revisioned state, seats, and optional **Host** authority. |
| **Checkpoint** | Confirmed state revision paired with host-private `assignments`, transferable on host failover. |
| **Library** | Activities approved and installed on an instance under **Cockpit → Activities**. |

---

## 1. Execution and isolation model

```mermaid
flowchart LR
    Frame["Activity Iframe (isolated release origin)"] <-->|"MessageChannel bridge"| Shell["Stellarr Web Client"]
    Shell <-->|"Authenticated HTTPS / stellarr.v1"| Instance["Stellarr Instance"]
```

- **Static-only packaging (*Decided*):** Activities ship HTML, JS, CSS, WASM, and media assets only—zero custom backend code executes on the Stellarr server.
- **Origin isolation (*Implemented*):** Fresh instances serve installed packages on the existing Stellarr HTTPS address inside an opaque-origin sandboxed frame connected via a private `MessageChannel` (native browser storage is unavailable in opaque-origin mode; durable state uses `session.progress`). Operators can optionally set `STELLARR_ACTIVITY_DOMAIN` to give each installed release a dedicated origin with isolated browser storage. `/_stellarr/` is reserved for the host bridge and `/_stellarr/sdk/v1.js`. `/_stellarr/host/` on the instance address belongs to the desktop client's activity engine, which answers it from its own bytes (the host page and its bridge, `/_stellarr/host/bridge`) so the page has the instance's origin; the server never serves anything there. *Since `0.6.0`:* `stellarr dev` frames the activity as a fresh instance does, under `/_activity/<key>/` on its own address with an opaque origin, and `stellarr dev --dedicated-origin` frames it on `game-<hash>.localhost` as an instance with `STELLARR_ACTIVITY_DOMAIN` does. The web client, both simulator frames and the server take the frame's `sandbox`, `allow`, CSP and response headers from one description (`sdk/host/frame.js`, mirrored in `api/crates/server/src/activities/frame.rs` and held to `sdk/test/fixtures/frame-parity.json`).
- **Iframe capabilities & blocks (*Implemented*):** Permits scripts, autoplay media, fullscreen, gamepads, and file downloads, plus isolated storage on a dedicated origin only; blocks popups, top-frame navigation, and direct `Permissions-Policy: microphone=(), camera=(), display-capture=()`. *Since `0.6.0`:* three declared permissions add to the frame once the owner installs the release (§2): `input.pointerLock` adds `allow-pointer-lock` to the iframe's `sandbox` and to the opaque frame's CSP `sandbox` directive; `clipboard.write` and `display.wakeLock` add `clipboard-write` and `screen-wake-lock` to the iframe's `allow` and `=(self)` to the files' `Permissions-Policy` (undeclared, the header sends `=()`). The activity calls the browser's own `requestPointerLock()`, `navigator.clipboard.writeText()` / `write()` and `navigator.wakeLock.request("screen")`; the browser still requires a click for pointer lock and the clipboard, Esc always releases pointer lock (in Chrome one Esc also ends full screen), and a wake lock ends when the page is hidden. There is no per-session player prompt for these three. Clipboard reading and the keyboard layout map stay unavailable. A frame cannot lock the keyboard either, since browsers take that only from the page: *since `0.6.4`*, a release that declares `input.keyboardLock` has the page do it (`shell.keyboard`, §3), and the frame's own attributes and headers stay as they are.
- **Limits of the frame (*Measured in Chrome*):**
  - In the default opaque-origin frame a `Worker` starts only from a `blob:` URL (a worker script at a package URL is refused for the `null` origin), and such a worker is **not a secure context**: no WebGPU, WebCodecs, `crypto.subtle`, IndexedDB or OPFS inside it. Classic blob workers work, including `importScripts`, `fetch` and `WebAssembly.instantiateStreaming` of package URLs and `OffscreenCanvas` WebGL2; module blob workers do not load. Shared and service workers are refused. On a dedicated origin (`STELLARR_ACTIVITY_DOMAIN`) workers load from package URLs as usual, as secure contexts with WebGPU.
  - `SharedArrayBuffer` and WebAssembly threads are unavailable in every mode: the frame is not cross-origin isolated, so shared memory cannot be posted to a worker.
  - `audioWorklet.addModule()` works with a package URL (`new URL("./processor.js", import.meta.url)`) in both modes; a `blob:` or `data:` module is refused because `script-src` does not list `blob:`.
  - From the opaque frame, which fetches across origins, only the CORS-safelisted range forms `bytes=N-M` and `bytes=N-` reach the server: a suffix range (`bytes=-N`), several ranges, `If-Range` or any other non-safelisted header needs a preflight, which the package routes refuse. Take the length from `Content-Range` or a `HEAD` request.
- **Default-deny CSP (*Implemented*):** `Content-Security-Policy` locks `default-src`, `script-src`, and `style-src` to `'self'` plus `https://<host>` entries declared in `connects` (`{ host, why }`) and approved by the owner in Cockpit. *Since `0.6.0`:* `connect-src` also lists `blob:` in both frames, so a loader that `fetch()`es a URL from `session.assets.url()` or `URL.createObjectURL()` reads it; a frame can make such a URL only from bytes it already holds. *(Because frames can still navigate themselves or open WebRTC channels, installing an activity remains an explicit owner trust decision.)*

---

## 2. Manifest (`stellarr.json`)

*Implemented in `sdk/dev/files.js` and `api/crates/server/src/activities/` (duplicate JSON keys are rejected).*

| Field | Rule / Bounds | Description |
| --- | --- | --- |
| `protocol` | integer `1` | Contract version spoken by the activity. |
| `id` | `1–100` chars `[a-z0-9-]+` | Stable identifier within its source repository. |
| `name` | `1–240` UTF-8 bytes | Non-blank title displayed in Cockpit and launchers. |
| `description` | `1–4000` UTF-8 bytes | Non-blank summary shown before launch/install. |
| `version` | SemVer `2.0.0` | Release version (independent of `protocol` and server version). |
| `icon` | relative path | Required for `validate` / `pack` / install (optional in `dev`): magic-byte verified PNG, JPEG, or WebP `≤ 512 KiB`. |
| `cover` | relative path *(opt)* | Optional banner PNG, JPEG, or WebP `≤ 2 MiB` (falls back to `icon` on theme surface). |
| `devices` | array *(opt)* | Subset of `["desktop", "tablet", "phone"]` (omitted = all three). Unsupported devices show an inline notice without loading assets. |
| `launchModes` | array *(opt)* | Unique list of `"voice"`, `"personal"`, or both (`["voice"]` default). |
| `authority` | `"shared"` \| `"host"` *(opt)* | `"shared"` (default) lets seated players patch state; `"host"` routes mutations through one elected host. |
| `seats` | integer `1..128` *(opt)* | Player seat cap; extra participants join as read-only spectators. |
| `minPlayers` | integer `1..128` *(opt)* | Fewest players the activity needs, no more than `seats`. The picker shows it with `seats` as the player count (`3–8 graczy`). |
| `categories` | array *(opt)* | `1–3` unique values from `["games", "party", "drawing", "media", "quiz", "tools"]`, the first the main one. The picker groups activities by them; Stellarr names them in each language. |
| `author` | `{ name, url? }` *(opt)* | `name` is `1–64` non-blank UTF-8 bytes; `url` is `https://`, a lowercase DNS host as in `connects`, then printable ASCII only (`≤ 2048` bytes, no port). Shown under the name on the picker's card. |
| `permissions` | array *(opt)* | Unique capabilities from `["media.microphoneLevel", "media.cameraTile", "media.gifs", "storage.shared", "input.keyboardLock", "input.pointerLock", "clipboard.write", "display.wakeLock"]` (`storage.shared` *since `0.6.1`*, `input.keyboardLock` *since `0.6.4`*, the last three *since `0.6.0`*). Cockpit shows each before install and marks added and removed ones on update; installing the release approves them. `connect()` names the granted ones in `capabilities`. |
| `connects` | `{ host, why }[]` *(opt)* | Up to `64` entries: lowercase DNS `host` (`≤ 253` chars) and `why` (`1–1024` UTF-8 bytes). |

### Minimal activity without a build step

`stellarr.json`:

```json
{
  "protocol": 1,
  "id": "shared-poll",
  "name": "Shared Poll",
  "description": "Vote together in a session.",
  "version": "1.0.0"
}
```

`index.html`:

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Shared Poll</title>
<form>
  <fieldset disabled>
    <legend>Play another round?</legend>
    <button value="yes">Yes</button> <button value="no">No</button>
  </fieldset>
</form>
<p role="status">Connecting…</p>
<script type="module">
  import { connect } from "/_stellarr/sdk/v1.js";

  const form = document.querySelector("form");
  const status = document.querySelector('[role="status"]');
  try {
    const { context, state } = await connect({ initialState: {} });
    state.subscribe(votes => {
      const choices = Object.values(votes);
      const count = choice => choices.filter(vote => vote === choice).length;
      status.textContent = `Yes: ${count("yes")} · No: ${count("no")}`;
    });
    form.onsubmit = async event => {
      event.preventDefault();
      try {
        await state.set({ ["vote-" + context.me.id]: event.submitter.value });
      } catch {
        status.textContent = "Could not confirm your vote. Try again.";
      }
    };
    form.querySelector("fieldset").disabled = false;
  } catch {
    status.textContent = "Could not join the poll.";
  }
</script>
</html>
```

---

## 3. Session, state, and media guarantees

*Implemented in `sdk/client.js`, `sdk/media.js`, and `sdk/dev/room.js`.*

| Surface | Guarantee |
| --- | --- |
| `connect({ initialState })` | Initializes room state once under concurrent first joins and returns `{ context, locale, device, theme, participants, state, seats, host, commands, assignments, progress, storage, media, assets, shell, capabilities, connection, send, on, now, close, limits }`. |
| `context`, `locale`, `device`, `theme` | Identifies session, `me`, `place` (`null` in `personal`), `standalone`, UI `locale`, and `device` (`desktop` / `tablet` / `phone`), with live observables for `locale`, `device`, and 6-color `theme`. |
| `participants` & `seats` | Person-scoped opaque IDs (`{ id, name, username?, avatar, connected }`, where `avatar` is `string \| null`, updating live on profile edits). Opening a newer frame retires the old frame (`403`). Disconnected players hold their place for `graceSeconds` (`10 s`). Extra joiners past `seats` spectate and can `claim()` / `release()` seats. |
| `state.get()` / `subscribe()` / `set()` | Revision-ordered JSON object (`≤ 256 KiB`). `set(patch)` overwrites top-level keys; `set(fn)` retries pure functional updates on conflict (`undefined` cancels) with sequence deduplication across network retries. |
| `commands`, `host` & `assignments` | Under `authority: "host"`, seated players call `commands.submit(kind, data, { id })` (idempotent per `(player, id)`). The elected host runs the activity rules in their browser, can see all players’ assignments, and decides outcomes and scores. The host commits `patch`, `result`, and per-seat secret `assignments` (`null` clears a seat's secret) atomically. Host disconnect (`> 10 s`) or `host.transfer(id)` promotes a connected seated successor who can read `assignments.checkpoint()`, rejecting stale host epochs (`409`). |
| `progress.load()` / `save(data, rev)` | Per-account private JSON save (`≤ 64 KiB`, `{ revision: 0, data: null }` initially, `409` on conflict) scoped to `(account, release source, activity ID)`, surviving room expiry, updates, and restarts. |
| `storage` | *Since `0.6.1`.* Needs the `storage.shared` permission. `session.storage` is data every launch of the activity on the instance shares, from any server, call or solo window; `session.storage.channel` is the same for the voice channel or call the session runs in (`null` in `personal`), taken from the session, never from the frame. *Since `0.6.2`:* `session.storage.mine` has the `records` and `files` of the calling account alone, from any server, call or solo window: nobody else reads, lists or downloads them, the account writes them whatever its seat and whoever hosts, and it keeps no boards. The server keeps each scope under `(release source, activity ID)` and, for a channel, the channel, for `mine` the account, taken from the session, through room expiry, updates and restarts. `records` keeps JSON documents by key: `get(key)` returns `{ key, revision, value, author, updatedAt }` or `null`; `set(key, value, { expected })` resolves the new revision and is a compare-and-set when `expected` is given (`0`: the record must not exist); `set(key, fn)` runs `fn(value, record)` again on `conflict` and cancels on `undefined`; a write replayed after a lost answer succeeds once; revisions are never given twice in one activity. `delete(key, { expected })` succeeds on a missing key. `list({ prefix, after, limit })` pages in UTF-8 byte order of keys and returns `{ items, next }`. `board(name)` keeps one ranked entry per account: `save({ score, data }, { keep: "higher" \| "lower", for })` returns `{ saved, score, data, updatedAt }` and keeps the better score atomically; `top({ order, limit, offset })` returns `{ items: [{ rank, person: { id, name, avatar }, score, data, updatedAt }], total }` with each person's current profile, ties ranked by who got there first; `get(person, { order })` gives one entry with its rank; `remove({ for })`. `files` keeps files of up to `16 MiB` in the same scopes: `put(blob, { name, type, signal, onProgress })` resolves `{ id, name, type, size, author, createdAt }` (`name` defaults to a `File`'s own, `type` to the Blob's media type without parameters, else `application/octet-stream`); `get(id, { signal, onProgress })` resolves a `Blob` typed as it was kept; `url(id)` resolves `{ url, type, size, release() }` with a `blob:` URL made in the frame; `info(id)` resolves the description or `null`; `list({ after, limit })` pages in id order and returns `{ items, next }`; `delete(id)` succeeds on a missing file. The parent page sends and fetches the bytes (`POST /api/activities/{place}/storage/files` with the lease and the frame in headers, `POST /api/activities/{place}/storage/file` for the bytes back) with the account's session, after the room's verdict on the declared size, and hands them over the media port as `Blob`s; the frame never names an address of the instance. The server serves a file as `application/octet-stream` with `nosniff`, `attachment` and `no-store`, and sends the kept media type beside it, never as the response's own. Where `capabilities` includes `"storage.files"` (the web client and `stellarr dev`, which say `storageFiles: true` in their `open` reply) the host carries the bytes; elsewhere every `files` call is refused with `unavailable`. Where `capabilities` includes `"storage.mine"` (an `open` reply with `storageMine: true`) the host keeps an account's own scope; elsewhere every `mine` call is refused with `unavailable`. Under `authority: "shared"` seated players write, each only their own entry, and spectators read; under `authority: "host"` only the elected host writes, and may write the entry of anybody in its session (`for`) and delete anybody's file. A file's author deletes it whatever their seat (a spectator, a player who gave up their seat, a former host), checked against the account that sent it, never against the frame. Every call needs the frame's live lease, and a channel's data is reachable only from a session in that channel. Uninstall and **Delete data** in Cockpit delete all of it; deleting a channel, its server or a direct conversation deletes that channel's data; deleting an account deletes its entries and its files, objects included, and the records of its own scope, and keeps its other records with `author: null`. Files are in the instance's backups and come back with a restore, like chat attachments; an object whose upload never finished (the server stopped between storing it and keeping its row) is in no backup, and the hourly housekeeping deletes it an hour after the upload began. Rejections carry `error.code`: `permission`, `readOnly`, `conflict`, `notFound`, `tooLarge`, `quota`, `rateLimited`, `unavailable` (a host without shared storage or without file transfers, or the paired preview), `aborted` (a file transfer whose `signal` aborted) or `failed`. Scores, records and files are what players' browsers send: a player can forge their own entry. Never store GIF bytes from `media.gifs` as a file: GIPHY's terms forbid keeping its media; keep the GIF's id. *Since `0.6.2`:* `records.watch(listener, { prefix })` on any scope hears of the records other frames change, wherever they run the activity: `{ key, revision, deleted, author, updatedAt }` without the value (a deleted record names the revision it had), one per key however often it changed, never the frame's own writes, and in `mine` only the account's own frames hear. The frame names the scopes it watches with the `watch` operation; the room keeps up to `64` notices per frame and hands them over with the frame's next `read`, which the room socket wakes it to make where there is one. A listener hears `{ missed: true }` once it is live, and again after the frame was away or had more notices waiting than the room keeps: it reads again what it shows. Where `capabilities` lacks `"storage.watch"` (an `open` reply without `storageWatch: true`), `watch` throws a `StorageError` with `unavailable`, and an activity tells the room with `send()` to read again. |
| `send(kind, data, { to, latest })` | Best-effort JSON or binary (`Uint8Array` / `ArrayBuffer`) messages (`≤ 64 KiB`, `32`-item client/recipient queues). `latest: true` replaces queued messages of the same `(sender, kind, recipient)`. |
| `media.*` | `volume` (`0..1` per-listener **Game audio**), `embed.mount(url, element, options?)` (HTTPS embeds from approved `connects` hosts, with provider-defined messages), `microphoneLevel` (`0..1` amplitude), and `cameraTile` (host-rendered video overlay unreadable by activity JS). Camera tiles and embeds support `setVisible(boolean)` on each mount. Device inputs require manifest declaration + Cockpit approval + per-session player consent, with a host **Stop** button and automatic release on mute/close. |
| `shell.dock` | Observable `{ fullscreen, visible, held, height }` of the dock Stellarr shows over a full-screen activity. `hold()` (counted, returns `release()`) stops the bottom edge from bringing the dock up and skips its entrance; `peek()` shows it for about 2.5 s, at most once every 10 s. A hold applies only in full screen and ends on reload, reconnect and exit. It never removes the way out: the player keeps a handle at the bottom edge, the keyboard and Esc, and may refuse holds in the activity's settings. The page answers `shell` requests itself; they never reach the server. Hosts without a dock leave `"shell.dock"` out of `capabilities`, and the API does nothing there. *Since `0.6.3`:* `stellarr dev` draws the dock too, with the web client's timings, and one dock serves every player of its page. |
| `shell.keyboard` | *Since `0.6.4`*, for a release that declares `input.keyboardLock`. Observable `{ locked }`: while the activity has the screen the page asks the browser for the keyboard, in Chromium through `navigator.keyboard.lock()` and in Firefox and Safari through `requestFullscreen({ keyboardLock: "browser" })`. Once `locked`, Esc and the browser's own shortcuts reach the activity, and the player leaves full screen by holding Esc or from the dock; where the browser refuses, it stays `false` and one Esc leaves as before. `hold()` (counted, returns `release()`) is for play, in a window too: the SDK cancels the browser's shortcuts the activity's `keydown` events carry (Ctrl, Alt and Cmd combinations and function keys but F11 and F12, leaving typing and editing in a text field alone), and the page has the browser ask before the tab closes or reloads, since outside full screen a browser never gives Ctrl+W to a page. A hold ends on reload, reconnect and exit, and never holds up the client's own reload or sign-out. The page answers both; they never reach the server. Hosts without it leave `"shell.keyboard"` out of `capabilities`, and the API does nothing there: older instances (which also refuse the manifest), releases that do not declare the permission and the paired preview. The desktop app locks the keyboard itself: `locked` is `true` in full screen while its window has the keyboard, holding Esc for 1.5 s leaves, and it answers `hold` and `release` with nothing to do, since it has no browser shortcuts. |
| Errors in the frame | *Since `0.6.3`.* From the moment it loads, the SDK listens in the frame for `error` events and unhandled promise rejections. Where the `open` reply says `devIssues: true` it sends each to the host as `{ op: "devIssue", kind: "error" \| "rejection", message, source, line, column, stack }` (message up to `512` characters, source up to `512`, stack up to `2 KiB`), at most `10` a second, with up to `20` kept from before `open`; elsewhere it stops listening and drops what it kept. The host answers the operation itself before any other handling, so a report is never delayed by the network, never reaches the server, and never rejects into the activity. `stellarr dev` asks for reports and lists them in its Issues panel; the web client does not ask. |
| `assets` | *Since `0.6.0`.* The release's own files by package-relative path, with no manifest permission: `get(path)` returns a `Blob` typed by extension, `url(path)` returns `{ url, type, size, release() }` with a `blob:` URL made in the frame, `preload(paths)` puts files on the device without bringing their bytes into the frame, and `status(paths?)` returns `{ supported, persistent, files: [{ path, bytes, cached }], cachedBytes, totalBytes }`; `get`, `url` and `preload` take `{ signal, onProgress }` (`{ loaded, total, files: { done, total } }`, at most every `50 ms`). Where `capabilities` includes `"assets"` (the default, opaque frame on an instance and in `stellarr dev`) the parent page keeps the files in its own Cache Storage, keyed by installation, release digest and path, and hands each over the media port as a `Blob`. It fetches only a path that passes the path rules and appears verbatim in the release's file index (`GET /api/activities/{place}/files/{install}`, checked as the files are), escapes every segment and keeps the URL below the launch's package address, and fetches with `credentials: "omit"`, `redirect: "error"` and `cache: "no-store"`, checking each length against the index. The frame never names an installation, a release or a URL, and installations never share a copy. Copies are deleted on sign-out (both paths), when another account signs in on the browser profile, when the activity list drops an installation or changes its release (Disable, Uninstall, Update) unless a frame of the page still uses it, after `30` days unused, and least recently used beyond the device budget; the page never asks for persistent storage. Elsewhere (a dedicated origin, the paired preview, older hosts) the same calls fetch from the package and keep nothing: `status()` says `supported: false`. Rejections carry `error.code`: `notFound`, `unavailable`, `ended`, `rateLimited`, `aborted`, `integrity` (reserved for per-file hashes) or `failed`. A full device is not an error: the file arrives uncached. |
| `media.gifs` | `search(query, { offset, limit })` returns `{ items: [{ id, alt?, width, height }], offset, total }` (an empty query is the trending list); `load(id, "preview" \| "full")` returns `{ url, type, width, height, alt?, release() }`, where `url` is a `blob:` URL the SDK makes in the frame. The frame never contacts a GIF provider: the parent page searches and fetches from the instance's GIF provider, GIPHY or a custom one, under the instance's GIF switch, and sends ids, descriptions, sizes and image bytes only, never a URL, a key or analytics; the frame is not told which provider answers. With GIPHY, the player's browser fetches from GIPHY directly and nothing passes through the Stellarr server; with a custom provider, the Stellarr server fetches and serves the bytes. An `id` is an opaque string of at most 66 characters from `A-Z a-z 0-9 . _ -`, and an id from a provider the instance no longer uses answers `notFound`. Rejections carry `error.code`: `permission`, `unavailable` (no GIFs on the instance), `declined` (GIPHY only: the player turned GIPHY off), `rateLimited`, `notFound` or `failed`. With GIPHY, once an activity has used GIFs, Stellarr shows GIPHY's mark in the activity bar; with a custom provider no mark is shown and no GIPHY analytics are sent. Put ids in shared state and let each client `load()` them; when the provider is GIPHY, its terms forbid storing its media. |

---

## 4. Packaging, Cockpit lifecycle, and limits

### Distribution and lifecycle (*Decided & Implemented*)

- **Deterministic archives (`stellarr pack`):** Normalizes file permissions (`0644`) and timestamps (`2000-01-01T00:00:00Z`), emitting `<id>-<sha256_16>.zip` and `stellarr-release.json` (`{ protocol: 1, activities: [{ id, name, version, asset, sha256, bytes }] }`). Multiple activities can publish from one GitHub repository using scoped tags (`<id>/v<version>`). The owner can also install and update from the archive itself, without a repository or an index: **Add activity → File** sends it to the instance in parts of at most `8 MiB`, the server reads it as it reads a downloaded one, and the owner approves the SHA-256 they reviewed. The source of such an installation is the file, so the server never checks it for updates, and it is updated only from another file with the same `id` and a higher version.
- **Files and types (*Implemented since `0.6.0`*):** Every regular file of the folder is published except dotfiles, `node_modules`, `_stellarr`, `package.json`, `package-lock.json`, `stellarr-release.json`, symbolic links, the `--out` folder, any folder holding a `stellarr-release.json`, and paths over `512` bytes or with `\`, `:` or control characters; `validate`, `pack` and `dev --instance` name each one left out and why. The server and `stellarr dev` serve the same type for each extension (case-insensitive, `sdk/test/fixtures/media-types.json`) and any other file as `application/octet-stream`, which `X-Content-Type-Options: nosniff` keeps from running as a script, a module, a worker or a style sheet; `validate` and `pack` list those files by extension. Every file answers a single `Range` with `206` (`Accept-Ranges: bytes`, `Content-Range` exposed to the opaque frame), an unsatisfiable one with `416`, and several ranges or an `If-Range` with the whole file (`200`). The server reads only the requested bytes of a stored file.
- **Session scoping:** Each voice channel/call runs at most one live session per installed activity; `"personal"` activities run independent per-account sessions from **Add a server and more → Solo activities** in the left rail.
- **Cockpit actions:** **Disable** ends live sessions while retaining files/grants; **Enable** reopens launches; **Update** previews SemVer/permission/`connects` diffs and switches new sessions while existing sessions finish on their pinned origin, keeping shared storage; **Keep files on players' devices** in **Details** lets the web client keep the files `session.assets` fetched (§3) after the session: on for an installation from a repository, off for one from a file; turning it off deletes the copies when a player's page next lists activities; **Uninstall** terminates sessions and deletes stored releases/grants and the activity's shared storage, whose size the confirmation names. **Details** shows what an activity keeps in shared storage on the instance and on channels (with how many channels) and, *since `0.6.2`*, how much people keep of their own (with how many accounts) but never what, and lists the instance's and channels' files with name, author, where (the instance, a channel and its server, a direct call, or a channel deleted meanwhile), size and date, a page at a time, each with a delete; **Delete data** clears every scope, files included.

### Enforced limits (`sdk/dev/room.js`, `sdk/dev/files.js` & `sdk/host/media-host.js`)

| Limit | Enforced value | Behavior when exceeded |
| --- | ---: | --- |
| `stateBytes` (shared state & total assignments) | `256 KiB` | `413` (`State is too large.`) |
| `messageBytes` (transient message, command payload, or command result) | `64 KiB` | `false` on `send()`; `413` on `submit()` / `decide()` |
| `progress` save payload | `64 KiB` | `413` (`State is too large.`) |
| `writesPerSecond` / `messagesPerSecond` (per participant) | `32 / s` · `96 / s` | `429` (`Participant rate limit reached.`) |
| `storage` calls (per participant, apart from state writes) *(since `0.6.1`; `sdk/test/fixtures/storage-limits.json`)* | `16 / s` | `rateLimited` |
| `storage` record key / value | `1–256` bytes of UTF-8 without control characters or lone surrogates · `64 KiB` of JSON | `400` · `tooLarge` |
| `storage` records per activity (every scope) / per channel / of an account's own *(since `0.6.2`)* | `10,000` and `32 MiB` of values · `2,000` · `2,000` | `quota` |
| `storage` boards per activity (both scopes) / per channel · entries per board · entry `data` | `64` · `16` · `100,000` · `4 KiB` of JSON | `quota` · `tooLarge` |
| `storage` pages | `list` `1–100` records (default `50`), ending early at about `1 MiB` of values; `top` `1–100` entries (default `10`); `files.list` `1–100` files (default `50`) | `400` |
| `storage` file · name · media type | `16 MiB` · `1–256` bytes of UTF-8 without control characters or lone surrogates · one plain `type/subtype` in lower case, no parameters | `tooLarge` · `400` · `400` |
| `storage` files per account per activity (its own scope's included) / per channel per activity / per activity (every scope) | `64 MiB` · `128 MiB` · `512 MiB` and `10,000` files | `quota` |
| `storage` file transfers per frame | `4` under way, `32` waiting | `rateLimited` |
| `storage` notices waiting per frame *(since `0.6.2`)* | `64`, one per key | `{ missed: true }` |
| `storage` file uploads per account, counted apart from chat attachments and emoji · at once across the instance | `60 / min` · `4` under way, `16` waiting (`STELLARR_MAX_CONCURRENT_ACTIVITY_UPLOADS`) | `rateLimited` |
| The instance's own storage limits (each account's stored bytes, the instance's, free disk) | Set by the instance | `quota` |
| `graceSeconds` / `emptySeconds` / `maxParticipants` | `10 s` · `120 s` · `128` | Disconnect eviction / room state reset / `429` (`The session is full.`) |
| Dev preview bundle (`stellarr dev --instance`) | `16 MiB` / `1,024` files | `413` (`Preview exceeds 16 MiB or 1024 files.`) |
| Published release archive (`stellarr pack` / `validate`) | `STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB` (1–768, default 256) for both the ZIP and its expanded contents, up to 8,192 files | An oversized upload declaration returns `413`. Review rejects oversized expanded files. |
| `media.gifs` searches / loads (per frame, sliding minute; a reloaded frame keeps its budget) | `30 / min` · `120 / min` | `rateLimited` |
| `media.gifs` loads in flight / waiting (per frame) | `4` · `32` | Extra loads wait; past `32` waiting, `rateLimited` |
| `media.gifs` image size | `4 MiB` (`preview`) · `8 MiB` (`full`) | `failed` |
| `media.gifs` page | `limit` `1–24` (default `12`), `offset` `0–4999`, query `≤ 50` characters | Clamped |
| `assets` files reachable *(since `0.6.0`; `sdk/host/assets.js`)* | The frame's own release (`≤ 8,192` files, instance package limit at installation); paths `≤ 512` bytes without `%`, `?`, `#`, `:`, `\`, control characters, empty or dot-led segments, `_stellarr` or `node_modules` | `notFound`, before anything is fetched |
| `assets` downloads in flight / requests waiting (per frame) | `4` · `64` | Extra requests wait; past `64` waiting, `rateLimited` |
| `assets` stall | `30 s` without bytes | `failed` |
| `assets` device budget (all activities, per browser profile) | `2 GiB` | The releases used longest ago are deleted first; a file that cannot fit arrives uncached |
| `assets` idle expiry | `30` days since a release was last used | Deleted at the next clean-up |

---

## 5. Open platform questions (*Open*)

1. **Instances without `STELLARR_ACTIVITY_DOMAIN`:** Should bare-IP or self-signed deployments serve built-in first-party activities only?
2. **Multi-hundred-MB asset packs:** *Decided on 2026-11-30 ([design](../docs/sdk/large-assets.md), §7 Q1–Q8); stage 1 implemented in `0.6.0`.* `session.assets` keeps a release's files on players' devices in the web client's own store (§3), unless the owner turned that off for the installation (§4). Proposed next: per-file hashes so an Update downloads only what changed, the dedicated origin through the same bridge, streaming and Storage Buckets, then storing larger packs outside SQLite. Still open: excluding those packs from `.zip` backups and fetching them again on restore (§7 Q9).
3. **Private GitHub repositories:** *Partly answered:* the owner installs and updates from the archive `stellarr pack` wrote (§4), so a private repository needs no public release and the instance no token. Still open: repository tokens in Cockpit, for update checks of private repositories.
4. **Persistent collaborative documents:** Retention rules beyond `emptySeconds` (`120 s`) for whiteboards and shared notes. *Partly answered:* `session.storage` (§3) keeps records and boards on the server until the owner uninstalls the activity or deletes its data. Files followed in the same scopes (`storage.files`). *Since `0.6.2`*, `records.watch` tells other frames of a write without `send()`, and `session.storage.mine` keeps an account's own documents. Still open: access to a record narrower than its scope.
5. **External bots:** The [bot contract](BOT-CONTRACT.md), confirmed and implemented on 2026-12-03, covers external workers, per-server installation and slash commands. Voice and music remain open.
