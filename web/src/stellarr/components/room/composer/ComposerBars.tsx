import { Icon } from "@stellarr/icons";
import type { Translator } from "@/i18n";

export interface ComposerReplyBarProps {
  authorName: string;
  preview: string;
  /** The author is a bot, and the answer will call it. */
  callsBot?: boolean;
  onCancel?(): void;
  t: Translator;
}

/** Names whose message is being answered. Sending consumes it; the host clears it. */
export function ComposerReplyBar({ authorName, preview, callsBot = false, onCancel, t }: ComposerReplyBarProps) {
  return (
    <div className="comp-reply">
      <span className="comp-reply-txt">
        {t("composer.replyingTo")} <b>{authorName}</b>
        {preview.length === 0 ? null : <i>{preview}</i>}
      </span>
      {callsBot ? <span className="comp-reply-calls">{t("composer.replyCallsBot")}</span> : null}
      <button
        type="button"
        className="comp-reply-x"
        aria-label={t("composer.cancelReply")}
        title={t("composer.cancelReply")}
        onClick={onCancel}
      >
        <Icon name="x" size={14} />
      </button>
    </div>
  );
}
