import type { MessageGroupVM } from "@/components/room/transcript/MessageGroup";
import type { TranscriptSectionVM } from "@/components/room/transcript/transcriptRows";
import type { InterfaceLocale } from "@/i18n";
import { formatDay } from "@/lib/format/format";

import type { Invocation } from "./invocations";

/** The row of one command in the transcript: a notice from the bot it was given to, local to this reader. */
export function commandGroup(invocation: Invocation): MessageGroupVM {
  return {
    id: `command-${invocation.id}`,
    authorId: invocation.bot.authorId,
    authorName: invocation.bot.name,
    timestamp: invocation.startedAt,
    bodies: [],
    notice: {
      kind: "command",
      id: invocation.id,
      command: invocation.typed,
      bot: invocation.bot.name,
      phase: invocation.phase.kind,
      reason: invocation.phase.kind === "declined" ? invocation.phase.reason : null,
    },
  };
}

/**
 * The channel's sections with this reader's commands at the end, oldest first:
 * they are of this moment, so they go under the last message, in today's
 * section, which is made when the channel has none for today.
 */
export function withCommandLines(
  sections: TranscriptSectionVM[],
  invocations: readonly Invocation[],
  channelId: string | null,
  now: Date,
  locale: InterfaceLocale,
): TranscriptSectionVM[] {
  const lines = invocations.filter((invocation) => invocation.channelId === channelId).map(commandGroup);
  if (lines.length === 0) return sections;
  const today = formatDay(now.toISOString(), now, locale);
  const last = sections.at(-1);
  if (last !== undefined && last.day === today) {
    return [...sections.slice(0, -1), { ...last, groups: [...last.groups, ...lines] }];
  }
  return [...sections, { day: today, groups: lines }];
}
