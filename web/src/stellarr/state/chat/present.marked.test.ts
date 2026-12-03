import { describe, expect, it } from "vitest";

import { buildTranscript } from "@/lib/format/format";
import type { Message } from "@/ports";
import { message } from "@/test/messages";

import { createTranscriptPresenter, pinnedRows, presentTranscript, type PresentationContext } from "./present";

const NOW = new Date("2026-01-01T13:00:00Z");
const DICE = { id: "a-dice", displayName: "Dice" };
const REPLY = { kind: "bot", invoker: { id: "u-ada", displayName: "Ada" }, command: "rzut" } as const;

const context = (overrides: Partial<PresentationContext> = {}): PresentationContext => ({
  selfId: "u-ada",
  server: { name: "Orbit", iconUrl: "/orbit.png" },
  faces: new Map(),
  customEmoji: new Map(),
  mentions: new Map(),
  pinnedIds: new Set(),
  reactionsOf: () => [],
  extFallback: "FILE",
  ...overrides,
});

const groups = (messages: Message[], overrides: Partial<PresentationContext> = {}) =>
  presentTranscript(buildTranscript(messages, NOW, "en"), context(overrides)).flatMap((section) => section.groups);

describe("presenting messages that no member wrote", () => {
  it("labels the block and every body with the marker, and a member's with nothing", () => {
    const [bot, member] = groups([
      message("r1", 1, { author: DICE, integration: REPLY }),
      message("m1", 30),
    ]);

    expect(bot?.integration).toEqual(REPLY);
    expect(bot?.bodies[0]?.integration).toEqual(REPLY);
    expect(member?.integration).toBeUndefined();
    expect(member?.bodies[0]?.integration).toBeUndefined();
  });

  it("never makes the block the reader's own, since the author row is nobody's account", () => {
    expect(groups([message("r1", 1, { author: DICE, integration: REPLY })])[0]?.own).toBeUndefined();
  });

  it("marks the reply of the reader's own command, and no other reader's", () => {
    const reply = message("r1", 1, { author: DICE, integration: REPLY });

    expect(groups([reply])[0]?.bodies[0]?.invokedByYou).toBe(true);
    expect(groups([reply], { selfId: "u-bob" })[0]?.bodies[0]?.invokedByYou).toBeUndefined();
    expect(groups([reply], { selfId: undefined })[0]?.bodies[0]?.invokedByYou).toBeUndefined();
  });

  it("does not mark a webhook's post as the reader's to delete, and keeps the invoker's reply from a null invoker", () => {
    const hook = message("w1", 1, { author: DICE, integration: { kind: "webhook", invoker: null, command: null } });
    const orphan = message("r2", 40, { author: DICE, integration: { kind: "bot", invoker: null, command: "rzut" } });

    expect(groups([hook, orphan]).flatMap((group) => group.bodies.map((body) => body.invokedByYou))).toEqual([
      undefined,
      undefined,
    ]);
  });

  it("follows who is signed in when the same message is presented again", () => {
    const present = createTranscriptPresenter();
    const transcript = buildTranscript([message("r1", 1, { author: DICE, integration: REPLY })], NOW, "en");

    const before = present(transcript, context({ selfId: "u-bob" }));
    const after = present(transcript, context({ selfId: "u-ada" }));

    expect(before[0]?.groups[0]?.bodies[0]?.invokedByYou).toBeUndefined();
    expect(after[0]?.groups[0]?.bodies[0]?.invokedByYou).toBe(true);
  });

  it("shows the label on a pinned row too", () => {
    const rows = pinnedRows(
      [
        message("r1", 1, { author: DICE, integration: REPLY, pinnedAt: "2026-01-01T12:05:00Z" }),
        message("m1", 2, { pinnedAt: "2026-01-01T12:06:00Z" }),
      ],
      "en",
      "Orbit",
    );

    expect(rows[0]?.integration).toBe("bot");
    expect(rows[1]).not.toHaveProperty("integration");
  });
});
