# `@stellarr/sdk`

Build multiplayer games, watch parties, polls, and solo mini-apps that run directly inside Stellarr.

An Activity is just a **static web app** (`stellarr.json` + `index.html` + assets)—no game servers to host, no auth flows to wire up, and no WebRTC plumbing to maintain. Stellarr serves your bundle from an isolated origin, identifies everyone in the room, and gives you a single `connect()` client for shared state, host-authoritative commands, secret player hands, binary/JSON events, cross-device saves, and consented mic/camera inputs.

> [!TIP]
> **Browsing the full documentation?** Read the multi-page SDK guides in [`docs/sdk/`](../docs/sdk/getting-started.md):
> [Getting started](../docs/sdk/getting-started.md) · [Rooms, state & saves](../docs/sdk/rooms-and-state.md) · [Media, manifest & publishing](../docs/sdk/media-and-publishing.md) · [API & CLI reference](../docs/sdk/api-reference.md) · [Platform contract](CONTRACT.md)

---

## Build a playable activity in 60 seconds

No bundler is required to try the SDK. Create an empty folder with two files:

**1. `stellarr.json`**

```json
{
  "protocol": 1,
  "id": "quick-buzz",
  "name": "Quick Buzz",
  "description": "First player to hit the buzzer claims the round.",
  "version": "0.1.0",
  "launchModes": ["voice", "personal"]
}
```

**2. `index.html`**

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Quick Buzz</title>
<main>
  <p id="status">Waiting for someone to buzz…</p>
  <button id="buzz" disabled>Buzz!</button>
  <button id="reset" disabled>Next round</button>
</main>
<script type="module">
  import { connect } from "/_stellarr/sdk/v1.js";

  const session = await connect({ initialState: { winnerId: null } });
  const statusEl = document.getElementById("status");
  const buzzBtn = document.getElementById("buzz");
  const resetBtn = document.getElementById("reset");

  function render(state = session.state.get(), roster = session.participants.get()) {
    const winner = roster.find((p) => p.id === state.winnerId);
    statusEl.textContent = winner ? `${winner.name} buzzed first!` : "Waiting for someone to buzz…";
    buzzBtn.disabled = state.winnerId !== null;
    resetBtn.disabled = state.winnerId === null;
  }

  session.state.subscribe(() => render());
  session.participants.subscribe(() => render());

  buzzBtn.onclick = () =>
    session.state.set((cur) => (cur.winnerId ? undefined : { winnerId: session.context.me.id }));
  resetBtn.onclick = () => session.state.set({ winnerId: null });
</script>
</html>
```

**3. Run the local multi-player simulator** (Node.js `22+`):

```sh
npx @stellarr/sdk dev --dir .
```

Open the printed `http://127.0.0.1:4174/` URL. The Stellarr pill in a corner of the page opens the simulator's tools; **New player** there joins the same room from a second tab, and **Players** → **Beside this one** puts up to four players side by side in one tab (*since `0.6.3`*). The simulator frames the activity as a default Stellarr instance does, with an opaque origin: `localStorage`, IndexedDB, the Cache API and cookies throw there as they do after installation, so keep saves in `session.progress`. Notice how `session.state.set((cur) => ...)` runs an optimistic transaction—if two tabs click **Buzz!** at the exact same millisecond, only the first wins and the second cancels cleanly by returning `undefined`.

*Since `0.6.3`*, edits reload the activity's frames as you save (the room keeps its state; a changed `stellarr.json` still needs a restart), and the pill counts issues: calls the room refused, errors the activity threw, and a manifest that changed or no longer validates. Its panels also show the room's state and limits, the save and shared storage, and the manifest and package, and change the theme, language, device size, network and host version the frame meets. The [getting started guide](../docs/sdk/getting-started.md) lists them.

---

## Using a bundler (Vite / TypeScript)

Install `@stellarr/sdk` in your project for full TypeScript autocomplete and module bundling:

```sh
npm install --save-dev @stellarr/sdk
```

```ts
import { connect } from "@stellarr/sdk";

interface GameState {
  round: number;
  scores: Record<string, number>;
}

const session = await connect<GameState>({
  initialState: { round: 1, scores: {} },
});
```

Point the CLI at your build output directory (`stellarr.json` + `index.html` at its root):

```sh
npx stellarr validate --dir dist
npx stellarr dev --dir dist
```

---

## Choosing the right data channel

`@stellarr/sdk` gives you four distinct primitives, and shared storage on request, so you never have to abuse one mechanism for another:

