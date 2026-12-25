import { describe, expect, it } from "vitest";

import { DEVICES, visitFrom } from "@/test/device";

import { isPhoneOrTablet } from "./device";

describe("telling phones and tablets from computers", () => {
  it.each(["Android phone", "Android tablet asking for desktop pages", "iPhone", "iPad"] as const)(
    "counts the %s as one of them",
    (device) => {
      visitFrom(device);
      expect(isPhoneOrTablet()).toBe(true);
    },
  );

  it.each([
    "Windows laptop with a touch screen", "Mac", "Linux laptop with a touch screen", "Ubuntu", "Chromebook",
  ] as const)("counts the %s as a computer", (device) => {
    visitFrom(device);
    expect(isPhoneOrTablet()).toBe(false);
  });

  it("tells an iPad from a Mac though both send the same user agent", () => {
    expect(DEVICES.iPad.userAgent).toBe(DEVICES.Mac.userAgent);
  });
});
