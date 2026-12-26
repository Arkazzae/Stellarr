/** A parsed `stellarr.bot.json` (section 2 of BOT-CONTRACT.md). `connectBot` checks it with the rules of `stellarr bot validate`. */
export interface BotManifest {
  protocol: 1;
  id: string;
  version: string;
  name: string;
  description: string;
  author: { name: string; url: string };
  /**
   * At least one of: `commands.respond` to answer commands, `mentions.respond` to answer members who write `@<id>` or
   * reply to the bot, `messages.send` to post messages of its own, or `direct.respond` to answer private messages.
   * `history.read`, beside one of the first two, lets it read the channel's recent messages while it answers, and `voice.play` lets it play in the voice channel of
   * whoever calls it.
   */
  permissions: string[];
  commands: {
    name: string;
    description: string;
    options: { name: string; description: string; type: "string" | "integer" | "boolean"; required: boolean }[];
  }[];
}

/** An argument value as the instance has validated it: a trimmed string, a safe integer or a boolean. */
export type BotArgument = string | number | boolean;

/** Who wrote a message the bot reads. */
export interface MessageAuthor {
  /** Opaque, stable within one installation; the same as `actorId` for the one who called the bot. */
  readonly id: string;
  /** `self` is this bot, `bot` another one. */
  readonly kind: "member" | "bot" | "self" | "webhook";
  /** The display name. */
  readonly name: string;
  /** What `@` calls: a member's username or a bot's `id`. Null for a webhook. */
  readonly handle: string | null;
}

export interface MessageAttachment {
  readonly id: string;
  readonly name: string;
  /** The media type, such as `image/png`. */
  readonly type: string;
  /** In bytes. */
  readonly size: number;
  readonly width: number | null;
  readonly height: number | null;
}

/** A message as a bot reads it. */
export interface ChannelMessage {
  readonly id: string;
  readonly author: MessageAuthor;
  /** As it was typed, with its formatting. */
  readonly text: string;
  /** UTC, RFC 3339. */
  readonly createdAt: string;
  readonly editedAt: string | null;
  /** The id of the message this one replies to. */
  readonly replyTo: string | null;
  readonly attachments: readonly MessageAttachment[];
}

export interface HistoryPage {
  /**
   * Oldest first: the last one of the first page is the message that called the bot. In a private conversation the
   * bot's answer to the call before may come after it.
   */
  readonly messages: readonly ChannelMessage[];
  /** Whether there is something to read before the first of them. */
  readonly more: boolean;
  /** On the first page after a mention or a reply: the message the calling one replies to. */
  readonly repliedTo: ChannelMessage | null;
  /** Null in a private conversation. */
  readonly channel: { readonly name: string } | null;
  readonly server: { readonly name: string };
}

/** What a handler can do while the interaction it answers lasts. After that the instance refuses every read. */
export interface Reading {
  /** Aborts when the interaction can no longer be answered: its window ended, the instance ended it, or the bot was closed. */
  readonly signal: AbortSignal;
  /**
   * The messages of the channel, back from the one that called the bot. `limit` is 1 to 100, 50 by default; `before`
   * is the id of the oldest message read so far, for the page before it. One interaction is shown 200 messages at
   * most. Without `history.read` there are the calling message and the one it replies to, and a command has neither.
   * A private conversation needs no permission to be read: these are its messages. Rejects with a `ReadError`.
   */
  history(options?: { limit?: number; before?: string }): Promise<HistoryPage>;
  /**
   * The bytes of a file (a Node `Buffer`) of a message that `history` has shown. `preview: true` gives the smaller
   * picture the instance keeps of an image, or a video's still, and the file itself when there is none. One
   * interaction is sent 100 MiB at most. Rejects with a `ReadError`.
   */
  attachment(file: MessageAttachment | string, options?: { preview?: boolean }): Promise<{ bytes: Uint8Array; type: string }>;
}

/**
 * - `interaction_ended`: it can no longer be answered: the window ended, the message was deleted, access was taken back.
 * - `not_permitted`: a command of a bot whose server did not accept `history.read`.
 * - `not_found`: no such file in the messages this interaction was shown.
 * - `attachment_limit`: the files asked for are over 100 MiB together.
 * - `rate_limited`: the wait would go past the window; see `retryAfterMs`.
 * - `invalid_request`: an option breaks a rule; the message says which.
 * - `unauthorized`, `bot_disabled`: the instance no longer takes this token, or its owner disabled the bot.
 * - `unsupported`: the instance is older than bots that read.
 * - `failed`: the instance could not be reached or answered something else; `cause` says what.
 * - `closed`: the bot was closed.
 */
