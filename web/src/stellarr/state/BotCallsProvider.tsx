import { createContext, useContext, type ReactNode } from "react";

import { NO_CALLS } from "./botCommands/botCalls";
import { useBotCalls, type BotCalls } from "./botCommands/useBotCalls";
import { usePorts } from "./PortsProvider";

const NOTHING_CALLED: BotCalls = { calls: NO_CALLS, dismiss: () => undefined };

const BotCallsContext = createContext<BotCalls>(NOTHING_CALLED);

/**
 * The reader's calls that got no answer, kept above every room: a bot has
 * minutes to answer, and by its end the reader may be in another channel or in
 * a private conversation. The notice is at the message when they come back.
 */
export function BotCallsProvider({ children }: { children: ReactNode }) {
  const { botCommands } = usePorts();
  return <BotCallsContext.Provider value={useBotCalls(botCommands)}>{children}</BotCallsContext.Provider>;
}

/** Nothing outside the provider. */
export function useBotCallsContext(): BotCalls {
  return useContext(BotCallsContext);
}
