import { describe, expect, it } from "vitest";

import { message } from "@/test/messages";

import { toParts, type InlineNode } from "./parts";

const PAGE = "https://giphy.com/gifs/reaction-happy-AbCd1234";
const BOT = { kind: "bot", invoker: { id: "u-ada", displayName: "Ada" }, command: "rzut" } as const;
const WEBHOOK = { kind: "webhook", invoker: null, command: null } as const;

const nodesOf = (parts: ReturnType<typeof toParts>): InlineNode[] =>
  parts.flatMap((part) => (part.kind === "text" ? part.nodes : []));

describe("the parts of a message that no member wrote", () => {
  it("keeps a message that is only a GIPHY page link as a link, where a member's becomes a GIF", () => {
    expect(toParts(message("m1", 1, { content: PAGE }))).toEqual([{ kind: "gif", provider: "giphy", id: "AbCd1234", pageUrl: PAGE }]);

    for (const integration of [WEBHOOK, BOT]) {
      const parts = toParts(message("m2", 2, { content: PAGE, integration }));
      expect(parts.map((part) => part.kind)).toEqual(["text"]);
      expect(nodesOf(parts)).toEqual([{ kind: "link", href: PAGE, text: PAGE }]);
    }
  });

  it("treats a null marker as a member's message", () => {
    expect(toParts(message("m3", 3, { content: PAGE, integration: null }))[0]?.kind).toBe("gif");
  });

  it("styles no @name and no group word, and shows a labelled link as literal text", () => {
    const content = "@ada @everyone https://example.com [x](https://evil.example)";
    const parts = toParts(message("m4", 4, { content, integration: WEBHOOK, mentionsEveryone: true }), {
      mentions: new Map([["ada", { userId: "u-ada", username: "ada", displayName: "Ada" }]]),
    });
    const nodes = nodesOf(parts);

    expect(nodes.map((node) => node.kind)).not.toContain("mention");
    expect(nodes.map((node) => node.kind)).not.toContain("group-mention");
    expect(nodes.map((node) => ("text" in node ? node.text : "")).join("")).toContain("[x](");
  });

  it("marks only the text of a marked message, for its translation to be read the same way", () => {
    expect(toParts(message("m5", 5, { content: "hej", integration: BOT }))[0]).toMatchObject({
      kind: "text",
      marked: true,
    });
    expect(toParts(message("m6", 6, { content: "hej" }))[0]).not.toHaveProperty("marked");
  });
});
