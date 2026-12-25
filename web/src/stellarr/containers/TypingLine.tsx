import { useSyncExternalStore } from "react";

import { Typing } from "@/components/room/transcript/Typing";
import { usePorts } from "@/state/hooks";

const NOBODY: string[] = [];

/**
 * Who is typing in one place, a channel or a private conversation, read where
 * it is drawn. The port keeps the list, so a notice, for this place or for any
 * other, renders this line and nothing else.
 */
export function TypingLine({ placeId }: { placeId: string | null }) {
  const { typing } = usePorts();
  const read = () => (placeId === null ? NOBODY : typing.typingIn(placeId));
  return <Typing names={useSyncExternalStore(typing.onTypingChanged, read, read)} />;
}
