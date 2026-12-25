import { afterEach, expect, it, vi } from "vitest";

import { confirmBeforeClosing, reloadPage } from "./closing";

afterEach(() => vi.unstubAllGlobals());

const closing = () => {
  const event = new Event("beforeunload", { cancelable: true });
  window.dispatchEvent(event);
  return event.defaultPrevented ? "asks" : "closes";
};

it("reloads the page without the question an activity asked for", () => {
  const reload = vi.fn(closing);
  vi.stubGlobal("location", { ...window.location, reload });
  confirmBeforeClosing();
  expect(closing()).toBe("asks");

  reloadPage();

  expect(reload).toHaveReturnedWith("closes");
});
