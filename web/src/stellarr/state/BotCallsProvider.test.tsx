import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { callableBot, fakeBotCommands, finished } from "@/test/botCommands";

import { BotCallsProvider, useBotCallsContext } from "./BotCallsProvider";

const mocks = vi.hoisted(() => ({ ports: null as unknown }));

vi.mock("./PortsProvider", () => ({ usePorts: () => mocks.ports }));

/** A room, which lists the messages in it that got no answer. */
function Room({ placeId }: { placeId: string }) {
  const { calls } = useBotCallsContext();
  const here = calls.filter((call) => call.placeId === placeId);
  return <p>{`${placeId}: ${here.map((call) => `${call.messageId} ${call.outcome}`).join(", ") || "nothing"}`}</p>;
}

const app = (placeId: string) => (
  <BotCallsProvider>
    <Room key={placeId} placeId={placeId} />
  </BotCallsProvider>
);

let hub: ReturnType<typeof fakeBotCommands>;

beforeEach(() => {
  hub = fakeBotCommands();
  mocks.ports = { botCommands: hub.port };
});

describe("the reader's calls that got no answer", () => {
  it("wait at their message while another room is open", () => {
    const view = render(app("c1"));

    view.rerender(app("dm-1"));
    act(() => hub.end(finished({ outcome: "timeout", messageId: null, kind: "mention", sourceMessageId: "m1" })));
    expect(screen.getByText("dm-1: nothing")).toBeInTheDocument();

    view.rerender(app("c1"));
    expect(screen.getByText("c1: m1 timeout")).toBeInTheDocument();
  });

  it("belong to the private conversation they were made in", () => {
    render(app("dm-1"));

    act(() =>
      hub.end(
        finished({
          channelId: null,
          conversationId: "dm-1",
          outcome: "unavailable",
          messageId: null,
          kind: "direct",
          sourceMessageId: "m7",
          bot: callableBot(),
        }),
      ),
    );

    expect(screen.getByText("dm-1: m7 unavailable")).toBeInTheDocument();
  });
});
