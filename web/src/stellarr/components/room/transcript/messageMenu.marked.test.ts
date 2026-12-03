import { describe, expect, it, vi } from "vitest";

import { messageMenuEntries, type MessageMenuInput } from "./messageMenu";

function ids(overrides: Partial<MessageMenuInput>): string[] {
  return messageMenuEntries({
    messageId: "m1",
    parts: [{ kind: "text", nodes: [{ kind: "text", text: "2d6 = 7" }] }],
    pinned: false,
    pointed: { part: 0, media: null },
    own: false,
    canModerate: false,
    developerMode: false,
    onAction: vi.fn(),
    confirm: vi.fn(),
    t: (key: string) => key,
    ...overrides,
  } as MessageMenuInput).flatMap((entry) => (typeof entry === "object" ? [entry.id] : []));
}

describe("the right-click menu of a message that no member wrote", () => {
  it("never offers edit, even when the block reads as the reader's own", () => {
    expect(ids({ marked: true, own: true })).not.toContain("edit");
    expect(ids({ own: true })).toContain("edit");
  });

  it("offers delete to a reader with manageMessages", () => {
    expect(ids({ marked: true, canModerate: true })).toContain("delete");
  });

  it("offers delete to the member whose command a bot answered, and to nobody else", () => {
    expect(ids({ marked: true, invokedByYou: true })).toContain("delete");
    expect(ids({ marked: true })).not.toContain("delete");
    // Being the invoker means nothing on a message that is not marked.
    expect(ids({ invokedByYou: true })).not.toContain("delete");
  });

  it("keeps reply and thread, and the pin for a moderator", () => {
    expect(ids({ marked: true })).toEqual(expect.arrayContaining(["reply", "thread"]));
    expect(ids({ marked: true })).not.toContain("pin");
    expect(ids({ marked: true, canModerate: true })).toContain("pin");
  });
});
