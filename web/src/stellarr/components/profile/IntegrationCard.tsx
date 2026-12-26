import { Icon } from "@stellarr/icons";
import { Button } from "@stellarr/ui";
import { AnchoredCard } from "@/components/primitives/AnchoredCard";
import { Avatar } from "@/components/primitives/Avatar";
import { safeHttpUrl } from "@/lib/format/safeUrl";
import type { IntegrationCard as IntegrationCardData } from "@/ports";
import { useLanguage } from "@/state/hooks";

export interface IntegrationCardProps {
  /** The control the card hangs off: the name that was pressed. */
  anchor: HTMLElement;
  autoFocus?: boolean;
  onClose: () => void;
  /** The author row: its colour is the one the name had in the transcript. */
  id: string;
  /** What the message already said, which stands until the server's answer comes and when it does not. */
  kind: "webhook" | "bot";
  name: string;
  /** The card as the server gave it; null while it is asked and when it refused. */
  card: IntegrationCardData | null;
  /** Whether the answer is on its way, came, or did not. */
  state: "loading" | "ready" | "failed";
  /** Opens the private conversation with the bot. The button is there when the card says it may be written to. */
  onWrite: () => void;
}

/**
 * The card behind the name of a webhook or a bot.
 *
 * It is not a profile: an integration is nobody's account, so it has no
 * picture to upload, no roster entry and nobody to befriend. It says what the
 * message labelled it as, and for a bot how it is called, whether it reads what
 * was said before, which catalog entry it is and who runs it, since what it is
 * given goes to the operator. A bot that answers in private is written to from
 * here.
 */
export function IntegrationCard({
  anchor,
  autoFocus = true,
  onClose,
  id,
  kind,
  name,
  card,
  state,
  onWrite,
}: IntegrationCardProps) {
  const { t } = useLanguage();
  // The server's name is the current one; the message's is what was shown.
  const shownName = card?.name ?? name;
  const operatorUrl = card?.operator === null || card === null ? undefined : safeHttpUrl(card.operator.url);

  return (
    <AnchoredCard
      anchor={anchor}
      onClose={onClose}
      label={t("integration.card.label", { name: shownName })}
      className="mini-profile"
      autoFocus={autoFocus}
    >
      <div className="mp-id integration-card-head">
        <Avatar id={id} displayName={shownName} size="xl" />
        <h2 className="mp-name">{shownName}</h2>
        <p className="mp-tag">
          <span className="msg-tag">{t(`integration.tag.${kind}`)}</span>
        </p>
      </div>

      <p className="mp-status">
        {kind === "webhook"
          ? t("integration.card.noteWebhook")
          : t(card?.mentions || card?.direct ? "integration.card.noteCalledBot" : "integration.card.noteBot")}
      </p>

      {state === "loading" ? <p className="mp-status">{t("common.loading")}</p> : null}
      {state === "failed" ? (
        <p className="mp-status" role="alert">
          {t("integration.card.failed")}
        </p>
      ) : null}
      {card !== null && !card.active ? <p className="mp-status">{t("integration.card.inactive")}</p> : null}

      {card !== null && card.active && card.mentions && card.slug !== null ? (
        <p className="mp-status">{t("integration.card.mentions", { id: card.slug })}</p>
      ) : null}
      {card !== null && card.active && card.readsHistory ? (
        <p className="mp-status">{t("integration.readsHistory")}</p>
      ) : null}

      {kind === "bot" && card !== null && (card.slug !== null || card.operator !== null) ? (
        <div className="mp-facts">
          {card.slug === null ? null : (
            <section className="mp-fact">
              <h3 className="mp-cap">{t("integration.card.slug")}</h3>
              <p className="mp-line">{card.slug}</p>
            </section>
          )}
          {card.operator === null ? null : (
            <section className="mp-fact">
              <h3 className="mp-cap">{t("integration.card.operator")}</h3>
              <p className="mp-line">{card.operator.name}</p>
              <p className="mp-line">
                {operatorUrl === undefined ? (
                  card.operator.url
                ) : (
                  <a href={operatorUrl} target="_blank" rel="noopener noreferrer">
                    {operatorUrl}
                  </a>
                )}
              </p>
            </section>
          )}
        </div>
      ) : null}
      {card?.direct ? (
        <div className="integration-card-write">
          <Button type="button" variant="secondary" size="sm" onClick={onWrite}>
            <Icon name="thread" size={15} />
            {t("integration.card.write")}
          </Button>
        </div>
      ) : (
        <div className="integration-card-end" />
      )}
    </AnchoredCard>
  );
}
