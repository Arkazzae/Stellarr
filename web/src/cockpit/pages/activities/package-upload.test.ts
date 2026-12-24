import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type * as CockpitApiModule from "../../lib/api";
import { CockpitApiError, cockpitRequest } from "../../lib/api";
import { selectPolish } from "../../test/locale";
import { sendPackage } from "./package-upload";

selectPolish();
vi.mock("../../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof CockpitApiModule>()),
  cockpitRequest: vi.fn(),
}));

const api = vi.mocked(cockpitRequest);
const uploads = "/api/cockpit/activities/uploads";
const file = new File([new Uint8Array(3 * 1024 * 1024)], "board.zip");
/** What was asked for, in order: the method and the path below the uploads. */
const asked = () => api.mock.calls.map(([path, options]) => `${options?.method} ${path.slice(uploads.length)}`);

/** An instance whose parts answer as `part` does. */
function instance(part: (call: number) => unknown) {
  let calls = 0;
  api.mockImplementation(async (path, { method } = {}) => {
    if (path === uploads) return { upload: "up", partBytes: 2 * 1024 * 1024 };
    if (method === "PUT") return part(++calls);
    if (method === "DELETE") return undefined;
    return { digest: "d", update: null };
  });
}

beforeEach(() => {
  api.mockReset();
  vi.useFakeTimers();
});
afterEach(() => vi.useRealTimers());

describe("sendPackage", () => {
  it("sends a part again after the connection broke, and says how far it is", async () => {
    instance((call) => {
      if (call === 2) throw new CockpitApiError(0, "Could not reach the server.");
      if (call === 3) throw new CockpitApiError(408, "Request timeout");
      return { received: 0 };
    });
    const onProgress = vi.fn();
    const sent = sendPackage(file, { signal: new AbortController().signal, onProgress });
    await vi.runAllTimersAsync();
    expect(await sent).toEqual({ upload: "up", digest: "d", update: null });
    expect(asked()).toEqual([
      "POST ", "PUT /up/0", "PUT /up/1048576", "PUT /up/1048576", "PUT /up/1048576", "PUT /up/2097152", "POST /up/review",
    ]);
    const mebibyte = 1024 * 1024;
    expect(onProgress.mock.calls.map(([progress]) => (progress as { sent: number }).sent)).toEqual([
      0, mebibyte, 2 * mebibyte, 3 * mebibyte,
    ]);
  });

  it("gives up after a few tries and leaves nothing on the server", async () => {
    instance(() => {
      throw new CockpitApiError(0, "Could not reach the server.");
    });
    const sent = sendPackage(file, { signal: new AbortController().signal, onProgress: () => undefined });
    const failed = expect(sent).rejects.toThrow("Could not reach the server.");
    await vi.runAllTimersAsync();
    await failed;
    expect(asked()).toEqual(["POST ", ...Array<string>(4).fill("PUT /up/0"), "DELETE /up"]);
  });

  it("does not repeat a part the server refuses, and explains a package it lost", async () => {
    instance(() => {
      throw new CockpitApiError(404, "The backend responded with status 404.");
    });
    const sent = sendPackage(file, { signal: new AbortController().signal, onProgress: () => undefined });
    await expect(sent).rejects.toThrow("Serwer nie ma już tej paczki. Wybierz plik jeszcze raz.");
    expect(asked()).toEqual(["POST ", "PUT /up/0", "DELETE /up"]);
  });

  it("stops between tries when the dialog closes", async () => {
    instance(() => {
      throw new CockpitApiError(0, "Could not reach the server.");
    });
    const controller = new AbortController();
    const sent = sendPackage(file, { signal: controller.signal, onProgress: () => undefined });
    const failed = expect(sent).rejects.toThrow("closed");
    await vi.advanceTimersByTimeAsync(500);
    controller.abort(new Error("closed"));
    await failed;
    expect(asked()).toEqual(["POST ", "PUT /up/0", "DELETE /up"]);
  });
});
