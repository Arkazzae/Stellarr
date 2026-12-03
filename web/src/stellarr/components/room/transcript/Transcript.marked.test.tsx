import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ConfirmProvider } from "@/components/primitives/ConfirmDialog";
import type { OpenProfile } from "@/components/view-models";

import type { MessageGroupVM } from "./MessageGroup";
import { Transcript } from "./Transcript";

function group(id: string, authorId: string, authorName: string, extra: Partial<MessageGroupVM> = {}): MessageGroupVM {
  return {
    id,
    authorId,
    authorName,
    timestamp: "2026-08-14T10:00:00Z",
    bodies: [{ id, parts: [] }],
    ...extra,
  };
}

function show(groups: MessageGroupVM[], onOpenAuthor: OpenProfile) {
  render(<Transcript sections={[{ day: "Dzisiaj", groups }]} label="Wiadomości" onOpenAuthor={onOpenAuthor} />, {
    wrapper: ConfirmProvider,
  });
}

describe("opening the author of a block from the transcript", () => {
  it("opens the card of a webhook or a bot with the kind and the name the block showed", async () => {
    const user = userEvent.setup();
    const onOpenAuthor = vi.fn();
    show(
      [group("r1", "a-dice", "Dice", { integration: { kind: "bot", invoker: null, command: "rzut" } })],
      onOpenAuthor,
    );

    await user.click(screen.getByRole("button", { name: "Dice" }));

    expect(onOpenAuthor).toHaveBeenCalledExactlyOnceWith("a-dice", expect.any(HTMLElement), {
      kind: "bot",
      name: "Dice",
    });
  });

  it("opens a person's profile, with no integration, for a member's block", async () => {
    const user = userEvent.setup();
    const onOpenAuthor = vi.fn();
    show([group("m1", "user-1", "Maja")], onOpenAuthor);

    await user.click(screen.getByRole("button", { name: "Maja" }));

    expect(onOpenAuthor).toHaveBeenCalledExactlyOnceWith("user-1", expect.any(HTMLElement));
  });
});
