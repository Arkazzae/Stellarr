/*
 * Bots on a server, on the wire: the five routes of the server's owner, the
 * shapes they answer with and how a refusal reads. Everything that depends on
 * the API's contract for them is in this file.
 */

import type {
  BotAcceptance,
  BotApp,
  BotChange,
  BotChannels,
  BotChangeWhat,
  ManifestCommand,
  BotDifference,
  BotDifferenceKind,
  BotEntry,
  BotInstallation,
  BotInstallationState,
  BotOption,
  ManifestOptionType,
  BotParty,
  BotPending,
  BotRefusalReason,
} from "@/ports/bots";
import { ANSWERS, BotRefusedError } from "@/ports/bots";

import { ApiError } from "../errors";
import {
  expectArray,
  expectBoolean,
  expectRecord,
  expectString,
  nullableString,
  stringArray,
} from "../expect";
import { getJson, route, sendJson, sendVoid, type Parse } from "./http";

export const BOTS_PATH = "/api/admin/bots";

/** The problem codes of a 409. */
const CONFLICT_CODES: Readonly<Record<string, BotRefusalReason>> = {
  "bot-not-ready": "unavailable",
  "bot-installed": "installed",
  "bot-version-changed": "version-changed",
  "bot-operator-changed": "operator-changed",
};

const CHANGES: readonly BotChangeWhat[] = [
  "name",
  "description",
  "author",
  "command.added",
  "command.removed",
  "option.added",
  "option.removed",
  "option.type",
  "option.required",
  "permission.added",
  "permission.removed",
];

const OPTION_TYPES: readonly ManifestOptionType[] = ["string", "integer", "boolean"];

const STATES: readonly BotInstallationState[] = ["active", "needs-channel", "awaiting-revision", "awaiting-operator"];

export const parseBotParty: Parse<BotParty> = (value, path) => {
  const record = expectRecord(value, path);
  return { name: expectString(record, "name", path), url: expectString(record, "url", path) };
};

const parseOption: Parse<BotOption> = (value, path) => {
  const record = expectRecord(value, path);
  const type = expectString(record, "type", path);
  if (!OPTION_TYPES.includes(type as ManifestOptionType)) {
    throw new ApiError("malformed", `${path}: "type" is not an option type`);
  }
  return {
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    type: type as ManifestOptionType,
    required: expectBoolean(record, "required", path),
  };
};

export const parseBotCommand: Parse<ManifestCommand> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    options: expectArray(record["options"], `${path}.options`).map((item) => parseOption(item, `${path}.options[]`)),
  };
};

const parseChange: Parse<BotChange> = (value, path) => {
  const record = expectRecord(value, path);
  const what = expectString(record, "what", path);
  return {
    // A difference this client does not know is still a difference to review.
    what: CHANGES.includes(what as BotChangeWhat) ? (what as BotChangeWhat) : "other",
    command: nullableString(record, "command", path),
    option: nullableString(record, "option", path),
    permission: nullableString(record, "permission", path),
  };
};

export const parseBotDifference: Parse<BotDifference> = (value, path) => {
  const record = expectRecord(value, path);
  const kind = expectString(record, "kind", path);
  return {
    // A kind this client does not know asks for consent: the cautious reading.
    kind: kind === "display" || kind === "removal" ? (kind as BotDifferenceKind) : "consent",
    changes: expectArray(record["changes"], `${path}.changes`).map((item) => parseChange(item, `${path}.changes[]`)),
  };
};

/** A server that does not say has only bots that answer commands. */
const permissions = (record: Record<string, unknown>): string[] =>
  record["permissions"] === undefined ? [ANSWERS] : stringArray(record["permissions"]);

const parseApp: Parse<BotApp> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    id: expectString(record, "id", path),
    slug: expectString(record, "slug", path),
    name: expectString(record, "name", path),
    description: expectString(record, "description", path),
    author: parseBotParty(record["author"], `${path}.author`),
    operator: parseBotParty(record["operator"], `${path}.operator`),
    version: expectString(record, "version", path),
    online: expectBoolean(record, "online", path),
    // A server that does not say has no way to disable a bot: it is enabled.
    enabled: record["enabled"] === undefined ? true : expectBoolean(record, "enabled", path),
    permissions: permissions(record),
    commands: expectArray(record["commands"], `${path}.commands`).map((item) =>
      parseBotCommand(item, `${path}.commands[]`),
    ),
  };
};

