import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { visitFrom } from "@/test/device";

import { installationMode, observeInstallation, offerInstallAfterInvite, takeInstallOffer } from "./install";

const manifest = () => document.head.querySelector('link[rel="manifest"]')?.getAttribute("href") ?? null;

beforeEach(() => localStorage.clear());

afterEach(() => {
  document.head.querySelector('link[rel="manifest"]')?.remove();
  vi.unstubAllGlobals();
});

describe("the web app manifest", () => {
  it.each(["Android phone", "iPhone", "iPad"] as const)("is linked on the %s", (device) => {
    visitFrom(device);
    observeInstallation();
    expect(manifest()).toBe("/api/client/manifest.webmanifest");
  });

  it.each(["Windows laptop with a touch screen", "Mac", "Chromebook"] as const)(
    "is not linked on the %s, whose browser would offer to install the page",
    (device) => {
      visitFrom(device);
      observeInstallation();
      expect(manifest()).toBeNull();
      expect(installationMode()).toBe("computer");
    },
  );
});

describe("the offer after an invitation", () => {
  it.each(["Mac", "iPhone"] as const)("is made once on the %s", (device) => {
    visitFrom(device);
    expect(takeInstallOffer()).toBe(false);
    offerInstallAfterInvite();
    expect(takeInstallOffer()).toBe(true);
    offerInstallAfterInvite();
    expect(takeInstallOffer()).toBe(false);
  });
});