| Primitive | Persistence & visibility | Ideal for | Limit |
| --- | --- | --- | --- |
| **`session.state`** | Shared across room; survives reloads (`emptySeconds: 120 s`) | Lobby state, scores, queues, board positions (`authority: "shared"`) | `256 KiB` JSON, `32` writes/s |
| **`session.commands` + `assignments`** | Host-decided state + per-seat secret state (`authority: "host"`) | Turn validation, trivia answers, hidden poker hands, charades prompts | `64 KiB` cmd/result, `256 KiB` assignments |
| **`session.send` / `session.on`** | Ephemeral, best-effort (broadcast or unicast `to`, JSON or `Uint8Array`) | Pointers, drawing strokes, 60 Hz physics inputs (`latest: true`) | `64 KiB` / msg, `96` msgs/s |
| **`session.progress`** | Private to each signed-in account across sessions, updates & devices | Personal bests, unlocked levels, personal keybinds/preferences | `64 KiB` JSON |
| **`session.storage`** | Shared by every launch on the instance, or (`.channel`) in one voice channel or call, until uninstall (`"permissions": ["storage.shared"]`) | Leaderboards, level libraries, a group's saved board | `64 KiB` / record, `16` calls/s |

---

## Common patterns

### 1. Match the player's Stellarr theme, locale, and device

Every Observable (`theme`, `locale`, `device`, `participants`, `seats`, `host`, `assignments`, `connection`) exposes `.get()` and `.subscribe(fn)`—invoking `fn` immediately with the current value and again whenever it changes during play:

```ts
session.theme.subscribe(({ mode, colors }) => {
  const root = document.documentElement;
  root.dataset.theme = mode; // "dark" | "light"
  for (const [key, hex] of Object.entries(colors)) {
    root.style.setProperty(`--stellarr-${key}`, hex);
    // --stellarr-background, -surface, -text, -muted, -accent, -border
  }
});

session.locale.subscribe((locale) => {
  document.documentElement.lang = locale; // e.g. "en" or "pl"
});

session.device.subscribe((device) => {
  document.documentElement.dataset.device = device; // "desktop" | "tablet" | "phone"
});
```

### 2. Host-authoritative games, spectators, and secret hands

Set `"authority": "host"` (and optionally `"seats": 4`) in `stellarr.json`. Stellarr automatically elects a seated connected player as host and fails over to the next player if the host disconnects past `graceSeconds` (`10 s`). Register the **same** `commands.handle` logic on every client so any player can take over seamlessly:

```ts
// Register on EVERY client so host failover works automatically:
session.commands.handle("deal", (_data, _meta, state) => {
  const seated = session.seats.get();
  const deck = shuffleDeck();
  const assignments = Object.fromEntries(seated.map((id) => [id, deck.splice(0, 5)]));
  return {
    patch: { round: state.round + 1, turn: seated[0] },
    assignments, // delivered privately: each player only sees their own hand!
    result: "dealt",
  };
});

// Any seated player submits a move (pass a stable `id` for safe network retries):
await session.commands.submit("deal", null, { id: `deal-${nextRound}` });

// Each seated player receives ONLY their own secret assignment:
session.assignments.subscribe((myHand) => {
  renderHand(myHand); // null for spectators or when cleared with `assignments: { [id]: null }`
});
```

Extra participants beyond `"seats"` join as spectators (`!session.seats.get().includes(session.context.me.id)`) and can claim an open seat with `await session.seats.claim()` or step down with `await session.seats.release()`.

### 3. Shared countdown timers with `session.now()`

Local device clocks drift. Store deadlines in server time using `session.now()` so every tab renders the exact same remaining time:

```ts
// Starting a 30-second round:
await session.state.set({ roundEndsAt: session.now() + 30_000 });

// Rendering the countdown locally:
const remainingSeconds = Math.max(0, Math.ceil((state.roundEndsAt - session.now()) / 1000));
```

### 4. High-frequency cursors or binary packets (`send` / `on`)

Pass `{ latest: true }` so slow connections coalesce older cursor/position updates instead of building up lag:

```ts
window.onpointermove = (e) => {
  session.send("cursor", { x: e.clientX / innerWidth, y: e.clientY / innerHeight }, { latest: true });
};

session.on("cursor", (pos, { from }) => {
  moveRemoteCursor(from, pos as { x: number; y: number });
});
```

`session.send` also accepts `Uint8Array` or `ArrayBuffer` (delivered to `session.on` listeners as `Uint8Array`).

