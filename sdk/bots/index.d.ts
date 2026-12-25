/** A parsed `stellarr.bot.json` (section 2 of BOT-CONTRACT.md). `connectBot` checks it with the rules of `stellarr bot validate`. */
export interface BotManifest {
  protocol: 1;
  id: string;
  version: string;
  name: string;
  description: string;
  author: { name: string; url: string };
  /** `commands.respond` to answer commands, `messages.send` to post messages of its own, or both. */
  permissions: string[];
  commands: {
    name: string;
    description: string;
    options: { name: string; description: string; type: "string" | "integer" | "boolean"; required: boolean }[];
  }[];
}

/** An argument value as the instance has validated it: a trimmed string, a safe integer or a boolean. */
export type BotArgument = string | number | boolean;

/** The fields of the `command.invoke` frame, which is all a handler is given. */
export interface CommandContext {
  interactionId: string;
  installationId: string;
  serverId: string;
  channelId: string;
  /** Opaque, stable within one installation; never an account id. */
  actorId: string;
  /** The revision the installation is pinned to: it names the exact shape of `args`. */
  manifestVersion: string;
  name: string;
  /** Omitted optional options are absent. */
  args: Record<string, BotArgument>;
  /** UTC, RFC 3339. */
  expiresAt: string;
  /** Milliseconds left when the instance wrote the frame. */
  ttlMs: number;
  /** A field a later version of the instance adds appears here too. */
  [field: string]: unknown;
}

/** Returned by a handler instead of text: ends the invocation with no message. */
export interface Decline {
  readonly reason: string | undefined;
}

/** `reason`: up to 200 UTF-16 units without control characters, shown to the caller alone. Otherwise it is dropped. */
export function decline(reason?: string): Decline;

/**
 * Returns the reply text (1 to 2,000 UTF-16 units, not blank), a `decline(...)`, or a promise of either.
 * A thrown error or a rejection declines with no reason and is logged. Any other value declines and is logged.
 */
export type CommandHandler = (context: CommandContext) => string | Decline | Promise<string | Decline>;

/** A channel the bot may post in, for one of the servers it is installed on. */
export interface Destination {
  readonly installationId: string;
  readonly channelId: string;
}

export interface SendOptions {
  channelId: string;
  /** Looked up in `bot.destinations` when it is left out. */
  installationId?: string;
  /** 1 to 2,000 UTF-16 units once white space is trimmed from both ends; `splitText` cuts a longer one. It mentions nobody and gets no preview cards. */
  text: string;
  /**
   * 1 to 64 visible ASCII characters without spaces, the channel's own. The same key with the same text within 24
   * hours posts once and resolves with the first message's receipt; with another text it is refused with "conflict".
   * A random one is made when it is left out, which covers a lost connection but not a restart of the worker.
   */
  key?: string;
  /** How long to wait for the receipt, through reconnections and the instance's rate limit. Default 120,000. */
  timeoutMs?: number;
}

/** The receipt: the message is stored and visible in the channel. */
export interface SentMessage {
  readonly messageId: string;
  readonly installationId: string;
  readonly channelId: string;
  readonly key: string;
}

/**
 * - `invalid_message`: the text, the key or another option breaks a rule; the message says which.
 * - `unknown_installation`: not an installation of this bot, or not any more.
 * - `not_permitted`: the manifest the server accepted has no `messages.send`, or the installation waits for the server's owner.
 * - `channel_not_allowed`: the server's owner has not chosen this channel, or it is gone.
 * - `conflict`: the key was used in this channel for another text.
 * - `rate_limited`: the wait would go past `timeoutMs`; see `retryAfterMs`.
 * - `unsupported`: the instance is older than messages a bot sends on its own.
 * - `timeout`: no receipt came within `timeoutMs`.
 * - `closed`: the bot was closed, or stopped for good (4001, 4401).
 */
export type SendErrorCode =
  | "invalid_message" | "unknown_installation" | "not_permitted" | "channel_not_allowed" | "conflict" | "rate_limited"
  | "unsupported" | "timeout" | "closed"
  /** A code from a later instance. */
  | (string & {});

/** What `bot.send` rejects with, always. */
export class SendError extends Error {
  constructor(code: SendErrorCode, details?: { key?: string; retryAfterMs?: number; uncertain?: boolean; detail?: string });
  readonly name: "SendError";
  readonly code: SendErrorCode;
  readonly key: string;
  readonly retryAfterMs?: number;
  /** The message may be in the channel although no receipt came. Send it again with the same key, not a new one. */
  readonly uncertain: boolean;
}

/**
 * Cuts a text into parts that fit one message each (`limit` UTF-16 units, 2,000 by default): at a line end when that
 * leaves a part at least half full, then at white space, never inside a character. Parts are trimmed and never blank.
 */
export function splitText(text: string, limit?: number): string[];

/**
 * Puts a backslash before every character that would format `text`, so that a message shows it as it is: no emphasis,
 * spoiler, code, server emoji or link. Use it on text that is not yours, before `splitText`; it makes the text longer.
 */
export function escapeText(text: string): string;

