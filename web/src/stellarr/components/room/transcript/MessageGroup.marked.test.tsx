import { screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { MessageIntegration } from "@/ports";
import { renderWithConfirm } from "@/test/confirm";

import { MessageGroup, type MessageGroupProps } from "./MessageGroup";

const BOT = (invoker: MessageIntegration["invoker"], command: string | null): MessageIntegration => ({
  kind: "bot",
  invoker,
  command,
});
const WEBHOOK: MessageIntegration = { kind: "webhook", invoker: null, command: null };

function show(integration: MessageIntegration, overrides: Partial<MessageGroupProps> = {}) {
  const props: MessageGroupProps = {
    id: "m-1",
    authorId: "a-1",
    authorName: "Dice",
    timestamp: "2026-08-13T10:00:00Z",
    integration,
    bodies: [
      {
        id: "m-1",
        integration,
        parts: [{ kind: "text", nodes: [{ kind: "text", text: "2d6 = 7" }] }],
      },
    ],
    ...overrides,
  };
  renderWithConfirm(<MessageGroup {...props} />);
}

describe("a message of the reader's that called a bot", () => {
  it("has the notice of what became of the call under itself, and not under its neighbour", () => {
    renderWithConfirm(
      <MessageGroup
        id="m-1"
        authorId="u-1"
        authorName="Maja"
        timestamp="2026-08-13T10:00:00Z"
        bodies={[
          {
            id: "m-1",
            parts: [{ kind: "text", nodes: [{ kind: "text", text: "@helium?" }] }],
            notices: [{ id: "q1", command: null, bot: "Helium", phase: "timeout", reason: null }],
          },
          { id: "m-2", parts: [{ kind: "text", nodes: [{ kind: "text", text: "anyone" }] }] },
        ]}
        renderNotice={(notice) => <p>{notice.kind === "command" ? `${notice.bot} ${notice.phase}` : null}</p>}
      />,
    );

    const order = ["@helium?", "Helium timeout", "anyone"].map((text) => screen.getByText(text));
    expect(order[0]!.compareDocumentPosition(order[1]!)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
    expect(order[1]!.compareDocumentPosition(order[2]!)).toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });
});

describe("a block that no member wrote", () => {
  it("labels a webhook's post beside the name, and a bot's reply", () => {
    show(WEBHOOK, { authorName: "CI" });
    expect(screen.getByText("Webhook", { selector: ".msg-tag" })).toBeInTheDocument();
  });

  it("labels a bot's reply beside the name", () => {
    show(BOT({ id: "u-ada", displayName: "Ada" }, "rzut"));
    expect(screen.getByText("Bot", { selector: ".msg-tag" })).toBeInTheDocument();
  });

  it("labels nothing on a member's message", () => {
    renderWithConfirm(
      <MessageGroup
        id="m-1"
        authorId="u-1"
        authorName="Maja"
        timestamp="2026-08-13T10:00:00Z"
        bodies={[{ id: "m-1", parts: [] }]}
      />,
    );
    expect(document.querySelector(".msg-tag")).toBeNull();
  });

  it("names who used which command above a bot's reply", () => {
    show(BOT({ id: "u-ada", displayName: "Ada" }, "rzut"));
    expect(screen.getByText("Komenda /rzut od Ada")).toHaveClass("msg-used");
  });

  it("words the line without a name when the invoker is gone", () => {
    show(BOT(null, "rzut"));
    expect(screen.getByText("Użyto komendy /rzut")).toBeInTheDocument();
  });

  it("draws no such line above a webhook's post", () => {
    show(WEBHOOK);
    expect(document.querySelector(".msg-used")).toBeNull();
  });

  it("folds a bot's long answer as it folds a member's, and says nothing of a command nobody gave", async () => {
    const answer = BOT({ id: "u-ada", displayName: "Ada" }, null);
    const text = Array.from({ length: 20 }, (_, line) => `Point ${line + 1}`).join("\n");
    show(answer, {
      authorName: "Helium",
      bodies: [{ id: "m-1", integration: answer, parts: [{ kind: "text", nodes: [{ kind: "text", text }] }] }],
    });

    expect(document.querySelector(".msg-used")).toBeNull();
    const more = screen.getByRole("button", { name: "Zobacz więcej" });
    expect(document.querySelector(".msg-text-content")).toHaveClass("collapsed");
    await userEvent.click(more);
    expect(document.querySelector(".msg-text-content")).not.toHaveClass("collapsed");
  });

  it("opens the card of the integration from the name, as the one place a name opens", async () => {
    const user = userEvent.setup();
    const onOpenAuthor = vi.fn();
    show(BOT({ id: "u-ada", displayName: "Ada" }, "rzut"), { onOpenAuthor });

    await user.click(screen.getByRole("button", { name: "Dice" }));

    expect(onOpenAuthor).toHaveBeenCalledOnce();
  });
});