### 5. Persistent per-player saves (`session.progress`)

Saves belong to the signed-in account (`≤ 64 KiB` JSON) and persist across voice rooms, personal launches, server restarts, and activity updates:

```ts
async function recordHighScore(score: number) {
  for (;;) {
    const { data, revision } = await session.progress.load();
    if (((data?.bestScore as number) ?? 0) >= score) return;
    try {
      await session.progress.save({ ...data, bestScore: score }, revision);
      return;
    } catch (err) {
      if ((err as { status?: number }).status !== 409) throw err;
    }
  }
}
```

### 6. Leaderboards, shared records and files (`session.storage`)

*Since `0.6.1`.* With `"permissions": ["storage.shared"]`, the server keeps data for everyone who launches the activity: `session.storage` across the instance, `session.storage.channel` for this voice channel or call (`null` when played solo). Records are JSON documents with revisions; boards keep one ranked entry per account; files hold up to `16 MiB` each:

```ts
const best = session.storage.board("high-score");
await best.save({ score }, { keep: "higher" });        // the server keeps the better one
const { items } = await best.top({ limit: 10 });       // [{ rank, person: { id, name, avatar }, score }]

await session.storage.channel?.records.set("drawing", strokes);  // this room's saved board
await session.storage.records.set("plays", (n: number | undefined) => (n ?? 0) + 1);

const kept = await session.storage.channel?.files.put(pngBlob, { name: "board.png" });
const { url, release } = await session.storage.files.url(id);    // a blob: URL made in the frame

await session.storage.mine.records.set("draft", text);           // this player's alone (0.6.2)
const stop = session.storage.records.watch((change) =>            // others' writes (0.6.2)
  change.missed ? reloadAll() : refresh(change.key));
```

Seated players write and spectators read; under `authority: "host"` only the host writes. A file is deleted by whoever sent it, or by the host under host authority. Stellarr's page carries a file's bytes to and from the frame, which never knows the instance's address; check `capabilities.includes("storage.files")`. Players' browsers send the scores, so a player can forge their own: keep boards friendly, or rank under host authority. *Since `0.6.2`*, `session.storage.mine` keeps records and files only this player reads, and `records.watch` tells the frame of records others change, without their values (check `"storage.mine"` and `"storage.watch"` in `capabilities`; on older hosts `send()` the room a nudge to read again). Store GIF ids, never GIF images, GIF bytes as files or GIPHY URLs. Refusals carry `error.code` (`conflict`, `readOnly`, `quota`…). Uninstalling the activity deletes everything, and the owner can delete it, or one file, in Cockpit. In `stellarr dev` the voice room has a channel, the solo window has none, **Data** in the pill's menu counts and (*since `0.6.3`*) lists what each scope keeps, and **Clear shared data** empties the store, files included.

### 7. Game audio volume, voice level, and camera tiles

- **Game audio (`0..1`):** Always scale your audio graph or `<audio>` elements by `session.media.volume` so each listener's **Game audio** slider in Stellarr works out of the box:

  ```ts
  gainNode.gain.value = session.media.volume.get();
  session.media.volume.subscribe((v) => { gainNode.gain.value = v; });
  ```

- **Microphone level (`"permissions": ["media.microphoneLevel"]`):** Prompts the player for consent and streams normalized `0..1` voice amplitude—ideal for voice-reactive games without exposing raw audio samples:

  ```ts
  const mic = await session.media.microphoneLevel.open();
  mic.subscribe((level) => { if (level > 0.6) jumpCharacter(); });
  mic.onEnded((reason) => showKeyboardFallback(reason));
  ```

- **Camera tile (`"permissions": ["media.cameraTile"]`):** Prompts the performer for consent while any participant calls `session.media.cameraTile.mount(performerId, placeholderEl)`. Stellarr renders the video overlay outside the iframe's readable DOM and tracks `placeholderEl` automatically. Call `setVisible(false)` on the returned unmount function to hide the tile locally.
- **External embeds (`session.media.embed`)**. Declare the service hostname in `connects`, then call `session.media.embed.mount(embedUrl, placeholderEl, { title, onMessage })`. The handle supports `setVisible(boolean)`, `postMessage(data)`, and `destroy()`. Use the service’s own embed URL and player protocol.
- **GIF search (`"permissions": ["media.gifs"]`):** `session.media.gifs.search(query)` returns GIF ids, descriptions and sizes, and `session.media.gifs.load(id)` returns a `blob:` URL ready for an `<img>`. The frame never contacts a GIF provider: Stellarr's page asks the instance's provider, GIPHY or a custom one, without telling the frame which. Ids are opaque strings of at most 66 characters from `A-Z a-z 0-9 . _ -`. Put ids in shared state and let every client load them. Rejections carry `error.code`, such as `declined` when the provider is GIPHY and the player turned it off. With GIPHY, Stellarr shows GIPHY's mark in the activity bar.

  ```ts
  const { items } = await session.media.gifs.search("high five");
  const gif = await session.media.gifs.load(items[0].id);
  image.src = gif.url; // gif.release() when it is no longer shown
  ```

