# Media, manifest, and publishing

Activities run inside a sandboxed origin with direct `getUserMedia` and `getDisplayMedia` disabled for privacy. Instead, Stellarr provides a built-in **Game audio** mixer plus two consented media capabilities—microphone voice levels and host-rendered camera tiles—and GIF search through the instance's GIF provider, alongside deterministic release packaging for **Cockpit → Activities**.

The sandbox does allow ordinary browser downloads. To save a file such as a replay GIF, turn it into a `Blob`, give it an object URL, and click an `<a download>` link. No SDK call or manifest permission is involved:

```ts
const link = document.createElement("a");
link.href = URL.createObjectURL(gifBlob);
link.download = "replay.gif";
link.click();
```

---

## 1. Respecting the Game audio slider (`session.media.volume`)

Every running activity has a **Game audio** control: a mute button beside the activity's name in the call bar, and a slider (`0–100%`) in its settings next to the call volume, so each listener can turn down background music or sound effects locally without muting voice chat or affecting anyone else.

No manifest permission is needed—wire `session.media.volume` (`0..1` number) to your Web Audio master `GainNode` or HTML `<audio>` / `<video>` elements at startup:

```ts
const audioCtx = new AudioContext();
const masterGain = audioCtx.createGain();
masterGain.connect(audioCtx.destination);

// Apply initial slider position and react to live changes:
masterGain.gain.value = session.media.volume.get();
session.media.volume.subscribe((volume) => {
  masterGain.gain.setTargetAtTime(volume, audioCtx.currentTime, 0.015);
});
```

---

## 2. Consented microphone and camera inputs

Declare requested device capabilities in `stellarr.json` under `"permissions"`:

```json
{
  "permissions": ["media.microphoneLevel", "media.cameraTile"]
}
```

Both capabilities follow a **two-tier consent model**:

1. **Instance owner review:** Cockpit displays requested permissions before installing or updating the activity.
2. **Per-session player consent:** Calling `.open()` prompts that specific player (even if their mic or camera is already on in the voice call) and adds a **Stop** button beside their call controls.

### Voice-reactive games (`media.microphoneLevel`)

Streams a normalized `0..1` speech level from the consenting player's microphone without exposing raw audio samples to game scripts:

```ts
try {
  const mic = await session.media.microphoneLevel.open();

  const unsubscribe = mic.subscribe((level) => {
    // level is 0..1 (automatically 0 while the player mutes their call mic)
    meterBar.style.transform = `scaleX(${level})`;
    if (level > 0.65) triggerJump();
  });

  mic.onEnded((reason) => {
    unsubscribe();
    // Player clicked Stop, muted/unplugged device, or closed session:
    enableSpacebarFallback(reason);
  });
} catch {
  // Player declined the consent prompt — fall back to keyboard/touch controls:
  enableSpacebarFallback("declined");
}
```

### Performer camera overlays (`media.cameraTile`)

Calling `open()` asks the player for permission to share their camera with this activity, including when their call camera is already on. In installed activities, Stellarr sends video over WebRTC through a dedicated media room. Only players who have joined the activity can receive it. A player can stop sharing from the activity bar or by leaving the game. The game positions the tile and Stellarr plays the video above the iframe. Camera tracks and pixels stay in the parent page.

```ts
// 1. On the active performer's client, ask permission to share their camera tile:
const camHandle = await session.media.cameraTile.open();
camHandle.onEnded(() => notifyTurnCameraStopped());

// 2. On EVERY viewer's client, mount the performer's tile over a placeholder element:
const stageSlot = document.getElementById("performer-slot")!;
const unmountTile = session.media.cameraTile.mount(currentPerformerId, stageSlot);

// Hide the tile while the viewer's pause menu is open.
unmountTile.setVisible(false);
// Restore it when the menu closes.
unmountTile.setVisible(true);
// Call unmountTile() when the round ends or the performer changes.
```

`mount()` tracks `stageSlot.getBoundingClientRect()` while the tile is visible and reads the current bounds when it is shown again.

Hiding the tile affects this viewer only. The performer can stop sharing at any time using the activity bar.

### External players and embeds (`session.media.embed`)

Declare the provider's hostname in `stellarr.json` under `connects`, then pass its HTTPS **embed URL** and a sized placeholder to `mount()`. The provider must support framing on your instance. Use the provider's embed URL format and include any parameters it requires. A normal share link may lead to a page that refuses framing.

