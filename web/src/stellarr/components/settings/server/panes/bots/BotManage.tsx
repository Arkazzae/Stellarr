import { useState } from "react";

import { Button } from "@stellarr/ui";
import { formatShortDate } from "@/components/settings/paneFormat";
import { SettingsSection } from "@/components/settings/SettingsSection";
import { POSTS, type BotAcceptance, type BotChannels, type BotEntry } from "@/ports";
import { useLanguage } from "@/state/hooks";

import { Fact } from "./BotInstallReview";
import { ChannelPicker } from "./ChannelPicker";
import {
  CallPermissions,
  PartyLine,
  STATE_EXPLANATION,
  canBeCalled,
  connection,
  describeChange,
  hasCallPermissions,
  isolate,
  sameParty,
} from "./botText";

type Installed = BotEntry & { installation: NonNullable<BotEntry["installation"]> };

export interface BotManageProps {
  entry: Installed;
  channels: readonly { id: string; name: string }[];
  busy: boolean;
  /** Replaces the channels of one kind; none is allowed. */
  onChannels: (channels: BotChannels) => void;
  /** Accepts exactly what was shown: the revision, the operator, or each in its own card. */
  onAccept: (acceptance: BotAcceptance) => void;
  onUninstall: () => void;
  onBack: () => void;
}

interface ChannelsCardProps {
  title: string;
  help: string;
  /** What it means that no channel is ticked. */
  empty: string;
  channels: readonly { id: string; name: string }[];
  /** The channels saved for this. */
  saved: readonly string[];
  busy: boolean;
  onSave: (channelIds: string[]) => void;
}

/** The channels a bot may do one thing in, to change and save apart from the rest. */
function ChannelsCard({ title, help, empty, channels, saved, busy, onSave }: ChannelsCardProps) {
  const { t } = useLanguage();
  const known = new Set(channels.map((channel) => channel.id));
  const chosen = saved.filter((id) => known.has(id));
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set(chosen));
  const changed = selected.size !== chosen.length || chosen.some((id) => !selected.has(id));

  return (
    <SettingsSection title={title}>
      <p className="set-note">{help}</p>
      {selected.size === 0 ? <p className="set-note">{empty}</p> : null}
      <ChannelPicker label={title} channels={channels} selected={selected} onChange={setSelected} disabled={busy} />
      <div className="sec-row ss-foot">
        <span className="ss-foot-note" />
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={busy || !changed}
          onClick={() => onSave(channels.filter((channel) => selected.has(channel.id)).map((channel) => channel.id))}
        >
          {t("srv.bots.manage.saveChannels")}
        </Button>
      </div>
    </SettingsSection>
  );
}

/**
 * What one installed bot is doing and what its owner can do about it: what it
 * may do when members call it, the channels it answers in and posts in, a newer
 * revision or a new operator that wait to be accepted, and removing it.
 */
export function BotManage({ entry, channels, busy, onChannels, onAccept, onUninstall, onBack }: BotManageProps) {
  const { locale, t } = useLanguage();
  const { app, installation } = entry;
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
          <ul className="set-note ss-points" aria-label={t("srv.bots.revision.differencesLabel")}>
            {pending.difference.changes.map((change, index) => (
              <li key={index}>{describeChange(t, change, app.slug)}</li>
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

      {hasCallPermissions(installation.permissions) ? (
        <SettingsSection title={t("srv.bots.review.callsTitle")}>
          <CallPermissions
            permissions={installation.permissions}
            slug={app.slug}
            label={t("srv.bots.manage.callsMay")}
            t={t}
          />
        </SettingsSection>
      ) : null}

      {canBeCalled(installation.permissions) ? (
        <ChannelsCard
          key={`called ${installation.channelIds.join(",")}`}
          title={t("srv.bots.channels")}
          help={t("srv.bots.manage.channelsHelp")}
          empty={t("srv.bots.manage.channelsEmpty")}
          channels={channels}
          saved={installation.channelIds}
          busy={busy}
          onSave={(channelIds) => onChannels({ channelIds })}
        />
      ) : null}

      {installation.permissions.includes(POSTS) ? (
        <ChannelsCard
          key={`posts ${installation.messageChannelIds.join(",")}`}
          title={t("srv.bots.messageChannels")}
          help={t("srv.bots.manage.messageChannelsHelp")}
          empty={t("srv.bots.manage.messageChannelsEmpty")}
          channels={channels}
          saved={installation.messageChannelIds}
          busy={busy}
          onSave={(messageChannelIds) => onChannels({ messageChannelIds })}
        />
      ) : null}
    </>
  );
}
