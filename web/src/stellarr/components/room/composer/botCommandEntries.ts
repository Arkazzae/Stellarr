import type { MessageKey, Translator } from "@/i18n";
import { readBotValue, type BotValueProblem } from "@/lib/messages/botCommandInput";
import type { BotCommand, BotCommandOption } from "@/ports/botCommands";

import type { CommandArgument, ComposerCommand } from "./commandRegistry";

/*
 * A channel's bot commands as entries of the composer's registry (C.5).
 *
 * They are made from what the instance listed, each time it does, and are
 * drawn after the client's own. Their words are the manifest's, so each entry
 * carries them literally; they have no English name beside the one they have.
 */

const PROBLEM_KEY: Record<BotValueProblem, MessageKey> = {
  control: "composer.command.bot.problem.control",
  long: "composer.command.bot.problem.long",
  integer: "composer.command.bot.problem.integer",
  boolean: "composer.command.bot.problem.boolean",
};

function argumentOf(option: BotCommandOption): CommandArgument {
  return {
    id: option.name,
    // `string` is the field the client already has for words.
    kind: option.type === "string" ? "text" : option.type,
    optional: !option.required,
    label: { literal: option.name },
    hint: { literal: option.description },
    check: (value) => {
      const read = readBotValue(option, value);
      return read.kind === "problem" ? PROBLEM_KEY[read.problem] : undefined;
    },
  };
}

/** The id of a bot's command in the list: one bot may be installed once per server, and names are unique within it. */
export function botCommandId(command: Pick<BotCommand, "installationId" | "name">): string {
  return `bot:${command.installationId}:${command.name}`;
}

export function botEntry(command: BotCommand, t: Translator): ComposerCommand {
  return {
    id: botCommandId(command),
    group: "bots",
    name: { literal: command.name },
    // A manifest's name is ASCII and answers to nothing else.
    alias: command.name,
    label: { literal: `/${command.name}` },
    summary: { literal: command.description },
    detail: { literal: command.description },
    where: { literal: t("composer.command.bot.where", { bot: command.bot.name }) },
    icon: "bot",
    sheet: "row",
    args: command.options.map(argumentOf),
    bot: command,
    available: (context) => (context.sendBot === undefined ? { shown: false } : { shown: true }),
    run: (context, input) => context.sendBot?.(command, input) ?? Promise.resolve(),
  };
}

/** Every command of the list as an entry, in the order the instance gave. */
export function botEntries(commands: readonly BotCommand[], t: Translator): ComposerCommand[] {
  return commands.map((command) => botEntry(command, t));
}
