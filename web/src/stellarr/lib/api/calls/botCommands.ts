/*
 * Bot commands on the wire (Appendix C of the bot contract): the list of a
 * channel's commands, the invocation, the read of an interaction, the two live
 * events and how a refusal reads. Everything that depends on the API's contract
 * for them is in this file.
 *
 * It has a refusal of its own because the shared one drops what these calls
 * need: the problem code of a 503, the wait in `Retry-After` of a 429 and which
 * 429 it was, and the option a 400 names.
 */

import {
  BotCommandRefusedError,
  type AcceptedInteraction,
  type BotCommand,
  type BotCommandOption,
  type BotIdentity,
  type RosterBot,
  type BotInvocation,
  type BotRefusal,
  type BotWaitCause,
  type CallableBot,
  type ChannelCommands,
  type InteractionKind,
  type InteractionResult,
  type InteractionState,
} from "@/ports/botCommands";

import { ApiError, statusToKind } from "../errors";
import { expectArray, expectBoolean, expectRecord, expectString, isRecord, nullableString } from "../expect";
import { JSON_HEADERS, problemCode, problemFields, readJson, request } from "../transport";
import { ACCEPT_JSON, route, type Parse } from "./http";

/** The live events. */
export const BOT_COMMAND_EVENTS = Object.freeze({
  /** Something about a server's commands may have changed; read the list again. */
  changed: "ChannelCommandsChanged",
  /** To the invoker's own connections only. */
  finished: "CommandFinished",
} as const);

/** The problem code of a 503 for a bot that is not there. */
export const BOT_UNAVAILABLE_CODE = "bot_unavailable";

const STATES: readonly InteractionState[] = [
  "pending",
  "answered",
  "declined",
  "timeout",
  "invalid",
  "unavailable",
];

const KINDS: readonly InteractionKind[] = ["command", "mention", "reply", "direct"];

function stateOf(value: unknown): InteractionState | null {
  return STATES.find((state) => state === value) ?? null;
}

function expectState(source: Record<string, unknown>, key: string, path: string): InteractionState {
  const state = stateOf(source[key]);
  if (state === null) throw new ApiError("malformed", `${path}: "${key}" is not a state of an interaction`);
  return state;
}

/** An instance that knows no other way to call a bot says nothing about it: it was a command. */
function kindOf(source: Record<string, unknown>, path: string): InteractionKind {
  const value = source["kind"];
  if (value === undefined || value === null) return "command";
  const kind = KINDS.find((known) => known === value);
  if (kind === undefined) throw new ApiError("malformed", `${path}: "kind" is not a way to call a bot`);
  return kind;
}

const parseOption: Parse<BotCommandOption> = (value, path) => {
  const record = expectRecord(value, path);
  const type = record["type"];
  if (type !== "string" && type !== "integer" && type !== "boolean") {
    throw new ApiError("malformed", `${path}: "type" is not a type of option this client knows`);
  }
  return {
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    type,
    required: expectBoolean(record, "required", path),
  };
};

const parseBot: Parse<BotIdentity> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    name: expectString(record, "name", path),
    slug: expectString(record, "slug", path),
    authorId: expectString(record, "authorId", path),
  };
};

export const parseBotCommand: Parse<BotCommand> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    installationId: expectString(record, "installationId", path),
    bot: parseBot(record["bot"], `${path}.bot`),
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    options: expectArray(record["options"], `${path}.options`).map((option) =>
      parseOption(option, `${path}.options[]`),
    ),
  };
};

export const parseCallableBot: Parse<CallableBot> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    ...parseBot(record, path),
    installationId: expectString(record, "installationId", path),
    mentions: expectBoolean(record, "mentions", path),
    readsHistory: expectBoolean(record, "readsHistory", path),
    online: expectBoolean(record, "online", path),
  };
};

/** The items this client can read, in order; one it cannot is left out. */
function readable<T>(items: readonly unknown[], parse: Parse<T>, path: string): T[] {
  return items.flatMap((item) => {
    try {
      return [parse(item, path)];
    } catch {
      return [];
    }
  });
}

/**
 * The list as `GET /api/channels/{id}/commands` answers. A command this client
 * cannot read (an option of a type it does not know) is left out and the rest
 * are kept: one odd manifest must not take every other bot's commands away. A
 * bot is read the same way. An instance that lists no bots lets them be called
 * by command alone.
 */
export const parseChannelCommands: Parse<ChannelCommands> = (value, path) => {
  const record = expectRecord(value, path);
  const bots = record["bots"];
  return {
    commands: readable(expectArray(record["commands"], `${path}.commands`), parseBotCommand, `${path}.commands[]`),
    bots: Array.isArray(bots) ? readable(bots, parseCallableBot, `${path}.bots[]`) : [],
  };
};

/** The 202 of an invocation. A repeat of a request can answer a state that is already an end. */
export const parseAccepted: Parse<AcceptedInteraction> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    interactionId: expectString(record, "interactionId", path),
    state: expectState(record, "state", path),
    expiresAt: expectString(record, "expiresAt", path),
    messageId: nullableString(record, "messageId", path),
  };
};

