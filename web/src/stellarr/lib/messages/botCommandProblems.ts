/*
 * What a refused invocation says to the person who gave the command. The
 * refusal stays at the composer and the command stays in it, so each of these
 * is a sentence for that place: what happened and what to do, with the wait
 * when the instance gave one.
 */

import type { Translator } from "@/i18n";
import { namedOption } from "@/lib/messages/botCommandInput";
import { BotCommandRefusedError, type BotCommand } from "@/ports/botCommands";

export interface BotRefusalText {
  text: string;
  /** The option the instance named, to put the focus on. */
  option?: string;
}

/** The sentence for a failed invocation; any failure that is not a refusal is "could not be sent". */
export function describeBotRefusal(
  error: unknown,
  command: Pick<BotCommand, "options">,
  t: Translator,
): BotRefusalText {
  if (!(error instanceof BotCommandRefusedError)) return { text: t("composer.command.bot.refused.failed") };
  const { refusal } = error;
  switch (refusal.reason) {
    case "unavailable":
      return { text: t("composer.command.bot.refused.unavailable") };
    case "wait": {
      const { seconds, cause } = refusal;
      // The four 429s are told apart by the code the instance names; without
      // one, no more than the wait is known.
      if (seconds === null) return { text: t("composer.command.bot.refused.waitSoon") };
      return {
        text: t(
          cause === "slow-mode"
            ? "composer.command.bot.refused.slowMode"
            : cause === "pending"
              ? "composer.command.bot.refused.pending"
              : cause === "rate"
                ? "composer.command.bot.refused.rate"
                : cause === "saturated"
                  ? "composer.command.bot.refused.saturated"
                  : "composer.command.bot.refused.wait",
          { seconds },
        ),
      };
    }
    case "option": {
      const option = namedOption(refusal.fields, command.options);
      return option === undefined
        ? { text: t("composer.command.bot.refused.values") }
        : { text: t("composer.command.bot.refused.option", { option: option.name }), option: option.name };
    }
    case "reused":
      return { text: t("composer.command.bot.refused.reused") };
    case "gone":
      return { text: t("composer.command.bot.refused.gone") };
  }
}
