# Rooms, state, and saves

Every Stellarr activity gets four specialized data channels out of the box, and one more on request, so you never have to force high-frequency cursor movement through persistent state or hide secret cards in public JSON.

## Picking the right primitive

```mermaid
flowchart TD
    Question{"What kind of data are you storing?"}
    Question -->|"Personal unlocks, settings"| Progress["session.progress (per-account, <= 64 KiB)"]
    Question -->|"Leaderboards, libraries, saved boards and files for everyone"| Storage["session.storage (instance or channel, needs storage.shared)"]
    Question -->|"Live cursors, strokes, physics snapshots"| Send["session.send / on (ephemeral JSON or Uint8Array)"]
    Question -->|"Shared room state"| Rules{"Need a trusted host for turns or secret hands?"}
    Rules -->|"No (polls, queues, boards)"| Shared["authority: 'shared' -> session.state.set()"]
    Rules -->|"Yes (card games, trivia, charades)"| Host["authority: 'host' -> session.commands + assignments"]
```

| Channel | Scope & lifetime | Visibility | Payload limit | Rate limit |
| --- | --- | --- | ---: | ---: |
| `session.state` | Current room (kept `120 s` after room empties) | Everyone in session (including spectators) | `256 KiB` JSON | `32 / s` |
| `session.commands` + `assignments` | Current room (`authority: "host"`) | Everyone sees the `patch`. The caller receives the `result`. The assigned player and the current host can read `assignments[id]`. | `64 KiB` cmd · `256 KiB` assignments | `32` writes/s |
| `session.send` / `on` | Live connected peers only (best-effort) | Broadcast or unicast (`{ to: playerId }`) | `64 KiB` JSON or bytes | `96 / s` |
| `session.progress` | Signed-in account across sessions, updates & devices | Private to the signed-in player | `64 KiB` JSON | `32 / s` |
| `session.storage` | The instance, or one voice channel or call, until the owner uninstalls the activity or deletes its data | Everyone who launches the activity there | `64 KiB` per record · `4 KiB` per board entry · `16 MiB` per file | `16 / s` |

---

## Launch modes and roster

Declare `"launchModes"` in `stellarr.json` as `["voice"]` (default), `["personal"]`, or `["voice", "personal"]`:

- **`voice` mode:** Scoped to a voice channel or 1:1 call (`session.context.place` holds `{ id }`). Launching joins the existing room session if one is already running.
- **`personal` mode:** Launched solo from **Add a server and more → Solo activities** in the left rail (`session.context.place === null`). Each account gets its own isolated room and state.

### Reading participants and connection state

`session.participants` lists everyone in join order (`{ id, name, username?, avatar, connected }`):

```ts
session.participants.subscribe((people) => {
  rosterEl.replaceChildren(
    ...people.map((person) => {
      const li = document.createElement("li");
      li.textContent = `${person.name}${person.connected ? "" : " (reconnecting…)"}`;
      return li;
    }),
  );
});

session.connection.subscribe((status) => {
  // "connected" | "reconnecting" | "closed"
  bannerEl.hidden = status === "connected";
});
```

- **Stable player IDs:** `person.id` represents the account—not the browser tab. Reloading a tab reconnects as the same `person.id`; opening the activity in a second tab retires the older frame (`status = "closed"`).
- **Grace window (`10 s`):** If a player refreshes or drops Wi-Fi briefly, they stay in `participants` (with `connected: false`) and keep their seat and secret assignment for `graceSeconds` (`10 s`).
- **Nullable avatars:** Always fall back to initials or `person.name` when `person.avatar === null`.

---

## Shared state (`authority: "shared"`)

With default `"shared"` authority, any seated participant can update top-level keys of the session state:

```ts
// 1. Direct top-level patch (last write wins):
await session.state.set({ topic: "Movie night" });

// 2. Optimistic transaction (recommended whenever next state depends on current state):
const committedRevision = await session.state.set((current) => {
  if (current.votes[session.context.me.id] === "ready") return; // returning undefined cancels cleanly!
  return {
    votes: { ...current.votes, [session.context.me.id]: "ready" },
  };
});
```