/** The body of `GET /api/interactions/{id}`. */
export const parseInteractionResult: Parse<InteractionResult> = (value, path) => {
  const record = expectRecord(value, path);
  const bot = record["bot"];
  const kind = kindOf(record, path);
  // Each way to call happens in one kind of place, and the end says which one.
  const direct = kind === "direct";
  return {
    interactionId: expectString(record, "interactionId", path),
    channelId: direct ? null : expectString(record, "channelId", path),
    conversationId: direct ? expectString(record, "conversationId", path) : null,
    outcome: expectState(record, "outcome", path),
    messageId: nullableString(record, "messageId", path),
    reason: nullableString(record, "reason", path),
    kind,
    sourceMessageId: nullableString(record, "sourceMessageId", path),
    bot: bot === undefined || bot === null ? null : parseBot(bot, `${path}.bot`),
  };
};

/** `CommandFinished`; null for a payload this client cannot read, and for one that says pending. */
export function parseCommandFinished(value: unknown): InteractionResult | null {
  try {
    const result = parseInteractionResult(value, "CommandFinished");
    return result.outcome === "pending" ? null : result;
  } catch {
    return null;
  }
}

/** `ChannelCommandsChanged`: the server and nothing else. */
export function parseCommandsChanged(value: unknown): { serverId: string } | null {
  return isRecord(value) && typeof value["serverId"] === "string" && value["serverId"].length > 0
    ? { serverId: value["serverId"] }
    : null;
}

/**
 * The causes a 429's problem names in its `code` (Appendix C.2): `slow_mode`,
 * `rate_limited`, `pending_limit` and `bot_saturated`. The hyphenated and short
 * spellings are kept for an instance that writes them so.
 */
const WAIT_CAUSES: Readonly<Record<string, BotWaitCause>> = {
  "slow-mode": "slow-mode",
  slow_mode: "slow-mode",
  rate: "rate",
  rate_limited: "rate",
  "rate-limited": "rate",
  pending: "pending",
  pending_limit: "pending",
  "pending-limit": "pending",
  saturated: "saturated",
  bot_saturated: "saturated",
  "bot-saturated": "saturated",
};

/** `Retry-After` in whole seconds; null when it is absent or is not a number of seconds. */
function retryAfter(response: Response): number | null {
  const header = response.headers.get("Retry-After");
  if (header === null || !/^\d+$/.test(header.trim())) return null;
  const seconds = Number(header);
  return Number.isSafeInteger(seconds) && seconds > 0 ? seconds : null;
}

/**
 * What a failed response means. Anything this has no word for is the shared
 * kind of error, classified by status, so a generic handler still reads it.
 */
export async function botCommandFailure(response: Response, path: string): Promise<unknown> {
  const { status } = response;
  let refusal: BotRefusal | null = null;
  if (status === 503) {
    if ((await problemCode(response)) === BOT_UNAVAILABLE_CODE) refusal = { reason: "unavailable" };
  } else if (status === 429) {
    const code = await problemCode(response);
    refusal = {
      reason: "wait",
      cause: (code === null ? undefined : WAIT_CAUSES[code]) ?? "unknown",
      seconds: retryAfter(response),
    };
  } else if (status === 400) {
    const fields = await problemFields(response);
    if (fields !== null) refusal = { reason: "option", fields: Object.keys(fields) };
  } else if (status === 409) {
    refusal = { reason: "reused" };
  } else if (status === 404) {
    refusal = { reason: "gone" };
  }
  const cause = new ApiError(statusToKind(status), `${path} responded ${status}`, status);
  return refusal === null ? cause : new BotCommandRefusedError(refusal, { cause });
}

async function call<T>(
  path: string,
  init: RequestInit,
  parse: Parse<T>,
  signal?: AbortSignal,
): Promise<T> {
  const response = await request(path, init, signal);
  if (!response.ok) throw await botCommandFailure(response, path);
  return parse(await readJson(response, path), path);
}

export interface BotCommandApiClient {
  botRoster?(signal?: AbortSignal): Promise<RosterBot[]>;
  listBotCommands(channelId: string, signal?: AbortSignal): Promise<ChannelCommands>;
  invokeBotCommand(channelId: string, invocation: BotInvocation): Promise<AcceptedInteraction>;
  readInteraction(interactionId: string): Promise<InteractionResult>;
}

export function botCommandCalls(): BotCommandApiClient {
  return {
    botRoster: (signal) => call("/api/bots/roster", { method: "GET", headers: ACCEPT_JSON },
      (value, path) => readable(expectArray(value, path), (item, at) => ({
        ...parseBot(item, at),
        online: expectBoolean(expectRecord(item, at), "online", at),
      }), path), signal),
    listBotCommands: (channelId, signal) =>
      call(route`/api/channels/${channelId}/commands`, { method: "GET", headers: ACCEPT_JSON }, parseChannelCommands, signal),
    invokeBotCommand: (channelId, invocation) =>
      call(
        route`/api/channels/${channelId}/commands`,
        {
          method: "POST",
          headers: JSON_HEADERS,
          body: JSON.stringify({
            installationId: invocation.installationId,
            name: invocation.name,
            args: invocation.args,
            requestId: invocation.requestId,
          }),
        },
        parseAccepted,
      ),
    readInteraction: (interactionId) =>
      call(route`/api/interactions/${interactionId}`, { method: "GET", headers: ACCEPT_JSON }, parseInteractionResult),
  };
}
