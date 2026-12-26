import type { BotArgument, BotManifest } from "./index.js";

/** A message the bot posted of its own accord. */
export interface TestMessage {
  readonly messageId: string;
  readonly installationId: string;
  readonly channelId: string;
  readonly key: string;
  readonly text: string;
}

/** A file of a message somebody says. */
export interface TestAttachment {
  name: string;
  type: string;
  bytes: Uint8Array;
  width?: number;
  height?: number;
}

/** A message of the channel people talk in, by a member or by the bot. */
export interface TestChannelMessage {
  readonly messageId: string;
  /** The display name. */
  readonly author: string;
  readonly text: string;
  readonly replyTo: string | null;
}

export interface TestInstance {
  /** What `connectBot` needs to connect to it: spread it into the options. */
  readonly connection: { readonly instance: string; readonly token: string; readonly allowPlaintext: true };
  readonly installationId: string;
  /** The channels the bot may post in. */
  readonly channelIds: string[];
  /** What the bot has posted with `bot.send`, oldest first. Replies to commands are what `invoke` resolves with. */
  readonly messages: TestMessage[];
  /**
   * Runs a command as a member would. Resolves with the reply, or with the decline a handler returned; a handler that
   * threw is a decline without a reason. Rejects for a command or arguments the manifest does not have.
   */
  invoke(name: string, args?: Record<string, BotArgument>): Promise<{ text: string } | { declined: true; reason?: string }>;
  /**
   * Says something as a member of the channel; `author` is a display name of your choice, "Ada" when it is left out,
   * and `replyTo` a `messageId`. When the message calls the bot, because it has `@` and the bot's `id` outside code or
   * replies to one of its messages, this resolves with the bot's answer or its decline; otherwise with null.
   * There are no previews: a bot that asks for one is given the file.
   *
   * With `direct: true` the member writes to the bot in private, which every message there does call. What is said
   * while the bot still answers belongs to the next call, and resolves with that one's answer.
   */
  say(message: { text?: string; author?: string; attachments?: TestAttachment[]; replyTo?: string; direct?: boolean }): Promise<{ text: string; messageId: string } | { declined: true; reason?: string } | null>;
  /** Everything said in the channel, oldest first, with the bot's own messages and answers. Nothing said in private. */
  readonly transcript: TestChannelMessage[];
  /** Makes these the channels the bot may post in, as a server's owner would, and tells the bot. */
  allow(channelIds: string[]): void;
  /** Refuses the next message with a code of `SendError`, and with how long to wait for "rate_limited". */
  refuse(code: string, retryAfterMs?: number): void;
  /** Cuts the connection as a network does. The bot connects again by itself. */
  disconnect(): void;
  close(): Promise<void>;
}

/**
 * An instance for the tests of a bot: in the test's own process, on a free loopback port, with the bot of `manifest`
 * installed and allowed to post in `channels` channels (1 by default). It keeps the rules of the protocol, with the
 * windows and what a bot may read, and has no rate limit of its own and no storage. Commands are used, and people
 * talk, in the first of the channels.
 */
export function startTestInstance(options: { manifest: BotManifest; channels?: number }): Promise<TestInstance>;
