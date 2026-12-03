import { describe, expect, it } from "vitest";

import { inlineText, parseInline, type InlineNode, type MentionTarget } from "./inline";

const ada: MentionTarget = { userId: "u-ada", username: "ada", displayName: "Ada" };
const mentions = new Map([["ada", ada]]);
const kinds = (nodes: readonly InlineNode[]) => nodes.map((node) => node.kind);

describe("inline text written by a webhook or a bot", () => {
  const marked = { marked: true, mentions };

  it("does not style @name as a mention, where a member's message does", () => {
    expect(kinds(parseInline("hej @ada", { mentions }))).toContain("mention");
    expect(parseInline("hej @ada", marked)).toEqual([{ kind: "text", text: "hej @ada" }]);
  });

  it("leaves group words as plain text even where the stamp would name them", () => {
    const groups = new Set(["everyone", "here"] as const);
    const nodes = parseInline("@everyone @wszyscy @here @obecni", { marked: true, groups });
    expect(nodes).toEqual([{ kind: "text", text: "@everyone @wszyscy @here @obecni" }]);
  });

  it("shows a labelled link as its literal text with the address visible", () => {
    const nodes = parseInline("@ada https://example.com [x](https://evil.example)", marked);

    expect(inlineText(nodes)).toBe("@ada https://example.com [x](https://evil.example)");
    expect(nodes.filter((node) => node.kind === "link")).toEqual([
      { kind: "link", href: "https://example.com", text: "https://example.com" },
      { kind: "link", href: "https://evil.example", text: "https://evil.example" },
    ]);
    expect(kinds(nodes)).not.toContain("mention");
  });

  it("keeps a label that is itself an address from joining the destination after it", () => {
    const nodes = parseInline("[https://good.example](https://evil.example)", marked);

    expect(inlineText(nodes)).toBe("[https://good.example](https://evil.example)");
    // Only the real destination is a link; the label is text.
    expect(nodes.filter((node) => node.kind === "link")).toEqual([
      { kind: "link", href: "https://evil.example", text: "https://evil.example" },
    ]);
  });

  it("shows the text of a formatted or empty label as typed, never hiding the address", () => {
    expect(inlineText(parseInline("[**x**](https://evil.example)", marked))).toBe("[x](https://evil.example)");
    expect(inlineText(parseInline("[](https://evil.example)", marked))).toBe(
      "[https://evil.example](https://evil.example)",
    );
  });

  it("still links a bare address and still reads emphasis and code", () => {
    const nodes = parseInline("**bold** `code` https://example.com/a", marked);

    expect(kinds(nodes)).toEqual(["strong", "text", "code", "text", "link"]);
  });

  it("reads a labelled link as a link when a member wrote it", () => {
    expect(parseInline("[x](https://example.com)", { mentions })).toEqual([
      { kind: "link", href: "https://example.com", text: "x" },
    ]);
  });
});
