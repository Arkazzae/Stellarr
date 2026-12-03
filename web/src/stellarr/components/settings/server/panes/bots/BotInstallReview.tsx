import { useState, type ReactNode } from "react";

import { Button } from "@stellarr/ui";
import { SettingsSection } from "@/components/settings/SettingsSection";
import type { BotApp } from "@/ports";
import { useLanguage } from "@/state/hooks";

import { ChannelPicker } from "./ChannelPicker";
import { CommandList, PartyLine, isolate, sameParty } from "./botText";

export function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="sec-row">
      <span className="sec-copy">
        <b>{label}</b>
        <small>{children}</small>
      </span>
    </div>
  );
}

export interface BotInstallReviewProps {
  app: BotApp;
  /** The server's text channels. */
  channels: readonly { id: string; name: string }[];
  busy: boolean;
  /** Installs for these channels, at least one. */
  onInstall: (channelIds: string[]) => void;
  onCancel: () => void;
}

/**
 * What the owner reads before anything is sent: who wrote the bot and who runs
 * it, what a member's command sends to whoever runs it, who sees the reply,
 * and which channels it may answer in. The channels start unchosen and at
 * least one is needed.
 */
export function BotInstallReview({ app, channels, busy, onInstall, onCancel }: BotInstallReviewProps) {
  const { t } = useLanguage();
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const same = sameParty(app.author, app.operator);

  return (
    <>
      <SettingsSection title={t("srv.bots.review.title", { name: isolate(app.name) })} bodyClassName="sec-list ss-list">
        <p className="acc-security-item acc-security-empty">
          <bdi>{app.description}</bdi>
        </p>
        {same ? (
          <Fact label={t("srv.bots.review.madeAndRunBy")}>
            <PartyLine party={app.author} />
          </Fact>
        ) : (
          <>
            <Fact label={t("srv.bots.review.madeBy")}>
              <PartyLine party={app.author} />
            </Fact>
            <Fact label={t("srv.bots.review.runBy")}>
              <PartyLine party={app.operator} />
            </Fact>
            <p className="acc-security-item acc-security-empty" role="note">
              {t("srv.bots.review.differs", { operator: isolate(app.operator.name) })}
            </p>
          </>
        )}
        <Fact label={t("srv.bots.review.version")}>{app.version}</Fact>
      </SettingsSection>

      <SettingsSection title={t("srv.bots.commands")}>
        <CommandList commands={app.commands} t={t} />
      </SettingsSection>

      <SettingsSection title={t("srv.bots.review.sendsTitle")}>
        <p className="set-note">{t("srv.bots.review.sends", { operator: isolate(app.operator.name) })}</p>
        <p className="set-note">{t("srv.bots.review.sendsNot")}</p>
        <p className="set-note">{t("srv.bots.review.reply")}</p>
      </SettingsSection>

      <SettingsSection title={t("srv.bots.channels")}>
        <p className="set-note">{t("srv.bots.review.channelsHelp")}</p>
        <ChannelPicker channels={channels} selected={selected} onChange={setSelected} disabled={busy} />
        <div className="sec-row ss-foot">
          <span className="ss-foot-note" />
          <Button type="button" variant="secondary" size="sm" disabled={busy} onClick={onCancel}>
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy || selected.size === 0}
            onClick={() => onInstall(channels.filter((channel) => selected.has(channel.id)).map((channel) => channel.id))}
          >
            {t("srv.bots.install")}
          </Button>
        </div>
      </SettingsSection>
    </>
  );
}
