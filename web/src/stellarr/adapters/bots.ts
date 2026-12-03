import type { BotApiClient } from "@/lib/api/calls/bots";
import type { BotsPort } from "@/ports";

/**
 * `BotsPort` over HTTP. Nothing is kept: the pane reads the list when it opens
 * and again after each change.
 */
export function createBotsAdapter(api: BotApiClient): BotsPort {
  return {
    list: () => api.listBots(),
    install: (appId, channelIds) => api.installBot(appId, channelIds),
    setChannels: (appId, channelIds) => api.setBotChannels(appId, channelIds),
    accept: (appId, acceptance) => api.acceptBot(appId, acceptance),
    uninstall: (appId) => api.uninstallBot(appId),
  };
}
