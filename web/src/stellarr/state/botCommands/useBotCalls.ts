import { useCallback, useEffect, useMemo, useReducer } from "react";

import type { BotCommandsPort } from "@/ports";

import { callsReducer, NO_CALLS, type UnansweredCall } from "./botCalls";

export interface BotCalls {
  /** This reader's messages that called a bot and got no answer, wherever they are. */
  calls: readonly UnansweredCall[];
  /** Takes a notice away, by its interaction. */
  dismiss(id: string): void;
}

/**
 * The messages of this reader that called a bot and got no answer, in every
 * channel and private conversation. A call is not known before it ends: the
 * instance reads it from the message, and until then the bot is shown writing.
 * An end that came while the socket was down is therefore not shown, since
 * there is nothing to ask about.
 */
export function useBotCalls(port: BotCommandsPort): BotCalls {
  const [calls, dispatch] = useReducer(callsReducer, NO_CALLS);
  useEffect(() => port.onCommandFinished((result) => dispatch({ type: "finished", result })), [port]);
  const dismiss = useCallback((id: string) => dispatch({ type: "dismissed", id }), []);
  return useMemo(() => ({ calls, dismiss }), [calls, dismiss]);
}
