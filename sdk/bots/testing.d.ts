import type { BotArgument, BotManifest } from "./index.js";

/** A message the bot posted of its own accord. */
export interface TestMessage {
  readonly messageId: string;
  readonly installationId: string;
  readonly channelId: string;
  readonly key: string;
  readonly text: string;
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
 * installed and allowed to post in `channels` channels (1 by default). It keeps the rules of the protocol and has no
 * members, no rate limit of its own and no storage.
 */
export function startTestInstance(options: { manifest: BotManifest; channels?: number }): Promise<TestInstance>;
