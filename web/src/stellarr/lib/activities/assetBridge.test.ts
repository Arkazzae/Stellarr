import { afterEach, expect, it, vi } from "vitest";

import type { HostAssets } from "../../../../../sdk/host/assets.js";
import { bindMediaHost } from "../../../../../sdk/host/media-host.js";
import { createMedia } from "../../../../../sdk/media.js";

/*
 * `session.assets` from the SDK in the frame to the media host in the page,
 * over their usual MessageChannel. What crosses is checked with Blobs in
 * sdk/test/session-assets.test.js and assets.test.ts (jsdom cannot clone one).
 */

function connect(store: HostAssets | undefined) {
  const frame = document.createElement("iframe");
  document.body.append(frame);
  vi.spyOn(window, "parent", "get").mockReturnValue({
    postMessage(data: unknown, _origin: string, ports: MessagePort[]) {
      window.dispatchEvent(Object.assign(new Event("message"), { source: frame.contentWindow, origin: "https://game.test", data, ports }));
    },
  } as unknown as Window);
  const host = bindMediaHost({ frame, origin: "https://game.test", title: "Game", volume: 1, assets: store });
  const media = createMedia({ context: {}, permissions: [], assets: true });
  return { assets: media.assets, dispose() { media.dispose(); host.dispose(); frame.remove(); } };
}

function store(): HostAssets & { get: ReturnType<typeof vi.fn> } {
  return {
    persistent: true,
    files: vi.fn(async () => new Map([["packs/world.bin", 1000], ["index.html", 10]])),
    get: vi.fn(async () => new Blob([])),
    preload: vi.fn(async () => true),
    cached: vi.fn(async () => new Set(["index.html"])),
    dispose: vi.fn(),
  };
}

afterEach(() => vi.restoreAllMocks());

it("answers status from the page's store, for the frame's own release", async () => {
  const kept = store();
  const { assets, dispose } = connect(kept);
  try {
    expect(await assets.status()).toEqual({ supported: true, persistent: true, cachedBytes: 10, totalBytes: 1010, files: [
      { path: "packs/world.bin", bytes: 1000, cached: false }, { path: "index.html", bytes: 10, cached: true }] });
    expect(await assets.preload(["packs/world.bin"])).toMatchObject({ files: [{ path: "packs/world.bin", bytes: 1000 }] });
    expect(kept.preload).toHaveBeenCalledWith("packs/world.bin", expect.objectContaining({ signal: expect.any(AbortSignal) }));
  } finally { dispose(); }
});

it("refuses paths outside the release before the store is asked, and says when the page keeps no files", async () => {
  const kept = store();
  const { assets, dispose } = connect(kept);
  try {
    await expect(assets.get("../../api/me")).rejects.toMatchObject({ code: "notFound" });
    await expect(assets.get("other.bin")).rejects.toMatchObject({ code: "notFound" });
    await expect(assets.status(["index.html", "other.bin"])).rejects.toMatchObject({ code: "notFound" });
    expect(kept.get).not.toHaveBeenCalled();
    expect(kept.files).toHaveBeenCalled();
  } finally { dispose(); }
  const none = connect(undefined);
  try {
    await expect(none.assets.status()).rejects.toMatchObject({ code: "unavailable" });
  } finally { none.dispose(); }
});

it("lets go of the store with the frame", () => {
  const kept = store();
  connect(kept).dispose();
  expect(kept.dispose).toHaveBeenCalledOnce();
});