```ts
const player = session.media.embed.mount(embedUrl, playerSlot, {
  title: "Watch together",
  onMessage(data) { handlePlayerEvent(data); },
});

function showPauseMenu(open: boolean) {
  player.setVisible(!open);
  pauseMenu.hidden = !open;
}
// Call player.destroy() when the viewer leaves this screen.
```

Showing the player again keeps its iframe and playback position. Playback and audio can continue while it is hidden. To control playback, use the provider's own message format with `player.postMessage(data)`. The optional `onLoad()` callback signals that the iframe loaded. Providers with a separate ready event deliver it through `onMessage(data)`.

On the default instance hostname, Stellarr draws the embed above the activity and limits the frame to hosts approved for that installation. In local previews and activities with a dedicated origin, the iframe lives inside the placeholder.

### Testing media without physical devices

The local simulator and private development previews use an image relay to simulate camera tiles. Install the activity on a test instance to exercise WebRTC and call coexistence.

In `npx stellarr dev`, declaring `media.microphoneLevel` or `media.cameraTile` adds a row for each to **Devices** in the simulator's tools (the menu behind the Stellarr pill, *since `0.6.3`*): **Microphone level** and **Camera tile**, each with **Choose a file**, and **Mute** for the microphone. A chosen file stands in for every player of the page, looped; without one the activity gets your own microphone or camera.

1. Choose any local audio (`.wav`, `.mp3`, `.ogg`) or video (`.mp4`, `.webm`) file in **Devices**.
2. Trigger `.open()` inside your game and click **Allow** in the Stellarr prompt. While it runs, a chip beside the pill shows it with its **Stop**.
3. Open **New player** in a second tab, or **Beside this one** in **Players**, to watch the live camera tile or resulting gameplay, and test **Deny**, **Mute**, and **Stop** transitions deterministically. Choosing another file while a device runs ends it, as a device that changed.

---

## 3. GIF search (`media.gifs`)

A party game can let each player search GIFs for a prompt and show everyone's picks. Declare the permission in `stellarr.json`:

```json
{
  "permissions": ["media.gifs"]
}
```

The activity's frame never contacts a GIF provider. The Stellarr page around it searches the instance's [GIF provider](../admin/gif-providers.md) and fetches each GIF itself, under the rules chat follows: the GIF switch and the provider chosen in **Cockpit → Integrations**. The provider is GIPHY or a custom one, and the frame is not told which. It receives GIF ids, descriptions, sizes and image bytes, never a provider's address, a key or analytics. Searches use the player's interface language; an empty query lists the provider's trending or popular GIFs.

| | GIPHY | Custom provider |
| --- | --- | --- |
| Who fetches | Each player's browser, directly from GIPHY; nothing passes through the Stellarr server | The Stellarr server, which serves the bytes to the page from the instance |
| Player's own setting | Each player's GIPHY setting under **Settings → Privacy** applies (`declined`) | None; `declined` does not occur |
| Attribution | GIPHY's mark in the activity bar, and GIPHY's analytics | Neither |
| Content rating | GIPHY's `pg-13` | The provider's own |

Treat an id as an opaque string of at most 66 characters from `A-Z a-z 0-9 . _ -`. A GIPHY id and a custom provider's id look different (the latter starts with `c.`); after the operator switches provider, an id of the other kind answers `notFound`.

Put GIF **ids** in shared state and let every client load each id itself:

```ts
import type { GifError } from "@stellarr/sdk";

// The player searches, sees the results through showPick(item.id, …), and chooses one.
const { items } = await session.media.gifs.search(prompt.value, { limit: 12 });
async function choose(id: string) {
  await session.state.set({ ["pick-" + session.context.me.id]: id });
}

// Every client shows every pick from the shared state.
async function showPick(id: string, slot: HTMLElement) {
  try {
    const gif = await session.media.gifs.load(id); // "preview" by default, or "full"
    const image = new Image(gif.width, gif.height);
    image.src = gif.url; // a blob: URL made inside the frame
    image.alt = gif.alt ?? "GIF";
    slot.replaceChildren(image);
    return gif; // call gif.release() when the round ends
  } catch (error) {
    slot.textContent = (error as GifError).code === "declined"
      ? "GIFs are off in your privacy settings."
      : "This GIF could not be shown.";
  }
}
```

