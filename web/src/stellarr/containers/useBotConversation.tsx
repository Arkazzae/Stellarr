import { useCallback, useMemo, type ReactNode } from "react";

import type { DmChatProps } from "@/components/friends/DmChat";
import { CommandNotice } from "@/components/room/transcript/CommandNotice";
import { isolatedMessage } from "@/components/room/transcript/isolatedText";
import type { TranscriptNotice } from "@/components/room/transcript/MessageGroup";
import type { TranscriptSectionVM } from "@/components/room/transcript/Transcript";
import type { DmConversation } from "@/ports";
import { withCallNotices } from "@/state/botCommands/botCalls";
import { useBotCalls, useLanguage } from "@/state/hooks";

import { TypingLine } from "./TypingLine";

type BotChat = Pick<
  DmChatProps,
  "username" | "sections" | "renderNotice" | "introText" | "typing" | "composerBlocked" | "composerBlockedIcon"
>;

/**
 * What the private conversation with a bot shows that one between people does
 * not: at its top that it is not encrypted end to end and who receives it, the
 * bot writing while it works on an answer, a notice at a message it did not
 * answer, and, once it may no longer be written to, that in place of the
 * composer. Null for a conversation between people.
 */
export function useBotConversation(
  conversation: DmConversation | null,
  sections: TranscriptSectionVM[],
): BotChat | null {
  const { t } = useLanguage();
  const { calls, dismiss } = useBotCalls();
  const bot = conversation?.bot;
  const id = conversation?.id ?? null;
  const operator = bot?.operator.name ?? "";

  const noticed = useMemo(() => withCallNotices(sections, calls, id), [sections, calls, id]);
  const renderNotice = useCallback(
    (notice: TranscriptNotice): ReactNode =>
      notice.kind === "command" ? (
        <CommandNotice notice={notice} onDismiss={() => dismiss(notice.id)} t={t} />
      ) : null,
    [dismiss, t],
  );
  // The transcript keeps its beginning for as long as this stays the same.
  const introText = useMemo(() => isolatedMessage(t, "dm.botIntro", { operator }), [t, operator]);

  if (conversation === null || bot === undefined) return null;
  return {
    username: bot.slug,
    sections: noticed,
    renderNotice,
    introText,
    typing: <TypingLine placeId={conversation.id} />,
    ...(bot.available
      ? {}
      : {
          composerBlocked: isolatedMessage(t, "integration.call.unavailable", { bot: conversation.peer.displayName }),
          composerBlockedIcon: "bot",
        }),
  };
}
