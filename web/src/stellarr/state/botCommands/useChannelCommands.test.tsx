import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { ApiError } from "@/lib/api/errors";
import { BotCommandRefusedError, type ChannelCommands } from "@/ports";
import { botCommand, callableBot, fakeBotCommands, fakeConnection, steppedTiming } from "@/test/botCommands";

import { REREAD_WINDOW_MS, useChannelCommands } from "./useChannelCommands";

const RZUT = botCommand();
const HELIUM = callableBot();
const STATUS = botCommand({ installationId: "n5", name: "status", bot: { name: "Stats", slug: "stats", authorId: "a-stats" } });
/** What a channel nobody is called in has. */
const NOTHING = { commands: [], bots: [] };

function setup(channelId: string | null = "c1", commands = [RZUT]) {
  const hub = fakeBotCommands(commands, [HELIUM]);
  const wait = steppedTiming(0.5);
  const link = fakeConnection();
  const view = renderHook(
    (props: { channelId: string | null }) =>
      useChannelCommands({
        port: hub.port,
        serverId: "s1",
        channelId: props.channelId,
        connection: link.connection,
        timing: wait.timing,
      }),
    { initialProps: { channelId } },
  );
  return { hub, wait, link, ...view };
}

describe("a channel's bot commands and its bots", () => {
  it("are read when a text channel opens, at once", async () => {
    const { hub, result } = setup();

    await waitFor(() => expect(result.current).toEqual({ commands: [RZUT], bots: [HELIUM] }));
    expect(hub.port.list).toHaveBeenCalledTimes(1);
    expect(hub.port.list.mock.calls[0]?.[0]).toBe("c1");
  });

  it("are none while no channel is open, and nothing is read", () => {
    const { hub, result } = setup(null);

    expect(result.current).toEqual(NOTHING);
    expect(hub.port.list).not.toHaveBeenCalled();
  });

  it("are dropped when the channel closes, and read again for the one that opens", async () => {
    const { hub, wait, result, rerender } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));
    hub.port.list.mockResolvedValueOnce({ commands: [STATUS], bots: [] });

    rerender({ channelId: "c2" });

    // Nothing of the first channel shows in the second, not even for a moment.
    expect(result.current).toEqual(NOTHING);
    await waitFor(() => expect(result.current.commands).toEqual([STATUS]));
    expect(hub.port.list.mock.calls.map(([id]) => id)).toEqual(["c1", "c2"]);
    // The first channel's news is no longer listened for.
    expect(hub.listeners()).toBe(1);
    expect(wait.waiting()).toBe(0);

    rerender({ channelId: null });
    expect(result.current).toEqual(NOTHING);
    expect(hub.listeners()).toBe(0);
  });

  it("are read again on ChannelCommandsChanged for the server, after a wait of up to five seconds", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));
    hub.port.list.mockResolvedValueOnce({ commands: [RZUT, STATUS], bots: [] });

    act(() => hub.news("s1", "commands"));

    // Not yet: a random wait comes first, so a server's members do not all ask at once.
    expect(hub.port.list).toHaveBeenCalledTimes(1);
    expect(wait.asked).toEqual([Math.floor(0.5 * REREAD_WINDOW_MS)]);
    expect(REREAD_WINDOW_MS).toBe(5000);
    act(() => wait.fire());
    await waitFor(() => expect(result.current.commands).toEqual([RZUT, STATUS]));
    expect(hub.port.list).toHaveBeenCalledTimes(2);
  });

  it("are read again on PermissionsChanged and on ChannelAccessChanged, each after its wait", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));

    act(() => hub.news("s1", "permissions"));
    act(() => wait.fire());
    await waitFor(() => expect(hub.port.list).toHaveBeenCalledTimes(2));
    act(() => hub.news("s1", "access"));
    expect(hub.port.list).toHaveBeenCalledTimes(2);
    act(() => wait.fire());
    await waitFor(() => expect(hub.port.list).toHaveBeenCalledTimes(3));
  });

  it("takes the whole range of the wait from the dice", async () => {
    const hub = fakeBotCommands([RZUT]);
    const low = steppedTiming(0);
    const high = steppedTiming(0.999999);
    for (const wait of [low, high]) {
      const { unmount } = renderHook(() =>
        useChannelCommands({ port: hub.port, serverId: "s1", channelId: "c1", timing: wait.timing }),
      );
      act(() => hub.news("s1"));
      unmount();
    }

    expect(low.asked).toEqual([0]);
    expect(high.asked).toEqual([4999]);
  });

  it("make news that arrives while a wait is running the same wait", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));

    act(() => {
      hub.news("s1", "commands");
      hub.news("s1", "permissions");
      hub.news("s1", "access");
    });

    expect(wait.waiting()).toBe(1);
    act(() => wait.fire());
    await waitFor(() => expect(hub.port.list).toHaveBeenCalledTimes(2));
  });

  it("are read once more after a read that was under way when news came", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));
    let finish: (list: ChannelCommands) => void = () => {};
    hub.port.list.mockImplementationOnce(() => new Promise((resolve) => (finish = resolve)));
    hub.port.list.mockResolvedValueOnce({ commands: [STATUS], bots: [] });

    act(() => hub.news("s1"));
    act(() => wait.fire());
    act(() => hub.news("s1"));
    act(() => wait.fire());
    await act(async () => finish({ commands: [RZUT], bots: [] }));

    await waitFor(() => expect(result.current.commands).toEqual([STATUS]));
    expect(hub.port.list).toHaveBeenCalledTimes(3);
  });

  it("are not read again for another server's news", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));

    act(() => hub.news("s9", "commands"));

    expect(wait.waiting()).toBe(0);
    expect(hub.port.list).toHaveBeenCalledTimes(1);
  });

  it("are not read after the channel closed, when a wait was still running", async () => {
    const { hub, wait, result, rerender } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));
    act(() => hub.news("s1"));

    rerender({ channelId: null });

    expect(wait.waiting()).toBe(0);
    act(() => wait.fire());
    expect(hub.port.list).toHaveBeenCalledTimes(1);
  });

  it("are read again after the socket came back, which may have missed the news", async () => {
    const { hub, wait, link, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));

    act(() => link.set("reconnecting"));
    expect(wait.waiting()).toBe(0);
    act(() => link.set("connected"));
    expect(wait.waiting()).toBe(1);
    act(() => wait.fire());
    await waitFor(() => expect(hub.port.list).toHaveBeenCalledTimes(2));
  });

  it("stay as they were when a read fails, and go when the channel turns out to be out of sight", async () => {
    const { hub, wait, result } = setup();
    await waitFor(() => expect(result.current.commands).toEqual([RZUT]));

    hub.port.list.mockRejectedValueOnce(new ApiError("network", "offline", 0));
    act(() => hub.news("s1"));
    act(() => wait.fire());
    await waitFor(() => expect(hub.port.list).toHaveBeenCalledTimes(2));
    expect(result.current.commands).toEqual([RZUT]);

    hub.port.list.mockRejectedValueOnce(new BotCommandRefusedError({ reason: "gone" }));
    act(() => hub.news("s1"));
    act(() => wait.fire());
    await waitFor(() => expect(result.current).toEqual(NOTHING));
  });
});
