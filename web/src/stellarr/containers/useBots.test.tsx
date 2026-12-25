import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { BotRefusedError, type BotRefusalReason, type BotsPort } from "@/ports";
import { availableBot, fakeBotsPort, installedBot } from "@/test/bots";

import { useBots } from "./useBots";

const harness = vi.hoisted(() => ({ port: null as unknown as BotsPort }));

vi.mock("@/state/hooks", () => ({ usePorts: () => ({ bots: harness.port }) }));

function mount(overrides: Partial<BotsPort> = {}) {
  harness.port = fakeBotsPort(overrides);
  return { port: harness.port, ...renderHook(() => useBots()) };
}

describe("useBots", () => {
  it("reads nothing until it is asked, then holds the list", async () => {
    const { port, result } = mount();
    expect(result.current.entries).toBeNull();
    expect(result.current.failed).toBe(false);
    expect(port.list).not.toHaveBeenCalled();

    act(() => result.current.load());

    await waitFor(() => expect(result.current.entries).toEqual([availableBot()]));
  });

  it("says the first read failed, and recovers on the next", async () => {
    const list = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue([availableBot()]);
    const { result } = mount({ list });

    act(() => result.current.load());
    await waitFor(() => expect(result.current.failed).toBe(true));
    expect(result.current.entries).toBeNull();

    act(() => result.current.load());
    await waitFor(() => expect(result.current.entries).not.toBeNull());
    expect(result.current.failed).toBe(false);
  });

  it("keeps the list it has when a later read fails", async () => {
    const list = vi.fn().mockResolvedValueOnce([availableBot()]).mockRejectedValue(new Error("offline"));
    const { result } = mount({ list });
    act(() => result.current.load());
    await waitFor(() => expect(result.current.entries).not.toBeNull());

    act(() => result.current.load());
    await waitFor(() => expect(list).toHaveBeenCalledTimes(2));

    expect(result.current.entries).toEqual([availableBot()]);
  });

  it("takes the answer of the read asked last, whichever answers last", async () => {
    let first!: (value: ReturnType<typeof availableBot>[]) => void;
    const list = vi
      .fn()
      .mockImplementationOnce(() => new Promise((resolve) => (first = resolve)))
      .mockResolvedValueOnce([installedBot()]);
    const { result } = mount({ list });

    act(() => result.current.load());
    act(() => result.current.load());
    await waitFor(() => expect(result.current.entries).toEqual([installedBot()]));
    await act(async () => first([availableBot()]));

    expect(result.current.entries).toEqual([installedBot()]);
  });

  it("reads the list again after each change that lands, and hands back what the change answered", async () => {
    const installed = installedBot({ channelIds: ["c-games", "c-general"] });
    const { port, result } = mount({ install: vi.fn(async () => installed) });

    await expect(result.current.install("a-dice", { channelIds: ["c-games", "c-general"] })).resolves.toBe(installed);
    expect(port.install).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: ["c-games", "c-general"] });
    await waitFor(() => expect(port.list).toHaveBeenCalledTimes(1));

    await result.current.setChannels("a-dice", { channelIds: [] });
    await result.current.accept("a-dice", { version: "1.1.0" });
    await result.current.uninstall("a-dice");
    expect(port.setChannels).toHaveBeenCalledWith("a-dice", { channelIds: [] });
    expect(port.accept).toHaveBeenCalledWith("a-dice", { version: "1.1.0" });
    expect(port.uninstall).toHaveBeenCalledWith("a-dice");
    await waitFor(() => expect(port.list).toHaveBeenCalledTimes(4));
  });

  it.each(["version-changed", "operator-changed", "gone", "unavailable", "installed"] as BotRefusalReason[])(
    "reads the list again when a change is refused as %s, since what was on screen is out of date, and passes the refusal on",
    async (reason) => {
      const refusal = new BotRefusedError(reason);
      const { port, result } = mount({ accept: vi.fn().mockRejectedValue(refusal) });

      await expect(result.current.accept("a-dice", { version: "1.1.0" })).rejects.toBe(refusal);

      await waitFor(() => expect(port.list).toHaveBeenCalledTimes(1));
    },
  );

  it("does not read the list again for a refusal that says nothing about it, or for another failure", async () => {
    const { port, result } = mount({
      setChannels: vi.fn().mockRejectedValue(new BotRefusedError("channels")),
      uninstall: vi.fn().mockRejectedValue(new Error("offline")),
    });

    await expect(result.current.setChannels("a-dice", { channelIds: ["nope"] })).rejects.toBeInstanceOf(BotRefusedError);
    await expect(result.current.uninstall("a-dice")).rejects.toThrow("offline");

    expect(port.list).not.toHaveBeenCalled();
  });

  it("passes on a missing second step untouched and reads nothing", async () => {
    const needsStep = new Error("fresh");
    const { port, result } = mount({ install: vi.fn().mockRejectedValue(needsStep) });

    await expect(result.current.install("a-dice", { channelIds: ["c-games"] })).rejects.toBe(needsStep);

    expect(port.list).not.toHaveBeenCalled();
  });
});
