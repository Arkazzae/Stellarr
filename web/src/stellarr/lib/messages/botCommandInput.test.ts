import { describe, expect, it } from "vitest";

import type { BotCommandOption } from "@/ports/botCommands";

import { BOT_STRING_BYTES, botArguments, namedOption, readBotValue, typedBotCommand } from "./botCommandInput";

const option = (name: string, type: BotCommandOption["type"], required = false): BotCommandOption => ({
  name,
  description: `The ${name}`,
  type,
  required,
});

describe("a string option", () => {
  const dice = option("dice", "string", true);

  it("is trimmed of Unicode white space at both ends and keeps what is inside", () => {
    expect(readBotValue(dice, "  2d6 　")).toEqual({ kind: "value", value: "2d6" });
    expect(readBotValue(dice, "2d6 + 1")).toEqual({ kind: "value", value: "2d6 + 1" });
  });

  it("counts a value that is empty after trimming as left out", () => {
    expect(readBotValue(dice, "")).toEqual({ kind: "omitted" });
    expect(readBotValue(dice, " \t  ")).toEqual({ kind: "omitted" });
  });

  it("refuses a control character, a new line included", () => {
    expect(readBotValue(dice, "a\u0007b")).toEqual({ kind: "problem", problem: "control" });
    expect(readBotValue(dice, "a\nb")).toEqual({ kind: "problem", problem: "control" });
    expect(readBotValue(dice, "a\u0085b")).toEqual({ kind: "problem", problem: "control" });
    expect(readBotValue(dice, "a\u007fb")).toEqual({ kind: "problem", problem: "control" });
  });

  it("lets directional characters through as typed", () => {
    expect(readBotValue(dice, "a‮b")).toEqual({ kind: "value", value: "a‮b" });
  });

  it("is held to 512 bytes of UTF-8, not 512 characters", () => {
    expect(readBotValue(dice, "a".repeat(BOT_STRING_BYTES))).toMatchObject({ kind: "value" });
    expect(readBotValue(dice, "a".repeat(BOT_STRING_BYTES + 1))).toEqual({ kind: "problem", problem: "long" });
    // 256 two-byte letters fit, and one more does not.
    expect(readBotValue(dice, "ł".repeat(256))).toMatchObject({ kind: "value" });
    expect(readBotValue(dice, "ł".repeat(257))).toEqual({ kind: "problem", problem: "long" });
  });
});

describe("an integer option", () => {
  const count = option("count", "integer");

  it("reads a whole number as a number", () => {
    expect(readBotValue(count, " 12 ")).toEqual({ kind: "value", value: 12 });
    expect(readBotValue(count, "-3")).toEqual({ kind: "value", value: -3 });
    expect(readBotValue(count, "007")).toEqual({ kind: "value", value: 7 });
    expect(Object.is((readBotValue(count, "-0") as { value: number }).value, 0)).toBe(true);
  });

  it("refuses anything that is not a safe integer", () => {
    for (const typed of ["1.5", "1e3", "12abc", "+4", "0x10", "9007199254740992", "--1"]) {
      expect(readBotValue(count, typed), typed).toEqual({ kind: "problem", problem: "integer" });
    }
    expect(readBotValue(count, "9007199254740991")).toEqual({ kind: "value", value: 9007199254740991 });
  });

  it("counts an empty field as left out", () => {
    expect(readBotValue(count, "  ")).toEqual({ kind: "omitted" });
  });
});

describe("a boolean option", () => {
  const loud = option("loud", "boolean");

  it("is typed as true or false, in every language", () => {
    expect(readBotValue(loud, "true")).toEqual({ kind: "value", value: true });
    expect(readBotValue(loud, " false ")).toEqual({ kind: "value", value: false });
  });

  it("refuses everything else, the words of other languages included", () => {
    for (const typed of ["True", "FALSE", "yes", "tak", "ja", "nein", "1", "0"]) {
      expect(readBotValue(loud, typed), typed).toEqual({ kind: "problem", problem: "boolean" });
    }
  });
});

describe("the arguments of a command", () => {
  const command = {
    options: [option("dice", "string", true), option("times", "integer"), option("loud", "boolean")],
  };
  const typing = (values: Record<string, string>) => (name: string) => values[name] ?? "";

  it("holds each option that was given, by name, and leaves the others out", () => {
    expect(botArguments(command, typing({ dice: " 2d6 ", times: "3" }))).toEqual({
      ok: true,
      args: { dice: "2d6", times: 3 },
    });
  });

  it("stops at a required option that was left empty", () => {
    expect(botArguments(command, typing({ dice: "  ", times: "3" }))).toEqual({
      ok: false,
      option: "dice",
      problem: "missing",
    });
  });

  it("stops at the first option that is refused", () => {
    expect(botArguments(command, typing({ dice: "2d6", times: "x", loud: "maybe" }))).toEqual({
      ok: false,
      option: "times",
      problem: "integer",
    });
  });

  it("names the command as it was typed, in the manifest's order", () => {
    expect(typedBotCommand({ name: "rzut", options: command.options }, typing({ times: "3", dice: " 2d6 " }))).toBe(
      "/rzut 2d6 3",
    );
    expect(typedBotCommand({ name: "ping", options: [] }, typing({}))).toBe("/ping");
  });
});

describe("the option a refused request names", () => {
  const options = [option("dice", "string"), option("times", "integer")];

  it("is found however the instance spells the field", () => {
    expect(namedOption(["dice"], options)?.name).toBe("dice");
    expect(namedOption(["args.times"], options)?.name).toBe("times");
    expect(namedOption(["Args[times]"], options)?.name).toBe("times");
    expect(namedOption(["$.args.dice"], options)?.name).toBe("dice");
  });

  it("is nothing when no option is named", () => {
    expect(namedOption(["requestId"], options)).toBeUndefined();
    expect(namedOption([], options)).toBeUndefined();
  });
});