/**
 * - `connecting`: there is no connection, at the start or since one was lost; the SDK is trying.
 * - `ready`: connected, and commands and messages go through.
 * - `disabled`: the instance's owner has disabled the bot (4403); the SDK tries again once a minute.
 * - `closed`: stopped for good; `closed` resolves with the code that says why.
 */
export type BotState = "connecting" | "ready" | "disabled" | "closed";

export interface BotLogger {
  info?(...parts: unknown[]): void;
  warn?(...parts: unknown[]): void;
  error?(...parts: unknown[]): void;
  /** Used for a level the logger has no method for. */
  log?(...parts: unknown[]): void;
}

export interface ConnectBotOptions {
  /**
   * The instance's origin: `https://stellarr.example` (or `wss://`). `http://` and `ws://` are accepted only
   * with `allowPlaintext: true` and a loopback address, a private address (10/8, 172.16/12, 192.168/16,
   * 169.254/16, ::1, fc00::/7, fe80::/10) or a host name of one label. Anything else is rejected before a
   * request is made. The path is always `/hubs/bots`.
   */
  instance: string;
  /** The credential Cockpit showed once. It is sent in `Authorization: Bearer` to this origin only; a redirect is never followed. */
  token: string;
  /**
   * Handlers by command name, across every revision the worker serves. Read `manifestVersion` to tell revisions apart.
   * A bot that only posts messages of its own needs none.
   */
  commands?: Record<string, CommandHandler>;
  /**
   * The parsed manifests this worker serves. `connectBot` rejects before connecting when one is invalid or
   * declares a command with no handler, and logs each revision in `ready.revisions.pinned` it has no manifest for.
   */
  manifests?: (BotManifest | string | Uint8Array)[];
  /** Allow `ws://` and `http://` for a loopback or private address or a name of one label. Default false. */
  allowPlaintext?: boolean;
  /**
   * A PEM certificate, or certificate authority, for an instance whose certificate no public authority signed
   * (a string, a Buffer, or a list of them). The instance is then verified against it alone. There is no option that turns
   * verification off. It needs the runtime's own dispatcher to be the plain `Agent` (Node 22 and 24 as measured);
   * when it is not, `connectBot` rejects instead of connecting unverified.
   */
  ca?: string | Uint8Array | (string | Uint8Array)[];
  /** Where the SDK reports what operators need to see. Default `console`. */
  logger?: BotLogger;
  /**
   * Stops the worker. `connectBot` retries a connection that cannot be made for as long as it runs, so this is how to
   * give up. Aborting after `connectBot` resolved closes the bot as `bot.close()` does.
   */
  signal?: AbortSignal;
  /**
   * Called with the list of channels the bot may post in, soon after `connectBot` resolved and whenever the list
   * changes: a server's owner chose other channels, installed the bot or removed it.
   */
  onDestinations?: (destinations: readonly Destination[]) => void | Promise<void>;
  /**
   * Called with each state after the first, `connecting`, from before `connectBot` resolves: a health check can tell
   * a worker that has not reached the instance yet from one that has.
   */
  onState?: (state: BotState) => void | Promise<void>;
  /**
   * Close the bot on SIGTERM and SIGINT, as `bot.close()` does; `closed` then resolves with 1000. The process ends
   * by itself when nothing else keeps it running, such as a timer of yours. Default false.
   */
  stopOnSignals?: boolean;
}

export interface Bot {
  /** Whether the bot is connected now. `connectBot` resolves for `ready`, `disabled` and `closed` alike. */
  readonly state: BotState;
  /**
   * What the instance of the last connection takes beyond the first version of the protocol. `messages.send` is
   * among them when `send` works there. Empty before the first connection is ready.
   */
  readonly features: readonly string[];
  /** Where the bot may post now: a new list each time it changes. Empty on an instance that is older than this. */
  readonly destinations: readonly Destination[];
  /**
   * Posts a message no command asked for. It resolves once the instance has stored the message, and rejects with a
   * `SendError` otherwise. It waits through a lost connection and the rate limit, for `timeoutMs` at most, and the
   * messages of one installation arrive in the order of the calls. Needs the permission `messages.send` in the
   * manifest, and a channel the server's owner has chosen for it.
   */
  send(options: SendOptions): Promise<SentMessage>;
  /**
   * Resolves with the close code when the SDK stops for good: 4001 (superseded) or 4401 (token refused), or 1000
   * after `close()`. A worker can exit with a status its supervisor does not restart.
   */
  readonly closed: Promise<number>;
  /** Stops the worker (no reconnection, no more retries) and resolves like `closed`. */
  close(): Promise<number>;
}

/**
 * Connects a worker to the instance's bot gateway and serves `commands`. Resolves once the first connection
 * has settled: when it is ready and the bot knows its destinations, or when the instance has refused the credential (4401, `closed` already resolved)
 * or reported the bot disabled (4403, retried once a minute); `state` says which. Rejects, before any request, for an address
 * or option the SDK refuses.
 *
 * Transport loss is retried with bounded exponential backoff and jitter. A reply that was computed is kept and
 * sent again over a new connection, with the same text and without calling the handler again, until the
 * instance acknowledges it, says a retry is pointless, or the interaction's window passes.
 */
export function connectBot(options: ConnectBotOptions): Promise<Bot>;
