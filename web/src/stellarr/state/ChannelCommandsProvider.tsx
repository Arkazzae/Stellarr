import { createContext, useContext, type ReactNode } from "react";

import type { ChannelCommands } from "@/ports";

import { NO_CHANNEL_COMMANDS, useChannelCommands } from "./botCommands/useChannelCommands";
import { useDirectoryContext } from "./DirectoryProvider";
import { usePorts } from "./PortsProvider";
import { useUiContext } from "./UiProvider";

const ChannelCommandsContext = createContext<ChannelCommands>(NO_CHANNEL_COMMANDS);

/**
 * What the bots offer in the open text channel, read once for everyone who
 * needs it: the composer offers their commands and their names, and the
 * transcript shows a name that calls one as a mention.
 */
export function ChannelCommandsProvider({ children }: { children: ReactNode }) {
  const { botCommands: port, connection } = usePorts();
  const { server } = useDirectoryContext();
  const { activeTextChannelId: channelId } = useUiContext();
  const commands = useChannelCommands({ port, serverId: server.id, channelId, connection });
  return <ChannelCommandsContext.Provider value={commands}>{children}</ChannelCommandsContext.Provider>;
}

/** Nothing outside the provider, and in a channel until its list was read. */
export function useChannelCommandsContext(): ChannelCommands {
  return useContext(ChannelCommandsContext);
}
