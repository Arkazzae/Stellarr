/*
 * Bot commands: what a server's bots offer in a channel, the invocation of
 * one, and how it ends. A bot's answer is an ordinary message; this port is
 * the part that is not: the list, the call, the outcome that comes back to the
 * person who gave the command, and the refusals of the call.
 */

export type BotOptionType = "string" | "integer" | "boolean";

/** One named value a command takes, as the manifest declared it. */
export interface BotCommandOption {
  name: string;
  /** The manifest's literal text; nothing translates it. */
  description: string;
  type: BotOptionType;
  required: boolean;
}

/** The bot a command belongs to, enough to name it and to open its card. */
export interface BotIdentity {
  name: string;
  slug: string;
  /** The installation's author row, whose card the command list opens. */
  authorId: string;
}

/** A command the reader may invoke in a channel right now. Every text is the manifest's own. */
export interface BotCommand {
  installationId: string;
  bot: BotIdentity;
  /** ASCII, without the slash. */
  name: string;
  description: string;
  options: readonly BotCommandOption[];
}

/** A value of one option, in the type its option has. */
export type BotArgument = string | number | boolean;

export interface BotInvocation {
  installationId: string;
  name: string;
  /** Only the options that were given; an omitted optional one is absent. */
  args: Readonly<Record<string, BotArgument>>;
  /** Fresh for every intentional invocation. */
  requestId: string;
}

/** The states an interaction can be in (the contract's section 5). */
export type InteractionState = "pending" | "answered" | "declined" | "timeout" | "invalid";

/** The states it ends in. */
export type InteractionOutcome = Exclude<InteractionState, "pending">;

/** What an accepted invocation answers. A repeat of a request can find it already ended. */
export interface AcceptedInteraction {
  interactionId: string;
  state: InteractionState;
  /** ISO 8601; the instance gives up on the bot then. */
  expiresAt: string;
  messageId: string | null;
}

/**
 * How an interaction ended: the body of the hub event `CommandFinished` and of
 * `GET /api/interactions/{id}`. A reader that asks too early finds it pending.
 */
export interface InteractionResult {
  interactionId: string;
  channelId: string;
  outcome: InteractionState;
  /** The bot's reply, when it answered. */
  messageId: string | null;
  /** The bot's own words for declining; literal text, which nothing translates. */
  reason: string | null;
}

/** Which of the four 429s it was, when the instance says; otherwise `unknown`. */
export type BotWaitCause = "slow-mode" | "rate" | "pending" | "saturated" | "unknown";

export type BotRefusal =
  /** 503 `bot_unavailable`: nothing was stored and the command stays where it is. */
  | { reason: "unavailable" }
  /** 429, with how long to wait when the instance says. */
  | { reason: "wait"; cause: BotWaitCause; seconds: number | null }
  /** 400: the fields the instance named, as it spelled them. */
  | { reason: "option"; fields: readonly string[] }
  /** 409: the request id was used for another command or other arguments. */
  | { reason: "reused" }
  /** 404: the channel, the installation or the command is not there, or not the reader's to use. */
  | { reason: "gone" };

export class BotCommandRefusedError extends Error {
  readonly refusal: BotRefusal;

  constructor(refusal: BotRefusal, options?: ErrorOptions) {
    super(`Bot command refused: ${refusal.reason}`, options);
    this.name = "BotCommandRefusedError";
    this.refusal = refusal;
  }
}

/** Why the list was read again. */
export type BotCommandsChange = "commands" | "permissions" | "access";

export interface BotCommandsPort {
  /** The commands the reader may invoke in the channel; refuses (not found) for one they cannot see. */
  list(channelId: string, signal?: AbortSignal): Promise<BotCommand[]>;
  /** Gives a command. Resolves at the 202; refuses with a `BotCommandRefusedError`. */
  invoke(channelId: string, invocation: BotInvocation): Promise<AcceptedInteraction>;
  /** How an interaction stands; for a client that missed its `CommandFinished`. */
  interaction(interactionId: string): Promise<InteractionResult>;
  /**
   * The list on a server may have changed: the bots said so, or the reader's
   * own permissions or access did. Only for `serverId`.
   */
  onCommandsChanged(serverId: string, handler: (change: BotCommandsChange) => void): () => void;
  /** An interaction of the reader's own ended. */
  onCommandFinished(handler: (result: InteractionResult) => void): () => void;
}
