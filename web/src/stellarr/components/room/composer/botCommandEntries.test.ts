import { describe, expect, it, vi } from "vitest";

import { translateMessage, type Translator } from "@/i18n";
import { botCommand } from "@/test/botCommands";

import { botCommandId, botEntries, botEntry } from "./botCommandEntries";
import {
  COMMAND_GROUPS,
  argumentProblems,
  argumentsComplete,
  commandText,
  type CommandContext,
  type CommandInput,
} from "./commandRegistry";

const t: Translator = (key, values) => translateMessage("en", key, values);

const MANY = botCommand({
  options: [
    { name: "dice", description: "Dice expression", type: "string", required: true },
    { name: "times", description: "How many times", type: "integer", required: false },
    { name: "loud", description: "Shout it", type: "boolean", required: false },
  ],
});

const typing = (values: Record<string, string>): CommandInput => ({
  text: (id) => values[id] ?? "",
  person: () => undefined,
});

describe("the registry's group of bot commands", () => {
  it("comes fourth, after add, message and server", () => {
    expect(COMMAND_GROUPS.map((group) => group.id)).toEqual(["add", "message", "server", "bots"]);
  });
});

describe("a bot's command as an entry", () => {
  const entry = botEntry(MANY, t);

  it("is in the bots' group, with an id of its own made from the installation and the name", () => {
    expect(entry.group).toBe("bots");
    expect(entry.id).toBe("bot:n4:rzut");
    expect(botCommandId(MANY)).toBe(entry.id);
    expect(botCommandId({ installationId: "n5", name: "rzut" })).not.toBe(entry.id);
  });

  it("carries the manifest's literal text, and answers to no English name beside its own", () => {
    expect(commandText(t, entry.name)).toBe("rzut");
    expect(entry.alias).toBe("rzut");
    expect(commandText(t, entry.summary)).toBe("Roll dice, for example 2d6.");
    expect(commandText(t, entry.detail)).toBe("Roll dice, for example 2d6.");
    expect(entry.example).toBeUndefined();
    expect(commandText(t, entry.where)).toContain("Dice");
  });

  it("does not translate the manifest's words, a message key among them", () => {
    const odd = botEntry(botCommand({ description: "composer.command.ban.summary", name: "x", options: [] }), t);

    expect(commandText(t, odd.summary)).toBe("composer.command.ban.summary");
  });

  it("has one field for each option, in the manifest's order, with its name and description", () => {
    expect(entry.args.map((arg) => [arg.id, commandText(t, arg.label), commandText(t, arg.hint), arg.optional])).toEqual([
      ["dice", "dice", "Dice expression", false],
      ["times", "times", "How many times", true],
      ["loud", "loud", "Shout it", true],
    ]);
  });

  it("uses the text kind for a string and its own kind for an integer and a boolean", () => {
    expect(entry.args.map((arg) => arg.kind)).toEqual(["text", "integer", "boolean"]);
  });

  it("is shown only where the composer can give a command", () => {
    const context = (sendBot?: CommandContext["sendBot"]) => ({ sendBot }) as CommandContext;

    expect(entry.available(context())).toEqual({ shown: false });
    expect(entry.available(context(vi.fn()))).toEqual({ shown: true });
  });

  it("runs by giving the command and what was typed, and waits for the answer", async () => {
    const sendBot = vi.fn(async () => {});
    const input = typing({ dice: "2d6" });

    await entry.run({ sendBot } as unknown as CommandContext, input);

    expect(sendBot).toHaveBeenCalledExactlyOnceWith(MANY, input);
  });

  it("is one entry for each command of the list, in the order the instance gave", () => {
    const entries = botEntries([MANY, botCommand({ installationId: "n5", name: "status", options: [] })], t);

    expect(entries.map((item) => item.id)).toEqual(["bot:n4:rzut", "bot:n5:status"]);
  });
});

describe("what a bot's command takes", () => {
  const entry = botEntry(MANY, t);
  const problems = (values: Record<string, string>) => argumentProblems(entry, typing(values), {});

  it("is complete once every required option has a value, white space alone being none", () => {
    expect(argumentsComplete(entry, typing({}))).toBe(false);
    expect(argumentsComplete(entry, typing({ dice: "  \t " }))).toBe(false);
    expect(argumentsComplete(entry, typing({ dice: "2d6" }))).toBe(true);
  });

  it("has no complaint about values that are right, or left empty when optional", () => {
    expect(problems({ dice: "2d6", times: "3", loud: "false" })).toEqual({});
    expect(problems({ dice: "2d6", times: "  ", loud: "" })).toEqual({});
  });

  it("refuses a control character in a string", () => {
    expect(problems({ dice: "a\u0000b" })).toEqual({ dice: "composer.command.bot.problem.control" });
  });

  it("refuses a value of more than 512 bytes", () => {
    expect(problems({ dice: "x".repeat(513) })).toEqual({ dice: "composer.command.bot.problem.long" });
  });

  it("refuses an integer that is not a whole number, and a boolean that is not true or false", () => {
    expect(problems({ dice: "2d6", times: "2.5", loud: "yes" })).toEqual({
      times: "composer.command.bot.problem.integer",
      loud: "composer.command.bot.problem.boolean",
    });
  });
});
