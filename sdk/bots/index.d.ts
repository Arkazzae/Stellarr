/** A parsed `stellarr.bot.json` (section 2 of BOT-CONTRACT.md). `connectBot` checks it with the rules of `stellarr bot validate`. */
export interface BotManifest {
  protocol: 1;
  id: string;
  version: string;
  name: string;
  description: string;
  author: { name: string; url: string };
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
  /** Handlers by command name, across every revision the worker serves. Read `manifestVersion` to tell revisions apart. */
  commands: Record<string, CommandHandler>;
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
}

export interface Bot {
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
 * has settled: after `ready`, or when the instance has refused the credential (4401, `closed` already resolved)
 * or reported the bot disabled (4403, retried once a minute). Rejects, before any request, for an address
 * or option the SDK refuses.
 *
 * Transport loss is retried with bounded exponential backoff and jitter. A reply that was computed is kept and
 * sent again over a new connection, with the same text and without calling the handler again, until the
 * instance acknowledges it, says a retry is pointless, or the interaction's window passes.
 */
export function connectBot(options: ConnectBotOptions): Promise<Bot>;
