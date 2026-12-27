import { BOT_COMMAND_EVENTS, type BotCommandApiClient } from "@/lib/api/calls/botCommands";
import type { RealtimeClient } from "@/lib/realtime/types";
import type { BotCommandsPort } from "@/ports";

/**
 * `BotCommandsPort` over HTTP and the hub. Nothing is kept here: the room
 * reads the list when a channel opens, and what an interaction came to is
 * the caller's own business, so the hub's events are only passed on.
 *
 * The list is also stale when the reader's own permissions or access change,
 * which the hub says with two events it already sends, so those are folded
 * into the one subscription the room makes.
 */
export function createBotCommandsAdapter(api: BotCommandApiClient, realtime: RealtimeClient): BotCommandsPort {
  return {
    ...(api.botRoster === undefined ? {} : { roster: api.botRoster }),
    list: (channelId, signal) => api.listBotCommands(channelId, signal),
    invoke: (channelId, invocation) => api.invokeBotCommand(channelId, invocation),
    interaction: (interactionId) => api.readInteraction(interactionId),
    onCommandsChanged: (serverId, handler) => {
      const subscriptions = [
        realtime.on(BOT_COMMAND_EVENTS.changed, (event) => {
          if (event.serverId === serverId) handler("commands");
        }),
        realtime.on("PermissionsChanged", (event) => {
          if (event.serverId === serverId) handler("permissions");
        }),
        realtime.on("ChannelAccessChanged", (event) => {
          if (event.serverId === serverId) handler("access");
        }),
      ];
      return () => {
        for (const unsubscribe of subscriptions) unsubscribe();
      };
    },
    onCommandFinished: (handler) => realtime.on(BOT_COMMAND_EVENTS.finished, handler),
  };
}