`load()` resolves to `{ url, type, width, height, alt?, release() }`. The `url` works in an `<img>` at once. `release()` revokes it, and closing the session revokes the rest. `"preview"` is the provider's small rendition, about 200 pixels wide; `"full"` is up to about 480 pixels and larger. Keep the image you loaded while you show it instead of loading the id again.

Every rejection carries `error.code`, so the game can choose what each player sees:

| `error.code` | Meaning | What to show |
| --- | --- | --- |
| `permission` | The manifest lacks `media.gifs`. | Nothing: fix the manifest. |
| `unavailable` | The instance offers no GIFs, or the activity runs outside Stellarr. | Hide the GIF parts, for example let the player type a caption. |
| `declined` | GIPHY only: this player turned GIPHY off. Other players' picks stay hidden for them too. | Say that GIFs are off in their privacy settings, and show other picks as placeholders. |
| `rateLimited` | This frame, or the instance's shared GIF provider, was asked too often. | Wait, then try again. |
| `notFound` | The provider has no such GIF any more, or the id belongs to a provider the instance no longer uses. | Skip the pick. |
| `failed` | The provider could not be reached, sent an unusable image, or did not answer in time. | Offer to try again. |

Each frame may search `30` times and load `120` GIFs per minute, with `4` loads in flight, because the instance's one GIF provider also serves chat. Wait for a pause in typing before searching. The [contract](../../sdk/CONTRACT.md#4-packaging-cockpit-lifecycle-and-limits) lists every limit.

When the provider is GIPHY, once the activity has searched or shown a GIF, Stellarr puts GIPHY's mark in the activity bar. GIPHY requires this attribution, so the activity does not need to draw its own. Under a custom provider no mark is shown and no GIPHY analytics are sent.

In `npx stellarr dev`, `media.gifs` answers from an offline set of generated SVG images labelled with the query, without a network or a key (`type` is `image/svg+xml` there; on an instance it is `image/gif` or `image/webp`, whichever the provider). Picks load in every **New player** tab. **GIFs** in **Devices** switches the page between **On**, **Off for this player** (`declined`) and **Off on the instance** (`unavailable`).

---

## 4. Pointer lock, the keyboard, clipboard and keeping the screen on

A first-person game needs the mouse, a party game copies its room code, and a film should not let the screen sleep. Declare each in `stellarr.json`:

```json
{
  "permissions": ["input.pointerLock", "clipboard.write", "display.wakeLock"]
}
```

| Permission | What the frame gets | Browser API |
| --- | --- | --- |
| `input.pointerLock` | `allow-pointer-lock` in the frame's sandbox | `element.requestPointerLock()`, in a click |
| `clipboard.write` | `clipboard-write` in the frame's `allow` and its `Permissions-Policy` | `navigator.clipboard.writeText()` or `write()`, in a click |
| `display.wakeLock` | `screen-wake-lock` in the frame's `allow` and its `Permissions-Policy` | `navigator.wakeLock.request("screen")` |

Cockpit shows each declared permission before the owner installs the release and marks a new one on update; installing approves it. Players are not asked again: the browser already requires a click for pointer lock and the clipboard, and releases a wake lock when the page is hidden. The frame can never read the clipboard. Undeclared, each call fails as it always has.

`session.capabilities` names the granted ones, so the game can choose before it calls:

```ts
const mouseLook = session.capabilities.includes("input.pointerLock");
canvas.addEventListener("click", () => {
  if (mouseLook) void canvas.requestPointerLock();
});
```

