import { useLayoutEffect, useRef } from "react";

import type { Translator } from "@/i18n";
import type { MentionCandidate } from "@/lib/messages/composerMentions";

export function mentionOptionId(listId: string, candidate: MentionCandidate): string {
  return `${listId}-${candidate.id}`;
}

export interface MentionListProps {
  id: string;
  label: string;
  candidates: readonly MentionCandidate[];
  selectedIndex: number;
  onChoose(candidate: MentionCandidate): void;
  t: Translator;
}

/**
 * The members offered after typing `@`, after `@everyone` and `@here` for
 * whoever may call on the channel, and then the bots a message can call. Focus
 * never leaves the textarea: the list is a combobox popup, navigated from the
 * field with the arrow keys, so pressing an option must not blur it.
 */
export function MentionList({
  id,
  label,
  candidates,
  selectedIndex,
  onChoose,
  t,
}: MentionListProps) {
  const list = useRef<HTMLDivElement>(null);
  // The list is taller than its box once it has bots under the members, and
  // the arrows move a selection that nothing else brings into view.
  useLayoutEffect(() => {
    list.current?.children.item(selectedIndex)?.scrollIntoView?.({ block: "nearest" });
  }, [selectedIndex]);

  return (
    <div ref={list} id={id} className="mention-suggestions" role="listbox" aria-label={label}>
      {candidates.map((candidate, index) => (
        <button
          key={candidate.id}
          id={mentionOptionId(id, candidate)}
          type="button"
          role="option"
          aria-selected={index === selectedIndex}
          className={index === selectedIndex ? "selected" : undefined}
          onMouseDown={(event) => event.preventDefault()}
          onClick={() => onChoose(candidate)}
        >
          {candidate.group !== undefined ? (
            // A group has no face: the word is what is written, and the line
            // under it says what writing it does.
            <>
              <span className="mention-avatar" aria-hidden="true">@</span>
              <span className="mention-copy">
                <b>@{candidate.username}</b>
                <small>{candidate.displayName}</small>
              </span>
            </>
          ) : (
            <>
              <span className="mention-avatar" aria-hidden="true">
                {candidate.displayName.trim().slice(0, 2).toLocaleUpperCase()}
              </span>
              <span className="mention-copy">
                {candidate.bot === undefined ? (
                  <b>{candidate.displayName}</b>
                ) : (
                  <span className="mention-bot">
                    <b>
                      <bdi>{candidate.displayName}</bdi>
                    </b>
                    <span className="mention-tag">{t("integration.tag.bot")}</span>
                    {candidate.bot.online ? null : (
                      <span className="mention-tag">{t("composer.mentionBot.unavailable")}</span>
                    )}
                  </span>
                )}
                <small>@{candidate.username}</small>
                {candidate.bot?.readsHistory === true ? <small>{t("integration.readsHistory")}</small> : null}
              </span>
            </>
          )}
        </button>
      ))}
    </div>
  );
}
