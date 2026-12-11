import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  CustomGifError,
  customGifIdFromUrl,
  customGifMediaUrl,
  customGifPageUrl,
  fetchCustomGif,
  searchCustomGifs,
} from "./custom";

const fetchMock = vi.fn();

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

describe("a custom provider's page addresses", () => {
  const link = "https://gifs.example.com/g/{id}";

  it("makes a page address from an id and reads the id back", () => {
    expect(customGifPageUrl(link, "a1B2_c-3")).toBe("https://gifs.example.com/g/a1B2_c-3");
    expect(customGifIdFromUrl(link, "https://gifs.example.com/g/a1B2_c-3")).toBe("a1B2_c-3");
  });

  it("knows nothing without a template, and nothing a template did not make", () => {
    expect(customGifIdFromUrl(undefined, "https://gifs.example.com/g/a1")).toBeNull();
    expect(customGifIdFromUrl(link, "https://gifs.example.com/g/a1?x=1")).toBeNull();
    expect(customGifIdFromUrl(link, "https://gifs.example.com/g/%61")).toBeNull();
  });

  it("serves every rendition from the instance's own origin", () => {
    expect(customGifMediaUrl("a1", "preview")).toBe("/api/gifs/a1/preview");
    expect(customGifMediaUrl("a1", "still")).toBe("/api/gifs/a1/still");
  });
});

describe("asking the instance", () => {
  it("searches with the query, the page and the reader's language, and keeps only usable items", async () => {
    fetchMock.mockResolvedValue(
      json({
        items: [
          { id: "a1", alt: "A cat", width: 480, height: 270, hasStill: true, url: "https://cdn.example.com/a1.gif" },
          // Only `true` is a still; anything else is none.
          { id: "c3", width: 200, height: 200, hasStill: "true" },
          { id: "d4", width: 200, height: 200 },
          { id: "bad id", width: 1, height: 1 },
          { id: "b2", width: 0, height: 10 },
        ],
        offset: 24,
        total: 100,
      }),
    );

    const page = await searchCustomGifs({ locale: "pl", query: "  kot ", offset: 24, limit: 500 });

    expect(page).toEqual({
      items: [
        { id: "a1", alt: "A cat", width: 480, height: 270, hasStill: true },
        { id: "c3", width: 200, height: 200, hasStill: false },
        { id: "d4", width: 200, height: 200, hasStill: false },
      ],
      offset: 24,
      total: 100,
    });
    const [target, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    const url = new URL(target, "https://stellarr.test");
    expect(url.pathname).toBe("/api/gifs/search");
    expect(Object.fromEntries(url.searchParams)).toEqual({ q: "kot", offset: "24", limit: "50", locale: "pl" });
    expect(init).toMatchObject({ credentials: "same-origin" });
  });

  it("says which status the instance answered, or that none came", async () => {
    fetchMock.mockResolvedValueOnce(new Response(null, { status: 429 }));
    await expect(fetchCustomGif("a1")).rejects.toMatchObject({ status: 429 });

    fetchMock.mockRejectedValueOnce(new TypeError("offline"));
    await expect(fetchCustomGif("a1")).rejects.toEqual(new CustomGifError(null));
  });

  it("asks nothing for an id the protocol does not allow, and refuses an answer about another GIF", async () => {
    await expect(fetchCustomGif("../config")).rejects.toMatchObject({ status: 404 });
    expect(fetchMock).not.toHaveBeenCalled();

    fetchMock.mockResolvedValueOnce(json({ id: "other", width: 1, height: 1 }));
    await expect(fetchCustomGif("a1")).rejects.toMatchObject({ status: 502 });
  });
});
