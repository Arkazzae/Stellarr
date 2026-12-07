# Writing a bot

A bot is a program that answers slash commands. A member types `/rzut 2d6` in a channel, Stellarr sends the command to your program, and your program returns one line of text that appears in the channel under the bot's name. `@stellarr/sdk/bots` is the server-side half of `@stellarr/sdk`: it keeps the connection to the instance, checks arguments against your handlers, and sends the replies.

This page is for the person who writes the bot. The instance owner and the server owners who admit and install it are described in [Bots](../admin/bots.md).

## What a bot is in v1

- **Commands only.** A bot answers a command a member chose to run, with one plain-text reply or a decline. It cannot read what is said in a channel, send a message nobody asked for, or choose where a reply goes.
- **Your program connects out.** The instance never connects to your program or to an address in your manifest. Your program opens one WebSocket to `/hubs/bots` and keeps it open, so it can run behind NAT.
- **One program, many installations.** A single connection serves every server that installed the bot. A program that serves several instances opens a separate connection to each, with the credential of each.

```mermaid
flowchart LR
    Manifest["stellarr.bot.json"] --> Owner["Instance owner admits it (Cockpit → Bots) and hands you a credential"]
    Owner --> Worker["Your program: connectBot()"]
    Worker -->|"wss://.../hubs/bots, Authorization: Bearer"| Instance["Stellarr instance"]
    Instance -->|"command.invoke"| Worker
    Worker -->|"reply or decline"| Instance
```

## Prerequisites

- **Node.js `22+`.** The SDK uses the runtime's own `WebSocket` and has no dependencies.
- `npm install @stellarr/sdk`, `0.6.1` or later: the first release with the `@stellarr/sdk/bots` entry point.
- A credential, which the instance owner generates in **Cockpit → Bots** and shows once.

## The manifest

The manifest is a UTF-8 JSON file named `stellarr.bot.json`. The instance owner imports it, and every server owner reviews what it says before installing.

```json
{
  "protocol": 1,
  "id": "dice",
  "version": "1.0.0",
  "name": "Dice",
  "description": "Roll dice in a selected channel.",
  "author": { "name": "Dice Club", "url": "https://dice.example" },
  "permissions": ["commands.respond"],
  "commands": [
    {
      "name": "rzut",
      "description": "Roll dice, for example 2d6.",
      "options": [
        { "name": "dice", "description": "Dice expression", "type": "string", "required": true }
      ]
    }
  ]
}
```

Every field shown is required. A command with no fields uses `"options": []`.

