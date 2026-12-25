import "fake-indexeddb/auto";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { SHARES_DATABASE } from "./sharedFiles";
import { removeWorker } from "./worker";

/** What a computer's browser holds of an earlier release, and what became of it, in order. */
function browser(options: { registered: boolean }) {
  const log: string[] = [];
  const names = new Set(["stellarr-shell:0123456789", "stellarr-kept", "somebody-elses"]);
  const registration = {
    getNotifications: async () => [],
    unregister: vi.fn(async () => {
      log.push("unregister");
      return true;
    }),
  };
  vi.stubGlobal("caches", {
    keys: async () => [...names],
    delete: async (name: string) => {
      log.push(`delete ${name}`);
      return names.delete(name);
    },
  });
  Object.defineProperty(navigator, "serviceWorker", {
    value: { getRegistration: async () => (options.registered ? registration : undefined) },
    configurable: true,
  });
  return { log, names, registration };
}

async function databases(): Promise<(string | undefined)[]> {
  return (await indexedDB.databases()).map(({ name }) => name);
}

beforeEach(async () => {
  await new Promise((resolve) => {
    indexedDB.open(SHARES_DATABASE).onsuccess = (event) => {
      (event.target as IDBOpenDBRequest).result.close();
      resolve(undefined);
    };
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(navigator, "serviceWorker");
});

describe("taking an earlier release's worker off a computer", () => {
  it("drops the shell first, then the subscription, then the worker", async () => {
    const { log, names } = browser({ registered: true });

    await removeWorker(async () => void log.push("end push"));

    expect(log).toEqual(["delete stellarr-shell:0123456789", "delete stellarr-kept", "end push", "unregister"]);
    expect([...names]).toEqual(["somebody-elses"]);
    await vi.waitFor(async () => expect(await databases()).not.toContain(SHARES_DATABASE));
  });

  it("clears what a tab on the old release stored after the worker was gone", async () => {
    const { names } = browser({ registered: false });
    const releasePush = vi.fn(async () => undefined);

    await removeWorker(releasePush);

    expect([...names]).toEqual(["somebody-elses"]);
    expect(releasePush).not.toHaveBeenCalled();
  });

  it.each([
    ["fails", () => Promise.reject(new Error("offline"))],
    ["never answers", () => new Promise<void>(() => undefined)],
  ])("removes the worker even when ending the subscription %s", async (_how, releasePush) => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const { registration } = browser({ registered: true });

    const removed = removeWorker(releasePush);
    await vi.advanceTimersByTimeAsync(10_000);
    await removed;

    expect(registration.unregister).toHaveBeenCalledOnce();
  });
});
