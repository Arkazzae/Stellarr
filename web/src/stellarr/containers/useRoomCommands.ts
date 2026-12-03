import { useCallback } from "react";

import type { CommandInput } from "@/components/room/composer/commandRegistry";
import { botArguments, typedBotCommand } from "@/lib/messages/botCommandInput";
import { BotCommandRefusedError, type BotCommand } from "@/ports";
import type { Invocation } from "@/state/botCommands/invocations";
import { useChannelCommands } from "@/state/botCommands/useChannelCommands";
import { useCommandInvocations } from "@/state/botCommands/useCommandInvocations";
import { useDirectory, usePorts } from "@/state/hooks";

/** What the room draws and does about the bots' commands in its open channel. */
export interface RoomCommands {
  /** The commands the bots offer here now. */
  bots: readonly BotCommand[];
  /** Gives a command what was typed; resolves once the instance took it, refuses with why not. */
  invoke(command: BotCommand, input: CommandInput): Promise<void>;
  /** The commands given and not yet ended, and the notices they became, in every channel. */
  invocations: readonly Invocation[];
  /** Grows with every command taken. */
  accepted: number;
  dismiss(id: string): void;
  /** The composer took the command that was waiting to go back. */
  putBack(id: string): void;
}

/**
 * The bots' commands in the open channel (C.1 to C.4): the list, giving one,
 * and what became of the ones given. It sits above both the composer and the
 * transcript because they share it: the composer gives, the transcript shows.
 */
export function useRoomCommands(channelId: string | null): RoomCommands {
  const { botCommands: port, connection } = usePorts();
  const { server } = useDirectory();
  const bots = useChannelCommands({ port, serverId: server.id, channelId, connection });
  const { invocations, accepted, begin, dismiss, putBack } = useCommandInvocations({ port, connection });

  const invoke = useCallback(
    async (command: BotCommand, input: CommandInput): Promise<void> => {
      if (channelId === null) throw new BotCommandRefusedError({ reason: "gone" });
      const typed = (option: string) => input.text(option);
      const built = botArguments(command, typed);
      // The composer does not let this happen; the instance would say the same.
      if (!built.ok) throw new BotCommandRefusedError({ reason: "option", fields: [built.option] });
      const accepted = await port.invoke(channelId, {
        installationId: command.installationId,
        name: command.name,
        args: built.args,
        // Fresh for every intentional invocation; a repeat of the request alone would reuse it.
        requestId: crypto.randomUUID(),
      });
      begin(accepted, {
        channelId,
        installationId: command.installationId,
        name: command.name,
        typed: typedBotCommand(command, typed),
        bot: command.bot,
        values: Object.fromEntries(command.options.map((option) => [option.name, typed(option.name)])),
      });
    },
    [port, channelId, begin],
  );

  return { bots, invoke, invocations, accepted, dismiss, putBack };
}
