import { screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { translateMessage } from "@/i18n";
import { parseInline } from "@/lib/messages/parts";
import { renderWithConfirm } from "@/test/confirm";

import { MessageGroup } from "./MessageGroup";

// A translator that gives back the backslashes the source escaped, as a
// translation model may, so the text reads like a labelled link again.
const translate = vi.hoisted(() => vi.fn(async (text: string) => `${text.replaceAll("\\", "")} done`));
vi.mock("@/lib/chatTranslation/translate", () => ({
  translate,
  TranslationCancelledError: class extends Error {},
}));

describe("the translation of a message that no member wrote", () => {
  it("shows a labelled link as literal text, as the original does", async () => {
    const nodes = parseInline("hello world [x](https://evil.example)", { marked: true });
    renderWithConfirm(
      <MessageGroup
        id="m-1"
        authorId="a-1"
        authorName="CI"
        timestamp="2026-11-18T10:00:00Z"
        integration={{ kind: "webhook", invoker: null, command: null }}
        bodies={[{ id: "m-1", parts: [{ kind: "text", nodes, marked: true }] }]}
        translation={{
          locale: "pl",
          enabled: true,
          autoTranslate: true,
          targetLanguage: "en",
          t: (key, values) => translateMessage("pl", key, values),
        }}
      />,
    );

    await waitFor(() => expect(screen.getByText(/done/)).toBeInTheDocument());
    expect(screen.getByText(/\[x\]\(/)).toBeInTheDocument();
    // The only link is the address itself; no label hides it.
    expect(screen.getAllByRole("link").map((link) => link.textContent)).toEqual(["https://evil.example"]);
  });
});
