# Writing a bot

A bot is a program that answers slash commands, answers members who write to it, posts messages of its own, plays sound in a voice channel, or does several of these. A member types `/rzut 2d6` in a channel, Stellarr sends the command to your program, and the text your program returns appears in the channel under the bot's name. A member writes `@recap what did I miss?`, and your program reads what was said before and answers. Or something happens elsewhere, such as a push to a repository, and your program posts it. `@stellarr/sdk/bots` is the server-side half of `@stellarr/sdk`: it keeps the connection to the instance, calls your handlers, and sees that a reply or a message arrives once.

This page is for the person who writes the bot. The instance owner and the server owners who admit and install it are described in [Bots](../admin/bots.md).

If you only want to post from a script or a CI job, an [incoming webhook](../admin/webhooks.md) needs no program that stays connected. A bot is worth it when it answers commands, posts in several channels or servers, or has to know what became of a message.

## What a bot is in v1

- **It answers commands.** A member chooses to run one, and the bot gives one text reply in that channel or declines. It does not choose where a reply goes.
- **It answers members who write to it,** if its manifest asks for that: `@` and the bot's `id` in a message, or a reply to one of the bot's messages. See [Conversations](#conversations).
- **It posts messages of its own,** if its manifest asks for that and only in the channels a server's owner chose for it. See [Messages of its own](#messages-of-its-own).
- **It plays in a voice channel,** if its manifest asks for that and a member calls it from there. It hears nothing of what is said in it. See [Playing in a voice channel](#playing-in-a-voice-channel).
- **It hears nothing by itself.** A bot is not told what is said in a channel. While it answers somebody who called it, it can read the message that called it and, with one more permission, the messages before that one. Without these permissions no message, name or channel's name ever reaches it.
- **Your program connects out.** The instance never connects to your program or to an address in your manifest. Your program opens one WebSocket to `/hubs/bots` and keeps it open, so it can run behind NAT.
- **One program, many installations.** A single connection serves every server that installed the bot. A program that serves several instances opens a separate connection to each, with the credential of each.

```mermaid
flowchart LR
    Manifest["stellarr.bot.json"] --> Owner["Instance owner admits it (Cockpit → Bots) and hands you a credential"]
    Owner --> Worker["Your program: connectBot()"]
    Worker -->|"wss://.../hubs/bots, Authorization: Bearer"| Instance["Stellarr instance"]
    Instance -->|"command.invoke, message.invoke"| Worker
    Worker -->|"GET messages and files, while it answers"| Instance
    Worker -->|"reply or decline"| Instance
    Worker -->|"message.send"| Instance
    Worker -->|"wss://.../hubs/bots/voice: sound"| Instance
```

## Prerequisites

- **Node.js `22+`.** The SDK uses the runtime's own `WebSocket` and has no dependencies.
- `npm install @stellarr/sdk`, `0.6.1` or later: the first release with the `@stellarr/sdk/bots` entry point. What is marked **new** on this page needs `0.6.4` or later.
- For messages of its own, an instance that takes them: `bot.features` then has `messages.send`. An older one refuses a manifest that asks for the permission.
- For [conversations](#conversations) and for [playing in a voice channel](#playing-in-a-voice-channel), `@stellarr/sdk` `0.7.1` or later and an instance of version `0.8.1` or later: `bot.features` then has `conversations` and `voice.play`. An older one refuses a manifest that asks for these permissions too.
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
| `permissions` | At least one of the five [below](#permissions), each once. |
| `commands` | 1 to 32 commands with `commands.respond`. Without it an empty list, `[]`. |
| `commands[].name` | Matches the same pattern as `id`. Unique among the commands. |
| `commands[].description` | Not blank, up to 240 bytes. |
| `commands[].options` | Up to 8 fields. Each `name` matches the same pattern and is unique within its command. |
| `options[].description` | Not blank, up to 240 bytes. |
| `options[].type` | `string`, `integer` or `boolean`. |
| `options[].required` | `true` or `false`. |

### Permissions

| Permission | What it allows |
| --- | --- |
| `commands.respond` | To answer the commands in `commands`. |
| `mentions.respond` | To answer a member who writes `@` and the bot's `id`, or replies to one of its messages, and to read that message and the one it replies to. |
| `history.read` | To read the recent messages of the channel, with names, times and attachments, while it answers. Only beside `commands.respond` or `mentions.respond`. |
| `messages.send` | To post messages of its own (**new**). |
| `voice.play` | To join the voice channel of the member who calls it and play sound there. Only beside `commands.respond` or `mentions.respond`. |

A server's owner reads each of them in plain words before they install the bot, so ask for what the bot uses. `history.read` shows the bot what people said who did not call it: leave it out when the question and the message it replies to are enough.

### Other rules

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

After its commands, if it has any, the line says what else the bot asks for: `answers mentions and replies`, `reads recent messages when it is called`, `plays in the voice channel it is called from`, `posts messages of its own`.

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
// 4401 when the token was revoked or replaced. The SDK has already logged the reason.
const code = await bot.closed;
console.error(`Stopped (close code ${code}).`);
process.exit(0);
```

Points to notice:

- The handler returns text, or `decline(reason)` when it cannot read the expression. `roll` returns `null` for an expression it cannot read, and `??` turns that into a decline.
- `manifests` lets `connectBot` check, before it connects, that every declared command has a handler.
- `bot.closed` resolves when the SDK has stopped for good. The worker then exits instead of staying idle.
- `bot.close()` on a signal lets a container stop at once. In a release that has it, `stopOnSignals: true` does the same (**new**).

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

The first connection that the instance accepts pairs the bot. Then the instance owner can tell the server owners to install it. Nothing is printed while the worker is healthy. While it cannot connect, the log says why: a name that does not resolve, a certificate that is not trusted, a proxy that does not pass the connection on.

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
    restart: unless-stopped
    environment:
      STELLARR_URL: https://chat.example.com
      STELLARR_BOT_TOKEN: ${DICE_BOT_TOKEN}
```

Use `restart: unless-stopped`. With `restart: on-failure` Docker does not start the container again after the Docker daemon or the host restarts, so the bot would stay down until somebody notices. Under systemd, `Restart=on-failure` with the unit enabled is fine: an enabled unit starts with the machine.

A worker whose credential was revoked or replaced (4401) exits, and Docker starts it again. That does no harm: the pause between the attempts doubles up to a minute, and the log says each time that the credential is refused, until you give the container the new one. Look at the log, or at **Cockpit → Bots** on the instance, when a bot is **Offline** and should not be.

Run **one worker per credential**. A second one with the same credential takes the connection from the first, which then stops, and a supervisor that starts the first again has the two take it from each other in turn.

### Plain connections

The address must be `https://` or `wss://`. The SDK accepts `http://` or `ws://` only when you set `allowPlaintext: true`, and then only for a loopback address, a private address (`10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, `::1`, `fc00::/7`, `fe80::/10`) or a host name of one label such as `api`. Anything else is rejected before a request is made. That is for a worker that reaches the instance over a network it controls, where no certificate matches the name.

Two things to know before you use it:

- The container Nginx that ships with Stellarr serves `/hubs/bots`, `/hubs/bots/voice` and the two addresses under `/api/bot/` that a bot [reads](#reading) from, over plain HTTP on its own port 80 to a peer on a private address that is not listed in `STELLARR_TRUSTED_PROXIES`. Every other path, and every other peer, still gets a redirect to HTTPS, which the SDK refuses. A worker in a container on the same Docker network as the instance can therefore use the instance's container name. With the default Compose file the container is `stellarr` and the network is `stellarr_default`:

  ```yaml
  services:
    dice:
      build: ./dice
      restart: unless-stopped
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
| `commands` | `Record<string, CommandHandler>` | One handler per command name, across every revision the worker serves. A bot without commands leaves it out (**new**; an earlier release wants at least `{}`). |
| `onCall` | `CallHandler` | Answers a member who mentioned the bot or replied to it. See [Conversations](#conversations). |
| `manifests` | `(BotManifest \| string \| Uint8Array)[]` | The manifests this worker serves: parsed objects, JSON text or bytes. `connectBot` rejects before it connects if one is invalid, declares a command with no handler or asks for `mentions.respond` with no `onCall`, and logs every pinned revision that has no manifest. |
| `allowPlaintext` | `boolean` | Allow `ws://` and `http://` for a loopback address, a private address or a one-label name. Default `false`. |
| `ca` | PEM `string`, `Uint8Array`, or a list of them | A certificate or authority for an instance whose certificate no public authority signed. See [A private certificate](#a-private-certificate). |
| `logger` | `{ info?, warn?, error?, log? }` | Where the SDK writes what an operator needs to see. Default `console`, each line starting with `[stellarr bots]`. |
| `signal` | `AbortSignal` | Stops the worker. `connectBot` keeps retrying a connection it cannot make for as long as it runs, so this is how to give up. Aborting after it resolved closes the bot as `bot.close()` does. |
| `stopOnSignals` | `boolean` | **New.** Close the bot on `SIGTERM` and `SIGINT`, also while it is still connecting. Default `false`. The process ends by itself when nothing else keeps it running, such as a timer of yours. |
| `onState` | `(state: BotState) => void` | **New.** Called with each state after the first one, from before `connectBot` resolves. See [Inside a larger program](#inside-a-larger-program). |
| `onDestinations` | `(destinations: readonly Destination[]) => void` | **New.** Called with where the bot may post, once it is connected and whenever that changes. |

It returns a `Bot`:

| Member | Meaning |
| --- | --- |
| `closed` | A `Promise<number>` that resolves with the close code when the SDK stops for good: `4001` (superseded), `4401` (credential refused), or `1000` after `close()`. |
| `close()` | Stops the worker, with no reconnection and no more retries, and resolves like `closed`. |
| `state` | **New.** `"connecting"` (no connection yet, or none since one was lost), `"ready"`, `"disabled"` (4403) or `"closed"` (for good). |
| `features` | **New.** What the instance takes beyond the first version of the protocol. It has `"messages.send"` where `send` works, and `"conversations"` where members can call the bot and it can read. |
| `destinations` | **New.** Where the bot may post now: a list of `{ installationId, channelId }`. |
| `send(options)` | **New.** Posts a message. See [Messages of its own](#messages-of-its-own). |

When does it settle? `connectBot` rejects, before any request, for an address or an option the SDK refuses. Otherwise it resolves once the first connection has settled: after the instance sent `ready`, or when the instance refused the credential (4401, and `closed` has already resolved) or reported the bot disabled (4403, and the SDK tries again once a minute). While the instance cannot be reached it **does not settle**: it logs the cause and retries until `signal` aborts, which rejects it with the signal's reason. `connectBot` resolves for a bot that is ready, disabled or refused alike, and `bot.state` says which.

### What a handler receives

A handler is `(context) => string | Decline | Promise<string | Decline>`. The context holds the fields of the instance's `command.invoke` frame, and what a bot [reads](#reading) with:

| Field | Meaning |
| --- | --- |
| `interactionId` | The id of this invocation. |
| `installationId` | The installation: one bot on one server. |
| `serverId`, `channelId` | Stellarr's own ids for the server and the channel. |
| `actorId` | An opaque identifier for the member who used the command. See below. |
| `manifestVersion` | The revision this installation is on. It names the exact shape of `args`. |
| `name` | The command's name. |
| `args` | An object with one value per option the member filled in: a trimmed string, a safe integer or a boolean. An optional option that was left empty is absent. |
| `expiresAt`, `ttlMs` | When the window ends (UTC, RFC 3339), and how many milliseconds were left when the instance wrote the frame, for a worker whose clock differs from the instance's. It is 15 seconds, or 5 minutes for a bot with `history.read`. |
| `history`, `attachment`, `signal` | What the bot may read while it answers, and an `AbortSignal` that aborts when it no longer can. A command needs the permission `history.read` for the first two. See [Reading](#reading). |
| `voice`, `joinVoice` | The voice channel the member sits in, and the way into it. See [Playing in a voice channel](#playing-in-a-voice-channel). |

The instance has already checked the arguments against the manifest: a missing required value, an unexpected argument or a wrong type never reaches your handler. A `string` is trimmed, has 1 to 512 bytes and no control characters; an empty one counts as omitted.

**`actorId`** is the same for the same member within one installation. It is derived so that your program cannot learn the account behind it, cannot match the member across servers, and gets a new value for the member when the bot is reinstalled. Use it as a key for per-member data on one server.

**What a handler never receives:** a member's account id, profile or roles, direct messages, voice data, or anything from another channel. Without `history.read` a command's handler learns no name either and nothing said in the channel apart from the command. Do not expect it, and do not ask members to type it in.

> [!IMPORTANT]
> What a member types into a command goes to you, and so does what you read. Server owners are told so before they install, but treat it as personal data: do not log or keep what you do not need, and say in your bot's description what you keep and which outside services you pass it to. The people in a channel's history did not call your bot.

### Replies

A handler that returns text sends it as the reply. The reply:

- is 1 to **2,000 UTF-16 units** (an emoji outside the basic plane counts as two) and not blank, measured after white space is trimmed from both ends (the instance trims it too);
- is text with the rules of a [webhook message](../admin/webhooks.md#how-a-message-looks-to-members): `@name`, `@everyone` and `@here` stay plain text and notify nobody, no preview is fetched, and a labelled link shows as its literal text. What does format it is under [Formatting](#formatting);
- appears under the bot's name with a `bot` label and a line naming the member who used the command and the command, and carries no reference to another message;
- always lands in the channel where the command was used. A destination or an author in a frame is invalid.

A handler may be `async`. The reply has to commit within **15 seconds** of the instance accepting the command, or 5 minutes for a bot with `history.read`, and a worker that neither replies nor declines produces a timeout for the member. A reply that arrives after the window is not sent, and the SDK logs it. A reply computed in time that the instance has not acknowledged when the window ends is logged too: as not sent if the connection was down the whole time, or, if it was sent, as having had no receipt, which leaves open whether the instance took it.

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

A refused upgrade has no close code: HTTP 401 for a header the instance cannot read, 429 after more than 30 failed attempts a minute from one address, or a proxy that does not forward WebSocket upgrades or the `Authorization` header. The runtime tells the SDK only that the connection could not be opened. The SDK then asks the same address with an ordinary request, without the credential and at most once a minute, and logs what it finds after `why it could not be opened:` (**new**): the name does not resolve, nothing listens there, the certificate is not trusted, the address redirects, or the instance is there and the WebSocket does not get through to it. It retries with backoff meanwhile.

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

## Conversations

With `mentions.respond` a member calls the bot by writing to it, as they would write to a person: `@recap what did I miss?`, or a reply to something the bot said. Your `onCall` returns the answer. It needs SDK `0.7.1` and an instance of version `0.8.1`.

### A complete bot: Recap

Recap says who wrote how much in the last messages of the channel. Its `stellarr.bot.json`:

```json
{
  "protocol": 1,
  "id": "recap",
  "version": "1.0.0",
  "name": "Recap",
  "description": "Counts the last 50 messages of a channel. Keeps nothing.",
  "author": { "name": "Example", "url": "https://example.com" },
  "permissions": ["mentions.respond", "history.read"],
  "commands": []
}
```

`recap.mjs`:

```js
import { readFile } from "node:fs/promises";
import { connectBot, decline, escapeText } from "@stellarr/sdk/bots";

const manifest = JSON.parse(await readFile(new URL("./stellarr.bot.json", import.meta.url), "utf8"));

/** "@recap" -> how many messages and files each member sent, and since when. */
async function recap(call) {
  const page = await call.history({ limit: 50 });
  // The last message of the page is the one that called the bot.
  const said = page.messages.filter(message => message.id !== call.messageId && message.author.kind === "member");
  if (said.length === 0) return decline("Nobody has written anything here yet.");

  const people = new Map();
  for (const { author, attachments } of said) {
    const person = people.get(author.id) ?? { name: author.name, messages: 0, files: 0 };
    person.messages += 1;
    person.files += attachments.length;
    people.set(author.id, person);
  }
  const lines = [...people.values()].map(({ name, messages, files }) =>
    `**${escapeText(name)}**: ${messages} messages, ${files} files`);
  return [`#${escapeText(page.channel.name)} since ${said[0].createdAt.slice(0, 16)} UTC`, ...lines].join("\n");
}

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  allowPlaintext: process.env.ALLOW_PLAINTEXT === "true",
  manifests: [manifest],
  onCall: recap,
  stopOnSignals: true,
});
await bot.closed;
```

Run it as [Dice](#run-it) is run.

### What calls a bot

A new message of a member, in a text channel the server's owner chose for the bot, that

- names it: `@` and the bot's `id`, in any case. Inside code, in an address or after a backslash it is text, as it is for a member's name;
- or replies to one of its messages. A thread under an answer of the bot is therefore a conversation with it, with no `@` in it.

Nothing else does: not an edit, a scheduled message, a poll, a webhook or another bot, so two bots cannot talk to each other for ever. When a member of the server has the bot's `id` as their username, `@name` is that member, and the bot is called by a reply. Choose an `id` that is unlikely to be somebody's name. An `id` of a single letter cannot be called by name at all.

One message calls three bots at most.

### What `onCall` receives

The fields of the instance's `message.invoke` frame, and what the bot reads with:

| Field | Meaning |
| --- | --- |
| `interactionId`, `installationId`, `serverId`, `channelId`, `actorId`, `manifestVersion`, `expiresAt`, `ttlMs` | As [a command's handler](#what-a-handler-receives) has them. The window is 5 minutes. |
| `messageId` | The message that called the bot. |
| `trigger` | `"mention"`, or `"reply"` for a message that replies to the bot without naming it. |
| `message`, `repliedTo` | The message that called the bot and the one it replies to, once `history` has read the first page. `null` before that, and `repliedTo` also when there is none. |
| `history`, `attachment`, `signal` | See below. |

The call itself holds no text. A bot that needs the question asks for it, with or without `history.read`: `await call.history()`, then `call.message.text`. It is the text as it was typed, with `@recap` in it.

It returns what a command's handler returns: text, or `decline(reason)`, which only the member who called sees. Everything under [Replies](#replies), [Declines](#declines) and [Reconnection](#reconnection) holds here too, except that

- the answer is a reply to the message that called the bot;
- it may be as long as a member's message: **20,000 UTF-16 units**, and up to 100,000 when what is over that is code in a fenced block. There is no need to split it;
- the member who called gets a notification of it. Nobody else does, whatever it says;
- the channel sees that the bot is writing until your handler has returned. You send nothing for that.

### Reading

```js
const page = await call.history({ limit: 40 });
for (const { author, createdAt, text, attachments } of page.messages) {
  console.log(createdAt, author.name, text, attachments.length);
}
const older = page.more ? await call.history({ limit: 40, before: page.messages[0].id }) : null;
```

`history` resolves with

| Field | Meaning |
| --- | --- |
| `messages` | The messages, **oldest first**. The last one of the first page is the message that called the bot, and what was said after it is never shown. For a command the page ends with the newest message at the moment the command was used. |
| `more` | Whether there is something to read before the first of them. Pass its `id` as `before`. |
| `repliedTo` | On the first page of a call: the message that the calling one replies to, wherever it stands in the channel. |
| `channel`, `server` | `{ name }` of each. |

A message has `id`, `author`, `text`, `createdAt`, `editedAt`, `replyTo` and `attachments`. `author` is `{ id, kind, name, handle }`: `kind` is `"member"`, `"self"` for your bot, `"bot"` for another or `"webhook"`; `name` is the display name, and `handle` is what follows an `@`. `author.id` is the `actorId` of that person.

- `limit` is 1 to 100, 50 when it is left out. One call is shown **200 messages** at most.
- Without `history.read` there are the calling message and the one it replies to. A command's handler without it is refused with `not_permitted`.
- Deleted messages and Stellarr's own notices are not there.

```js
for (const file of call.message.attachments) {
  if (!file.type.startsWith("image/")) continue;
  const { bytes, type } = await call.attachment(file, { preview: true });
  // A Buffer. Many services take a picture as base64: bytes.toString("base64").
}
```

`attachment` takes an attachment of a message that `history` has shown, or its `id`. With `preview: true` it gives the smaller picture the instance keeps of an image, or a still of a video, and the file itself when there is none. One call is sent **100 MiB** at most; `size` says beforehand how much a file is.

**A read ends with the call.** Once the bot has answered or declined, after the 5 minutes, when the calling message is deleted, or when the member can no longer see the channel, the instance refuses every read. `signal` then aborts: pass it to your own requests, so that work nobody waits for stops.

```js
const answer = await fetch(service, { method: "POST", body, signal: call.signal });
```

A read that fails rejects with a `ReadError`:

| `code` | Meaning |
| --- | --- |
| `interaction_ended` | It can no longer be answered. `signal` has aborted. |
| `not_permitted` | A command of a bot whose server did not accept `history.read`. |
| `not_found` | No such file in the messages this call was shown. |
| `attachment_limit` | The file would take the call over 100 MiB. |
| `rate_limited` | The bot reads more than 600 times a minute. The SDK waits by itself, and rejects only when the wait would go past the window. `retryAfterMs` says how long it is. |
| `invalid_request` | `limit` or `before` breaks a rule, or `before` is not a message this call was shown. |
| `unauthorized`, `bot_disabled` | The instance no longer takes this credential, or the bot was disabled. |
| `unsupported` | The instance is too old for conversations. |
| `failed` | The instance could not be reached, or answered something else. `cause` says what. |
| `closed` | The bot was closed. |

A handler that lets it through declines without a reason, as for any error, and the error is logged.

### On an older instance

An instance from before `0.8.1` refuses a manifest with these permissions, so a bot that has to run on both needs a manifest for each. A worker with `onCall` that connects to such an instance logs one line about it, `bot.features` has no `conversations`, and its commands and messages work.

## Private messages

Add `direct.respond` to let a server member open the bot's card and write to it in private. The bot can have just that permission, an empty `commands` array and no channels. Tell members who runs the bot and where it sends their messages. The operator can read the conversation and its files. End-to-end encryption is unavailable here.

`onCall` receives `trigger === "direct"`, a `conversationId` and a null `channelId`. Use the conversation ID for any state you keep, so two members never share a history. While answering, `await call.history({ limit: 20 })` reads this conversation alone, even without `history.read`. Return one answer from the handler. Neither `bot.send` nor `joinVoice` can act on a private conversation. Test this path with `instance.say({ direct: true, author: "Ada", text: "Hello" })`.

## Playing in a voice channel

With `voice.play` a bot joins the voice channel of the member who calls it and plays sound there. It hears nothing: your program is told how many people listen, never who they are or what they say. It needs SDK `0.7.1` and an instance of version `0.8.1`, and `bot.features` then has `voice.play`.

### A complete bot: Jukebox

Jukebox plays the files of a folder. Its `stellarr.bot.json`:

```json
{
  "protocol": 1,
  "id": "jukebox",
  "version": "1.0.0",
  "name": "Jukebox",
  "description": "Plays the songs of a folder in your voice channel.",
  "author": { "name": "Example", "url": "https://example.com" },
  "permissions": ["commands.respond", "voice.play"],
  "commands": [
    {
      "name": "play",
      "description": "Play a song in your voice channel.",
      "options": [
        { "name": "song", "description": "The name of the song.", "type": "string", "required": true }
      ]
    },
    { "name": "stop", "description": "Stop the music.", "options": [] }
  ]
}
```

`jukebox.mjs`:

```js
import { createReadStream } from "node:fs";
import { readdir, readFile } from "node:fs/promises";
import { connectBot, decline, escapeText } from "@stellarr/sdk/bots";

const manifest = JSON.parse(await readFile(new URL("./stellarr.bot.json", import.meta.url), "utf8"));
const music = new URL("./music/", import.meta.url);
const sessions = new Map(); // installationId -> where the bot plays on that server

const refusals = {
  not_in_voice: "Join a voice channel first.",
  busy: "A bot plays there already, or I play in another channel of this server.",
};

/** "/play tone" -> music/tone.ogg, in the voice channel of whoever asked. */
async function play({ args, installationId, joinVoice }) {
  const file = (await readdir(music)).find(name => name.toLowerCase() === `${args.song.toLowerCase()}.ogg`);
  if (!file) return decline("There is no song of that name.");
  let session;
  try {
    session = await joinVoice(); // the same session when the bot is there already
  } catch (error) {
    return decline(refusals[error.code] ?? "I cannot play there now.");
  }
  sessions.set(installationId, session);
  // Not waited for: the answer is due in 15 seconds, and a song is longer.
  session.play(createReadStream(new URL(encodeURIComponent(file), music)), { nowPlaying: args.song });
  return `Playing **${escapeText(args.song)}**.`;
}

async function stop({ installationId, voice }) {
  const session = sessions.get(installationId);
  if (!session?.active) return decline("Nothing is playing.");
  if (voice?.channelId !== session.channelId) return decline("Join the channel I play in first.");
  await session.leave();
  return "Stopped.";
}

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  allowPlaintext: process.env.ALLOW_PLAINTEXT === "true",
  manifests: [manifest],
  commands: { play, stop },
  stopOnSignals: true,
});
await bot.closed;
```

Put songs into the folder `music`, prepared as [below](#what-can-be-played), and run it as [Dice](#run-it) is run.

### Joining

The context of a command and of a call has two members for it:

| Member | Meaning |
| --- | --- |
| `voice` | `{ channelId }`, the voice channel of this server the member sat in when they called, or `null`. Absent for a bot without the permission. |
| `joinVoice()` | Joins the voice channel they sit in now and resolves with the session. It works until a minute after you answered. |

A bot cannot choose a channel, and it cannot come back by itself: somebody has to call it from there. One bot plays in a channel at a time, and one installation plays in one channel. `joinVoice()` rejects with a `VoiceError`:

| `code` | Meaning |
| --- | --- |
| `not_in_voice` | The member sits in no voice channel of this server. |
| `busy` | Another bot plays there, or yours plays in another channel of the server. |
| `not_permitted` | The server's owner has not accepted a revision with `voice.play`, or the member could not join that channel themselves. |
| `unknown_interaction` | The interaction was answered more than a minute ago, or ended without an answer. |
| `rate_limited` | More than 10 attempts in a minute. `retryAfterMs` says how long to wait. |
| `unavailable` | The instance has no voice at the moment. |
| `unsupported`, `timeout`, `closed` | From the SDK: the instance is older than this, it did not answer in 10 seconds, or the bot was closed. |

### What can be played

`session.play(source, { nowPlaying, signal })` takes the bytes of an Ogg Opus file or stream in pieces of any size, as an async iterable (a Node stream is one), a `ReadableStream` or one `Uint8Array`. It also takes Opus packets without a container, one in each piece. The sound is

- Opus in packets of one frame of 20 ms, which is what FFmpeg writes unless it is told otherwise;
- mono or stereo;
- at most 256 kbit/s. 96 to 128 kbit/s is plenty for music.

FFmpeg makes such a file of anything it can read:

```sh
ffmpeg -i song.mp3 -vn -ac 2 -c:a libopus -b:a 128k music/song.ogg
```

It can also do it while the bot plays. `-page_duration 20000` lets the first sound out at once instead of after a second:

```js
const encoder = spawn("ffmpeg", ["-v", "error", "-i", address, "-vn", "-ac", "2", "-c:a", "libopus", "-b:a", "128k",
  "-page_duration", "20000", "-f", "ogg", "pipe:1"], { stdio: ["ignore", "pipe", "inherit"] });
await session.play(encoder.stdout, { nowPlaying: title });
```

The promise of `play` resolves with `true` when all of the source has been played, and with `false` when it was cut short: by `stop()`, the `signal`, another `play()` or the end of the session. That is all a queue needs:

```js
for (let song; session.active && (song = queue.shift()); )
  await session.play(open(song), { nowPlaying: song.title });
```

It rejects when the source breaks, with the source's own error, or with a `VoiceError` of code `invalid_sound` when it is not such sound. What came before the fault has been played by then. The SDK logs a rejection too, so a bot that does not wait for the promise is not stopped by it.

### The session

| Member | Meaning |
| --- | --- |
| `pause()`, `resume()` | Stops the clock and starts it again. |
| `stop()` | Drops what is played. The bot stays in the channel. |
| `setNowPlaying(text)` | Shows the channel one line of text, cut to 128 characters, or nothing for `null`. `play` does it with `nowPlaying`, and takes it away at the end. |
| `leave()` | Leaves the channel. |
| `position` | How much of the source has been played, in milliseconds. |
| `listeners` | How many people are in the channel. |
| `muted` | Whether a moderator has muted the bot for everybody. What it plays goes on in silence. |
| `active`, `paused`, `channelId`, `installationId` | Whether the bot is still there, whether it is paused, and where it is. A moderator can move it. |
| `on(event, listener)` | `"left"` with a reason, `"listeners"` with the number, `"drained"` when a source has been played to its end. Returns a function that takes the listener away. |

A session ends with one of these reasons: `left`, `kicked` (a moderator removed the bot), `empty` (nobody was in the channel for 2 minutes), `revoked` (the installation, its permission or the channel is gone) and `error` (a part of the instance failed, or your program was away for more than 30 seconds). A bot that is closed leaves its channels.

**The instance keeps the time.** The SDK reads your source about 8 seconds ahead and hands it over, and the instance plays a packet every 20 ms by its own clock. A pause in your program, or a connection that breaks and comes back within that time, is not heard. Do not slow a source down yourself.

> [!IMPORTANT]
> What you play in somebody's server is your responsibility and that of the people who use the bot: play what you may, and follow the terms of the service it comes from.

## Messages of its own

**New.** A bot whose manifest has the permission `messages.send` can post without a command. The owner of each server chooses the channels for it, apart from the channels its commands work in, and none is chosen to begin with.

### A complete bot: Reporter

Reporter has no commands. It posts one message about each event it is told of. Its `stellarr.bot.json`:

```json
{
  "protocol": 1,
  "id": "example-reporter",
  "version": "1.0.0",
  "name": "Reporter",
  "description": "Posts what happened in a repository.",
  "author": { "name": "Example", "url": "https://example.com" },
  "permissions": ["messages.send"],
  "commands": []
}
```

`reporter.mjs`:

```js
import { readFile } from "node:fs/promises";
import { connectBot, escapeText, SendError, splitText } from "@stellarr/sdk/bots";

const manifest = JSON.parse(await readFile(new URL("./stellarr.bot.json", import.meta.url), "utf8"));

const bot = await connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  manifests: [manifest],
  stopOnSignals: true,
  onDestinations: list => console.log(`may post in ${list.length} channel(s)`),
});

/** `event.id` stays the same for one event, so an event that is handled twice is posted once. */
async function report(event) {
  const text = `**${escapeText(event.repository)}**\n${escapeText(event.summary)}`;
  for (const { installationId, channelId } of bot.destinations) {
    for (const [part, piece] of splitText(text).entries()) {
      try {
        await bot.send({ installationId, channelId, text: piece, key: `${event.id}.${part}` });
      } catch (error) {
        if (!(error instanceof SendError)) throw error;
        console.error(`event ${event.id} was not posted to ${channelId}: ${error.message}`);
        break;
      }
    }
  }
}

await report({ id: "push-1024", repository: "example/repo", summary: "3 commits pushed to main" });
await bot.closed;
```

Replace the last call to `report` with whatever tells your program about events: a timer that asks a service, a queue, an HTTP server of yours. Run it as [Dice](#run-it) is run.

### Where it may post

`bot.destinations` is the list of channels the owners have chosen, over every server that installed the bot, as `{ installationId, channelId }`. The SDK keeps it up to date, and `onDestinations` is called when it changes. It holds identifiers only: a bot does not learn what a channel or a server is called. If your bot has to post different things in different channels, let the server's owner give you the channel's identifier (with **Developer mode** on in their settings, a channel's menu has **Copy ID**), or let them say it with a command: a handler gets `installationId` and `channelId` too.

The list can be empty, and that is normal: nobody has installed the bot yet, or the owner chose no channel. The instance checks every message again when it arrives, so a channel that was taken away a moment ago refuses it.

### `bot.send`

```js
const receipt = await bot.send({ channelId, text: "3 commits pushed to main", key: "push-1024" });
console.log(receipt.messageId);
```

| Field | Meaning |
| --- | --- |
| `channelId` | **Required.** One of `bot.destinations`. |
| `installationId` | The installation the channel belongs to. Looked up in `bot.destinations` when it is left out. |
| `text` | **Required.** 1 to 2,000 UTF-16 units once white space is trimmed from both ends, with the look of a [reply](#replies). `splitText(text)` cuts a longer one into parts that fit, at line ends where it can. |
| `key` | Your name for this message: 1 to 64 visible ASCII characters without spaces. See below. |
| `timeoutMs` | How long to wait for the receipt, through a lost connection and the rate limit. Default `120000`. |

It resolves with `{ messageId, installationId, channelId, key }` once the message is stored and visible. Messages of one installation go out in the order of the calls, one at a time. There is no need to wait for a connection: a message sent while there is none waits for it, up to `timeoutMs`.

**Give each message a key.** When the connection drops before the receipt arrives, nobody can tell whether the message was stored. The SDK sends it again with the same key, and the instance posts it only if it has not yet. A key made from the event itself, such as a commit or a delivery id, does the same over a restart of your program: for 24 hours the same key with the same text in the same channel returns the first message and posts nothing. A key belongs to one channel, so an event posted in three channels can use one key. If an id is longer than 64 characters, hash it: `createHash("sha256").update(id).digest("hex").slice(0, 32)`. Without a `key` the SDK makes a random one, which covers a lost connection and not a restart.

**Limit.** 30 messages a minute for each installation. The SDK waits it out within `timeoutMs`, so a short burst only arrives later. If you have more to say than that, put it in fewer messages.

### When a message is not posted

`bot.send` rejects with a `SendError`. Its `code` says what to do:

| `code` | Meaning | What to do |
| --- | --- | --- |
| `invalid_message` | The text, the key or another field breaks a rule. `message` says which. | Fix the program. |
| `unknown_installation` | Not an installation of this bot, or not any more. | Drop it. The server removed the bot. |
| `not_permitted` | The revision the owner accepted, or the current one, has no `messages.send`, or the installation waits for its owner to accept something. | Drop it, or keep it until `onDestinations` lists the channel again. |
| `channel_not_allowed` | The owner has not chosen this channel, or it was deleted. | The same. |
| `conflict` | The key was used in this channel for another text within 24 hours. | Use a key of its own for each message. |
| `rate_limited` | The wait would go past `timeoutMs`. `retryAfterMs` says how long it is. | Send it again later, with the same key. |
| `unsupported` | The instance is too old for messages of a bot's own. `bot.features` says so before you try. | Ask the instance's owner to update. |
| `timeout` | No receipt came within `timeoutMs`. | Send it again with the same key. |
| `closed` | The bot was closed, or stopped for good (4001, 4401). | Send it again after a restart, with the same key. |

`error.uncertain` is `true` when the message may be in the channel although no receipt came. Sending it again with the **same** key is safe. With a new one it could appear twice.

Nothing is queued at the instance. A message your program still holds when it stops is lost unless you keep it yourself.

## Formatting

Replies and messages are formatted as a member's message is: `**strong**`, `*emphasis*`, `~~strike~~`, `||spoiler||`, `` `code` `` and fenced code blocks. The [webhook page](../admin/webhooks.md#formatting) lists all of it. There are no headings, lists, tables or labelled links.

Text that is not yours can hold those characters by accident: a file called `__init__.py`, a commit message with a `*`. `escapeText(text)` puts a backslash before each one, so that members see the text as it was written (**new**):

```js
import { escapeText, splitText } from "@stellarr/sdk/bots";

const text = `**${escapeText(author)}** pushed: ${escapeText(commitMessage)}\nhttps://example.com/commit/1024`;
for (const part of splitText(text)) await bot.send({ channelId, text: part });
```

- Escape first and split afterwards. The backslashes count towards the 2,000 units, and `splitText` does not part one from its character.
- An address inside escaped text is shown and cannot be clicked. Put an address that should be a link outside it, as above.
- Inside `` `code` `` a backslash is a backslash. Do not escape what you put there.
- Names after an `@` need nothing: a bot's message notifies nobody.

## Inside a larger program

`await connectBot(...)` at the top of a file is right for a worker that does nothing else. In a program with other work it is not: while the instance cannot be reached the promise stays open, and everything below the line waits. Keep the promise instead, and await it where the bot is needed:

```js
import { createServer } from "node:http";
import { connectBot } from "@stellarr/sdk/bots";

let state = "connecting";
const connecting = connectBot({
  instance: process.env.STELLARR_URL,
  token: process.env.STELLARR_BOT_TOKEN,
  manifests: [manifest],
  onState: now => { state = now; },
});
// It rejects only for a mistake in the options, before any connection is made.
connecting.catch(error => {
  console.error(error.message);
  process.exit(2);
});

createServer((request, response) => {
  // For the health check of a container or a monitor.
  response.writeHead(state === "ready" ? 200 : 503).end(state);
}).listen(8080);

async function report(channelId, text, key) {
  const bot = await connecting;
  return bot.send({ channelId, text, key });
}
```

`state` is `connecting` while there is no connection, `ready` when commands and messages go through, `disabled` while the instance's owner has the bot switched off, and `closed` when the SDK has stopped for good. After `closed` only a restart of the program helps, and after 4401 only a new credential.

## Test your bot

**New.** `@stellarr/sdk/bots/testing` starts a small instance inside your test, with your bot installed on it. It speaks the real protocol on a loopback port, so the test runs your handlers and `bot.send` as they are, without Docker, an account or a credential:

```js
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { test } from "node:test";
import { connectBot, decline } from "@stellarr/sdk/bots";
import { startTestInstance } from "@stellarr/sdk/bots/testing";

const manifest = JSON.parse(await readFile(new URL("./stellarr.bot.json", import.meta.url), "utf8"));

test("rolls dice, and says what it cannot read", async t => {
  const instance = await startTestInstance({ manifest });
  t.after(() => instance.close());
  const bot = await connectBot({
    ...instance.connection,
    manifests: [manifest],
    commands: { rzut: ({ args }) => (args.dice === "2d6" ? "2d6 → 8" : decline("Use a form like 2d6.")) },
  });
  t.after(() => bot.close());

  assert.deepEqual(await instance.invoke("rzut", { dice: "2d6" }), { text: "2d6 → 8" });
  assert.deepEqual(await instance.invoke("rzut", { dice: "?" }), { declined: true, reason: "Use a form like 2d6." });
});
```

For a bot that posts, `instance.channelIds` are the channels it may post in (`channels: 2` in the options makes two) and `instance.messages` is what it posted. `instance.allow([])` takes the channels away as an owner would, `instance.refuse("rate_limited", 200)` refuses the next message, and `instance.disconnect()` cuts the connection. It keeps the rules of the protocol and has no rate limit of its own and no storage, so try the bot on a real instance as well before you hand it over.

For a bot that people talk to, `instance.say` says something in the channel as a member, and resolves with the bot's answer when that calls it and with `null` when it does not. Here `recap` is the function of [Recap](#a-complete-bot-recap), imported from a file of its own:

```js
test("counts who wrote", async t => {
  const instance = await startTestInstance({ manifest });
  t.after(() => instance.close());
  const bot = await connectBot({ ...instance.connection, manifests: [manifest], onCall: recap });
  t.after(() => bot.close());

  assert.equal(await instance.say({ author: "Ada", text: "The build is green." }), null);
  const picture = { name: "board.png", type: "image/png", bytes: await readFile("board.png") };
  const answer = await instance.say({ author: "Nils", text: "@recap", attachments: [picture] });
  assert.match(answer.text, /\*\*Ada\*\*: 1 messages, 0 files/);
});
```

`answer.messageId` is what `replyTo` takes, to go on with the conversation, and `instance.transcript` is everything said in the channel.

For a bot that plays, `{ voice: true }` lets the member sit in the instance's voice channel when they call. Nothing is played there until the test says that time has passed, so a test of an hour of music takes no hour. Here `play` is the function of [Jukebox](#a-complete-bot-jukebox), with `music/tone.ogg` of one second:

```js
test("plays a song to its end", async t => {
  const instance = await startTestInstance({ manifest });
  t.after(() => instance.close());
  const bot = await connectBot({ ...instance.connection, manifests: [manifest], commands: { play, stop } });
  t.after(() => bot.close());

  assert.deepEqual(await instance.invoke("play", { song: "tone" }), { declined: true, reason: "Join a voice channel first." });
  assert.deepEqual(await instance.invoke("play", { song: "tone" }, { voice: true }), { text: "Playing **tone**." });
  assert.equal(await instance.voice.advance(400), 400);
  assert.equal(instance.voice.nowPlaying, "tone");
  await instance.voice.advance(60_000); // stops at the end of the song
  assert.equal(instance.voice.packets.length, 51); // of 20 ms each
});
```

`instance.voice` also makes a moderator's moves (`mute(true)`, `remove()`), changes how many listen (`listen(3)`), refuses the next attempt to join (`refuse("busy")`) and cuts the connection of the sound (`disconnect()`).

## Without the SDK

The SDK is optional. A program in any language can speak the protocol directly:

- Open `wss://<instance>/hubs/bots` with the WebSocket subprotocol `stellarr.bot.v1` and the header `Authorization: Bearer <credential>`. A browser cannot set that header, and no `Origin` or cookie is used.
- Each frame is one UTF-8 JSON object in a text message with a `type`: `ready`, `revisions.changed`, `destinations.changed`, `ping`, `command.invoke` and `message.invoke` from the instance, each up to 32 KiB; `pong`, `interaction.reply`, `interaction.decline` and `message.send` from you; and `interaction.result`, `interaction.error`, `message.result` and `message.error` back from the instance. What you send may be up to `maxFrameBytes` of `ready`: 640 KiB, and 32 KiB before `0.8.1`.
- While you answer, `GET https://<instance>/api/bot/interactions/<interactionId>/messages` and `.../attachments/<attachmentId>` read the channel, with the same `Authorization` header. Do not follow a redirect with it.
- To play in a voice channel, send `voice.join` with the `interactionId` and open `wss://<instance>/hubs/bots/voice` with the subprotocol `stellarr.bot.voice.v1` and the `ticket` of the answer as `Authorization: Bearer`. The [contract](../../sdk/BOT-CONTRACT.md#playing-in-a-voice-channel) has the frames of both connections.
- Ignore frame types and fields you do not know. Send a frame or field added later only when `ready.features` names it. `message.send` is one: it needs `messages.send` there, and the frames that begin with `voice.` need `voice.play`.
- Treat a connection on which nothing has arrived for twice `pingIntervalMs` as lost.

The [bot contract](../../sdk/BOT-CONTRACT.md) has the exact frames, the error codes, the receipt rules for retried replies and the close codes.