> [!TIP]
> Keep `state.set((current) => ...)` **pure and free of side effects**—if another player commits a change at the same time, the SDK automatically re-runs your function against the fresh snapshot until it commits without conflict.

---

## Host-authoritative games (`authority: "host"`)

Card games, trivia, and turn-based games often need one referee to enforce turn order, shuffle decks, or hold secret answers. Set `"authority": "host"` in `stellarr.json`:

The host runs your rules in their own browser. They can read every hand or secret answer, choose the outcome of a move, and change scores. Other seated players receive only their own assignment. A player promoted to host gains access to the full current checkpoint. Use this mode when everyone trusts whoever may become host.

1. **Automatic election & failover:** Stellarr elects the first connected seated player as `host` (`session.host.get()`). If the host disconnects for more than `graceSeconds` (`10 s`) or calls `await session.host.transfer(nextPlayerId)`, Stellarr promotes the next connected seated player automatically.
2. **Symmetric handler registration:** Register `session.commands.handle(...)` on **every** client at startup so whichever client is currently host (or becomes host mid-game) can process moves immediately.
3. **Atomic decisions & private assignments:** A command handler receives `(data, { id, from }, currentState, { assignments })` and returns `{ patch?, result?, assignments? }`, which Stellarr commits in a single atomic step.

### Complete example: Charades with secret words & spectators

`stellarr.json`:

```json
{
  "protocol": 1,
  "id": "charades",
  "name": "Charades",
  "description": "Act out the secret prompt before time runs out.",
  "version": "1.0.0",
  "authority": "host",
  "seats": 4
}
```

Game logic (`main.ts`):

```ts
import { connect } from "@stellarr/sdk";

interface CharadesState {
  round: number;
  actorId: string | null;
  endsAt: number | null;
  scores: Record<string, number>;
}

const WORDS = ["astronaut", "campfire", "lighthouse", "skateboard"];
const session = await connect<CharadesState>({
  initialState: { round: 0, actorId: null, endsAt: null, scores: {} },
});

// 1. Register rules on EVERY client (runs only on whichever player is currently host):
session.commands.handle("start-round", (_data, { from }, state, { assignments }) => {
  const seated = session.seats.get();
  if (!seated.includes(from)) throw new Error("Spectators cannot start a round.");

  const actorId = seated[state.round % seated.length];
  const secretWord = WORDS[Math.floor(Math.random() * WORDS.length)];

  // Clear previous secrets with `null` and assign the new word ONLY to `actorId`:
  const nextAssignments: Record<string, string | null> = {};
  for (const id of Object.keys(assignments)) nextAssignments[id] = null;
  nextAssignments[actorId] = secretWord;

  return {
    patch: {
      round: state.round + 1,
      actorId,
      endsAt: session.now() + 60_000,
    },
    assignments: nextAssignments,
    result: { round: state.round + 1 },
  };
});

session.commands.handle("guess", (guess, { from }, state, { assignments }) => {
  if (from === state.actorId) throw new Error("The actor cannot guess!");
  if (!state.actorId || !state.endsAt || session.now() > state.endsAt) {
    return { result: "too-late" };
  }
  const secret = String(assignments[state.actorId] ?? "");
  if (String(guess).trim().toLowerCase() !== secret) {
    return { result: "wrong" };
  }
  return {
    patch: {
      endsAt: null,
      scores: { ...state.scores, [from]: (state.scores[from] ?? 0) + 1 },
    },
    assignments: { [state.actorId]: null },
    result: "correct",
  };
});

// 2. Read ONLY this player's private assignment (spectators & guessers receive `null`):
session.assignments.subscribe((mySecretWord) => {
  secretBanner.textContent = mySecretWord ? `Act out: ${mySecretWord}` : "";
});

// 3. Submit moves from any seated player (pass `id` when retrying a specific turn move):
guessForm.onsubmit = async (e) => {
  e.preventDefault();
  const outcome = await session.commands.submit("guess", guessInput.value);
  feedbackEl.textContent = outcome === "correct" ? "You got it!" : "Keep guessing!";
};
```