Esc always gives the pointer back, and the browser blocks taking it again without another click. In full screen one Esc also leaves full screen (unless the activity has [the keyboard](#the-keyboard-in-a-game)), and `requestFullscreen()` uses up the click it runs in, so ask for full screen and pointer lock in separate clicks. While the pointer is locked the player cannot reach Stellarr's dock with the mouse; Esc frees it. `stellarr dev` grants the same permissions to the same frame.

### The keyboard in a game

*Since `0.6.4`.* On Windows and Linux a player who crouches with Ctrl and walks with W presses Ctrl+W, which closes the tab. Declare `input.keyboardLock`, and hold the keys while a round runs:

```json
{ "permissions": ["input.keyboardLock", "input.pointerLock"] }
```

```ts
const { keyboard } = session.shell;
let keys = keyboard.hold();      // the round starts

function openMenu() {
  document.exitPointerLock();
  keys.release();                // in a menu the browser's shortcuts work again
}
window.addEventListener("keydown", event => {
  if (event.key === "Escape" && keyboard.get().locked) openMenu();
});
keyboard.subscribe(({ locked }) => {
  hint.textContent = locked ? "Hold Esc to leave full screen" : "";
});
```

| Where | With the permission | With a `hold()` as well |
| --- | --- | --- |
| Full screen, `locked` | Every key reaches the activity, Esc included. Holding Esc leaves full screen, as the browser says on the way in | Browser shortcuts do nothing else, so Ctrl+W is only the game's |
| Full screen, not `locked` (the browser has no keyboard lock, or refused) | One Esc leaves full screen | Shortcuts the browser lets a page keep do nothing else, and closing the tab asks first |
| A window | Nothing changes | The browser still takes Ctrl+W, Ctrl+T and Ctrl+N, but asks before the tab closes. Ctrl+S, Ctrl+R and the like do nothing |

Browsers give the lock only to the page, never to a frame, so `navigator.keyboard.lock()` in the activity always fails and Stellarr takes the lock for it: Chrome and Edge once the activity has the screen, Firefox from 151 and Safari from 26.4 with the request for full screen. With the lock on in Chrome, one Esc no longer frees a locked pointer, so call `document.exitPointerLock()` when you open the menu.

A hold leaves F11, F12 and everything that types or edits in a text field alone. Release it in menus and lobbies: a tab that always asks before it closes is a nuisance. `stellarr dev` does the same in full screen from its tools' menu, and asks before its tab closes too.

## 5. Frame limits: workers, threads and audio

These were measured in Chrome in the default frame (an instance without `STELLARR_ACTIVITY_DOMAIN`, and `stellarr dev`) and in the dedicated-origin frame (`STELLARR_ACTIVITY_DOMAIN`, and `stellarr dev --dedicated-origin`).

| Need | Default (opaque origin) | Dedicated origin |
| --- | --- | --- |
| `new Worker(url)` from a package file | Refused for the `null` origin | Works |
| Worker from a `blob:` URL | Classic workers work, with `importScripts`, `fetch` and `WebAssembly.instantiateStreaming` of package URLs and `OffscreenCanvas` WebGL2. Module blob workers do not load. The worker is **not a secure context**: no WebGPU, WebCodecs, `crypto.subtle`, IndexedDB or OPFS | Works as a secure context, with WebGPU |
| Shared and service workers | Refused | Work |
| `SharedArrayBuffer`, WebAssembly threads | Unavailable: the frame is not cross-origin isolated, so shared memory cannot reach a worker | Unavailable, for the same reason |
| `audioWorklet.addModule()` | Works with a package URL | Works with a package URL |
| Browser storage | `localStorage`, IndexedDB, the Cache API, OPFS and cookies throw; use `session.progress` | Works, per release origin |
| `Range` requests | `bytes=N-M` and `bytes=N-` only (the frame fetches across origins, and other forms need a preflight the instance refuses) | Every single range |

Load an AudioWorklet processor from a file in the package. A `blob:` or `data:` module is refused because the frame's `script-src` does not list `blob:`:

```ts
await audioContext.audioWorklet.addModule(new URL("./mixer-processor.js", import.meta.url));
```

On the default frame, run GPU work on the page itself (or in the dedicated-origin mode), and give blob workers the CPU work that needs no secure context.

## 6. Complete `stellarr.json` manifest guide

Place `stellarr.json` beside `index.html` at the root of your published folder (`public/stellarr.json` in Vite):

```json
{
  "protocol": 1,
  "id": "synctube",
  "name": "SyncTube",
  "description": "Watch videos together in frame-accurate sync.",
  "version": "1.2.0",
  "icon": "icon.webp",
  "cover": "cover.webp",
  "devices": ["desktop", "tablet", "phone"],
  "launchModes": ["voice"],
  "authority": "host",
  "seats": 25,
  "permissions": [],
  "connects": [
    {
      "host": "www.youtube-nocookie.com",
      "why": "Embeds the privacy-enhanced YouTube video player."
    }
  ]
}
```

### Declaring external origins (`connects`)

By default, Stellarr serves every activity with a strict `Content-Security-Policy` blocking third-party scripts, styles, fonts, analytics, and `fetch`/`WebSocket` calls (`default-src 'self'`).

- Bundle your fonts, icons, WASM, and libraries inside your static build whenever possible so participants leak zero IP traffic outside their Stellarr server.
- When an activity genuinely requires an external service (such as an embedded player or public API), list each lowercase hostname in `connects` (up to `64` entries) with a clear `why` explanation (`≤ 1024` bytes). Cockpit shows every host and reason to the instance owner during installation and whitelists `https://<host>` upon approval.

---

## 7. Packaging and publishing releases

### Validate and build deterministic archives

Before cutting a release, verify your manifest, artwork magic bytes (`icon ≤ 512 KiB`, optional `cover ≤ 2 MiB`), and file limits (256 MiB by default and up to 8,192 files). Match the [instance limit](../install/configuration.md) before validation. For example, use `export STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB=512` for an instance configured for 512 MiB. The ZIP and its expanded contents must each fit the limit.

```sh
npx stellarr validate --dir dist
npx stellarr pack --dir dist --out release
```

`stellarr pack` normalizes timestamps and file modes so identical builds always produce the exact same SHA-256 hash, writing two artifacts into `release/`:

- `synctube-<16-char-sha256>.zip` — deterministic archive with `index.html` and `stellarr.json` at its root.
- `stellarr-release.json` — release index read by Cockpit (`protocol`, `id`, `name`, `version`, `asset`, `sha256`, `bytes`).

Dotfiles, `node_modules`, `_stellarr`, `package.json`, `package-lock.json`, symbolic links, the `--out` folder and any folder holding a `stellarr-release.json` are left out, and `validate` and `pack` name each with the reason. Every other file is packaged. A file whose extension Stellarr has no type for is served as `application/octet-stream`, and `validate` and `pack` list those too, so a stray `.map` or source file shows before it ships.

### Publish on GitHub Releases (single or monorepo)

One GitHub repository can host either a single activity or dozens of independent activities side by side:

1. Tag the release as `<id>/v<version>` matching `id` and `version` in `stellarr.json` (for example, `synctube/v1.2.0`).
2. Attach the generated `.zip` file and `stellarr-release.json` to that GitHub Release (see the [reference GitHub Actions workflow](https://github.com/Arkazzae/StellarrActivities/blob/main/.github/workflows/release.yml)).

### Install and update in Stellarr Cockpit

1. Open **Cockpit → Activities → Add activity** and paste your GitHub repository URL (or a direct release URL). Installed packages run on the instance's existing HTTPS address out of the box (always use package-relative asset paths and `/_stellarr/sdk/v1.js`); configure `STELLARR_ACTIVITY_DOMAIN` only if an activity requires origin-bound browser storage ([Configuration: Address and TLS](../install/configuration.md#address-and-tls)).
2. Select the activity from the picker, review its size, permissions, and `connects` hosts, and click **Install and enable**.

When you publish a higher SemVer tag later, Cockpit offers **Update**, highlights any changed permissions or external hosts before approval, and lets any in-progress sessions finish undisturbed on their original release origin.

### Install from a file

An activity from a private repository, or from none, does not need a public release. The instance owner opens **Cockpit → Activities → Add activity → File**, chooses the `.zip` that `stellarr pack` wrote (`stellarr-release.json` is not needed) and reviews the same size, permissions and hosts before **Install and enable**.

- **Updating:** the instance has no repository to check, so there is no update notice. Pack a higher version with the same `id`, then choose **Update from a file** in the activity's menu. The review marks what changed, as for a release from GitHub.
- **One way in per installation:** an activity installed from a file is updated from a file, and one installed from a repository from that repository. To change over, uninstall it first; that deletes its shared storage too.
- **Files on players' devices:** off for an activity installed from a file, because a copy would outlive the person's account on the instance. Each launch then downloads what it needs through [`session.assets`](api-reference.md#files-of-the-release-sessionassets) again. The owner turns copies on in the activity's **Details** with **Keep files on players' devices**, which is worth it for large packs. For an activity from a public repository the switch starts on.

The file is sent in parts, so a proxy's limit on one request does not matter as long as it lets `8 MiB` through. A file that was sent waits `30` minutes for the owner's decision and is then deleted.
