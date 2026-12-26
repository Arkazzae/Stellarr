import type { CommandNoticeData, MessageGroupVM } from "@/components/room/transcript/MessageGroup";
import type { TranscriptSectionVM } from "@/components/room/transcript/transcriptRows";
import type { InteractionResult } from "@/ports";

/*
 * The messages of this reader that called a bot, by its name, by an answer to
 * it or in private, and got no answer. Each becomes a private notice at the message that
 * called. All of it is local: nothing is stored, nobody else sees it and a
 * reload forgets it.
 */

export interface UnansweredCall {
  /** The interaction. A message can call several bots, and each call is one. */
  id: string;
  /** The channel or the private conversation of the message. */
  placeId: string;
  /** The message that called. */
  messageId: string;
  /** The bot's name; null when it has left the server. */
  bot: string | null;
  outcome: "declined" | "timeout" | "invalid" | "unavailable";
  reason: string | null;
}

export type CallsAction = { type: "finished"; result: InteractionResult } | { type: "dismissed"; id: string };

export const NO_CALLS: readonly UnansweredCall[] = [];

/** The most kept: an old one is far up a channel, or in one that was left long ago. */
const CALLS_LIMIT = 50;

/** The notice an end leaves, or null: an answer is an ordinary message, and a command has a line of its own. */
function unanswered(result: InteractionResult): UnansweredCall | null {
  const { interactionId, kind, sourceMessageId, bot, outcome, reason } = result;
  const placeId = result.conversationId ?? result.channelId;
  if (kind === "command" || placeId === null || sourceMessageId === null) return null;
  if (outcome === "pending" || outcome === "answered") return null;
  return { id: interactionId, placeId, messageId: sourceMessageId, bot: bot?.name ?? null, outcome, reason };
}

export function callsReducer(calls: readonly UnansweredCall[], action: CallsAction): readonly UnansweredCall[] {
  if (action.type === "dismissed") return calls.filter((call) => call.id !== action.id);
  const call = unanswered(action.result);
  if (call === null || calls.some((known) => known.id === call.id)) return calls;
  return [...calls, call].slice(-CALLS_LIMIT);
}

function noticeOf({ id, bot, outcome, reason }: UnansweredCall): CommandNoticeData {
  return { id, command: null, bot, phase: outcome, reason: outcome === "declined" ? reason : null };
}

/**
 * The sections of a channel or of a private conversation with each notice at
 * the message that called. A call whose message is not among them, deleted or
 * not loaded, shows nowhere.
 */
export function withCallNotices(
  sections: TranscriptSectionVM[],
  calls: readonly UnansweredCall[],
  placeId: string | null,
): TranscriptSectionVM[] {
  const here = calls.filter((call) => call.placeId === placeId);
  if (here.length === 0) return sections;
  const callers = new Set(here.map((call) => call.messageId));
  const called = (group: MessageGroupVM) => group.bodies.some((body) => callers.has(body.id));

  const noticed = (group: MessageGroupVM): MessageGroupVM => ({
    ...group,
    bodies: group.bodies.map((body) =>
      callers.has(body.id)
        ? {
            ...body,
            notices: here.filter((call) => call.messageId === body.id).map(noticeOf),
          }
        : body,
    ),
  });
  return sections.map((section) =>
    section.groups.some(called)
      ? { ...section, groups: section.groups.map((group) => (called(group) ? noticed(group) : group)) }
      : section,
  );
}
