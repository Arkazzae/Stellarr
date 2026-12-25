import { useCallback, useEffect, useReducer } from "react";

import type { BotCommandsPort } from "@/ports";

import { callsReducer, NO_CALLS } from "./botCalls";

/**
 * The messages of this reader that called a bot and got no answer, in every
 * channel. A call is not known before it ends: the instance reads it from the
 * message, and until then the bot is shown writing. An end that came while the
 * socket was down is therefore not shown, since there is nothing to ask about.
 */
export function useBotCalls(port: BotCommandsPort) {
  const [calls, dispatch] = useReducer(callsReducer, NO_CALLS);
  useEffect(() => port.onCommandFinished((result) => dispatch({ type: "finished", result })), [port]);
  return {
    calls,
    dismiss: useCallback((id: string) => dispatch({ type: "dismissed", id }), []),
  };
}
