import { describe, expect, it } from "vitest";

import { message } from "@/test/messages";

import { toParts } from "./parts";

const LINK = "https://gifs.example.com/g/{id}";
const PAGE = "https://gifs.example.com/g/a1B2_c-3";
const GIPHY_PAGE = "https://giphy.com/gifs/reaction-happy-AbCd1234";
const BOT = { kind: "bot", invoker: { id: "u-ada", displayName: "Ada" }, command: "rzut" } as const;
const WEBHOOK = { kind: "webhook", invoker: null, command: null } as const;

const kinds = (content: string, customGifLink?: string) =>
  toParts(message("m1", 1, { content }), customGifLink === undefined ? {} : { customGifLink }).map((part) => part.kind);

describe("a custom provider's GIF in a message", () => {
  it("is a GIF part once the provider's page template is known, and a link before", () => {
    expect(toParts(message("m1", 1, { content: `  ${PAGE}\n` }), { customGifLink: LINK })).toEqual([
      { kind: "gif", provider: "custom", id: "a1B2_c-3", pageUrl: PAGE },
    ]);
    expect(kinds(PAGE)).toEqual(["text"]);
  });

  it("is recognised with the id in the query, and only there", () => {
    const link = "https://gifs.example.com/view?gif={id}&from=stellarr";
    expect(kinds("https://gifs.example.com/view?gif=Zz9&from=stellarr", link)).toEqual(["gif"]);
    expect(kinds("https://gifs.example.com/view?gif=Zz9", link)).toEqual(["text"]);
  });

  it("is not recognised from another host, a longer path, or an id the protocol does not allow", () => {
    for (const content of [
      "https://gifs.example.com.evil.example/g/a1B2",
      "https://evil.example/g/a1B2",
      "https://gifs.example.com/g/a1B2/extra",
      "https://gifs.example.com/g/a.b",
      "https://gifs.example.com/g/",
      `https://gifs.example.com/g/${"x".repeat(65)}`,
      `look: ${PAGE}`,
    ]) {
      expect(kinds(content, LINK)).not.toContain("gif");
    }
    expect(kinds(`https://gifs.example.com/g/${"x".repeat(64)}`, LINK)).toEqual(["gif"]);
  });

  it("stays a link when a webhook or a bot wrote it", () => {
    for (const integration of [WEBHOOK, BOT]) {
      const parts = toParts(message("m2", 2, { content: PAGE, integration }), { customGifLink: LINK });
      expect(parts.map((part) => part.kind)).toEqual(["text"]);
    }
  });

  it("leaves GIPHY's pages recognised as GIPHY's whichever provider is active", () => {
    expect(toParts(message("m3", 3, { content: GIPHY_PAGE }), { customGifLink: LINK })).toEqual([
      { kind: "gif", provider: "giphy", id: "AbCd1234", pageUrl: GIPHY_PAGE },
    ]);
  });
});
