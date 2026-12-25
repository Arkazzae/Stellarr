import { afterEach, describe, expect, it } from "vitest";

import { visitFrom } from "@/test/device";

import { observeInstallation } from "./install";

const manifest = () => document.head.querySelector('link[rel="manifest"]')?.getAttribute("href") ?? null;

afterEach(() => {
  document.head.querySelector('link[rel="manifest"]')?.remove();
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
    },
  );
});
