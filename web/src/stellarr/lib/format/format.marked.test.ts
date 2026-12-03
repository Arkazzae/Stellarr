import { describe, expect, it } from "vitest";

import { message } from "@/test/messages";

import { buildTranscript } from "./format";

const NOW = new Date("2026-01-01T13:00:00Z");
const DICE = { id: "a-dice", displayName: "Dice" };
const bot = (invokerId: string | null, command: string | null) =>
  ({
    kind: "bot",
    invoker: invokerId === null ? null : { id: invokerId, displayName: invokerId },
    command,
  }) as const;
const groups = (messages: ReturnType<typeof message>[]) =>
  buildTranscript(messages, NOW, "en").flatMap((section) => section.groups);

describe("grouping of messages that no member wrote", () => {
  it("gives two bot replies of one author row with different invokers a block each", () => {
    const blocks = groups([
      message("r1", 1, { author: DICE, integration: bot("u-ada", "rzut") }),
      message("r2", 2, { author: DICE, integration: bot("u-bob", "rzut") }),
    ]);
    expect(blocks.map((block) => block.messages.map((m) => m.id))).toEqual([["r1"], ["r2"]]);
  });

  it("gives two bot replies with different commands, and two with no invoker, a block each", () => {
    expect(
      groups([
        message("r1", 1, { author: DICE, integration: bot("u-ada", "rzut") }),
        message("r2", 2, { author: DICE, integration: bot("u-ada", "status") }),
      ]),
    ).toHaveLength(2);
    expect(
      groups([
        message("r3", 1, { author: DICE, integration: bot(null, "rzut") }),
        message("r4", 2, { author: DICE, integration: bot(null, "rzut") }),
      ]),
    ).toHaveLength(2);
  });

  it("still groups a webhook's posts as a member's are, and never with a member's message", () => {
    const hook = {
      author: { id: "a-ci", displayName: "CI" },
      integration: { kind: "webhook", invoker: null, command: null },
    } as const;
    expect(groups([message("w1", 1, hook), message("w2", 2, hook)])).toHaveLength(1);
    expect(groups([message("w3", 1, hook), message("w4", 2, { author: hook.author, integration: null })])).toHaveLength(2);
  });
});
