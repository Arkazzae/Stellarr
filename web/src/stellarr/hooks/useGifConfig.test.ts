import { renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const fetchMock = vi.fn();

function respond(body: unknown, init: { ok?: boolean; status?: number } = {}) {
  return { ok: init.ok ?? true, status: init.status ?? 200, json: async () => body };
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("useGifConfig", () => {
  it("hears an answer another component's request brought, after its own request failed", async () => {
    vi.resetModules();
    const { useGifConfig } = await import("./useGifConfig");
    fetchMock.mockResolvedValueOnce(respond({}, { ok: false, status: 503 }));
    fetchMock.mockResolvedValueOnce(
      respond({ provider: "custom", custom: { name: "My GIFs", link: "https://gifs.example.com/g/{id}" } }),
    );

    const first = renderHook(() => useGifConfig());
    await waitFor(() => expect(fetchMock).toHaveBeenCalledOnce());
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(first.result.current).toBeUndefined();

    const second = renderHook(() => useGifConfig());
    await waitFor(() => expect(second.result.current?.provider).toBe("custom"));
    expect(first.result.current?.provider).toBe("custom");
    expect(fetchMock).toHaveBeenCalledTimes(2);
  });
});
