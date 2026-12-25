import { render } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { visitFrom } from "@/test/device";

const release = vi.hoisted(() => ({ watch: vi.fn(() => () => undefined) }));
const releaseDevice = vi.fn(async () => undefined);
const world = vi.hoisted(() => ({ desktop: undefined as object | undefined }));

vi.mock("@/lib/platform/release", () => ({
  releaseWatcher: () => ({}),
  runningRelease: () => "0123456789",
  watchRelease: release.watch,
}));
vi.mock("./PortsProvider", () => ({
  useRuntime: () => ({
    ports: { desktop: world.desktop, connection: {}, notificationDelivery: { releaseDevice } },
  }),
}));

import { ReleaseWatcher } from "./ReleaseWatcher";

const registration = { getNotifications: async () => [], unregister: vi.fn(async () => true) };
const serviceWorker = {
  register: vi.fn(async () => registration),
  getRegistration: vi.fn(async () => registration),
};

beforeEach(() => {
  vi.clearAllMocks();
  world.desktop = undefined;
  Object.defineProperty(navigator, "serviceWorker", { value: serviceWorker, configurable: true });
});

afterEach(() => {
  Reflect.deleteProperty(navigator, "serviceWorker");
});

describe("the service worker as the page starts", () => {
  it("is registered on a phone or tablet, and never removed there", async () => {
    visitFrom("Android tablet asking for desktop pages");
    render(<ReleaseWatcher />);

    await vi.waitFor(() => expect(serviceWorker.register).toHaveBeenCalledWith("/stellarr-worker.js", { scope: "/" }));
    expect(releaseDevice).not.toHaveBeenCalled();
    expect(registration.unregister).not.toHaveBeenCalled();
    expect(release.watch).toHaveBeenCalledOnce();
  });

  it("is removed on a computer, with its push subscription ended first", async () => {
    visitFrom("Mac");
    render(<ReleaseWatcher />);

    await vi.waitFor(() => expect(registration.unregister).toHaveBeenCalledOnce());
    expect(releaseDevice).toHaveBeenCalledOnce();
    expect(serviceWorker.register).not.toHaveBeenCalled();
    expect(release.watch).toHaveBeenCalledOnce();
  });

  it("is left alone inside the desktop client", () => {
    world.desktop = {};
    render(<ReleaseWatcher />);

    expect(serviceWorker.getRegistration).not.toHaveBeenCalled();
    expect(release.watch).not.toHaveBeenCalled();
  });
});