In `stellarr dev`, **Devices** in the pill's menu takes a local audio or video file that stands in for the microphone or the camera, and a **Mute**, to test consented mic levels, camera tiles, mutes, and denials without physical hardware; without a file the activity gets your own device. `media.gifs` answers there from an offline set of generated images, and **GIFs** in the same panel turns GIFs off for the player or the instance.

---

### 8. Pointer lock, the clipboard and keeping the screen on

Declare what the game needs, and the instance owner approves it with the install:

```json
{ "permissions": ["input.pointerLock", "clipboard.write", "display.wakeLock"] }
```

Then use the browser's own APIs. `session.capabilities` names what was granted:

```js
canvas.onclick = () => {
  if (session.capabilities.includes("input.pointerLock")) canvas.requestPointerLock();
};
copyButton.onclick = () => navigator.clipboard.writeText(roomCode); // clipboard.write
const awake = await navigator.wakeLock.request("screen"); // display.wakeLock; ends when the page is hidden
```

Pointer lock and the clipboard need a click in the activity, and Esc always gives the player the pointer back (in full screen one Esc also leaves full screen, so ask for full screen and pointer lock in separate clicks). Without the declaration each call fails as before.

*Since `0.6.4`*, `input.keyboardLock` gives the activity every key in full screen, Esc and browser shortcuts included, and `session.shell.keyboard.hold()` keeps Ctrl+W from closing the tab in the middle of a round:

```js
const keys = session.shell.keyboard.hold(); // the round starts
keys.release();                             // the menu opens
```