const parsePending: Parse<BotPending> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    version: expectString(record, "version", path),
    difference: parseBotDifference(record["difference"], `${path}.difference`),
    expiresAt: expectString(record, "expiresAt", path),
  };
};

const parseInstallation: Parse<BotInstallation> = (value, path) => {
  const record = expectRecord(value, path);
  const state = expectString(record, "state", path);
  // A state this client does not know is not guessed at: it could be a restriction.
  if (!STATES.includes(state as BotInstallationState)) {
    throw new ApiError("malformed", `${path}: "state" is not an installation state`);
  }
  const pending = record["pending"];
  return {
    id: expectString(record, "id", path),
    permissions: permissions(record),
    channelIds: stringArray(record["channelIds"]),
    messageChannelIds: stringArray(record["messageChannelIds"]),
    version: expectString(record, "version", path),
    operator: parseBotParty(record["operator"], `${path}.operator`),
    state: state as BotInstallationState,
    pending: pending === null || pending === undefined ? null : parsePending(pending, `${path}.pending`),
  };
};

/** One bot of the catalog, with the installation on this server when there is one. */
export const parseBotEntry: Parse<BotEntry> = (value, path) => {
  const record = expectRecord(value, path);
  const installation = record["installation"];
  return {
    app: parseApp(record["app"], `${path}.app`),
    installation:
      installation === null || installation === undefined
        ? null
        : parseInstallation(installation, `${path}.installation`),
  };
};

/** The list as `GET /api/admin/bots` answers. */
export const parseBotList: Parse<BotEntry[]> = (value, path) => {
  const record = expectRecord(value, path);
  return expectArray(record["bots"], `${path}.bots`).map((item) => parseBotEntry(item, `${path}.bots[]`));
};

/**
 * What a refusal of a change means. A second step that is not fresh, and
 * anything this does not know, is passed on as it came.
 */
export function botRefusal(error: unknown): unknown {
  if (!(error instanceof ApiError)) return error;
  if (error.status === 409 && error.code !== undefined) {
    const reason = CONFLICT_CODES[error.code];
    if (reason !== undefined) return new BotRefusedError(reason, { cause: error });
  }
  if (error.status === 400 && error.fields !== undefined) {
    if (Object.keys(error.fields).some((field) => /^(message)?channelids$/i.test(field))) {
      return new BotRefusedError("channels", { cause: error });
    }
  }
  if (error.status === 404) return new BotRefusedError("gone", { cause: error });
  return error;
}

async function refused<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw botRefusal(error);
  }
}

export interface BotApiClient {
  listBots(signal?: AbortSignal): Promise<BotEntry[]>;
  installBot(appId: string, channels: BotChannels): Promise<BotEntry>;
  setBotChannels(appId: string, channels: BotChannels): Promise<BotEntry>;
  acceptBot(appId: string, acceptance: BotAcceptance): Promise<BotEntry>;
  uninstallBot(appId: string): Promise<void>;
}

export function botCalls(): BotApiClient {
  return {
    listBots: (signal) => getJson(BOTS_PATH, parseBotList, signal),
    installBot: (appId, channels) =>
      refused(sendJson("POST", route`/api/admin/bots/${appId}/install`, channels, parseBotEntry)),
    setBotChannels: (appId, channels) =>
      refused(sendJson("PUT", route`/api/admin/bots/${appId}/channels`, channels, parseBotEntry)),
    acceptBot: (appId, { version, operator }) =>
      refused(
        sendJson(
          "POST",
          route`/api/admin/bots/${appId}/accept`,
          {
            ...(version === undefined ? {} : { version }),
            ...(operator === undefined ? {} : { operator: { name: operator.name, url: operator.url } }),
          },
          parseBotEntry,
        ),
      ),
    uninstallBot: (appId) => refused(sendVoid("DELETE", route`/api/admin/bots/${appId}`)),
  };
}
