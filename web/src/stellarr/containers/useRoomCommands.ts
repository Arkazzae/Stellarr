import { useCallback } from "react";

import type { CommandInput } from "@/components/room/composer/commandRegistry";
import { botArguments, typedBotCommand } from "@/lib/messages/botCommandInput";
import { BotCommandRefusedError, type BotCommand, type CallableBot } from "@/ports";
import type { UnansweredCall } from "@/state/botCommands/botCalls";
import type { Invocation } from "@/state/botCommands/invocations";
import { useBotCalls } from "@/state/botCommands/useBotCalls";
import { useCommandInvocations } from "@/state/botCommands/useCommandInvocations";
import { useChannelCommands, usePorts } from "@/state/hooks";

/** What the room draws and does about the bots in its open channel. */
export interface RoomCommands {
  /** The commands the bots offer here now. */
  bots: readonly BotCommand[];
  /** The bots that can be called here, by whichever way. */
  callable: readonly CallableBot[];
  /** Gives a command what was typed; resolves once the instance took it, refuses with why not. */
  invoke(command: BotCommand, input: CommandInput): Promise<void>;
  /** The commands given and not yet ended, and the notices they became, in every channel. */
  invocations: readonly Invocation[];
  /** Grows with every command taken. */
  accepted: number;
  /** This reader's messages that called a bot and got no answer, in every channel. */
  calls: readonly UnansweredCall[];
  /** Takes a notice away, of a command or of a message, by its interaction. */
  dismiss(id: string): void;
  /** The composer took the command that was waiting to go back. */
  putBack(id: string): void;
}

/**
 * The bots of the open channel (C.1 to C.4): what they offer, giving a command,
 * and what became of the commands given and of the messages that called one. It
 * sits above both the composer and the transcript because they share it: the
 * composer gives, the transcript shows.
 */
export function useRoomCommands(channelId: string | null): RoomCommands {
  const { botCommands: port, connection } = usePorts();
  const { commands: bots, bots: callable } = useChannelCommands();
  const { invocations, accepted, begin, dismiss: dismissCommand, putBack } = useCommandInvocations({
    port,
    connection,
  });
  const { calls, dismiss: dismissCall } = useBotCalls(port);
  const dismiss = useCallback(
    (id: string) => {
      dismissCommand(id);
      dismissCall(id);
    },
    [dismissCommand, dismissCall],
  );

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

  return { bots, callable, invoke, invocations, accepted, calls, dismiss, putBack };
}
