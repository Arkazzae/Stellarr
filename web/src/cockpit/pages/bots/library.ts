import { t, type MessageKey } from "../../i18n";
import { CockpitApiError, FRESH_SECOND_STEP_REQUIRED, cockpitRequest } from "../../lib/api";

/** A name and the HTTPS address that goes with it: of an author, or of an operator. */
export interface BotParty {
  name: string;
  url: string;
}

export interface BotOption {
  name: string;
  description: string;
  type: "string" | "integer" | "boolean";
  required: boolean;
}

export interface BotCommand {
  name: string;
  description: string;
  options: BotOption[];
}

/** A bot of the instance's catalog. It never carries a credential. */
export interface CockpitBot {
  id: string;
  slug: string;
  name: string;
  description: string;
  author: BotParty;
  /** Whoever runs the worker, as recorded here. */
  operator: BotParty;
  /** The approved revision. */
  version: string;
  enabled: boolean;
  /** A worker has connected with its credential at least once. */
  paired: boolean;
  online: boolean;
  /** Its commands are being answered, and not left to time out. */
  answering: boolean;
  /** How many servers have it installed: what an edit of the operator would suspend. */
  installations: number;
  commands: BotCommand[];
}

/** The manifest the server read from a file, as it will be stored. */
export interface BotManifest {
  protocol: number;
  id: string;
  version: string;
  name: string;
  description: string;
  author: BotParty;
  permissions: string[];
  commands: BotCommand[];
}

export type DifferenceKind = "display" | "removal" | "consent";

export type ChangeKind =
  | "name"
  | "description"
  | "author"
  | "command.added"
  | "command.removed"
  | "option.added"
  | "option.removed"
  | "option.type"
  | "option.required"
  | "permission.added"
  | "permission.removed"
  | "other";

export interface BotChange {
  what: ChangeKind;
  command: string | null;
  option: string | null;
  /** The name of the permission that came or went. */
  permission: string | null;
}

export interface BotDifference {
  kind: DifferenceKind;
  changes: BotChange[];
}

/** What reading a manifest file found. Nothing is stored by it. */
export interface BotReview {
  manifest: BotManifest;
  digest: string;
  /** The bot of that slug already in the catalog, with what the file would change against its approved revision. */
  existing: { id: string; version: string; difference: BotDifference } | null;
}

/** What admitting answers. The credential is there once, and not at all when the same file was admitted before. */
export interface Admitted {
  bot: CockpitBot;
  token: string | null;
}

export interface Updated {
  bot: CockpitBot;
  /** Installations moved to the new revision at once. */
  moved: number;
  /** Installations left on the revision their owner accepted, until the owner accepts. */
  pinned: number;
}

export interface Edited {
  bot: CockpitBot;
  /** The new credential, when the operator changed. */
  token: string | null;
}

// --- what the server answers, read strictly ---------------------------------

type Wire = Record<string, unknown>;

function malformed(): never {
  throw new Error(t("bots.malformed"));
}

function record(value: unknown): Wire {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Wire) : malformed();
}

function text(source: Wire, key: string): string {
  const value = source[key];
  return typeof value === "string" ? value : malformed();
}

function flag(source: Wire, key: string): boolean {
  const value = source[key];
  return typeof value === "boolean" ? value : malformed();
}

function count(source: Wire, key: string): number {
  const value = source[key];
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : malformed();
}

function list(value: unknown): unknown[] {
  return Array.isArray(value) ? value : malformed();
}

function nullableText(source: Wire, key: string): string | null {
  const value = source[key];
  if (value === null || value === undefined) return null;
  return typeof value === "string" ? value : malformed();
}

export function parseParty(value: unknown): BotParty {
  const wire = record(value);
  return { name: text(wire, "name"), url: text(wire, "url") };
}

const OPTION_TYPES = ["string", "integer", "boolean"] as const;

function parseOption(value: unknown): BotOption {
  const wire = record(value);
  const type = OPTION_TYPES.find((known) => known === wire["type"]);
  if (type === undefined) return malformed();
  return { name: text(wire, "name"), description: text(wire, "description"), type, required: flag(wire, "required") };
}

function parseCommand(value: unknown): BotCommand {
  const wire = record(value);
  return {
    name: text(wire, "name"),
    description: text(wire, "description"),
    options: list(wire["options"]).map(parseOption),
  };
}

export function parseBot(value: unknown): CockpitBot {
  const wire = record(value);
  return {
    id: text(wire, "id"),
    slug: text(wire, "slug"),
    name: text(wire, "name"),
    description: text(wire, "description"),
    author: parseParty(wire["author"]),
    operator: parseParty(wire["operator"]),
    version: text(wire, "version"),
    enabled: flag(wire, "enabled"),
    paired: flag(wire, "paired"),
    online: flag(wire, "online"),
    answering: flag(wire, "answering"),
    installations: count(wire, "installations"),
    commands: list(wire["commands"]).map(parseCommand),
  };
}

