import { Icon } from "@stellarr/icons";
import type { Translator } from "@/i18n";

import css from "./CommandNotice.module.css";
import { isolatedMessage } from "./isolatedText";
import type { CommandNoticeData } from "./MessageGroup";

export interface CommandNoticeProps {
  notice: CommandNoticeData;
  /** Dismisses a notice; a line that is still pending cannot be. */
  onDismiss(): void;
  t: Translator;
}

/**
 * A command this reader gave, in the channel and for nobody else (C.4): the
 * line that says the bot has it, and what it turned into when it ended without
 * an answer. The words of the bot (its name, the command typed, the reason for
 * a decline) are literal text and are drawn in a run of their own, isolated
 * for direction.
 */
export function CommandNotice({ notice, onDismiss, t }: CommandNoticeProps) {
  const values = { bot: notice.bot, command: notice.command };
  const pending = notice.phase === "pending";
  const key =
    notice.phase === "pending"
      ? "integration.command.pending"
      : notice.phase === "declined"
        ? "integration.command.declined"
        : notice.phase === "timeout"
          ? "integration.command.timeout"
          : "integration.command.invalid";
  return (
    <div
      className={pending ? `${css.notice} ${css.pending}` : css.notice}
      role={pending ? "status" : "note"}
      aria-busy={pending ? true : undefined}
    >
      <span className={css.icon} aria-hidden="true">
        <Icon name="bot" size={16} />
      </span>
      <div className={css.body}>
        <p className={css.text}>{isolatedMessage(t, key, values)}</p>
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
