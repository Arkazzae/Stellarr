import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { parseGifConfig } from "./config";

const fetchMock = vi.fn();

function respond(body: unknown, init: { ok?: boolean; status?: number } = {}) {
  return { ok: init.ok ?? true, status: init.status ?? 200, json: async () => body };
}

/** The answer lives in the module, once per page load, so each test loads it afresh. */
async function load() {
  vi.resetModules();
  return import("./config");
}

beforeEach(() => {
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("reading the instance's GIF configuration", () => {
  it("asks /api/config/gifs once for callers that overlap or come later, and tells every listener", async () => {
    const config = await load();
    fetchMock.mockResolvedValue(respond({ provider: "giphy", giphy: { apiKey: "key" } }));
    const heard = vi.fn();
    config.subscribeGifConfig(heard);

    const answers = await Promise.all([config.readGifConfig(), config.readGifConfig()]);
    answers.push(await config.readGifConfig());

    expect(answers).toEqual(Array(3).fill({ provider: "giphy", apiKey: "key" }));
    expect(fetchMock).toHaveBeenCalledExactlyOnceWith("/api/config/gifs", expect.objectContaining({ method: "GET" }));
    expect(config.answeredGifConfig()).toEqual({ provider: "giphy", apiKey: "key" });
    expect(heard).toHaveBeenCalledOnce();
  });

  it("asks again after a failure instead of remembering it", async () => {
    const config = await load();
    fetchMock.mockResolvedValueOnce(respond({}, { ok: false, status: 503 }));
    fetchMock.mockRejectedValueOnce(new TypeError("offline"));
    fetchMock.mockResolvedValueOnce(respond({ provider: null }));

    await expect(config.readGifConfig()).rejects.toBeInstanceOf(config.GifConfigError);
    expect(config.answeredGifConfig()).toBeUndefined();
    await expect(config.readGifConfig()).rejects.toBeInstanceOf(config.GifConfigError);
    await expect(config.readGifConfig()).resolves.toEqual({ provider: null });
  });
});

describe("parseGifConfig", () => {
  const custom = {
    name: " My GIFs ",
    link: "https://gifs.example.com/g/{id}",
    attribution: { text: "My GIFs", url: "https://gifs.example.com" },
  };

  it("reads a custom provider with and without its attribution", () => {
    expect(parseGifConfig({ provider: "custom", custom })).toEqual({
      provider: "custom",
      custom: { ...custom, name: "My GIFs" },
    });
    expect(parseGifConfig({ provider: "custom", custom: { ...custom, attribution: undefined } })).toEqual({
      provider: "custom",
      custom: { name: "My GIFs", link: custom.link },
    });
    // An attribution address that is not https: is dropped, its words kept.
    expect(parseGifConfig({ provider: "custom", custom: { ...custom, attribution: { text: "x", url: "javascript:1" } } }))
      .toMatchObject({ custom: { attribution: { text: "x" } } });
  });

  it("takes a page template that does not keep the id out of the host as no GIFs", () => {
    for (const link of [
      "http://gifs.example.com/g/{id}",
      "https://{id}.example.com/g",
      "https://gifs.example.com/g/{id}/{id}",
      "https://gifs.example.com/g/",
    ]) {
      expect(parseGifConfig({ provider: "custom", custom: { ...custom, link } })).toEqual({ provider: null });
    }
    expect(parseGifConfig({ provider: "custom", custom: { ...custom, link: "https://g.example/v?id={id}" } }))
      .toMatchObject({ provider: "custom" });
  });

  it("takes GIPHY without a key, or an answer it does not know, as no GIFs", () => {
    expect(parseGifConfig({ provider: "giphy", giphy: { apiKey: "  " } })).toEqual({ provider: null });
    expect(parseGifConfig({ provider: "tenor" })).toEqual({ provider: null });
    expect(parseGifConfig(null)).toEqual({ provider: null });
  });
});