export type ReadErrorCode =
  | "interaction_ended" | "not_permitted" | "not_found" | "attachment_limit" | "rate_limited" | "invalid_request"
  | "unauthorized" | "bot_disabled" | "unsupported" | "failed" | "closed"
  /** A code from a later instance. */
  | (string & {});

/** What `history` and `attachment` reject with, always. */
export class ReadError extends Error {
  constructor(code: ReadErrorCode, details?: { detail?: string; retryAfterMs?: number; cause?: unknown });
  readonly name: "ReadError";
  readonly code: ReadErrorCode;
  readonly retryAfterMs?: number;
}

/**
 * What a bot plays: an Ogg Opus file or stream in pieces of any size (a Node `Readable`, a web `ReadableStream`, an
 * async iterable), a whole file as a `Uint8Array`, or Opus packets one by one. The sound is Opus at 48 kHz, mono or
 * stereo, in packets of one frame of 20 ms, with at most 256 kbit/s.
 */
export type Sound = AsyncIterable<Uint8Array> | Iterable<Uint8Array> | ReadableStream<Uint8Array> | Uint8Array;

export interface PlayOptions {
  /** What the channel is shown while this plays: one line, cut to 128 UTF-16 units. */
  nowPlaying?: string | null;
  /** Aborting stops this source and nothing that is played after it. */
  signal?: AbortSignal;
}

/**
 * Why a session ended: the bot left, a moderator removed it (`kicked`), nobody listened for two minutes (`empty`),
 * the bot may not play there any more or the channel is gone (`revoked`), or a part of the instance failed (`error`).
 */
export type LeftReason = "left" | "kicked" | "empty" | "revoked" | "error" | (string & {});

/** The bot in a voice channel. It plays there and hears nothing. */
export interface VoiceSession {
  readonly installationId: string;
  /** Where the bot is: another channel once a moderator has moved it. */
  readonly channelId: string;
  /** Whether the bot is still there. When it is not, `play` resolves with false at once and the rest does nothing. */
  readonly active: boolean;
  /** How many people are in the channel. */
  readonly listeners: number;
  /** Whether a moderator has muted the bot for everybody. What it plays goes on in silence. */
  readonly muted: boolean;
  readonly paused: boolean;
  /** How much of the source has been played, in milliseconds. 0 when nothing is. */
  readonly position: number;
  /**
   * Plays a source, in place of the one that is played now. Resolves with true when all of it has been played, and
   * with false when it was cut short: by `stop`, the signal, another `play` or the end of the session. Rejects when
   * the source fails, with its error, or with a `VoiceError` of code `invalid_sound` when it is not such sound; what
   * came before that is still played. A rejection is logged too, so a bot need not wait for it.
   * The source is read a few seconds ahead of what is heard, and no further.
   */
  play(source: Sound, options?: PlayOptions): Promise<boolean>;
  pause(): void;
  resume(): void;
  /** Stops what is played, at once. The bot stays in the channel. */
  stop(): void;
  /** Shows the channel what is played, one line cut to 128 UTF-16 units, or nothing for null. */
  setNowPlaying(text: string | null): void;
  /** Leaves the channel. */
  leave(): Promise<void>;
  /** The session has ended. Returns a function that takes the listener away. */
  on(event: "left", listener: (reason: LeftReason) => void | Promise<void>): () => void;
  /** Somebody joined the channel or left it. */
  on(event: "listeners", listener: (listeners: number) => void | Promise<void>): () => void;
  /** Everything of a source has been played, and nothing follows it yet. */
  on(event: "drained", listener: () => void | Promise<void>): () => void;
}

/**
 * - `not_in_voice`: whoever called the bot sits in no voice channel of the server now.
 * - `not_permitted`: the server did not accept `voice.play`, or whoever called could not join that channel themselves.
 * - `busy`: another bot plays in the channel, or this one plays in another channel of the server.
 * - `unknown_interaction`: the interaction was answered more than a minute ago, or it ended without an answer.
 * - `rate_limited`: more than 10 attempts in a minute; see `retryAfterMs`.
 * - `unavailable`: the instance has no voice right now.
 * - `unsupported`: the instance is older than bots that play.
 * - `timeout`: no answer came within 10 seconds.
 * - `closed`: the bot was closed.
 * - `invalid_sound`: what `play` was given cannot be played; the message says why.
 */
