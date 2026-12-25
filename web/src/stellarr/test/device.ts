import { afterEach } from "vitest";

const chrome = (system: string, mobile = "") =>
  `Mozilla/5.0 (${system}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 ${mobile}Safari/537.36`;
const safari = (system: string, mobile = "") =>
  `Mozilla/5.0 (${system}) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/27.0 ${mobile}Safari/605.1.15`;

/** What browsers say of the device they run on. */
export const DEVICES = {
  "Windows laptop with a touch screen": {
    userAgent: chrome("Windows NT 10.0; Win64; x64"), platform: "Win32", maxTouchPoints: 10,
  },
  Mac: { userAgent: safari("Macintosh; Intel Mac OS X 10_15_7"), platform: "MacIntel", maxTouchPoints: 0 },
  "Linux laptop with a touch screen": {
    userAgent: chrome("X11; Linux x86_64"), platform: "Linux x86_64", maxTouchPoints: 10,
  },
  Ubuntu: {
    userAgent: "Mozilla/5.0 (X11; Ubuntu; Linux x86_64; rv:150.0) Gecko/20100101 Firefox/150.0",
    platform: "Linux x86_64", maxTouchPoints: 0,
  },
  Chromebook: { userAgent: chrome("X11; CrOS x86_64 14541.0.0"), platform: "Linux x86_64", maxTouchPoints: 10 },
  "Android phone": {
    userAgent: chrome("Linux; Android 10; K", "Mobile "), platform: "Linux armv81", maxTouchPoints: 5,
  },
  "Android tablet asking for desktop pages": {
    userAgent: chrome("X11; Linux x86_64"), platform: "Linux armv81", maxTouchPoints: 5,
  },
  iPhone: {
    userAgent: safari("iPhone; CPU iPhone OS 18_7 like Mac OS X", "Mobile/15E148 "), platform: "iPhone", maxTouchPoints: 5,
  },
  iPad: { userAgent: safari("Macintosh; Intel Mac OS X 10_15_7"), platform: "MacIntel", maxTouchPoints: 5 },
} as const;

const KEYS = ["userAgent", "platform", "maxTouchPoints"] as const;

/** Has the page run on `device` until the test ends. A test starts on a computer, which is what jsdom looks like. */
export function visitFrom(device: keyof typeof DEVICES): void {
  for (const key of KEYS) Object.defineProperty(navigator, key, { value: DEVICES[device][key], configurable: true });
}

afterEach(() => {
  for (const key of KEYS) Reflect.deleteProperty(navigator, key);
});