### Seats and spectators (`session.seats`)

When `"seats": 4` is set in `stellarr.json`, the first 4 joiners receive playing seats (`session.seats.get()` contains their IDs) and a 5th joiner enters automatically as a **spectator**:

- Spectators see `participants` and public `state`, receive `null` for `assignments`, and are blocked by the server from writing state or submitting commands (`403 A playing seat is required.`).
- Active players can step out to spectate via `await session.seats.release()`, and spectators can take an open seat via `await session.seats.claim()` (`409` if full).

---

## Synchronized timers (`session.now()`)

Never compare `Date.now()` across two players' machines—a laptop clock skewed by 4 seconds will show the wrong countdown. `session.now()` continuously estimates the instance's monotonic millisecond clock using half-RTT samples:

```ts
function updateTimer() {
  const { endsAt } = session.state.get();
  if (!endsAt) return;
  const msLeft = Math.max(0, endsAt - session.now());
  timerEl.textContent = `${(msLeft / 1000).toFixed(1)}s`;
}
```

---

## Fast transient events (`session.send` / `session.on`)

Installed activities using the current SDK receive live messages on Stellarr’s authenticated WebSocket. The room wakes the host when a command arrives and the caller when its decision is ready. After reconnection the SDK reads from its last confirmed revision. Transient messages are best effort and can be lost while disconnected.

Packages importing the SDK from Stellarr use the instance’s copy. If you bundled an older SDK, rebuild your package with the updated SDK to receive pushed events. The local simulator and private development preview use polling.

Use `send` and `on` for ephemeral updates that do not belong in saved state (mouse pointers, live brush previews, emotes, or real-time physics snapshots):

```ts
// Broadcast latest cursor position (supersedes unsent/unreceived cursor frames per recipient):
canvas.onpointermove = (e) => {
  session.send("cursor", { x: e.offsetX, y: e.offsetY }, { latest: true });
};

// Unicast a message to one specific participant:
session.send("ping-peer", { ts: session.now() }, { to: targetPlayerId });

// Send compact binary packets (ArrayBuffer or TypedArray -> received as Uint8Array):
const packet = new Float32Array([player.x, player.y, player.vx, player.vy]);
session.send("tick", packet, { latest: true });

session.on("tick", (bytes, { from }) => {
  if (bytes instanceof Uint8Array) {
    const coords = new Float32Array(bytes.buffer, bytes.byteOffset, 4);
    updateEntity(from, coords);
  }
});
```

`session.send(...)` returns `false` synchronously if disconnected, if the local 32-message outbox is full, or if the payload exceeds `limits.messageBytes` (`64 KiB`).

---

## Persistent player progress (`session.progress`)

While `session.state` resets `120 s` after the last player leaves the room, `session.progress` stores up to `64 KiB` of JSON **privately per signed-in account**—persisting across rooms, devices, voice and personal modes, server restarts, and version updates:

```ts
interface PlayerSave {
  xp: number;
  unlockedSkins: string[];
}

// First visit returns { revision: 0, data: null }
const initial = await session.progress.load();

async function grantReward(skin: string, xpGain: number) {
  for (;;) {
    const { data, revision } = await session.progress.load();
    const prev = (data as PlayerSave | null) ?? { xp: 0, unlockedSkins: [] };
    const next: PlayerSave = {
      xp: prev.xp + xpGain,
      unlockedSkins: [...new Set([...prev.unlockedSkins, skin])],
    };
    try {
      await session.progress.save(next, revision);
      return next;
    } catch (err) {
      // Another tab/device saved concurrently — reload and merge:
      if ((err as { status?: number }).status !== 409) throw err;
    }
  }
}
```

> [!NOTE]
> If your bundled activity might run on an older host build, check `session.capabilities.includes("progress")` before calling `session.progress`. In `stellarr dev`, local test saves live under `~/.stellarr-preview/progress` per project, port, and simulated tab. *Since `0.6.3`*, **Data** in the simulator's tools shows the selected player's save and its size against the limit, and **Delete my save** removes it and loads the activity again.

