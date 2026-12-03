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
  type BotInvocation,
  type BotRefusal,
  type BotWaitCause,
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

const STATES: readonly InteractionState[] = ["pending", "answered", "declined", "timeout", "invalid"];

function stateOf(value: unknown): InteractionState | null {
  return STATES.find((state) => state === value) ?? null;
}

function expectState(source: Record<string, unknown>, key: string, path: string): InteractionState {
  const state = stateOf(source[key]);
  if (state === null) throw new ApiError("malformed", `${path}: "${key}" is not a state of an interaction`);
  return state;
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

export const parseBotCommand: Parse<BotCommand> = (value, path) => {
  const record = expectRecord(value, path);
  const bot = expectRecord(record["bot"], `${path}.bot`);
  return {
    installationId: expectString(record, "installationId", path),
    bot: {
      name: expectString(bot, "name", `${path}.bot`),
      slug: expectString(bot, "slug", `${path}.bot`),
      authorId: expectString(bot, "authorId", `${path}.bot`),
    },
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    options: expectArray(record["options"], `${path}.options`).map((option) =>
      parseOption(option, `${path}.options[]`),
    ),
  };
};

/**
 * The list as `GET /api/channels/{id}/commands` answers. A command this client
 * cannot read (an option of a type it does not know) is left out and the rest
 * are kept: one odd manifest must not take every other bot's commands away.
 */
export const parseBotCommandList: Parse<BotCommand[]> = (value, path) => {
  const commands: BotCommand[] = [];
  for (const item of expectArray(expectRecord(value, path)["commands"], `${path}.commands`)) {
    try {
      commands.push(parseBotCommand(item, `${path}.commands[]`));
    } catch {
      // Left out: see above.
    }
  }
  return commands;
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
  return {
    interactionId: expectString(record, "interactionId", path),
    channelId: expectString(record, "channelId", path),
    outcome: expectState(record, "outcome", path),
    messageId: nullableString(record, "messageId", path),
    reason: nullableString(record, "reason", path),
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
  listBotCommands(channelId: string, signal?: AbortSignal): Promise<BotCommand[]>;
  invokeBotCommand(channelId: string, invocation: BotInvocation): Promise<AcceptedInteraction>;
  readInteraction(interactionId: string): Promise<InteractionResult>;
}

export function botCommandCalls(): BotCommandApiClient {
  return {
    listBotCommands: (channelId, signal) =>
      call(route`/api/channels/${channelId}/commands`, { method: "GET", headers: ACCEPT_JSON }, parseBotCommandList, signal),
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