export type VoiceErrorCode =
  | "not_in_voice" | "not_permitted" | "busy" | "unknown_interaction" | "rate_limited" | "unavailable" | "unsupported"
  | "timeout" | "closed" | "invalid_sound"
  /** A code from a later instance. */
  | (string & {});

/** What `joinVoice` rejects with, always, and `play` for a source that cannot be played. */
export class VoiceError extends Error {
  constructor(code: VoiceErrorCode, details?: { detail?: string; retryAfterMs?: number; cause?: unknown });
  readonly name: "VoiceError";
  readonly code: VoiceErrorCode;
  readonly retryAfterMs?: number;
}

/** What a handler can do about the voice channel of whoever called the bot. Needs the permission `voice.play`. */
export interface Joining {
  /** The voice channel of this server they sat in when they called, or null. Absent when the bot may not play there. */
  readonly voice?: { readonly channelId: string } | null;
  /**
   * Joins the voice channel they sit in now, until a minute after the interaction was answered. Where the bot already
   * plays in that channel this is the same session. Rejects with a `VoiceError`.
   */
  joinVoice(): Promise<VoiceSession>;
}

/** The fields of the `command.invoke` frame, and what the handler can read. */
export interface CommandContext extends Reading, Joining {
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

/** A message that called the bot: the fields of the `message.invoke` frame, and what the handler can read. */
export interface Call extends Reading, Joining {
  interactionId: string;
  installationId: string;
  /** The server the bot is installed on, for a private message too. */
  serverId: string;
  /** Null for a private message. */
  channelId: string | null;
  /** The member's private conversation with the bot, for a private message only. */
  conversationId?: string;
  /** The message that called the bot. The answer replies to it, and in a private conversation it follows. */
  messageId: string;
  /**
   * `mention` when the message names the bot, `reply` when it only replies to one of its messages, `direct` when the
   * member wrote to the bot in private.
   */
  trigger: "mention" | "reply" | "direct" | (string & {});
  /** Opaque, stable within one installation; never an account id. */
  actorId: string;
  manifestVersion: string;
  /** UTC, RFC 3339. */
  expiresAt: string;
  /** Milliseconds left when the instance wrote the frame: 5 minutes. */
  ttlMs: number;
  /** The message that called the bot, once `history` has read the first page; null before. */
  readonly message: ChannelMessage | null;
  /** The message that one replies to, once `history` has read the first page. */
  readonly repliedTo: ChannelMessage | null;
  /** A field a later version of the instance adds appears here too. */
  [field: string]: unknown;
}

/**
 * Returns the answer, a `decline(...)`, or a promise of either, as a command's handler does. The answer may be as long
 * as a member's message: 20,000 UTF-16 units, and up to 100,000 when what is over that is fenced code.
 */
export type CallHandler = (call: Call) => string | Decline | Promise<string | Decline>;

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
   * Answers a member who mentioned the bot or replied to it, with the permission `mentions.respond` in the manifest, or
   * who wrote to it in private, with `direct.respond`.
   */
  onCall?: CallHandler;
  /**
   * The parsed manifests this worker serves. `connectBot` rejects before connecting when one is invalid,
   * declares a command with no handler or asks for `mentions.respond` or `direct.respond` with no `onCall`, and logs each revision in `ready.revisions.pinned` it has no manifest for.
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
   * among them when `send` works there, `conversations` when people can call the bot there and it can read, and `voice.play` when it can play in voice channels. Empty before the first connection is ready.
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
 * Connects a worker to the instance's bot gateway and serves `commands` and `onCall`. Resolves once the first connection
 * has settled: when it is ready and the bot knows its destinations, or when the instance has refused the credential (4401, `closed` already resolved)
 * or reported the bot disabled (4403, retried once a minute); `state` says which. Rejects, before any request, for an address
 * or option the SDK refuses.
 *
 * Transport loss is retried with bounded exponential backoff and jitter. A reply that was computed is kept and
 * sent again over a new connection, with the same text and without calling the handler again, until the
 * instance acknowledges it, says a retry is pointless, or the interaction's window passes.
 */
export function connectBot(options: ConnectBotOptions): Promise<Bot>;
