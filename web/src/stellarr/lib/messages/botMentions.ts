/*
 * Calling a bot by its name. The instance decides who a message calls; what is
 * here only keeps the composer's list and the highlight in the transcript to
 * the names it reads as a bot's.
 */

import type { CallableBot, User } from "@/ports";

import type { MentionCandidate } from "./composerMentions";
import { isGroupWord } from "./groupMentions";
import type { BotMentionTarget } from "./inline";

/** The shortest name the reader of mentions takes; a manifest's slug may be shorter. */
const SHORTEST_NAME = 2;

/**
 * The bots of a channel that `@slug` calls. An account's name is the account's
 * whatever a bot is called, and a group's word calls the group, so a bot under
 * either is called by an answer to it or by a command, never by its name.
 */
function namedBots(bots: readonly CallableBot[], members: readonly Pick<User, "username">[]): CallableBot[] {
  const taken = new Set(members.map((member) => member.username.toLocaleLowerCase()));
  return bots.filter(
    ({ mentions, slug }) =>
      mentions && slug.length >= SHORTEST_NAME && !taken.has(slug.toLocaleLowerCase()) && !isGroupWord(slug),
  );
}

/** Slug to the bot an `@slug` in a message leads to. One that is away for now keeps its name. */
export function botMentionTargets(
  bots: readonly CallableBot[],
  members: readonly Pick<User, "username">[],
): Map<string, BotMentionTarget> {
  return new Map(
    namedBots(bots, members).map(({ slug, authorId, name }) => [slug.toLowerCase(), { slug, authorId, name }]),
  );
}

/** Whether two maps name the same bots, so that a list read again without news parses no message again. */
export function sameBotMentionTargets(
  left: ReadonlyMap<string, BotMentionTarget>,
  right: ReadonlyMap<string, BotMentionTarget>,
): boolean {
  if (left.size !== right.size) return false;
  return [...left].every(([slug, bot]) => {
    const other = right.get(slug);
    return other !== undefined && other.authorId === bot.authorId && other.name === bot.name;
  });
}

/** The bots as the composer offers them after `@`. */
export function botMentionCandidates(
  bots: readonly CallableBot[],
  members: readonly Pick<User, "username">[],
): MentionCandidate[] {
  return namedBots(bots, members).map(({ installationId, slug, name, readsHistory, online }) => ({
    id: `bot:${installationId}`,
    username: slug,
    displayName: name,
    bot: { readsHistory, online },
  }));
}