| Field | Rule |
| --- | --- |
| `protocol` | The integer `1`. |
| `id` | The bot's identifier, unique in the instance's catalog: 1 to 32 characters matching `^[a-z][a-z0-9-]{0,31}$`. |
| `version` | A [SemVer](https://semver.org) version. A new version must have higher precedence than the approved one. |
| `name` | Not blank, up to 64 bytes in UTF-8. It becomes the name shown on the bot's replies. |
| `description` | Not blank, up to 240 bytes. |
| `author.name` | Not blank, up to 64 bytes. |
| `author.url` | An `https://` link with a lowercase DNS host and no port, printable ASCII after it, at most 2,048 bytes. Informational: it carries no credentials. |
| `permissions` | A list that contains `commands.respond`, once, and nothing else. That is the only permission in v1. |
| `commands` | 1 to 32 commands. |
| `commands[].name` | Matches the same pattern as `id`. Unique among the commands. |
| `commands[].description` | Not blank, up to 240 bytes. |
| `commands[].options` | Up to 8 fields. Each `name` matches the same pattern and is unique within its command. |
| `options[].description` | Not blank, up to 240 bytes. |
| `options[].type` | `string`, `integer` or `boolean`. |
| `options[].required` | `true` or `false`. |

Other rules:

- The file is at most **64 KiB**. That limit binds before the others: 32 commands of 8 fields with every description at its limit come to about 95 KiB.
- **Unknown fields, duplicate keys and unsupported values are refused**, so the owners approve exactly what the file says. A field added to the format later will be a new `protocol` number, never an addition inside `1`.
- No name or description holds a control character (U+0000 to U+001F, U+007F to U+009F). Clients draw each one isolated for direction, so directional characters cannot reorder the text next to them.
- The manifest holds one name and one description per item, and command names are ASCII. Write them in the language of your audience: nothing in a manifest is translated.
- The instance binds each approved version to the SHA-256 digest of the bytes submitted. Submitting identical bytes again changes nothing. Reusing a version with different bytes is refused.

### Check a manifest

```sh
npx stellarr bot validate stellarr.bot.json
```

`stellarr bot validate` applies the rules above and names **every** fault, one to a line. It prints nothing but the summary when the file is valid:

```text
dice 1.0.0 · 1 command
```

```text
stellarr.bot.json: extra: unknown field.
stellarr.bot.json: id: must be 1 to 32 characters of a-z, 0-9 and -, starting with a letter.
stellarr.bot.json: version: must be a SemVer version.
```

It exits with `0` for a valid file and `1` for a faulty or unreadable one or a bad command line. The instance holds itself to the same rules, so a file that passes here is not refused for its format when the owner imports it. The instance reports the first fault it finds, and it also checks the version against what it has approved before.

## A complete bot: Dice

Dice answers `/rzut 2d6`. Make a folder with three files and install the SDK:

```sh
mkdir dice && cd dice
npm init -y
npm install @stellarr/sdk
```

`stellarr.bot.json` is the manifest above.

`worker.mjs`:

```js
import { randomInt } from "node:crypto";
import { readFile } from "node:fs/promises";
import { connectBot, decline } from "@stellarr/sdk/bots";

const { STELLARR_URL, STELLARR_BOT_TOKEN, ALLOW_PLAINTEXT } = process.env;
if (!STELLARR_URL || !STELLARR_BOT_TOKEN) {
  console.error("Set STELLARR_URL and STELLARR_BOT_TOKEN.");
  process.exit(2);
}

const manifest = JSON.parse(await readFile(new URL("./stellarr.bot.json", import.meta.url), "utf8"));

/** "2d6" -> "2d6 → 8 (3 + 5)", or null for anything this function cannot read. */
function roll(expression) {
  const match = /^(\d{1,2})d(\d{1,3})$/i.exec(expression);
  if (!match) return null;
  const count = Number(match[1]);
  const sides = Number(match[2]);
  if (count < 1 || sides < 2) return null;
  const dice = Array.from({ length: count }, () => randomInt(1, sides + 1));
  const total = dice.reduce((sum, die) => sum + die, 0);
  return `${count}d${sides} → ${total}` + (count > 1 ? ` (${dice.join(" + ")})` : "");
}

const bot = await connectBot({
  instance: STELLARR_URL,
  token: STELLARR_BOT_TOKEN,
  allowPlaintext: ALLOW_PLAINTEXT === "true",
  manifests: [manifest],
  commands: {
    rzut: ({ args }) => roll(args.dice) ?? decline("Use a form like 2d6: up to 99 dice with 2 to 999 sides."),
  },
});

process.on("SIGTERM", () => bot.close());
process.on("SIGINT", () => bot.close());

// Resolves when the SDK stops for good: 1000 after close(), 4001 when another worker took this credential,
// 4401 when the token was revoked or replaced. The SDK has already logged the reason. Exit with status 0 so a
// supervisor that restarts only on failure does not start this worker again in a loop.
const code = await bot.closed;
console.error(`Stopped (close code ${code}).`);
process.exit(0);
```

Points to notice:

- The handler returns text, or `decline(reason)` when it cannot read the expression. `roll` returns `null` for an expression it cannot read, and `??` turns that into a decline.
- `manifests` lets `connectBot` check, before it connects, that every declared command has a handler.
- `bot.closed` resolves when the SDK has stopped for good. The worker then exits instead of staying idle.

### Environment

| Variable | Meaning |
| --- | --- |
| `STELLARR_URL` | The instance's address, for example `https://chat.example.com`. Only the origin: no path. |
| `STELLARR_BOT_TOKEN` | The credential from **Cockpit → Bots**. Keep it in a secret store or an environment file, not in the repository. |
| `ALLOW_PLAINTEXT` | Optional. `true` lets the worker use a `http://` address; see [Plain connections](#plain-connections). |

### Run it

```sh
STELLARR_URL=https://chat.example.com STELLARR_BOT_TOKEN=<credential> node worker.mjs
```

The first connection that the instance accepts pairs the bot. Then the instance owner can tell the server owners to install it. Nothing is printed while the worker is healthy.

### Run it in a container

A `Dockerfile` next to the worker:

```dockerfile
FROM node:22-alpine
WORKDIR /app
COPY package.json package-lock.json ./
RUN npm ci --omit=dev
COPY stellarr.bot.json worker.mjs ./
USER node
CMD ["node", "worker.mjs"]
```

And a Compose service, with the credential in an `.env` file beside it:

```yaml
services:
  dice:
    build: ./dice
    restart: on-failure
    environment:
      STELLARR_URL: https://chat.example.com
      STELLARR_BOT_TOKEN: ${DICE_BOT_TOKEN}
```

`restart: on-failure` matters. The worker exits with status `0` when the SDK gives up for good (another worker took its place, or its credential was revoked), and a supervisor that restarts on every exit (`restart: always` or `unless-stopped` in Docker, `Restart=always` in systemd) would start it again, and again. With `on-failure` the container stays stopped, and its log says why. Because status `0` also means "stopped on purpose", watch the log or the instance's **Cockpit → Bots** page for a bot that is **Offline** when it should not be.

Run **one worker per credential**. A second one with the same credential takes the connection from the first, which then stops.

### Plain connections

The address must be `https://` or `wss://`. The SDK accepts `http://` or `ws://` only when you set `allowPlaintext: true`, and then only for a loopback address, a private address (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `::1`, `fc00::/7`, `fe80::/10`) or a host name of one label such as `api`. Anything else is rejected before a request is made. That is for a worker that reaches the instance over a network it controls, where no certificate matches the name.

Two things to know before you use it:

- The container Nginx that ships with Stellarr serves `/hubs/bots`, and nothing else, over plain HTTP on its own port 80 to a peer on a private address that is not listed in `STELLARR_TRUSTED_PROXIES`. Every other path, and every other peer, still gets a redirect to HTTPS, which the SDK refuses. A worker in a container on the same Docker network as the instance can therefore use the instance's container name. With the default Compose file the container is `stellarr` and the network is `stellarr_default`:

  ```yaml
  services:
    dice:
      build: ./dice
      restart: on-failure
      environment:
        STELLARR_URL: http://stellarr
        ALLOW_PLAINTEXT: "true"
        STELLARR_BOT_TOKEN: ${DICE_BOT_TOKEN}
      networks: [stellarr]

  networks:
    stellarr:
      name: stellarr_default
      external: true
  ```

  A host listed in `STELLARR_TRUSTED_PROXIES` is treated as a proxy, not as a worker, and gets the redirect unless it sends `X-Forwarded-Proto: https`. Do not publish the plain port beyond the host: behind Docker's userland proxy, rootless Docker or Docker Desktop, an outside client of a published port can appear as a private address, so the default Compose file publishes it on the host's loopback only. Without this setup, use the instance's public `https://` address, even from a container on the same host, or point the worker at a proxy of yours that speaks plain HTTP and forwards as the [reverse proxy page](../install/reverse-proxy-and-tls.md#run-behind-a-reverse-proxy) describes.
- In the [split Compose deployment](https://github.com/Arkazzae/Stellarr/tree/main/deploy/services) the `api` service listens on port 5000 inside the Compose network without a published port. A worker on that network could use `http://api:5000` with `allowPlaintext: true`. Do not publish that port to reach it from elsewhere.

## `connectBot`

```ts
import { connectBot, decline } from "@stellarr/sdk/bots";

const bot = await connectBot({ instance, token, commands /* , options */ });
```

| Option | Type | Meaning |
| --- | --- | --- |
| `instance` | `string` | **Required.** The instance's origin: `https://chat.example.com` or `wss://chat.example.com`. The path is always `/hubs/bots`; an address with a path, a query, a fragment or credentials is refused. |
| `token` | `string` | **Required.** The credential. It is sent in an `Authorization: Bearer` header to this origin only, and a redirect is never followed. |
| `commands` | `Record<string, CommandHandler>` | **Required.** One handler per command name, across every revision the worker serves. |
| `manifests` | `(BotManifest \| string \| Uint8Array)[]` | The manifests this worker serves: parsed objects, JSON text or bytes. `connectBot` rejects before it connects if one is invalid or declares a command with no handler, and logs every pinned revision that has no manifest. |
| `allowPlaintext` | `boolean` | Allow `ws://` and `http://` for a loopback address, a private address or a one-label name. Default `false`. |
| `ca` | PEM `string`, `Uint8Array`, or a list of them | A certificate or authority for an instance whose certificate no public authority signed. See [A private certificate](#a-private-certificate). |
| `logger` | `{ info?, warn?, error?, log? }` | Where the SDK writes what an operator needs to see. Default `console`, each line starting with `[stellarr bots]`. |
| `signal` | `AbortSignal` | Stops the worker. `connectBot` keeps retrying a connection it cannot make for as long as it runs, so this is how to give up. Aborting after it resolved closes the bot as `bot.close()` does. |

It returns a `Bot`:

| Member | Meaning |
| --- | --- |
| `closed` | A `Promise<number>` that resolves with the close code when the SDK stops for good: `4001` (superseded), `4401` (credential refused), or `1000` after `close()`. |
| `close()` | Stops the worker, with no reconnection and no more retries, and resolves like `closed`. |

When does it settle? `connectBot` rejects, before any request, for an address or an option the SDK refuses. Otherwise it resolves once the first connection has settled: after the instance sent `ready`, or when the instance refused the credential (4401, and `closed` has already resolved) or reported the bot disabled (4403, and the SDK tries again once a minute). While the instance cannot be reached it **does not settle**: it logs the cause and retries until `signal` aborts, which rejects it with the signal's reason.

### What a handler receives

A handler is `(context) => string | Decline | Promise<string | Decline>`. The context holds the fields of the instance's `command.invoke` frame, and nothing else:

| Field | Meaning |
| --- | --- |
| `interactionId` | The id of this invocation. |
| `installationId` | The installation: one bot on one server. |
| `serverId`, `channelId` | Stellarr's own ids for the server and the channel. |
| `actorId` | An opaque identifier for the member who used the command. See below. |
| `manifestVersion` | The revision this installation is on. It names the exact shape of `args`. |
| `name` | The command's name. |
| `args` | An object with one value per option the member filled in: a trimmed string, a safe integer or a boolean. An optional option that was left empty is absent. |
| `expiresAt`, `ttlMs` | When the 15-second window ends (UTC, RFC 3339), and how many milliseconds were left when the instance wrote the frame, for a worker whose clock differs from the instance's. |

The instance has already checked the arguments against the manifest: a missing required value, an unexpected argument or a wrong type never reaches your handler. A `string` is trimmed, has 1 to 512 bytes and no control characters; an empty one counts as omitted.

**`actorId`** is the same for the same member within one installation. It is derived so that your program cannot learn the account behind it, cannot match the member across servers, and gets a new value for the member when the bot is reinstalled. Use it as a key for per-member data on one server.

**What a handler never receives:** the member's account id, name, profile or roles, other messages, direct messages, voice data, or anything said in the channel apart from the command. Do not expect it, and do not ask members to type it in.

> [!IMPORTANT]
> What a member types into a command goes to you. Server owners are told so before they install, but treat it as personal data: do not log arguments you do not need, and say in your bot's description what you keep.

### Replies

A handler that returns text sends it as the reply. The reply:

- is 1 to **2,000 UTF-16 units** (an emoji outside the basic plane counts as two) and not blank, measured after white space is trimmed from both ends (the instance trims it too);
- is plain text with the rules of a [webhook message](../admin/webhooks.md#how-a-message-looks-to-members): `@name`, `@everyone` and `@here` stay plain text and notify nobody, no preview is fetched, and a labelled link shows as its literal text;
- appears under the bot's name with a `bot` label and a line naming the member who used the command and the command, and carries no reference to another message;
- always lands in the channel where the command was used. A destination or an author in a frame is invalid.

A handler may be `async`. The reply has to commit within **15 seconds** of the instance accepting the command, and a worker that neither replies nor declines produces a timeout for the member. A reply that arrives after the window is not sent, and the SDK logs it. A reply computed in time that the instance has not acknowledged when the window ends is logged too: as not sent if the connection was down the whole time, or, if it was sent, as having had no receipt, which leaves open whether the instance took it.

A reply the SDK computed is kept. If the connection drops after your handler returned, the SDK sends the **same text** again over the new connection, without calling the handler again, until the instance acknowledges it, says a retry cannot help, or the window ends. For dice this keeps the original roll. The instance returns the first message for an identical retry within five minutes, even when that message was deleted since, and refuses a different text.

If the instance refuses an answer, the SDK logs the code. It sends again only after `rate_limited`, which carries the delay to wait, and only if that delay fits in the window. The other codes are `invalid_reply`, `unknown_interaction`, `access_revoked`, `expired` and `conflict`.

### Declines

`decline(reason?)` ends the invocation without a message. The member alone sees a notice at once, with your `reason` as literal text attributed to the bot, so they do not wait out the window.

- `reason` is optional, up to 200 UTF-16 units and without control characters. A reason that is empty, longer or has a control character is dropped with a warning in the log, and the decline is sent without it.
- The reason is kept with the invocation until housekeeping deletes it. No message, audit entry or log has it. Only the member who used the command sees it, so a decline is also the one way v1 lets you say something privately.

Other outcomes:

| Handler | What the SDK does |
| --- | --- |
| Throws, or returns a rejected promise | Sends a decline with no reason and logs the error, so a bug does not cost the member the full window. |
| Returns anything other than text or `decline(...)` | Declines and logs it. |
| Returns text that is blank, over 2,000 units or too large for a frame | Declines and logs it. |
| No handler for the command's name | Declines at once with no reason and logs it. |

### Several revisions in one worker

When you release a new version of the manifest, installations whose owners have not accepted it yet keep working on the old revision, with the old commands and options, for a number of days the instance owner sets (30 by default). Your worker serves both at once. `commands` is keyed by command name across every revision, and `manifestVersion` in the context tells you which shape `args` has:

```js
import { readFile } from "node:fs/promises";

const read = name => readFile(new URL(name, import.meta.url), "utf8").then(JSON.parse);

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  manifests: [await read("./manifests/1.0.0.json"), await read("./manifests/1.1.0.json")],
  commands: {
    rzut: ({ args, manifestVersion }) => {
      // 1.1.0 added the optional boolean `details`; under 1.0.0 it is never present.
      // Here `roll` returns { total, full } as text, or null.
      const result = roll(args.dice);
      if (result === null) return decline("Use a form like 2d6.");
      return manifestVersion === "1.0.0" || args.details !== true ? result.total : result.full;
    },
  },
});
```

The `ready` frame lists the revisions in use and the limit in days, and a `revisions.changed` frame follows whenever the list changes. The SDK compares that list with the manifests you passed and logs each revision that has installations and no manifest, so a missing handler shows in your log and not in a member's timeout.

**Order of release:** deploy a worker that handles the new revision first, then ask the instance owner to approve it. From the approval on, an installation whose owner accepts it is sent commands in the new shape. Options are pinned without exception: an installation on 1.0.0 keeps sending an option that 1.1.0 removed, until its owner accepts. A command removed in the approved revision stops being called at once on every installation.

### Reconnection

The SDK reconnects after transport loss with exponential backoff and jitter, starting at about half a second and capped at 30 seconds. A connection that reaches `ready` resets the backoff. The connection attempt itself gives up after 10 seconds, and a connection on which nothing has arrived for twice the ping interval (40 seconds by default) counts as lost.

The instance sends `{"type":"ping"}` after 20 seconds without a frame, and the SDK answers each with `{"type":"pong"}`. The instance closes a connection from which nothing has arrived for 45 seconds.

Commands are never queued or replayed. A command that arrives while your worker is disconnected is not sent later, and one the worker held when it disconnected is answered over the new connection if the worker still has its reply, and otherwise times out.

### Close codes

The close code is how the instance tells a worker why. The SDK acts on them like this:

| Code | Meaning | The SDK |
| --- | --- | --- |
| 1001 | The instance heard nothing from the worker for 45 seconds. | Reconnects. |
| 1002, 1009 | An unreadable envelope or a frame of an unknown type; a message over the limit. | Logs it and reconnects with backoff. |
| 1012 | The instance is restarting. | Reconnects with backoff. |
| 1013 | The instance is overloaded, or this connection would take over from another within 5 seconds. | Reconnects with backoff. |
| 4001 | A newer connection with the same credential took over. | Stops. `bot.closed` resolves with `4001`. |
| 4401 | The credential is unknown, revoked or replaced. Replacing it, changing the operator, removing the bot and restoring a backup all do this. | Stops. `bot.closed` resolves with `4401`. The operator needs a new credential. |
| 4403 | The bot is disabled in Cockpit. | Tries again once a minute, so enabling it again needs nothing from you. |
| Anything else | For example `1011`, an internal failure of the instance. | Logs it and reconnects with backoff. |

A refused upgrade before any close code (HTTP 401 for a header the instance cannot read, or 429 after more than 30 failed attempts a minute from one address, or a proxy that does not forward WebSocket upgrades or the `Authorization` header) reaches the SDK only as a connection that could not be opened, and it retries with backoff. If the log keeps saying so, check the address, the proxy and the credential in that order.

### A private certificate

An instance on a self-signed certificate, or one that a private authority signed, has to be trusted explicitly. Pass the certificate, or its authority, as `ca`:

```js
import { readFile } from "node:fs/promises";

const bot = await connectBot({
  instance: "https://chat.internal.example",
  token: process.env.STELLARR_BOT_TOKEN,
  ca: await readFile("./stellarr-ca.pem"),
  commands,
});
```

With `ca` the instance is verified against it **alone**, in place of the public authorities. There is no option that turns verification off.

`ca` depends on the runtime: it relies on the plain `Agent` that Node's global `WebSocket` uses by default, which is an undocumented detail of Node 22 and 24, as measured. If your application replaced the global dispatcher or you run another runtime, `connectBot` rejects instead of connecting unverified.

## Without the SDK

The SDK is optional. A program in any language can speak the protocol directly:

- Open `wss://<instance>/hubs/bots` with the WebSocket subprotocol `stellarr.bot.v1` and the header `Authorization: Bearer <credential>`. A browser cannot set that header, and no `Origin` or cookie is used.
- Each frame is one UTF-8 JSON object in a text message, up to 32 KiB, with a `type`: `ready`, `revisions.changed`, `ping` and `command.invoke` from the instance; `pong`, `interaction.reply` and `interaction.decline` from you; and `interaction.result` and `interaction.error` back from the instance.
- Ignore frame types and fields you do not know. Send a frame or field added later only when `ready.features` names it.
- Treat a connection on which nothing has arrived for twice `pingIntervalMs` as lost.

The [bot contract](../../sdk/BOT-CONTRACT.md) has the exact frames, the error codes, the receipt rules for retried replies and the close codes.
