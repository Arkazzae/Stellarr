import { act, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { botCommand, callableBot, fakeBotCommands, fakeConnection } from "@/test/botCommands";

import { ChannelCommandsProvider, useChannelCommandsContext } from "./ChannelCommandsProvider";

const mocks = vi.hoisted(() => ({ ports: null as unknown, channelId: null as string | null }));

vi.mock("./PortsProvider", () => ({ usePorts: () => mocks.ports }));
vi.mock("./DirectoryProvider", () => ({ useDirectoryContext: () => ({ server: { id: "s1" } }) }));
vi.mock("./UiProvider", () => ({ useUiContext: () => ({ activeTextChannelId: mocks.channelId }) }));

function Names() {
  const { commands, bots } = useChannelCommandsContext();
  return <p>{[...commands.map(({ name }) => `/${name}`), ...bots.map(({ slug }) => `@${slug}`)].join(" ") || "nothing"}</p>;
}

async function open(channelId: string | null) {
  mocks.channelId = channelId;
  const hub = fakeBotCommands([botCommand()], [callableBot()]);
  mocks.ports = { botCommands: hub.port, connection: fakeConnection().connection };
  // Two readers: the composer and the transcript both ask.
  render(
    <ChannelCommandsProvider>
      <Names />
      <Names />
    </ChannelCommandsProvider>,
  );
  await act(async () => {});
  return hub;
}

beforeEach(() => {
  mocks.channelId = null;
});

describe("what the bots offer in the open channel", () => {
  it("is read once, for the open channel and its server, however many ask", async () => {
    const hub = await open("c1");

    expect(screen.getAllByText("/rzut @helium")).toHaveLength(2);
    expect(hub.port.list.mock.calls.map(([channel]) => channel)).toEqual(["c1"]);
    expect(hub.port.onCommandsChanged).toHaveBeenCalledWith("s1", expect.any(Function));
  });

  it("is nothing, and nothing is read, while no text channel is open", async () => {
    const hub = await open(null);

    expect(screen.getAllByText("nothing")).toHaveLength(2);
    expect(hub.port.list).not.toHaveBeenCalled();
  });
});