---

## Shared storage (`session.storage`)

*Since `0.6.1`.* `session.progress` is one player's; `session.storage` is everyone's. It keeps JSON records, ranked boards and files on the server for every launch of the activity on the instance, from any server, call or solo window, until the owner uninstalls the activity or deletes its data in Cockpit. Updates and restarts keep it. Ask for it in the manifest:

```json
{ "permissions": ["storage.shared"] }
```

It comes in three scopes with the same calls, but for boards, which `mine` does not keep:

| Scope | Shared by | Use it for |
| --- | --- | --- |
| `session.storage` | Every launch on the instance | Leaderboards, libraries of levels or templates, anything one channel should not own |
| `session.storage.channel` | Sessions in this voice channel or call; `null` in a solo launch | Per-room artefacts: the board a group draws on, a saved game they come back to |
| `session.storage.mine` *(since `0.6.2`)* | The player alone, in every launch | Drafts, private notes, a player's own pages |

Deleting a channel, its server or a direct conversation deletes that channel's data. A player reaches a channel's data only from a session in that channel; the frame never names the channel. Nobody but the player reads `mine`, lists its files or downloads them, and the player writes it whatever their seat and whoever hosts; Cockpit shows the owner how much players keep of their own, never what.

### Records

Records are JSON documents (`≤ 64 KiB`) under keys of up to `256` bytes. Each write gets a new revision, and no revision is given twice, so a record that was deleted and written again never looks unchanged:

```ts
const doc = await session.storage.channel?.records.get("board");
// doc is null, or { key, revision, value, author, updatedAt }

// Compare-and-set: refused with error.code "conflict" when someone wrote first.
await session.storage.records.set("levels/forest", level, { expected: 0 }); // 0: must not exist yet

// A function runs again on every conflict; returning undefined cancels.
await session.storage.records.set("plays", (count: number | undefined) => (count ?? 0) + 1);

// Pages in byte order of keys, up to 100 records and about 1 MiB of values each.
let after: string | null = null;
do {
  const page = await session.storage.records.list({ prefix: "levels/", after });
  for (const item of page.items) show(item.key, item.value);
  after = page.next;
} while (after);
```

A write the network lost an answer to can be sent again: the same compare-and-set from the same player succeeds once and returns the revision it got.

### Boards

A board keeps one entry per account and ranks them on the server:

```ts
const best = session.storage.board("fastest-lap");
// Keeps the lower of the old and new time, atomically.
const { saved } = await best.save({ score: lapMs, data: { car: "red" } }, { keep: "lower" });
const { items, total } = await best.top({ order: "asc", limit: 10 });
// items: [{ rank, person: { id, name, avatar }, score, data, updatedAt }]
const mine = await best.get(null, { order: "asc" }); // your entry and rank, or null
```

Equal scores rank by who got there first. Names and avatars are each person's current profile.

### Files

`files` keeps files of up to `16 MiB` each, in the same scopes, for what does not fit a record: a drawing's exported image, a saved level, a replay:

```ts
const kept = await session.storage.channel?.files.put(blob, {
  name: "board.png",              // a File's own name by default
  onProgress: ({ loaded, total }) => showProgress(loaded / total),
});
// kept: { id, name, type, size, author, createdAt }

const image = await session.storage.files.url(id); // { url, type, size, release() }
img.src = image.url;               // a blob: URL made in this frame
image.release();                   // when the image is gone; closing the session frees the rest

const bytes = await session.storage.files.get(id, { signal }); // a Blob, typed as it was kept
const info = await session.storage.files.info(id);            // the description, or null
const { items, next } = await session.storage.files.list({ limit: 50 }); // in id order; pass next as after
await session.storage.files.delete(id);
```

