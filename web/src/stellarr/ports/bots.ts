/*
 * Bots on a server: what the instance's owner admitted, what this server has
 * installed and what its owner may do about it. The server's owner installs,
 * chooses the channels, accepts a newer revision or a new operator, and
 * uninstalls; this port is what that takes.
 */

/** A name and the HTTPS address that goes with it: of an author, or of an operator. */
export interface BotParty {
  name: string;
  url: string;
}

export type ManifestOptionType = "string" | "integer" | "boolean";

export interface BotOption {
  name: string;
  description: string;
  type: ManifestOptionType;
  required: boolean;
}

export interface ManifestCommand {
  name: string;
  description: string;
  options: BotOption[];
}

/** What the update does to an installation that has not accepted it, as the server classifies it. */
export type BotDifferenceKind = "display" | "removal" | "consent";

/** `other` is a difference this client does not know, read as a plain change. */
export type BotChangeWhat =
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
  what: BotChangeWhat;
  /** The command it is about, when it is about one. */
  command: string | null;
  /** The option it is about, when it is about one. */
  option: string | null;
  /** The permission it is about, when it is about one. */
  permission: string | null;
}

export interface BotDifference {
  kind: BotDifferenceKind;
  changes: BotChange[];
}

/** The permission to answer commands, and the one to post messages nobody asked for. */
export const ANSWERS = "commands.respond";
export const POSTS = "messages.send";
/** The permission to answer a message that names the bot or replies to it. */
export const MENTIONS = "mentions.respond";
/** The permission to read a channel's recent messages while it answers a call there. */
export const READS = "history.read";
/** The permission to answer members in a private conversation, which each of them opens. It takes no channel. */
export const DIRECT = "direct.respond";
export const VOICE = "voice.play";

/** An admitted bot as its current revision describes it. */
export interface BotApp {
  id: string;
  slug: string;
  name: string;
  description: string;
  author: BotParty;
  /** Whoever runs the worker, as the instance's owner recorded them. */
  operator: BotParty;
  version: string;
  online: boolean;
  /**
   * Whether the instance's owner has the bot enabled. A disabled bot is listed
   * only where it is installed, and its commands are unavailable there until it
   * is enabled again.
   */
  enabled: boolean;
  /** What the bot asks for: of `ANSWERS`, `MENTIONS`, `READS`, `DIRECT`, `VOICE` and `POSTS`, at least one that lets it do something. */
  permissions: string[];
  commands: ManifestCommand[];
}

/**
 * What an installation is doing. A bot that is neither waiting for a channel,
 * a revision nor an operator is `active`.
 */
export type BotInstallationState = "active" | "needs-channel" | "awaiting-revision" | "awaiting-operator";

/** A newer revision that waits for this server's owner. */
export interface BotPending {
  version: string;
  difference: BotDifference;
  /** ISO 8601: when the revision the installation is on stops being supported. */
  expiresAt: string;
}

export interface BotInstallation {
  id: string;
  /** What the bot may do here now, of what its owner accepted. */
  permissions: string[];
  /** Where members can call it: by a command, by its name or by a reply to it. */
  channelIds: string[];
  /** Where it may post messages of its own. */
  messageChannelIds: string[];
  /** The revision the owner accepted. */
  version: string;
  /** The operator the owner accepted. */
  operator: BotParty;
  state: BotInstallationState;
  pending: BotPending | null;
}

export interface BotEntry {
  app: BotApp;
  installation: BotInstallation | null;
}

/** The channels an owner chooses, apart for each thing a bot may do in them. A list that is left out is not touched. */
export interface BotChannels {
  channelIds?: readonly string[];
  messageChannelIds?: readonly string[];
}

/** What an owner accepts: the revision and/or the operator they were shown. */
export interface BotAcceptance {
  version?: string;
  operator?: BotParty;
}

/**
 * Why a change was refused. `unavailable`: the bot is not paired or has been
 * disabled. `installed`: it is installed here already, with other channels.
 * `version-changed` and `operator-changed`: what was shown is no longer
 * current. `channels`: a channel the server does not accept. `gone`: no such
 * bot or installation.
 */
export type BotRefusalReason =
  | "unavailable"
  | "installed"
  | "version-changed"
  | "operator-changed"
  | "channels"
  | "gone";

export class BotRefusedError extends Error {
  readonly reason: BotRefusalReason;

  constructor(reason: BotRefusalReason, options?: ErrorOptions) {
    super(`Bot change refused: ${reason}`, options);
    this.name = "BotRefusedError";
    this.reason = reason;
  }
}

export interface BotsPort {
  /** What this server can install and what it has installed; the owner's alone. */
  list(): Promise<BotEntry[]>;
  /** Installs for the channels chosen (at least one of either kind); asks for a fresh second step. */
  install(appId: string, channels: BotChannels): Promise<BotEntry>;
  /** Replaces the channels of the kinds given; none is allowed. */
  setChannels(appId: string, channels: BotChannels): Promise<BotEntry>;
  /** Accepts the revision and/or the operator that were shown; asks for a fresh second step. */
  accept(appId: string, acceptance: BotAcceptance): Promise<BotEntry>;
  uninstall(appId: string): Promise<void>;
}
