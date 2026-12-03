/*
 * What a person typed into an option of a bot's command, read as the instance
 * will read it (section 2 of the bot contract, *String values*, and C.5):
 * trimmed, refused for a control character, an empty value counted as left out,
 * and a number or a `true` or `false` held to what its type says. The client
 * checks before it sends so a mistake is said at the field; the instance
 * checks again.
 */

import type { BotArgument, BotCommand, BotCommandOption } from "@/ports/botCommands";

/** The longest a `string` value is, in UTF-8 bytes. */
export const BOT_STRING_BYTES = 512;

export type BotValueProblem = "control" | "long" | "integer" | "boolean";

export type BotValue =
  /** Nothing was given: an optional option is left out, a required one blocks the command. */
  | { kind: "omitted" }
  | { kind: "value"; value: BotArgument }
  | { kind: "problem"; problem: BotValueProblem };

// The whitespace of Unicode, as a message is trimmed of it.
const EDGE_SPACE = /^\p{White_Space}+|\p{White_Space}+$/gu;
// U+0000 to U+001F and U+007F to U+009F.
const CONTROL = /[\u0000-\u001F\u007F-\u009F]/;
const WHOLE_NUMBER = /^-?\d+$/;

/** The words a bot command's `boolean` is typed as, in every language. */
export const BOT_BOOLEAN_WORDS = ["true", "false"] as const;

const encoder = new TextEncoder();

/** Reads what was typed into one option. */
export function readBotValue(option: Pick<BotCommandOption, "type">, typed: string): BotValue {
  const text = typed.replace(EDGE_SPACE, "");
  if (text === "") return { kind: "omitted" };
  if (CONTROL.test(text)) return { kind: "problem", problem: "control" };
  switch (option.type) {
    case "string":
      return encoder.encode(text).length > BOT_STRING_BYTES
        ? { kind: "problem", problem: "long" }
        : { kind: "value", value: text };
    case "integer": {
      const number = Number(text);
      return WHOLE_NUMBER.test(text) && Number.isSafeInteger(number)
        ? // "-0" is the number 0 and JSON has one zero.
          { kind: "value", value: number === 0 ? 0 : number }
        : { kind: "problem", problem: "integer" };
    }
    case "boolean":
      return text === "true" || text === "false"
        ? { kind: "value", value: text === "true" }
        : { kind: "problem", problem: "boolean" };
  }
}

export type BotArguments =
  | { ok: true; args: Record<string, BotArgument> }
  /** Why the command cannot be sent yet, for the first option that has a reason. */
  | { ok: false; option: string; problem: BotValueProblem | "missing" };

/**
 * The arguments of a command from what was typed, by option name, in the
 * manifest's order. Options left empty are absent; a required one left empty
 * or any that is refused stops the command.
 */
export function botArguments(
  command: Pick<BotCommand, "options">,
  typed: (option: string) => string,
): BotArguments {
  const args: Record<string, BotArgument> = {};
  for (const option of command.options) {
    const value = readBotValue(option, typed(option.name));
    if (value.kind === "problem") return { ok: false, option: option.name, problem: value.problem };
    if (value.kind === "omitted") {
      if (option.required) return { ok: false, option: option.name, problem: "missing" };
      continue;
    }
    args[option.name] = value.value;
  }
  return { ok: true, args };
}

/**
 * The command as it was typed, for the line that says it is being worked on:
 * the slash and the name, then each option that was given, in order.
 */
export function typedBotCommand(
  command: Pick<BotCommand, "name" | "options">,
  typed: (option: string) => string,
): string {
  const parts = [`/${command.name}`];
  for (const option of command.options) {
    const text = typed(option.name).replace(EDGE_SPACE, "");
    if (text !== "") parts.push(text);
  }
  return parts.join(" ");
}

/** Which of an option list a 400's field names refer to, by the way the instance spells them. */
export function namedOption(
  fields: readonly string[],
  options: readonly BotCommandOption[],
): BotCommandOption | undefined {
  for (const field of fields) {
    const segments = field.split(/[.[\]/]+/).filter((segment) => segment !== "");
    for (const option of options) {
      if (segments.some((segment) => segment.toLowerCase() === option.name)) return option;
    }
  }
  return undefined;
}
