import { useEffect, useState } from "react";

import { IntegrationCard } from "@/components/profile/IntegrationCard";
import type { IntegrationCard as IntegrationCardData } from "@/ports";
import { useFriends, usePorts, useProfile } from "@/state/hooks";

type Answer =
  | { authorId: string; state: "ready"; card: IntegrationCardData }
  | { authorId: string; state: "failed" };

/**
 * The card of a webhook or a bot, asked of the server when it opens.
 *
 * What the message showed (the name, the label) draws at once, so a slow or a
 * refused answer still leaves a card that says what it is. The answer of an
 * earlier card is dropped when another is opened.
 */
export function IntegrationCardContainer() {
  const { integrations } = usePorts();
  const { integration, close } = useProfile();
  const { messagePerson } = useFriends();
  const [answer, setAnswer] = useState<Answer | null>(null);
  const authorId = integration?.authorId ?? null;

  useEffect(() => {
    if (authorId === null) return;
    let current = true;
    integrations.card(authorId).then(
      (card) => {
        if (current) setAnswer({ authorId, state: "ready", card });
      },
      () => {
        if (current) setAnswer({ authorId, state: "failed" });
      },
    );
    return () => {
      current = false;
    };
  }, [authorId, integrations]);

  if (integration === null) return null;
  const mine = answer?.authorId === integration.authorId ? answer : null;
  return (
    <IntegrationCard
      anchor={integration.anchor}
      autoFocus={integration.autoFocus}
      onClose={close}
      id={integration.authorId}
      kind={integration.kind}
      name={integration.name}
      card={mine?.state === "ready" ? mine.card : null}
      state={mine === null ? "loading" : mine.state}
      onWrite={() => {
        messagePerson(integration.authorId);
        close();
      }}
    />
  );
}