export function parseBots(value: unknown): CockpitBot[] {
  return list(record(value)["bots"]).map(parseBot);
}

function parseManifest(value: unknown): BotManifest {
  const wire = record(value);
  return {
    protocol: count(wire, "protocol"),
    id: text(wire, "id"),
    version: text(wire, "version"),
    name: text(wire, "name"),
    description: text(wire, "description"),
    author: parseParty(wire["author"]),
    permissions: list(wire["permissions"]).map((name) => (typeof name === "string" ? name : malformed())),
    commands: list(wire["commands"]).map(parseCommand),
  };
}

const CHANGES: readonly ChangeKind[] = [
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

export function parseDifference(value: unknown): BotDifference {
  const wire = record(value);
  const kind = text(wire, "kind");
  return {
    // A kind this panel does not know is shown as the one that asks the owners, the cautious reading.
    kind: kind === "display" || kind === "removal" ? kind : "consent",
    changes: list(wire["changes"]).map((item) => {
      const change = record(item);
      const what = text(change, "what");
      return {
        what: CHANGES.find((known) => known === what) ?? "other",
        command: nullableText(change, "command"),
        option: nullableText(change, "option"),
        permission: nullableText(change, "permission"),
      };
    }),
  };
}

export function parseReview(value: unknown): BotReview {
  const wire = record(value);
  const existing = wire["existing"];
  const known = existing === null || existing === undefined ? null : record(existing);
  return {
    manifest: parseManifest(wire["manifest"]),
    digest: text(wire, "digest"),
    existing:
      known === null
        ? null
        : { id: text(known, "id"), version: text(known, "version"), difference: parseDifference(known["difference"]) },
  };
}

export function parseAdmitted(value: unknown): Admitted {
  const wire = record(value);
  return { bot: parseBot(wire["bot"]), token: nullableText(wire, "token") };
}

export function parseUpdated(value: unknown): Updated {
  const wire = record(value);
  return { bot: parseBot(wire["bot"]), moved: count(wire, "moved"), pinned: count(wire, "pinned") };
}

export function parseEdited(value: unknown): Edited {
  const wire = record(value);
  return { bot: parseBot(wire["bot"]), token: nullableText(wire, "token") };
}

/** The credential `POST …/credential` answers. It is required: without it the answer is useless. */
export function parseToken(value: unknown): string {
  return text(record(value), "token");
}

// --- the routes -------------------------------------------------------------

const BASE = "/api/cockpit/bots";
const segment = encodeURIComponent;

export const botApi = {
  list: async (signal?: AbortSignal) => parseBots(await cockpitRequest<unknown>(BASE, {}, signal)),
  /** Reads a manifest file's text without storing anything. */
  review: async (manifest: string) =>
    parseReview(await cockpitRequest<unknown>(`${BASE}/review`, { method: "POST", body: { manifest } })),
  /** Admits the bot with the operator recorded for it; answers its credential once. */
  admit: async (manifest: string, operator: BotParty) =>
    parseAdmitted(await cockpitRequest<unknown>(BASE, { method: "POST", body: { manifest, operator } })),
  /** Approves a newer revision of a bot. */
  update: async (id: string, manifest: string) =>
    parseUpdated(
      await cockpitRequest<unknown>(`${BASE}/${segment(id)}/revisions`, { method: "POST", body: { manifest } }),
    ),
  /** Records another operator, which replaces the credential, and/or enables or disables the bot. */
  edit: async (id: string, change: { operator?: BotParty; enabled?: boolean }) =>
    parseEdited(await cockpitRequest<unknown>(`${BASE}/${segment(id)}`, { method: "PATCH", body: change })),
  /** Replaces the credential; answers the new one once. */
  rotate: async (id: string) =>
    parseToken(await cockpitRequest<unknown>(`${BASE}/${segment(id)}/credential`, { method: "POST" })),
  remove: (id: string) => cockpitRequest<void>(`${BASE}/${segment(id)}`, { method: "DELETE" }),
};

// --- how a failure reads ----------------------------------------------------

/** The problem codes of a 409, each in words for the owner. */
const CONFLICTS: Readonly<Record<string, MessageKey>> = {
  "bot-exists": "bots.err.exists",
  "bot-slug-mismatch": "bots.err.slugMismatch",
  "bot-digest-mismatch": "bots.err.digestMismatch",
  "bot-version-not-higher": "bots.err.versionNotHigher",
};

export interface Failure {
  /** In the panel's language. */
  message: string;
  /** The server's own English sentence, which a manifest fault carries; shown as it is. */
  detail: string | null;
}

/**
 * Why a request failed. A manifest fault is a 400 whose first `manifest`
 * error is the parser's English text: the heading is the panel's, the text is
 * the server's.
 */
export function describe(cause: unknown): Failure {
  if (cause instanceof CockpitApiError) {
    const conflict = cause.code === null ? undefined : CONFLICTS[cause.code];
    if (conflict !== undefined) return { message: t(conflict), detail: null };
    if (cause.code === FRESH_SECOND_STEP_REQUIRED) return { message: t("bots.err.fresh"), detail: null };
    const manifest = cause.errors["manifest"]?.[0];
    if (manifest !== undefined) return { message: t("bots.err.manifest"), detail: manifest };
    const operator = cause.errors["operator.name"]?.[0] ?? cause.errors["operator.url"]?.[0];
    if (operator !== undefined) return { message: t("bots.err.operator"), detail: operator };
    return { message: cause.message, detail: null };
  }
  return { message: cause instanceof Error ? cause.message : t("bots.failed"), detail: null };
}

/** What the server said of one field of the operator, when it refused it. */
export function operatorFault(cause: unknown, field: "name" | "url"): string | null {
  return cause instanceof CockpitApiError ? (cause.errors[`operator.${field}`]?.[0] ?? null) : null;
}

const ANSWERS = "commands.respond";
const POSTS = "messages.send";
const MENTIONS = "mentions.respond";
const READS = "history.read";
const DIRECT = "direct.respond";
const VOICE = "voice.play";

/**
 * A permission as a sentence, with what an owner should know before approving
 * it when there is more to say. `slug` is what members write after the `@`.
 */
export function permissionLabel(name: string, slug: string): { label: string; more: string | null } {
  if (name === ANSWERS) return { label: t("bots.permission.respond"), more: null };
  if (name === MENTIONS) {
    return { label: t("bots.permission.mentions", { id: slug }), more: t("bots.permission.mentionsMore") };
  }
  if (name === READS) return { label: t("bots.permission.history"), more: t("bots.permission.historyMore") };
  if (name === VOICE) return { label: t("bots.permission.voice"), more: t("bots.permission.voiceMore") };
  if (name === DIRECT) return { label: t("bots.permission.direct"), more: t("bots.permission.directMore") };
  if (name === POSTS) return { label: t("bots.permission.send"), more: t("bots.permission.sendMore") };
  return { label: name, more: null };
}

/** The sentence for a kind of update: what it does to the installations. */
export const KIND_EXPLANATION: Readonly<Record<DifferenceKind, MessageKey>> = {
  display: "bots.kind.display",
  removal: "bots.kind.removal",
  consent: "bots.kind.consent",
};

const OPTION_TYPE: Readonly<Record<BotOption["type"], MessageKey>> = {
  string: "bots.type.string",
  integer: "bots.type.integer",
  boolean: "bots.type.boolean",
};

export function optionTypeLabel(type: BotOption["type"]): string {
  return t(OPTION_TYPE[type]);
}

const CHANGE: Readonly<Record<Exclude<ChangeKind, "description">, MessageKey>> = {
  name: "bots.change.name",
  author: "bots.change.author",
  "command.added": "bots.change.commandAdded",
  "command.removed": "bots.change.commandRemoved",
  "option.added": "bots.change.optionAdded",
  "option.removed": "bots.change.optionRemoved",
  "option.type": "bots.change.optionType",
  "option.required": "bots.change.optionRequired",
  "permission.added": "bots.change.permissionAdded",
  "permission.removed": "bots.change.permissionRemoved",
  other: "bots.change.other",
};

/** A permission that came or went, for the ones this panel knows, in words that say what it lets the bot do. */
const PERMISSION_CHANGE: Readonly<Record<string, MessageKey>> = {
  [`permission.added ${ANSWERS}`]: "bots.change.mayAnswer",
  [`permission.removed ${ANSWERS}`]: "bots.change.mayNotAnswer",
  [`permission.added ${POSTS}`]: "bots.change.mayPost",
  [`permission.removed ${POSTS}`]: "bots.change.mayNotPost",
};

/** Text from a manifest, set in an isolate so a directional character in it cannot reorder what is beside it. */
export function isolate(value: string): string {
  return `⁨${value}⁩`;
}

/** One difference between two revisions of the bot called `slug`, worded for the instance's owner. */
export function describeChange(change: BotChange, slug: string): string {
  const command = isolate(`/${change.command ?? ""}`);
  const option = isolate(change.option ?? "");
  if (change.what === "description") {
    if (change.command === null) return t("bots.change.description");
    return change.option === null
      ? t("bots.change.descriptionCommand", { command })
      : t("bots.change.descriptionOption", { command, option });
  }
  if (change.permission === MENTIONS || change.permission === READS || change.permission === DIRECT || change.permission === VOICE) {
    const { label: permission } = permissionLabel(change.permission, slug);
    if (change.what === "permission.added") return t("bots.change.permissionGained", { permission });
    if (change.what === "permission.removed") return t("bots.change.permissionLost", { permission });
  }
  return t(PERMISSION_CHANGE[`${change.what} ${change.permission}`] ?? CHANGE[change.what], { command, option });
}

/** Reads the text of a file the owner chose. */
export async function readText(file: File): Promise<string> {
  if (typeof file.text === "function") return file.text();
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result ?? ""));
    reader.onerror = () => reject(reader.error ?? new Error(t("bots.failed")));
    reader.readAsText(file);
  });
}
