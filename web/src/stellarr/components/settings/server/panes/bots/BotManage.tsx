import { useState } from "react";

import { Button } from "@stellarr/ui";
import { formatShortDate } from "@/components/settings/paneFormat";
import { SettingsSection } from "@/components/settings/SettingsSection";
import type { BotAcceptance, BotEntry } from "@/ports";
import { useLanguage } from "@/state/hooks";

import { Fact } from "./BotInstallReview";
import { ChannelPicker } from "./ChannelPicker";
import { PartyLine, STATE_EXPLANATION, connection, describeChange, isolate, sameParty } from "./botText";

type Installed = BotEntry & { installation: NonNullable<BotEntry["installation"]> };

export interface BotManageProps {
  entry: Installed;
  channels: readonly { id: string; name: string }[];
  busy: boolean;
  /** Replaces the channels; none is allowed. */
  onChannels: (channelIds: string[]) => void;
  /** Accepts exactly what was shown: the revision, the operator, or each in its own card. */
  onAccept: (acceptance: BotAcceptance) => void;
  onUninstall: () => void;
  onBack: () => void;
}

/**
 * What one installed bot is doing and what its owner can do about it: the
 * channels it answers in, a newer revision or a new operator that wait to be
 * accepted, and removing it.
 */
export function BotManage({ entry, channels, busy, onChannels, onAccept, onUninstall, onBack }: BotManageProps) {
  const { locale, t } = useLanguage();
  const { app, installation } = entry;
  const known = new Set(channels.map((channel) => channel.id));
  const chosen = installation.channelIds.filter((id) => known.has(id));
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set(chosen));
  const changed = selected.size !== chosen.length || chosen.some((id) => !selected.has(id));
  const operatorWaits = !sameParty(installation.operator, app.operator);
  const { pending } = installation;
  const stopped = installation.state === "awaiting-revision";

  return (
    <>
      <SettingsSection title={isolate(app.name)} bodyClassName="sec-list ss-list">
        <p className="acc-security-item acc-security-empty" role="status">
          {t(STATE_EXPLANATION[installation.state])}
        </p>
        {app.enabled ? null : (
          <p className="acc-security-item acc-security-empty" role="status">
            {t("srv.bots.explain.disabled")}
          </p>
        )}
        <Fact label={t("srv.bots.review.madeBy")}>
          <PartyLine party={app.author} />
        </Fact>
        <Fact label={t("srv.bots.manage.operator")}>
          <PartyLine party={installation.operator} />
        </Fact>
        <Fact label={t("srv.bots.manage.version")}>{installation.version}</Fact>
        <Fact label={t("srv.bots.manage.status")}>
          {connection(app, installation, t)}
        </Fact>
        <div className="sec-row ss-foot">
          <span className="ss-foot-note" />
          <Button type="button" variant="secondary" size="sm" disabled={busy} onClick={onBack}>
            {t("srv.bots.back")}
          </Button>
          <Button
            type="button"
            variant="danger"
            size="sm"
            disabled={busy}
            aria-label={t("srv.bots.uninstallLabel", { name: isolate(app.name) })}
            onClick={onUninstall}
          >
            {t("srv.bots.uninstall")}
          </Button>
        </div>
      </SettingsSection>

      {operatorWaits ? (
        <SettingsSection title={t("srv.bots.operator.title")} bodyClassName="sec-list ss-list">
          <p className="acc-security-item acc-security-empty">{t("srv.bots.operator.help")}</p>
          <Fact label={t("srv.bots.operator.new")}>
            <PartyLine party={app.operator} />
          </Fact>
          <Fact label={t("srv.bots.operator.accepted")}>
            <PartyLine party={installation.operator} />
          </Fact>
          <div className="sec-row ss-foot">
            <span className="ss-foot-note" />
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy}
              onClick={() => onAccept({ operator: app.operator })}
            >
              {t("srv.bots.operator.accept")}
            </Button>
          </div>
        </SettingsSection>
      ) : null}

      {pending === null ? null : (
        <SettingsSection title={t("srv.bots.revision.title", { version: pending.version })}>
          <p className="set-note">
            {t(stopped ? "srv.bots.revision.stopped" : "srv.bots.revision.stops", {
              version: installation.version,
              date: formatShortDate(pending.expiresAt, locale),
            })}
          </p>
          <p className="set-note">{t("srv.bots.revision.differences")}</p>
          <ul className="set-note" aria-label={t("srv.bots.revision.differencesLabel")}>
            {pending.difference.changes.map((change, index) => (
              <li key={index}>{describeChange(t, change)}</li>
            ))}
          </ul>
          <div className="sec-row ss-foot">
            <span className="ss-foot-note" />
            <Button
              type="button"
              variant="secondary"
              size="sm"
              disabled={busy}
              onClick={() => onAccept({ version: pending.version })}
            >
              {t("srv.bots.revision.accept", { version: pending.version })}
            </Button>
          </div>
        </SettingsSection>
      )}

      <SettingsSection title={t("srv.bots.channels")}>
        <p className="set-note">{t("srv.bots.manage.channelsHelp")}</p>
        {selected.size === 0 ? <p className="set-note">{t("srv.bots.manage.channelsEmpty")}</p> : null}
        <ChannelPicker channels={channels} selected={selected} onChange={setSelected} disabled={busy} />
        <div className="sec-row ss-foot">
          <span className="ss-foot-note" />
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={busy || !changed}
            onClick={() => onChannels(channels.filter((channel) => selected.has(channel.id)).map((channel) => channel.id))}
          >
            {t("srv.bots.manage.saveChannels")}
          </Button>
        </div>
      </SettingsSection>
    </>
  );
}