In a window no page can stop Ctrl+W, so there the browser asks before the tab closes. [The keyboard in a game](https://github.com/Arkazzae/Stellarr/blob/main/docs/sdk/media-and-publishing.md#the-keyboard-in-a-game) has the details.

### 9. Full screen and Stellarr's dock (`session.shell.dock`)

In full screen a small dock comes up from the bottom edge with the call and the way out. If your game needs that edge (edge scrolling, a bottom HUD), hold it while a round runs and let it go afterwards:

```js
const round = session.shell.dock.hold();
// ...
round.release();
session.shell.dock.peek(); // show the dock for a moment
```

Players keep a small handle, the keyboard and Esc, and can refuse holds. `session.shell.dock.subscribe(({ visible, height }) => ...)` tells you how much of the bottom the dock covers. *Since `0.6.3`*, `stellarr dev` draws the dock too: the full-screen button at the top of the pill's menu puts the page in full screen, where holds, peeks and the handle behave as in Stellarr.

### 10. Large files that stay on the device (`session.assets`)

*Since `0.6.0`.* The default Stellarr frame has no storage of its own, so a file the activity `fetch()`es is downloaded again on every launch. `session.assets` asks Stellarr's page for the release's own files instead: where `capabilities` includes `"assets"`, the page keeps them on the player's device and the next launch makes no request. Elsewhere the same calls fetch from the package, so you can use them everywhere. No manifest permission is needed.

```js
const { assets } = session;
await assets.preload(["packs/world.bin", "audio/theme.ogg"], {
  onProgress: ({ loaded, total }) => { bar.value = loaded / total; },
});
const world = await assets.get("packs/world.bin");   // a Blob
const theme = await assets.url("audio/theme.ogg");   // { url, type, size, release() }
music.src = theme.url;                               // fetch(theme.url) works too
const { files, cachedBytes, totalBytes } = await assets.status();
```

Paths are the release's own (`"packs/world.bin"`: no leading `/` or `./`, and no `%`, `?`, `#` or `:` in a name). Keep code and pages on relative URLs (`<script src>`, `import`): `assets` is for data such as meshes, textures, audio, WASM and level packs. Rejections carry `error.code` (`notFound`, `ended` when the session is over, `rateLimited`, `aborted`, `failed`). Stellarr deletes the copies when the player signs out, when the owner disables, uninstalls or updates the activity, and after 30 days unused. In `stellarr dev` **Assets** in the pill's **Data** panel chooses **Cached**, **Cold every launch** or **Slow network (4 MiB/s)** for testing a loading screen, **Forget files** empties the store as signing out does, and an edit to any file counts as an Update. `--dedicated-origin` keeps nothing, as an instance with `STELLARR_ACTIVITY_DOMAIN` does for now.

## CLI workflow: preview and publish

```sh
# 1. Local simulator (--mode voice | personal, --port 0 for a random free port)
npx stellarr dev --dir dist
#    ...as on an instance with STELLARR_ACTIVITY_DOMAIN, where the frame has its own origin and storage
npx stellarr dev --dir dist --dedicated-origin

# 2. Pair with a live development Stellarr instance (Cockpit -> Integrations -> Connect project)
npx stellarr dev --dir dist --instance http://localhost:3000
npx stellarr dev --dir dist --instance http://localhost:3000 --stop <tester-invite>

# 3. Validate artwork/manifest and build deterministic release archives
npx stellarr validate --dir dist
npx stellarr pack --dir dist --out release
```

For a larger or smaller target instance, set `STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB` to the limit shown in **Cockpit → Activities → Add activity → File**. For example, run `export STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB=512` before the commands above. Local development, validation and packing accept whole numbers from 1 to 768. Validation checks the total size of the published files. Packing also checks the final ZIP. The server enforces its own setting on both sizes. A paired development preview still has a 16 MiB limit.

`stellarr pack` verifies `icon` (`≤ 512 KiB` PNG/JPEG/WebP), bundles static assets (256 MiB by default, up to 8,192 files), and writes `<id>-<sha256>.zip` plus `stellarr-release.json` into `release/`. It and `validate` name every file they leave out (dotfiles, `node_modules`, links, old release folders and the like) and list files with an extension Stellarr has no type for, which are published and served as `application/octet-stream`. Every file answers a `Range` request (`bytes=N-M` or `bytes=N-` from the default frame), so large packs can be read in parts. Attach both files to a GitHub Release tagged `<id>/v<version>` (for example, `quick-buzz/v0.1.0`), then paste your repository URL into **Cockpit → Activities**. For a private activity, the instance owner can choose the `.zip` itself there instead (**Add activity → File**). Installed activities run on the instance's existing HTTPS address out of the box (using package-relative asset URLs); `STELLARR_ACTIVITY_DOMAIN` is optional.

---

## Bots

The package also has `@stellarr/sdk/bots`, for **bot workers**: programs that run outside Stellarr, connect to an instance, and answer slash commands, answer members who write to them, or post messages of their own in the channels a server owner chose. It needs Node.js `22+`.

```js
import { connectBot, decline } from "@stellarr/sdk/bots";

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  commands: { rzut: ({ args }) => rollDice(args.dice) ?? decline("Use a form like 2d6.") },
});
```

`rollDice` is your own function that returns text, or nothing for an expression it cannot read. A bot with the permission `messages.send` posts with `await bot.send({ channelId, text, key })` (from `0.6.4` on).

With `mentions.respond` and `history.read` a bot answers whoever writes `@` and its `id` or replies to it, and reads the messages and files before that one while it does (from `0.7.1` on, with an instance of version `0.8.1` or later):

```js
onCall: async call => {
  const { messages } = await call.history({ limit: 40 });
  return `${messages.at(-1).author.name}, I have read ${messages.length} messages.`;
}
```

It hears nothing else that is said there. Describe the bot in a `stellarr.bot.json` manifest and check it with `npx stellarr bot validate stellarr.bot.json`. The full guide, with complete bots, is [Writing a bot](../docs/sdk/bots.md); the instance owner's side is [Bots](../docs/admin/bots.md), and the protocol is the [bot contract](BOT-CONTRACT.md).

---

## Further reading

- [Getting started tutorial](../docs/sdk/getting-started.md) — project setup, the local simulator and its tools, and live voice-channel previews.
- [Rooms, state & saves](../docs/sdk/rooms-and-state.md) — deep dive into concurrency, host failover, seats, secret assignments, and saves.
- [Media, manifest & publishing](../docs/sdk/media-and-publishing.md) — `stellarr.json` schema, CSP `connects`, media permissions, and multi-activity repos.
- [API & CLI reference](../docs/sdk/api-reference.md) — complete TypeScript types, error status codes, file types and ranges, and runtime limits.
- [Activity contract](CONTRACT.md) — security model, isolation guarantees, and open platform design items.
