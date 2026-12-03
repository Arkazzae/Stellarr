import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { BotCommandRefusedError } from "@/ports";
import { ACCEPTED, botCommand, fakeBotCommands, fakeConnection, finished } from "@/test/botCommands";

import type { InvocationStart } from "./useCommandInvocations";
import { useCommandInvocations } from "./useCommandInvocations";

const NOW = new Date("2026-12-03T12:00:00Z");
const START: InvocationStart = {
  channelId: "c1",
  installationId: "n4",
  name: "rzut",
  typed: "/rzut 2d6",
  bot: botCommand().bot,
  values: { dice: "2d6" },
};

function setup() {
  const hub = fakeBotCommands();
  const link = fakeConnection();
  const view = renderHook(() => useCommandInvocations({ port: hub.port, connection: link.connection, now: () => NOW }));
  return { hub, link, ...view };
}

describe("a command that was given", () => {
  it("is a pending line from the 202, with the command as typed and the bot's name", () => {
    const { result } = setup();

    act(() => result.current.begin(ACCEPTED, START));

    expect(result.current.invocations).toEqual([
      {
        id: "q9",
        channelId: "c1",
        installationId: "n4",
        name: "rzut",
        typed: "/rzut 2d6",
        bot: { name: "Dice", slug: "dice", authorId: "a-dice" },
        values: { dice: "2d6" },
        startedAt: NOW.toISOString(),
        expiresAt: ACCEPTED.expiresAt,
        phase: { kind: "pending" },
        putBack: false,
      },
    ]);
    expect(result.current.accepted).toBe(1);
  });

  it("is removed when it was answered: the reply arrives as an ordinary message", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => hub.end(finished({ outcome: "answered" })));

    expect(result.current.invocations).toEqual([]);
  });

  it("becomes a private notice with the bot's reason when it was declined, and does not go back to the composer", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => hub.end(finished({ outcome: "declined", messageId: null, reason: "Not a dice expression" })));

    expect(result.current.invocations[0]).toMatchObject({
      phase: { kind: "declined", reason: "Not a dice expression" },
      putBack: false,
    });
  });

  it("becomes a private notice, and goes back to the composer, on a timeout", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => hub.end(finished({ outcome: "timeout", messageId: null })));

    expect(result.current.invocations[0]).toMatchObject({ phase: { kind: "timeout" }, putBack: true });
  });

  it("becomes a private notice, and goes back to the composer, when it was revoked", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => hub.end(finished({ outcome: "invalid", messageId: null })));

    expect(result.current.invocations[0]).toMatchObject({ phase: { kind: "invalid" }, putBack: true });
  });

  it("is put back once: the composer says it took it, and the notice stays", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    act(() => hub.end(finished({ outcome: "timeout", messageId: null })));

    act(() => result.current.putBack("q9"));

    expect(result.current.invocations[0]).toMatchObject({ phase: { kind: "timeout" }, putBack: false });
  });

  it("leaves when a notice is dismissed", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    act(() => hub.end(finished({ outcome: "declined", messageId: null, reason: null })));

    act(() => result.current.dismiss("q9"));

    expect(result.current.invocations).toEqual([]);
  });

  it("keeps an end that comes before the request answered, and applies it when the line is made", () => {
    const { hub, result } = setup();

    act(() => hub.end(finished({ outcome: "timeout", messageId: null })));
    expect(result.current.invocations).toEqual([]);
    act(() => result.current.begin(ACCEPTED, START));

    expect(result.current.invocations[0]).toMatchObject({ phase: { kind: "timeout" }, putBack: true });
  });

  it("is never made, for an answer that came before the request did", () => {
    const { hub, result } = setup();

    act(() => hub.end(finished({ outcome: "answered" })));
    act(() => result.current.begin(ACCEPTED, START));

    expect(result.current.invocations).toEqual([]);
  });

  it("ignores the end of a command it never gave", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => hub.end(finished({ interactionId: "other", outcome: "answered" })));

    expect(result.current.invocations).toHaveLength(1);
  });

  it("keeps the line of each command apart", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    act(() => result.current.begin({ ...ACCEPTED, interactionId: "q10" }, { ...START, typed: "/rzut 1d4" }));

    act(() => hub.end(finished({ interactionId: "q9", outcome: "answered" })));

    expect(result.current.invocations.map((line) => [line.id, line.typed])).toEqual([["q10", "/rzut 1d4"]]);
    expect(result.current.accepted).toBe(2);
  });

  it("is not changed by a second word about one that has ended", () => {
    const { hub, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    act(() => hub.end(finished({ outcome: "declined", messageId: null, reason: "No" })));

    act(() => hub.end(finished({ outcome: "timeout", messageId: null })));

    expect(result.current.invocations[0]?.phase).toEqual({ kind: "declined", reason: "No" });
  });
});

