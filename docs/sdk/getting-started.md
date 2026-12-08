# Getting started

Stellarr Activities let you ship multiplayer games, watch parties, whiteboards, and solo tools as ordinary static web apps (`stellarr.json` + `index.html` + assets).

You write zero backend code and manage zero servers: Stellarr serves your bundle from an isolated origin, authenticates everyone in the voice room (or personal session), and exposes a single `connect()` API for room state, host commands, secret player hands, transient events, cross-device saves, and consented media inputs.

```mermaid
flowchart LR
    Code["Your Static Bundle (index.html + stellarr.json)"] --> Sim["stellarr dev (Local Multi-Tab Simulator)"]
    Sim --> Preview["stellarr dev --instance (Live Voice Preview)"]
    Preview --> Release["stellarr pack -> GitHub Release -> Cockpit"]
```

## Prerequisites

- **Node.js `22+`** on your development machine (for the `stellarr` CLI simulator and bundler). Deployed activities run purely in the browser.

---

## 1. Create a zero-build activity in two minutes

Create an empty directory with `stellarr.json` and `index.html`. No build step is needed because Stellarr serves the browser SDK directly at `/_stellarr/sdk/v1.js`.

### `stellarr.json`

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

The picker's card can say more about it. These fields are optional; the [contract](../../sdk/CONTRACT.md) lists their limits:

```json
{
  "author": { "name": "Quick Buzz Team", "url": "https://github.com/example/quick-buzz" },
  "categories": ["party", "quiz"],
  "minPlayers": 2,
  "seats": 8
}
```

`categories` sorts the activity into the picker's groups, `minPlayers` and `seats` make its player count, `author` stands under its name, and `"personal"` in `launchModes` gives it the card's Solo pill.

### `index.html`

```html
<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Quick Buzz</title>
<style>
  body {
    margin: 0; padding: 2rem; font: 16px/1.5 system-ui, sans-serif;
    background: var(--bg, #17191d); color: var(--fg, #f2f3f5);
  }
  button {
    padding: 0.6rem 1.2rem; border-radius: 8px; border: 0; font: inherit;
    background: var(--accent, #6f65d1); color: #fff; cursor: pointer;
  }
  button:disabled { opacity: 0.45; cursor: default; }
</style>

<h1 id="status">Connecting…</h1>
<p id="players"></p>
<button id="buzz" disabled>Buzz!</button>
<button id="reset" disabled>Next round</button>

<script type="module">
  import { connect } from "/_stellarr/sdk/v1.js";

  const session = await connect({ initialState: { winnerId: null } });
  const statusEl = document.getElementById("status");
  const playersEl = document.getElementById("players");
  const buzzBtn = document.getElementById("buzz");
  const resetBtn = document.getElementById("reset");

  // Match the player's active Stellarr palette automatically:
  session.theme.subscribe(({ colors }) => {
    document.documentElement.style.setProperty("--bg", colors.background);
    document.documentElement.style.setProperty("--fg", colors.text);
    document.documentElement.style.setProperty("--accent", colors.accent);
  });

  function render() {
    const { winnerId } = session.state.get();
    const roster = session.participants.get();
    const winner = roster.find((p) => p.id === winnerId);
    statusEl.textContent = winner ? `${winner.name} buzzed first!` : "Ready — hit the buzzer!";
    playersEl.textContent = `In room: ${roster.map((p) => p.name).join(", ")}`;
    buzzBtn.disabled = winnerId !== null;
    resetBtn.disabled = winnerId === null;
  }

  session.state.subscribe(render);
  session.participants.subscribe(render);

  buzzBtn.onclick = () =>
    session.state.set((cur) => (cur.winnerId ? undefined : { winnerId: session.context.me.id }));
  resetBtn.onclick = () => session.state.set({ winnerId: null });
</script>
```

---

## 2. Test multiplayer locally (`stellarr dev`)

Start the local simulator from your project directory:

```sh
npx @stellarr/sdk dev --dir .
```

Open `http://127.0.0.1:4174/` in your browser. The simulator wraps your activity inside a local Stellarr host shell (`context.standalone === true`) and frames it as a default Stellarr instance does: from `/_activity/<key>/` on the simulator's own address, in a sandboxed frame with an opaque origin, with the instance's `sandbox`, `allow`, Content Security Policy and headers.

