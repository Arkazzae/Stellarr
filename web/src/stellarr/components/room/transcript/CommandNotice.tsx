import { Icon } from "@stellarr/icons";
import type { MessageKey, Translator } from "@/i18n";

import css from "./CommandNotice.module.css";
import { isolatedMessage } from "./isolatedText";
import type { CommandNoticeData } from "./MessageGroup";

export interface CommandNoticeProps {
  notice: CommandNoticeData;
  /** Dismisses a notice; a line that is still pending cannot be. */
  onDismiss(): void;
  t: Translator;
}

type Phase = CommandNoticeData["phase"];

/** What each phase of a command says. One for a bot that is not there is refused before it is a line. */
const COMMAND_TEXT: Record<Phase, MessageKey> = {
  pending: "integration.command.pending",
  declined: "integration.command.declined",
  timeout: "integration.command.timeout",
  invalid: "integration.command.invalid",
  unavailable: "integration.call.unavailable",
};

/** What each end of a message that called a bot says; until then the bot is among those who write. */
const CALL_TEXT: Record<Exclude<Phase, "pending">, MessageKey> = {
  declined: "integration.call.declined",
  timeout: "integration.call.timeout",
  invalid: "integration.call.invalid",
  unavailable: "integration.call.unavailable",
};

function textOf({ command, phase }: CommandNoticeData): MessageKey {
  return command === null && phase !== "pending" ? CALL_TEXT[phase] : COMMAND_TEXT[phase];
}

/**
 * A command this reader gave, in the channel and for nobody else (C.4): the
 * line that says the bot has it, and what it turned into when it ended without
 * an answer. A message that called a bot has the same notice, under it. The
 * words of the bot (its name, the command typed, the reason for a decline) are
 * literal text and are drawn in a run of their own, isolated for direction.
 */
export function CommandNotice({ notice, onDismiss, t }: CommandNoticeProps) {
  const values = {
    bot: notice.bot ?? t("integration.call.someBot"),
    ...(notice.command === null ? {} : { command: notice.command }),
  };
  const pending = notice.phase === "pending";
  return (
    <div
      className={[css.notice, pending && css.pending, notice.command === null && css.atMessage].filter(Boolean).join(" ")}
      role={pending ? "status" : "note"}
      aria-busy={pending ? true : undefined}
    >
      <span className={css.icon} aria-hidden="true">
        <Icon name="bot" size={16} />
      </span>
      <div className={css.body}>
        <p className={css.text}>{isolatedMessage(t, textOf(notice), values)}</p>
        {notice.phase === "declined" && notice.reason !== null ? (
          <p className={css.reason}>{isolatedMessage(t, "integration.command.declinedWith", { reason: notice.reason })}</p>
        ) : null}
        <p className={css.private}>{t("integration.command.private")}</p>
      </div>
      {pending ? null : (
        <button type="button" className={css.dismiss} onClick={onDismiss}>
          {t("integration.command.dismiss")}
        </button>
      )}
    </div>
  );
}
