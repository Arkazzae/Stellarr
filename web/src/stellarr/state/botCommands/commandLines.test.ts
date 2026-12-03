import { describe, expect, it } from "vitest";

import type { TranscriptSectionVM } from "@/components/room/transcript/transcriptRows";
import { formatDay } from "@/lib/format/format";

import { commandGroup, withCommandLines } from "./commandLines";
import type { Invocation } from "./invocations";

const NOW = new Date("2026-12-03T12:00:00Z");

const line = (overrides: Partial<Invocation> = {}): Invocation => ({
  id: "q9",
  channelId: "c1",
  installationId: "n4",
  name: "rzut",
  typed: "/rzut 2d6",
  bot: { name: "Dice", slug: "dice", authorId: "a-dice" },
  values: { dice: "2d6" },
  startedAt: NOW.toISOString(),
  expiresAt: "2026-12-03T12:00:15Z",
  phase: { kind: "pending" },
  putBack: false,
  ...overrides,
});

const today = formatDay(NOW.toISOString(), NOW, "en");
const earlier: TranscriptSectionVM = {
  day: formatDay("2026-12-01T12:00:00Z", NOW, "en"),
  groups: [{ id: "m1", authorId: "u1", authorName: "Ada", timestamp: "2026-12-01T12:00:00Z", bodies: [] }],
};

describe("a command as a row of the transcript", () => {
  it("is a notice from the bot with the command as typed and the bot's name", () => {
    expect(commandGroup(line())).toMatchObject({
      id: "command-q9",
      authorName: "Dice",
      bodies: [],
      notice: { kind: "command", id: "q9", command: "/rzut 2d6", bot: "Dice", phase: "pending", reason: null },
    });
  });

  it("carries the bot's reason for a decline, as literal text, and nothing for the other ends", () => {
    expect(commandGroup(line({ phase: { kind: "declined", reason: "No ‮" } })).notice).toMatchObject({
      phase: "declined",
      reason: "No ‮",
    });
    expect(commandGroup(line({ phase: { kind: "timeout" } })).notice).toMatchObject({ phase: "timeout", reason: null });
  });
});

describe("the channel's sections with the reader's commands", () => {
  it("are as they were when there is no command in this channel", () => {
    const sections = [earlier];

    expect(withCommandLines(sections, [], "c1", NOW, "en")).toBe(sections);
    expect(withCommandLines(sections, [line({ channelId: "c2" })], "c1", NOW, "en")).toBe(sections);
  });

  it("have the lines in a section of today, made when the channel has none", () => {
    const result = withCommandLines([earlier], [line()], "c1", NOW, "en");

    expect(result.map((section) => section.day)).toEqual([earlier.day, today]);
    expect(result[1]?.groups.map((group) => group.id)).toEqual(["command-q9"]);
  });

  it("put the lines under today's last message, in its section, in the order they were given", () => {
    const todays: TranscriptSectionVM = { day: today, groups: [{ ...earlier.groups[0]!, id: "m2" }] };

    const result = withCommandLines(
      [earlier, todays],
      [line(), line({ id: "q10", typed: "/rzut 1d4" })],
      "c1",
      NOW,
      "en",
    );

    expect(result).toHaveLength(2);
    expect(result[1]?.groups.map((group) => group.id)).toEqual(["m2", "command-q9", "command-q10"]);
  });

  it("are a section of their own in an empty channel", () => {
    expect(withCommandLines([], [line()], "c1", NOW, "en")).toEqual([
      { day: today, groups: [expect.objectContaining({ id: "command-q9" })] },
    ]);
  });
});
