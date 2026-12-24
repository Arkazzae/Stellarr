import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ASSET_STORE, createAssetBridge } from "../../../../../sdk/host/assets.js";
import { fakeCaches, fileServer } from "../../../../../sdk/test/fake-caches.js";

import { activitiesApi } from "./api";
import { claimActivityAssets, createActivityAssets, keepActivityAssets, launchBase } from "./assets";
import { wipeActivityAssets } from "./assetWipe";

/*
 * The web client's store of activity files, in Node: jsdom's Blob cannot be
 * read by a Response or cloned through a MessagePort, and these tests hand
 * Blobs over as the page does. The bridge's own rules are tested with the SDK
 * (sdk/test/session-assets.test.js); these are the web client's parts.
 */

const ORIGIN = "https://chat.test";
const KEY = "6f1d2c3b-4a59-4e6f-8a7b-9c0d1e2f3a4b";
const NEXT_KEY = "0f1d2c3b-4a59-4e6f-8a7b-9c0d1e2f3a4b";
const A = "9f77e982-01b8-4934-ada0-1fb14cc3dd71";
const B = "18f8c6a1-26ea-471b-a6db-eb11c353095c";
const D1 = "b".repeat(64);
const D2 = "c".repeat(64);
const SCOPE = `${ORIGIN}/_stellarr/activity-assets/`;
const world = Uint8Array.from({ length: 200_000 }, (_, index) => index % 251);
const files: Record<string, Uint8Array> = { "packs/world.bin": world, "index.html": new TextEncoder().encode("<p>Game</p>") };

let store: ReturnType<typeof fakeCaches>;
let calls: { url: string; init: RequestInit }[];
const opened: { dispose(): void }[] = [];

/** The instance: the file index route for the lease, and the files below each launch's address. */
function instance(index: Record<string, { digest: string; files: Record<string, Uint8Array> }>) {
  calls = [];
  const servers = [KEY, NEXT_KEY].map((key) => fileServer(`${ORIGIN}/_activity/${key}/`, files));
  vi.stubGlobal("fetch", async (input: string, init: RequestInit = {}) => {
    calls.push({ url: input, init });
    const listed = /^\/api\/activities\/personal\/files\/([^/]+)$/.exec(input);
    if (listed) {
      const release = index[decodeURIComponent(listed[1] ?? "")];
      const access = new Headers(init.headers).get("X-Stellarr-Access");
      if (release === undefined || access !== "lease-1") return new Response("", { status: 403 });
      return Response.json({ digest: release.digest,
        files: Object.entries(release.files).map(([path, bytes]) => ({ path, bytes: bytes.byteLength })) });
    }
    const server = servers.find((candidate, at) => input.startsWith(`${ORIGIN}/_activity/${[KEY, NEXT_KEY][at]}/`));
    return server ? server.fetch(input, init) : new Response("", { status: 404 });
  });
}

function launch(key = KEY, install = A, digest = D1, account = "u-ada", keep = true) {
  const assets = createActivityAssets({ place: "personal", install, access: "lease-1", digest, account, keep,
    src: `${ORIGIN}/_activity/${key}/index.html` });
  if (assets) opened.push(assets);
  return assets;
}

/** One request of the frame through the host's bridge. */
function ask(bridge: ReturnType<typeof createAssetBridge>, data: Record<string, unknown>) {
  return new Promise<Record<string, unknown>>((resolve) => {
    bridge.request({ id: Math.floor(Math.random() * 1e9), ...data }, (message) => {
      if (message["op"] === "reply") resolve(message);
    });
  });
}

const keptOf = (install: string, digest: string) =>
  store.stored(ASSET_STORE).filter((url) => url.startsWith(`${SCOPE}${install}/${digest}/`));

beforeEach(() => {
  store = fakeCaches();
  vi.stubGlobal("location", new URL(`${ORIGIN}/channels/x`));
  vi.stubGlobal("caches", store.storage);
});

afterEach(async () => {
  for (const assets of opened.splice(0)) assets.dispose();
  await wipeActivityAssets();
  vi.unstubAllGlobals();
});

describe("which frames get a store", () => {
  it("only the default frame on this instance's own address, with a release and an account", () => {
    expect(launchBase(`${ORIGIN}/_activity/${KEY}/index.html`)).toBe(`${ORIGIN}/_activity/${KEY}/`);
    expect(launchBase(`/_activity/${KEY}/index.html`)).toBe(`${ORIGIN}/_activity/${KEY}/`);
    for (const src of [
      `https://label.games.test/_stellarr/start/${KEY}`,
      `https://evil.test/_activity/${KEY}/index.html`,
      `${ORIGIN}/_activity/${KEY}/levels/index.html`,
      `${ORIGIN}/_activity/not-a-key/index.html`,
      `${ORIGIN}/api/index.html`,
      "::",
    ]) {
      expect(launchBase(src), src).toBeNull();
    }
    instance({});
    expect(launch(KEY, A, D1, "")).toBeUndefined();
    expect(launch(KEY, A, "")).toBeUndefined();
    expect(createActivityAssets({ place: "personal", install: A, access: "lease-1", digest: D1, account: "u-ada", keep: true,
      src: `https://label.games.test/_stellarr/start/${KEY}` })).toBeUndefined();
  });
});

