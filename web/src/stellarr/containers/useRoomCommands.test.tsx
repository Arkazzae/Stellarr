import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { CommandInput } from "@/components/room/composer/commandRegistry";
import { BotCommandRefusedError, type ChannelCommands, type Ports } from "@/ports";
import { ACCEPTED, botCommand, callableBot, fakeBotCommands, fakeConnection, finished } from "@/test/botCommands";

import { useRoomCommands } from "./useRoomCommands";

const mocks = vi.hoisted(() => ({ ports: null as unknown, channel: null as unknown }));

vi.mock("@/state/hooks", async () => {
  const { useBotCalls } = await import("@/state/botCommands/useBotCalls");
  return {
    usePorts: () => mocks.ports,
    useBotCalls: () => useBotCalls((mocks.ports as Pick<Ports, "botCommands">).botCommands),
    useChannelCommands: () => mocks.channel,
  };
});

const DICE = botCommand({
  options: [
    { name: "dice", description: "Dice expression", type: "string", required: true },
    { name: "times", description: "How many times", type: "integer", required: false },
    { name: "loud", description: "Shout it", type: "boolean", required: false },
  ],
});

const typing = (values: Record<string, string>): CommandInput => ({
  text: (id) => values[id] ?? "",
  person: () => undefined,
});

function setup(channelId: string | null = "c1") {
  const hub = fakeBotCommands();
  const link = fakeConnection();
  mocks.ports = { botCommands: hub.port, connection: link.connection };
  const view = renderHook(() => useRoomCommands(channelId));
  return { hub, link, ...view };
}

beforeEach(() => {
  mocks.channel = { commands: [DICE], bots: [callableBot()] } satisfies ChannelCommands;
});

describe("giving a bot's command from the open channel", () => {
  it("sends the installation, the name and the typed arguments with a request id, and starts a pending line", async () => {
    const { hub, result } = setup();
    await act(async () => result.current.invoke(DICE, typing({ dice: " 2d6 ", times: "3", loud: "true" })));

    expect(hub.port.invoke).toHaveBeenCalledExactlyOnceWith("c1", {
      installationId: "n4",
      name: "rzut",
      args: { dice: "2d6", times: 3, loud: true },
      requestId: expect.any(String),
    });
    expect(result.current.invocations).toHaveLength(1);
    expect(result.current.invocations[0]).toMatchObject({
      id: "q9",
      channelId: "c1",
      typed: "/rzut 2d6 3 true",
      bot: { name: "Dice" },
      phase: { kind: "pending" },
      values: { dice: " 2d6 ", times: "3", loud: "true" },
    });
  });

  it("leaves out an option that was left empty", async () => {
    const { hub, result } = setup();

    await act(async () => result.current.invoke(DICE, typing({ dice: "2d6" })));

    expect(hub.port.invoke.mock.calls[0]?.[1].args).toEqual({ dice: "2d6" });
  });

  it("uses a fresh request id for every intentional invocation", async () => {
    const { hub, result } = setup();

    await act(async () => result.current.invoke(DICE, typing({ dice: "2d6" })));
    await act(async () => result.current.invoke(DICE, typing({ dice: "2d6" })));

    const ids = hub.port.invoke.mock.calls.map(([, invocation]) => invocation.requestId);
    expect(ids).toHaveLength(2);
    expect(new Set(ids).size).toBe(2);
  });

  it("refuses, and sends nothing, for a value that is not one", async () => {
    const { hub, result } = setup();

    await expect(result.current.invoke(DICE, typing({ dice: "2d6", times: "many" }))).rejects.toMatchObject({
      refusal: { reason: "option", fields: ["times"] },
    });
    await expect(result.current.invoke(DICE, typing({ dice: "  " }))).rejects.toMatchObject({
      refusal: { reason: "option", fields: ["dice"] },
    });
    expect(hub.port.invoke).not.toHaveBeenCalled();
  });

  it("starts no line when the instance refuses, and lets the refusal through for the composer to say", async () => {
    const { hub, result } = setup();
    const refusal = new BotCommandRefusedError({ reason: "unavailable" });
    hub.port.invoke.mockRejectedValueOnce(refusal);

    await expect(result.current.invoke(DICE, typing({ dice: "2d6" }))).rejects.toBe(refusal);

    expect(result.current.invocations).toEqual([]);
    expect(result.current.accepted).toBe(0);
  });

  it("says each end of the line it started, here in the hook that both the composer and the transcript read", async () => {
    const { hub, result } = setup();
    await act(async () => result.current.invoke(DICE, typing({ dice: "2d6" })));

    act(() => hub.end(finished({ outcome: "timeout", messageId: null })));

    expect(result.current.invocations[0]).toMatchObject({ phase: { kind: "timeout" }, putBack: true });
    act(() => result.current.dismiss("q9"));
    expect(result.current.invocations).toEqual([]);
  });

  it("reads an interaction after a reconnect, for a command that is still pending", async () => {
    const { hub, link, result } = setup();
    await act(async () => result.current.invoke(DICE, typing({ dice: "2d6" })));
    hub.port.interaction.mockResolvedValueOnce(finished({ outcome: "invalid", messageId: null }));

    act(() => link.set("reconnecting"));
    act(() => link.set("connected"));

    await waitFor(() => expect(result.current.invocations[0]?.phase).toEqual({ kind: "invalid" }));
    expect(hub.port.interaction).toHaveBeenCalledWith(ACCEPTED.interactionId);
  });

  it("has nowhere to send a command while no channel is open", async () => {
    const { hub, result } = setup(null);

    await expect(result.current.invoke(DICE, typing({ dice: "2d6" }))).rejects.toMatchObject({
      refusal: { reason: "gone" },
    });
    expect(hub.port.invoke).not.toHaveBeenCalled();
  });
});

describe("a message that called a bot", () => {
  /** An end of the reader's own message `m1`, which named Helium. */
  const ended = (outcome: "answered" | "declined" | "timeout" | "invalid" | "unavailable", reason: string | null = null) =>
    finished({
      interactionId: "q20",
      outcome,
      reason,
      messageId: outcome === "answered" ? "m2" : null,
      kind: "mention",
      sourceMessageId: "m1",
      bot: callableBot(),
    });

  it("leaves a notice for every end that is not an answer, and no line of a command", () => {
    for (const outcome of ["declined", "timeout", "invalid", "unavailable"] as const) {
      const { hub, result, unmount } = setup();

      act(() => hub.end(ended(outcome, "No questions today")));

      expect(result.current.calls).toEqual([
        { id: "q20", placeId: "c1", messageId: "m1", bot: "Helium", outcome, reason: "No questions today" },
      ]);
      expect(result.current.invocations).toEqual([]);
      unmount();
    }
  });

  it("leaves nothing for an answer, which is a message in the channel", () => {
    const { hub, result } = setup();

    act(() => hub.end(ended("answered")));

    expect(result.current.calls).toEqual([]);
  });

  it("loses its notice when the reader takes it away", () => {
    const { hub, result } = setup();
    act(() => hub.end(ended("unavailable")));

    act(() => result.current.dismiss("q20"));

    expect(result.current.calls).toEqual([]);
  });
});