The Stellarr page around the frame sends and fetches the bytes with the player's session and hands them over as `Blob`s, so the frame never knows an address of the instance. `type` is the Blob's own media type without parameters (`application/octet-stream` when it has none), and it is only a label: the server never serves a file as that type, so a file cannot become a page of the instance. Each frame has `4` transfers under way and `32` waiting; more are refused with `rateLimited`. An upload also counts against the instance's own limits: `60` uploads a minute per player, counted apart from chat attachments and emoji (`rateLimited`), and the storage the instance allows each account and itself, which chat uses too (`quota`). A transfer whose `signal` aborts is refused with `aborted`.

Files count against `64 MiB` per player and `128 MiB` per channel for each activity, and `512 MiB` and `10,000` files for the activity in every scope; a player's own files count against their `64 MiB`. They are in the instance's backups, like chat attachments.

### Hearing of other writes

*Since `0.6.2`.* `records.watch` tells this frame of the records other frames change, in this room or in any other launch of the activity:

```ts
const stop = session.storage.records.watch((change) => {
  if (change.missed) return reloadPages();       // first, and after a gap: read again what you show
  if (change.deleted) dropPage(change.key);
  else refreshPage(change.key, change.revision); // read the record for its value
}, { prefix: "pages/" });

stop(); // stops listening
```

A notice names the key, its new revision (or the revision a deleted record had), `deleted`, `author` and `updatedAt`, never the value. A key has one notice however often it changed meanwhile, and this frame's own writes are never told back. In `mine`, only the player's own frames hear. The room keeps up to `64` notices for a frame and hands them over with its next read, which the room socket wakes it to make, so they arrive within moments; a frame that was away, or had more waiting, hears `{ missed: true }`. Where `capabilities` lacks `"storage.watch"`, `watch` throws `unavailable`.

### Who may write

- Under `authority: "shared"` seated players write, and each writes only their own board entry. Spectators read.
- Under `authority: "host"` only the elected host writes, and may save or remove the entry of anybody in its session with `{ for: playerId }` and delete anybody's file.
- A file's author deletes it whatever their seat: a spectator, a player who gave up their seat and a former host still delete their own files, and nobody else's. They still need a live session of the activity, in that channel for the channel's files.

Every call needs the frame's live session. Refusals carry `error.code`: `permission` (the manifest did not ask), `readOnly`, `conflict`, `notFound`, `tooLarge`, `quota`, `rateLimited` (`16` calls a second per player, too many transfers, or more than `60` uploads a minute), `unavailable` (an older host, or `stellarr dev --instance`), `aborted` (a transfer you aborted) or `failed`.

### What it is not

- **Not tamper-proof.** Scores and records are what players' browsers send, so a player can forge their own entry. Rank under host authority when that matters, and treat a board as friendly competition.
- **Not live state.** A notice from `records.watch` says that a record changed, not how, and two players writing one record still overwrite each other: keep a document in records small enough to merge, and use `session.state` and `send()` for what everyone sees as it happens. On a host without `"storage.watch"`, tell the room with `session.send("saved", { key })` and let each client read again.
- **Not for GIFs.** Store a GIF's id from `session.media.gifs` and `load()` it again; never store its image, its bytes as a file, or a provider's URL. When the instance's provider is GIPHY, GIPHY's terms forbid keeping its media.
- **Not a file host.** A file goes with the activity, its channel and the player who sent it. Cockpit lists every file with who sent it and where, and the owner deletes any of them.

When the owner uninstalls the activity, everything goes; Cockpit's confirmation says how much. A deleted account's board entries, files and own records go with it, and its other records stay with `author: null`.

> [!NOTE]
> Check `session.capabilities.includes("storage")` before relying on it: an older host leaves it out and refuses with `unavailable`. Files need `"storage.files"` too, which a host that does not carry their bytes leaves out, and `mine` and `watch` need `"storage.mine"` and `"storage.watch"`, which hosts older than `0.6.2` leave out. In `stellarr dev`, the voice room has a channel and the solo window has none, and the data lives under `~/.stellarr-preview/storage` per project and port, files beside it. **Data** in the simulator's tools counts what each scope keeps; *since `0.6.3`*, **Browse** there lists the records, boards and files of each scope, read only, and **Clear shared data** empties them all.
