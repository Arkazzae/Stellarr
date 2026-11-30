import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { ASSET_STORE } from "../../../../sdk/host/asset-store.js";
import { fakeCaches } from "../../../../sdk/test/fake-caches.js";
import { createRuntime, type Runtime } from "@/adapters";
import { FakeRealtimeClient, SELF } from "@/test/fakes";
import { fullApi, type FullApi } from "@/test/runtime";

import { LanguageProvider } from "./LanguageProvider";
import { PortsProvider } from "./PortsProvider";
import { SessionProvider, useSessionContext } from "./SessionProvider";

/* The activity files this device keeps (`session.assets`) go with the account. */

function Probe() {
  const session = useSessionContext();
  return (
    <>
      <output aria-label="phase">{session.phase}</output>
      <button type="button" onClick={() => void session.logout()}>
        Log out
      </button>
    </>
  );
}

const runtimes: Runtime[] = [];
let store: ReturnType<typeof fakeCaches>;
const scope = () => `${window.location.origin}/_stellarr/activity-assets/`;
const file = () => `${scope()}9f77e982-01b8-4934-ada0-1fb14cc3dd71/${"b".repeat(64)}/packs/world.bin`;

beforeEach(() => {
  store = fakeCaches();
  vi.stubGlobal("caches", store.storage);
});

afterEach(() => {
  for (const runtime of runtimes.splice(0)) runtime.dispose();
  vi.unstubAllGlobals();
});

const phase = () => screen.getByLabelText("phase");

function mount(api: FullApi) {
  const realtime = new FakeRealtimeClient();
  const runtime = createRuntime({ api, realtime });
  runtimes.push(runtime);
  render(
    <LanguageProvider initialLocale="pl">
      <PortsProvider runtime={runtime}>
        <SessionProvider>
          <Probe />
        </SessionProvider>
      </PortsProvider>
    </LanguageProvider>,
  );
  return realtime;
}

/** A copy of a pack on the device, in a store that `owner` claimed. */
async function keep(owner: string): Promise<void> {
  const cache = await store.storage.open(ASSET_STORE);
  await cache.put(`${scope()}ledger`, new Response(JSON.stringify({ owner, releases: {} })));
  await cache.put(file(), new Response("pack"));
}

const kept = () => store.stored(ASSET_STORE).includes(file());

describe("the activity files this device keeps", () => {
  it("are gone after signing out", async () => {
    await keep(SELF.id);
    mount(fullApi());
    await waitFor(() => expect(phase()).toHaveTextContent("ready"));
    expect(kept()).toBe(true);

    await userEvent.setup().click(screen.getByRole("button", { name: "Log out" }));
    await waitFor(() => expect(phase()).toHaveTextContent("anonymous"));

    expect(await store.storage.has(ASSET_STORE)).toBe(false);
  });

  it("are gone when the session ends elsewhere", async () => {
    await keep(SELF.id);
    const realtime = mount(fullApi({ session: vi.fn(async () => null) }));
    await waitFor(() => expect(realtime.getStatus()).toBe("connected"));

    act(() => realtime.drop());
    await waitFor(() => expect(phase()).toHaveTextContent("anonymous"));

    await waitFor(async () => expect(await store.storage.has(ASSET_STORE)).toBe(false));
  });

  it("are gone when another account signs in on this browser, and kept for the same one", async () => {
    await keep("u-somebody-else");
    mount(fullApi());
    await waitFor(() => expect(phase()).toHaveTextContent("ready"));

    await waitFor(() => expect(kept()).toBe(false));
    const ledger = (await (await (await store.storage.open(ASSET_STORE)).match(`${scope()}ledger`))?.json()) as { owner: string };
    expect(ledger.owner).toBe(SELF.id);
  });

  it("stay for the account that kept them", async () => {
    await keep(SELF.id);
    mount(fullApi());
    await waitFor(() => expect(phase()).toHaveTextContent("ready"));
    // The claim runs once the app is ready; give it the time it takes.
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(kept()).toBe(true);
  });
});