describe("store and fetch", () => {
  it("asks for the index with the lease, fetches a file once and finds it on the next launch", async () => {
    instance({ [A]: { digest: D1, files } });
    const first = createAssetBridge(launch());
    const reply = await ask(first, { op: "assetGet", path: "packs/world.bin" });
    const blob = (reply["value"] as { blob: Blob }).blob;
    expect(new Uint8Array(await blob.arrayBuffer())).toEqual(world);
    const index = calls.find((call) => call.url.startsWith("/api/"));
    expect(index?.url).toBe(`/api/activities/personal/files/${A}`);
    expect(new Headers(index?.init.headers).get("X-Stellarr-Access")).toBe("lease-1");
    const download = calls.filter((call) => call.url.startsWith(`${ORIGIN}/_activity/`));
    expect(download.map((call) => call.url)).toEqual([`${ORIGIN}/_activity/${KEY}/packs/world.bin`]);
    expect(download[0]?.init).toMatchObject({ credentials: "omit", redirect: "error", cache: "no-store", mode: "same-origin" });

    // A launch tomorrow: a new key, a new lease check, no download.
    const next = createAssetBridge(launch(NEXT_KEY));
    const again = await ask(next, { op: "assetGet", path: "packs/world.bin" });
    expect(new Uint8Array(await (again["value"] as { blob: Blob }).blob.arrayBuffer())).toEqual(world);
    expect(calls.filter((call) => call.url.startsWith(`${ORIGIN}/_activity/${NEXT_KEY}/`))).toEqual([]);
    const status = (await ask(next, { op: "assetStatus" }))["value"];
    expect(status).toMatchObject({ supported: true, persistent: true, cachedBytes: world.byteLength });
  });

  it("leaves nothing on the device when the owner lets it keep none", async () => {
    instance({ [A]: { digest: D1, files } });
    for (const key of [KEY, NEXT_KEY]) {
      const bridge = createAssetBridge(launch(key, A, D1, "u-ada", false));
      const reply = await ask(bridge, { op: "assetGet", path: "packs/world.bin" });
      expect(new Uint8Array(await (reply["value"] as { blob: Blob }).blob.arrayBuffer())).toEqual(world);
      expect((await ask(bridge, { op: "assetStatus" }))["value"]).toMatchObject({ persistent: false, cachedBytes: 0 });
    }
    expect(calls.filter((call) => call.url.endsWith("packs/world.bin"))).toHaveLength(2);
    expect(keptOf(A, D1)).toEqual([]);
  });

  it("refuses a frame whose lease the instance no longer honours", async () => {
    instance({});
    const reply = await ask(createAssetBridge(launch()), { op: "assetGet", path: "packs/world.bin" });
    expect(reply["code"]).toBe("ended");
    expect(calls.some((call) => call.url.includes("/_activity/"))).toBe(false);
  });
});

describe("clean-up from the activity list", () => {
  async function keepTwoReleases() {
    instance({ [A]: { digest: D1, files }, [B]: { digest: D1, files } });
    for (const install of [A, B]) {
      const assets = launch(KEY, install);
      await assets?.get("index.html");
      assets?.dispose();
    }
    expect(keptOf(A, D1)).toHaveLength(1);
    expect(keptOf(B, D1)).toHaveLength(1);
  }

  /** The list's answer, as the server sends it. */
  function answer(installed: unknown) {
    const listed = vi.fn(async () => Response.json({ activities: [], live: null, owner: null, viewerIsOwner: false, voiceOnly: [],
      ...(installed === undefined ? {} : { installed }) }));
    vi.stubGlobal("fetch", listed);
    return listed;
  }

  it("deletes an installation the list drops (Disable, Uninstall) and a release it replaced (Update)", async () => {
    await keepTwoReleases();
    answer([{ install: A, digest: D2 }]);
    const library = await activitiesApi.list("personal", { device: "desktop" });
    expect(library.installed).toEqual([{ install: A, digest: D2 }]);
    await vi.waitFor(() => {
      expect(keptOf(A, D1)).toEqual([]);
      expect(keptOf(B, D1)).toEqual([]);
    });
  });

  it("keeps a release the list still names, and deletes nothing on a list without installed", async () => {
    await keepTwoReleases();
    answer(undefined);
    expect((await activitiesApi.list("personal", { device: "desktop" })).installed).toBeNull();
    answer([{ install: A, digest: D1 }]);
    await activitiesApi.list("personal", { device: "desktop" });
    await vi.waitFor(() => expect(keptOf(B, D1)).toEqual([]));
    expect(keptOf(A, D1)).toHaveLength(1);
  });

  it("keeps the release of a frame that is still open", async () => {
    await keepTwoReleases();
    const running = launch(KEY, B);
    expect(await keepActivityAssets([])).toBe(true);
    expect(keptOf(A, D1)).toEqual([]);
    expect(keptOf(B, D1)).toHaveLength(1);
    running?.dispose();
  });
});

describe("another account on this browser profile", () => {
  it("finds the store empty: the copies of the last one go first", async () => {
    instance({ [A]: { digest: D1, files } });
    await launch()?.get("packs/world.bin");
    expect(keptOf(A, D1)).toHaveLength(1);
    await claimActivityAssets("u-bob");
    expect(store.stored(ASSET_STORE)).toEqual([`${SCOPE}ledger`]);
    // Bob's own launch downloads again; it never sees Ada's copy.
    await launch(KEY, A, D1, "u-bob")?.get("packs/world.bin");
    expect(calls.filter((call) => call.url.endsWith("packs/world.bin"))).toHaveLength(2);
  });

  it("is wiped whole by signing out, and a later launch starts empty", async () => {
    instance({ [A]: { digest: D1, files } });
    await launch()?.get("index.html");
    await wipeActivityAssets();
    expect(await store.storage.has(ASSET_STORE)).toBe(false);
  });
});