describe("a command still pending after the socket was down", () => {
  it("is asked about when the socket is back, and ended as it says", async () => {
    const { hub, link, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    hub.port.interaction.mockResolvedValueOnce(finished({ outcome: "answered" }));

    act(() => link.set("reconnecting"));
    expect(hub.port.interaction).not.toHaveBeenCalled();
    act(() => link.set("connected"));

    await waitFor(() => expect(result.current.invocations).toEqual([]));
    expect(hub.port.interaction).toHaveBeenCalledExactlyOnceWith("q9");
  });

  it("turns into the notice a timeout was, from what the instance reads back", async () => {
    const { hub, link, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    hub.port.interaction.mockResolvedValueOnce(finished({ outcome: "timeout", messageId: null }));

    act(() => link.set("disconnected"));
    act(() => link.set("connected"));

    await waitFor(() => expect(result.current.invocations[0]?.phase).toEqual({ kind: "timeout" }));
    expect(result.current.invocations[0]?.putBack).toBe(true);
  });

  it("stays pending when the instance says it still is", async () => {
    const { hub, link, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    act(() => link.set("reconnecting"));
    act(() => link.set("connected"));

    await waitFor(() => expect(hub.port.interaction).toHaveBeenCalledTimes(1));
    expect(result.current.invocations[0]?.phase).toEqual({ kind: "pending" });
  });

  it("asks about nothing that already ended, and about nothing when nothing is pending", () => {
    const { hub, link, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));
    act(() => hub.end(finished({ outcome: "declined", messageId: null, reason: null })));

    act(() => link.set("reconnecting"));
    act(() => link.set("connected"));

    expect(hub.port.interaction).not.toHaveBeenCalled();
  });

  it("drops a line whose interaction the instance no longer has, and keeps it when the read merely failed", async () => {
    const { hub, link, result } = setup();
    act(() => result.current.begin(ACCEPTED, START));

    hub.port.interaction.mockRejectedValueOnce(new Error("offline"));
    act(() => link.set("reconnecting"));
    act(() => link.set("connected"));
    await waitFor(() => expect(hub.port.interaction).toHaveBeenCalledTimes(1));
    expect(result.current.invocations).toHaveLength(1);

    hub.port.interaction.mockRejectedValueOnce(new BotCommandRefusedError({ reason: "gone" }));
    act(() => link.set("reconnecting"));
    act(() => link.set("connected"));
    await waitFor(() => expect(result.current.invocations).toEqual([]));
  });

  it("is not asked about on the first connection, only on a return", () => {
    const hub = fakeBotCommands();
    const link = fakeConnection("connecting");
    const { result } = renderHook(() =>
      useCommandInvocations({ port: hub.port, connection: link.connection, now: () => NOW }),
    );
    act(() => result.current.begin(ACCEPTED, START));

    act(() => link.set("connected"));

    expect(hub.port.interaction).not.toHaveBeenCalled();
  });

  it("reads an invocation that was answered already, as a repeat of a request can be", async () => {
    const { hub, result } = setup();
    hub.port.interaction.mockResolvedValueOnce(finished({ outcome: "answered" }));

    act(() => result.current.begin({ ...ACCEPTED, state: "answered", messageId: "m5" }, START));

    await waitFor(() => expect(result.current.invocations).toEqual([]));
    expect(hub.port.interaction).toHaveBeenCalledWith("q9");
  });
});