In that frame `localStorage`, `sessionStorage`, IndexedDB, the Cache API, the origin private file system and cookies throw, and service and shared workers are refused, exactly as after installation on a default instance. The simulator prints a notice about it in the browser console. Keep saves in [`session.progress`](rooms-and-state.md). Workers start from `blob:` URLs there; *Frame limits* in [Media, manifest, and publishing](media-and-publishing.md) lists what that frame cannot do.

The simulator's tools sit behind the Stellarr pill in a corner of the page (drag it to another corner). The pill counts issues and says when the network is not as usual; a microphone or camera the activity runs shows beside it with its stop. *Since `0.6.3`*, its menu has these panels; each acts on the selected player.

| Simulator feature | How to use it |
| --- | --- |
| **Add players** | **New player** at the foot of the menu, or **New tab** in **Players**, opens another tab with its own persistent player ID in the same voice room. **Beside this one** in **Players** puts up to four players side by side in one tab, each with its own frame; **Acting as** at the top of the menu, or a player's name over its frame, chooses the one the tools act on, and **×** closes one. Reloading the page keeps every player's seat and saves. |
| **Test personal vs. voice mode** | Pass `--mode voice` (shared room across tabs, default when supported) or `--mode personal` (isolated solo room per tab). |
| **See what goes wrong** | **Issues** lists the calls the room refused, with the call as your code made it and the status, errors the activity threw and rejections nobody handled, with the file, line and stack, and a `stellarr.json` that changed or no longer validates. Repeats fold into one entry with a count. Thrown errors show when the frame runs `@stellarr/sdk` `0.6.3` or newer. |
| **Watch the room** | **Room** shows the revision, the host, the seats, the shared state, and your writes, messages, state and assignment against their limits. **End session** ends it for everyone in it and starts an empty room. **Players** lists who is in the room, with **Make host** under `authority: "host"` and **Remove**, which lets a player go as removing them from the channel does. |
| **Change the look** | **Look** sets the theme (dark, light or the system's), the accent, the language and the device the frame is told of: **Tablet** and **Phone** give the frame that device's size, shrunk to fit. **Game audio** (`0–100%`) tests your `session.media.volume` listener. |
| **Test a poor network** | **Network** delays every call to the room, drops one in ten `session.send` messages, or goes offline: calls fail without a status, the activity sees `reconnecting`, and after the grace period the room lets the player go. |
| **Simulate mic & camera** | When `permissions` declares `media.microphoneLevel` or `media.cameraTile`, **Devices** takes a local audio or video file that stands in for your voice or camera, looped, and a **Mute** for the microphone; without a file the activity gets your own device. Test consent prompts, mutes, stops and denials without hardware. |
| **Simulate GIF search** | When `permissions` declares `media.gifs`, searches answer from an offline set of generated images labelled with the query, with no network or key. **GIFs** in **Devices** turns GIFs off for this player or for the instance. |
| **Look at saved data** | **Data** shows the player's `session.progress` save, which you can view or delete, and what each scope of shared storage keeps, with **Browse** for the records, boards and files and **Clear shared data**. **Assets** there chooses how `session.assets` behaves. |
| **Check the package** | **Activity** shows the manifest as the simulator loaded it, the package's files, size and release, the frame's origin, and the warnings `stellarr validate` gives. |
| **Use full screen** | The button at the top of the menu puts the page in full screen with Stellarr's dock, so `session.shell.dock` holds, peeks and its height behave as on an instance. |
| **Meet an older host** | **Preferences** → **Host features as of SDK** gives the frame only what a host of that version offered, such as no `storage.mine` before `0.6.2`. **Preferences** also places the pill, turns off reloading on save, and hides the tools until the page reloads. |
| **Preview a dedicated origin** | Pass `--dedicated-origin` to frame the activity on its own `game-<hash>.localhost` origin with its own storage, as an instance with `STELLARR_ACTIVITY_DOMAIN` does. Without it you see the default instance. |
| **Pick a free port** | Pass `--port 0` to bind an available OS port. *Since `0.6.3`*, an edit to a file of the folder reloads every frame as you save, and the room keeps its state; restart `stellarr dev` only when you edit `stellarr.json`. |

---

## 3. Set up Vite and TypeScript (optional)

For larger projects with TypeScript, React, Svelte, PixiJS, or Three.js, install `@stellarr/sdk` as a dev dependency:

```sh
npm install --save-dev @stellarr/sdk
```

Set `base` in `vite.config.ts` so generated scripts, styles, and chunks resolve from the installed package directory.

```ts
import { defineConfig } from "vite";

export default defineConfig({ base: "./" });
```

A default instance serves each launch under `/_activity/<key>/`. Use relative URLs for your own assets, such as `./sprites.png`. A leading slash resolves from the instance root, and `stellarr dev` shows that mistake as an instance does: the file is not found. (With `--dedicated-origin` the package sits at the root of its own origin, which masks it.) `stellarr validate` warns when a published HTML file uses a root-relative `src` or `href` such as `/assets/game.js`. The warning names the file and URL. Paths under `/_stellarr/` are reserved for Stellarr and are allowed.

Import typed helpers directly from `@stellarr/sdk` and place `stellarr.json` inside your Vite `public/` folder so `vite build` copies it next to `dist/index.html`:

```ts
import { connect, type Participant } from "@stellarr/sdk";

interface QuizState {
  questionIndex: number;
  scores: Record<string, number>;
}

const session = await connect<QuizState>({
  initialState: { questionIndex: 0, scores: {} },
});
```

Run `vite build` (or `vite build --watch` in one terminal) and point the simulator at `dist/`:

```sh
npx stellarr validate --dir dist
npx stellarr dev --dir dist
```

> [!NOTE]
> During local development (`stellarr dev`) and live previews (`--instance`), `icon` in `stellarr.json` is optional so you can prototype immediately. Adding a `PNG`, `JPEG`, or `WebP` `icon` (`≤ 512 KiB`) is required only when running `stellarr validate` or `stellarr pack` for a release.

---

## 4. Adapt to theme, language, and device class

Every player in a shared voice room may use a different Stellarr color palette, UI language (`en`, `pl` or `de`), or device (`desktop`, `tablet`, or `phone`). Subscribe to the live observables so your UI updates immediately—even if a player switches settings mid-round:

```ts
// 1. Theme: mode ("dark" | "light") + 6 semantic hex colors
session.theme.subscribe(({ mode, colors }) => {
  const root = document.documentElement;
  root.dataset.theme = mode;
  for (const [token, value] of Object.entries(colors)) {
    root.style.setProperty(`--ui-${token}`, value);
    // background, surface, text, muted, accent, border
  }
});

// 2. Interface language (e.g. "en", "pl", or browser tag like "pl-PL" in local preview)
session.locale.subscribe((locale) => {
  document.documentElement.lang = locale;
  applyTranslations(locale.startsWith("pl") ? "pl" : "en");
});

// 3. Device class ("desktop" = fine pointer, "tablet" = coarse >= 600px, "phone" = smaller touch)
session.device.subscribe((device) => {
  document.documentElement.dataset.device = device;
});
```

If your activity only works on desktop screens (for example, keyboard-heavy games), set `"devices": ["desktop"]` in `stellarr.json`—mobile participants in the channel will see a clear *"Available on desktop"* badge instead of loading an unplayable frame.

---

## 5. Preview live with friends on a test instance

Before publishing a GitHub release, you can test your local `dist/` folder with real friends inside a voice channel on a development Stellarr instance (`STELLARR_ACTIVITY_DEV_ENABLED=true`; see [Configuration](../install/configuration.md#development-stack)):

1. Ask the instance owner to open **Cockpit → Integrations → Connect project for testing** and generate a single-use pairing code (`5 min` validity).
2. Upload your build from your machine:

   ```sh
   npx stellarr dev --dir dist --instance http://localhost:3000
   ```

3. Enter the pairing code when prompted. The CLI saves a 24-hour author credential in `~/.stellarr-preview`, uploads your bundle (`≤ 16 MiB`, `≤ 1,024` files), and prints a **Tester invite** code (valid up to `2 hours`).
4. Join a voice channel with your co-tester, open **Activity preview**, and paste the tester invite. Re-run step 2 anytime to push a fresh build, or tear down the preview early with:

   ```sh
   npx stellarr dev --dir dist --instance http://localhost:3000 --stop <tester-invite>
   ```

## Next steps

- **[Rooms, state, and saves](rooms-and-state.md):** Learn when to use shared state, host-authoritative commands, spectator seats, secret player hands, fast events, and persistent saves.
- **[Media, manifest, and publishing](media-and-publishing.md):** Wire up Game audio, voice-reactive inputs, camera tiles, and ship a release to Cockpit.
- **[API and CLI reference](api-reference.md):** Look up exact TypeScript signatures, error codes, and runtime limits.
