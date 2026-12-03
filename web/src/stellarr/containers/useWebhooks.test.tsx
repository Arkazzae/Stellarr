import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { WebhookRefusedError, type WebhooksPort } from "@/ports";
import { fakeWebhooksPort, issued, webhook, webhookList } from "@/test/webhooks";

import { useWebhooks } from "./useWebhooks";

const harness = vi.hoisted(() => ({ port: null as unknown as WebhooksPort }));

vi.mock("@/state/hooks", () => ({ usePorts: () => ({ webhooks: harness.port }) }));

function mount(overrides: Partial<WebhooksPort> = {}) {
  harness.port = fakeWebhooksPort(overrides);
  return { port: harness.port, ...renderHook(() => useWebhooks()) };
}

describe("useWebhooks", () => {
  it("reads nothing until it is asked, then holds the list", async () => {
    const { port, result } = mount();
    expect(result.current.list).toBeNull();
    expect(result.current.failed).toBe(false);
    expect(port.list).not.toHaveBeenCalled();

    act(() => result.current.load());

    await waitFor(() => expect(result.current.list).toEqual(webhookList()));
  });

  it("says the first read failed, and recovers on the next", async () => {
    const list = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue(webhookList());
    const { result } = mount({ list });

    act(() => result.current.load());
    await waitFor(() => expect(result.current.failed).toBe(true));
    expect(result.current.list).toBeNull();

    act(() => result.current.load());
    await waitFor(() => expect(result.current.list).not.toBeNull());
    expect(result.current.failed).toBe(false);
  });

  it("keeps the list it has when a later read fails", async () => {
    const list = vi.fn().mockResolvedValueOnce(webhookList()).mockRejectedValue(new Error("offline"));
    const { result } = mount({ list });
    act(() => result.current.load());
    await waitFor(() => expect(result.current.list).not.toBeNull());

    act(() => result.current.load());
    await waitFor(() => expect(list).toHaveBeenCalledTimes(2));

    expect(result.current.list).toEqual(webhookList());
  });

  it("lets the read that was asked last decide, whichever answers last", async () => {
    let answerFirst: (value: ReturnType<typeof webhookList>) => void = () => {};
    const list = vi
      .fn()
      .mockImplementationOnce(() => new Promise((resolve) => (answerFirst = resolve)))
      .mockResolvedValue(webhookList({ webhooks: [webhook({ name: "Newer" })] }));
    const { result } = mount({ list });

    act(() => result.current.load());
    act(() => result.current.load());
    await waitFor(() => expect(result.current.list?.webhooks[0]?.name).toBe("Newer"));
    await act(async () => answerFirst(webhookList({ webhooks: [webhook({ name: "Older" })] })));

    expect(result.current.list?.webhooks[0]?.name).toBe("Newer");
  });

  it("hands the address of a create to the caller and reads the list again", async () => {
    const { port, result } = mount();

    let made: Awaited<ReturnType<typeof result.current.create>> | undefined;
    await act(async () => {
      made = await result.current.create({ name: "Wydania", channelId: "c-releases" });
    });

    expect(port.create).toHaveBeenCalledExactlyOnceWith({ name: "Wydania", channelId: "c-releases" });
    expect(made).toEqual(issued());
    await waitFor(() => expect(port.list).toHaveBeenCalledTimes(1));
    // The address is not kept in what the hook shows.
    expect(JSON.stringify(result.current)).not.toContain("sekret");
  });

  it("reads the list again after a rename, a rotate and a delete", async () => {
    const { port, result } = mount();

    await act(async () => result.current.rename("w-1", "Releases"));
    await act(async () => void (await result.current.rotate("w-1")));
    await act(async () => result.current.remove("w-1"));

    expect(port.rename).toHaveBeenCalledWith("w-1", "Releases");
    expect(port.rotate).toHaveBeenCalledWith("w-1");
    expect(port.remove).toHaveBeenCalledWith("w-1");
    await waitFor(() => expect(port.list).toHaveBeenCalledTimes(3));
  });

  it.each(["limit", "disabled", "gone"] as const)(
    "reads the list again after a refusal that says it was out of date: %s",
    async (reason) => {
      const create = vi.fn().mockRejectedValue(new WebhookRefusedError(reason));
      const { port, result } = mount({ create });

      await act(async () => {
        await expect(result.current.create({ name: "x", channelId: "c-releases" })).rejects.toMatchObject({ reason });
      });

      await waitFor(() => expect(port.list).toHaveBeenCalledTimes(1));
    },
  );

  it("does not read again after a refusal that is the caller's to fix, or any other failure", async () => {
    const create = vi
      .fn()
      .mockRejectedValueOnce(new WebhookRefusedError("name"))
      .mockRejectedValueOnce(new WebhookRefusedError("channel"))
      .mockRejectedValueOnce(new Error("boom"));
    const { port, result } = mount({ create });

    for (let attempt = 0; attempt < 3; attempt += 1) {
      await act(async () => {
        await expect(result.current.create({ name: "x", channelId: "c-releases" })).rejects.toBeDefined();
      });
    }

    expect(port.list).not.toHaveBeenCalled();
  });
});
