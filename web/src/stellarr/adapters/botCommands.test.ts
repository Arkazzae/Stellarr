import { describe, expect, it, vi } from "vitest";

import type { BotCommandApiClient } from "@/lib/api/calls/botCommands";
import { HUB_DECODERS } from "@/lib/realtime/hubPayloads";
import { FakeRealtimeClient } from "@/test/fakes";

import { createBotCommandsAdapter } from "./botCommands";

function setup() {
  const api: BotCommandApiClient = {
    listBotCommands: vi.fn(async () => []),
    invokeBotCommand: vi.fn(async () => ({ interactionId: "q9", state: "pending" as const, expiresAt: "x", messageId: null })),
    readInteraction: vi.fn(async () => ({
      interactionId: "q9",
      channelId: "c8",
      outcome: "pending" as const,
      messageId: null,
      reason: null,
    })),
  };
  const realtime = new FakeRealtimeClient();
  return { api, realtime, port: createBotCommandsAdapter(api, realtime) };
}

describe("the bot commands port", () => {
  it("hands each call to the routes", async () => {
    const { api, port } = setup();
    const controller = new AbortController();

    await port.list("c8", controller.signal);
    await port.invoke("c8", { installationId: "n4", name: "rzut", args: {}, requestId: "r1" });
    await port.interaction("q9");

    expect(api.listBotCommands).toHaveBeenCalledWith("c8", controller.signal);
    expect(api.invokeBotCommand).toHaveBeenCalledWith("c8", {
      installationId: "n4",
      name: "rzut",
      args: {},
      requestId: "r1",
    });
    expect(api.readInteraction).toHaveBeenCalledWith("q9");
  });

  it("says the list may have changed for ChannelCommandsChanged, PermissionsChanged and ChannelAccessChanged of that server", () => {
    const { realtime, port } = setup();
    const changed = vi.fn();
    port.onCommandsChanged("s2", changed);

    realtime.push("ChannelCommandsChanged", { serverId: "s2" });
    realtime.push("PermissionsChanged", { serverId: "s2", permissions: [] });
    realtime.push("ChannelAccessChanged", { serverId: "s2" });

    expect(changed.mock.calls).toEqual([["commands"], ["permissions"], ["access"]]);
  });

  it("says nothing about another server's news", () => {
    const { realtime, port } = setup();
    const changed = vi.fn();
    port.onCommandsChanged("s2", changed);

    realtime.push("ChannelCommandsChanged", { serverId: "s9" });
    realtime.push("PermissionsChanged", { serverId: "s9", permissions: [] });
    realtime.push("ChannelAccessChanged", { serverId: "s9" });

    expect(changed).not.toHaveBeenCalled();
  });

  it("stops listening when asked", () => {
    const { realtime, port } = setup();
    const changed = vi.fn();
    const stop = port.onCommandsChanged("s2", changed);

    stop();
    realtime.push("ChannelCommandsChanged", { serverId: "s2" });

    expect(changed).not.toHaveBeenCalled();
  });

  it("passes on how a command of the reader's own ended", () => {
    const { realtime, port } = setup();
    const finished = vi.fn();
    port.onCommandFinished(finished);
    const result = { interactionId: "q9", channelId: "c8", outcome: "declined" as const, messageId: null, reason: "No" };

    realtime.push("CommandFinished", result);

    expect(finished).toHaveBeenCalledWith(result);
  });
});

describe("the hub's two bot events", () => {
  it("are decoded from the wire under their own names", () => {
    expect(HUB_DECODERS.ChannelCommandsChanged({ serverId: "s2" })).toEqual({ serverId: "s2" });
    expect(HUB_DECODERS.ChannelCommandsChanged({})).toBeNull();
    expect(
      HUB_DECODERS.CommandFinished({
        interactionId: "q9",
        channelId: "c8",
        outcome: "timeout",
        messageId: null,
        reason: null,
      }),
    ).toMatchObject({ outcome: "timeout" });
    expect(HUB_DECODERS.CommandFinished({ interactionId: "q9" })).toBeNull();
  });
});
