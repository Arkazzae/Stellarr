import { useState, type ReactNode } from "react";

import { Button } from "@stellarr/ui";
import { SettingsSection } from "@/components/settings/SettingsSection";
import { ANSWERS, DIRECT, MENTIONS, POSTS, READS, VOICE, type BotApp, type BotChannels } from "@/ports";
import { useLanguage } from "@/state/hooks";

import { ChannelPicker } from "./ChannelPicker";
import {
  CallPermissions,
  CommandList,
  PartyLine,
  canBeCalled,
  hasCallPermissions,
  isolate,
  sameParty,
} from "./botText";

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
  /** Installs for these channels: at least one of either kind, or none for a bot that answers in private. */
  onInstall: (channels: BotChannels) => void;
  onCancel: () => void;
}

/**
 * What the owner reads before anything is sent: who wrote the bot and who runs
 * it, what a member's command or message to it sends to whoever runs it, who
 * sees the reply, what it means that the bot may post of its own accord, and
 * which channels it may do each in. The channels start unchosen and at least
 * one is needed, unless the bot answers in private, which takes none.
 */
export function BotInstallReview({ app, channels, busy, onInstall, onCancel }: BotInstallReviewProps) {
  const { t } = useLanguage();
  const [answering, setAnswering] = useState<ReadonlySet<string>>(new Set());
  const [posting, setPosting] = useState<ReadonlySet<string>>(new Set());
  const answers = app.permissions.includes(ANSWERS);
  const mentions = app.permissions.includes(MENTIONS);
  const reads = app.permissions.includes(READS);
  const called = canBeCalled(app.permissions);
  const direct = app.permissions.includes(DIRECT);
  const posts = app.permissions.includes(POSTS);
  const none = answering.size + posting.size === 0;
  const chosen = (selected: ReadonlySet<string>) =>
    channels.filter((channel) => selected.has(channel.id)).map((channel) => channel.id);
  const same = sameParty(app.author, app.operator);
  // It closes the last list of channels, whichever that is, and what is said
  // of calls when there is no list. With two lists the first is out of sight by
  // then, so it says how many were chosen in each.
  const foot = (
    <div className="sec-row ss-foot">
      <span className="ss-foot-note">
        {none
          ? called || posts
            ? t(direct ? "srv.bots.review.onlyPrivate" : "srv.bots.review.needsChannel")
            : null
          : called && posts
            ? t("srv.bots.review.chosen", { commands: chosen(answering).length, messages: chosen(posting).length })
            : null}
      </span>
      <span className="ss-foot-acts">
        <Button type="button" variant="secondary" size="sm" disabled={busy} onClick={onCancel}>
          {t("common.cancel")}
        </Button>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          disabled={busy || (none && !direct)}
          onClick={() =>
            onInstall({
              ...(called ? { channelIds: chosen(answering) } : {}),
              ...(posts ? { messageChannelIds: chosen(posting) } : {}),
            })
          }
        >
          {t("srv.bots.install")}
        </Button>
      </span>
    </div>
  );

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

      {answers ? (
        <>
          <SettingsSection title={t("srv.bots.commands")}>
            <CommandList commands={app.commands} t={t} />
          </SettingsSection>

          <SettingsSection title={t("srv.bots.review.sendsTitle")}>
            <p className="set-note">{t("srv.bots.review.sends", { operator: isolate(app.operator.name) })}</p>
            {/* A bot that reads the channel learns names and other messages, so it is not said that it does not. */}
            <p className="set-note">{t(reads ? "srv.bots.review.sendsNotReads" : "srv.bots.review.sendsNot")}</p>
            <p className="set-note">{t("srv.bots.review.reply")}</p>
          </SettingsSection>
        </>
      ) : null}

      {hasCallPermissions(app.permissions) ? (
        <SettingsSection title={t("srv.bots.review.callsTitle")}>
          <CallPermissions
            permissions={app.permissions}
            slug={app.slug}
            label={t("srv.bots.review.callsAsks")}
            t={t}
          />
          {mentions ? (
            <p className="set-note">{t("srv.bots.review.callsSends", { operator: isolate(app.operator.name) })}</p>
          ) : null}
          {reads ? (
            <p className="set-note">{t("srv.bots.review.callsHistory", { operator: isolate(app.operator.name) })}</p>
          ) : mentions ? (
            <p className="set-note">{t("srv.bots.review.callsOnly")}</p>
          ) : null}
          {mentions ? <p className="set-note">{t("srv.bots.review.callsReply")}</p> : null}
          {direct ? (
            <p className="set-note">{t("srv.bots.review.direct", { operator: isolate(app.operator.name) })}</p>
          ) : null}
          {app.permissions.includes(VOICE) ? <p className="set-note">{t("srv.bots.review.voice")}</p> : null}
          {called || posts ? null : foot}
        </SettingsSection>
      ) : null}

      {posts ? (
        <SettingsSection title={t("srv.bots.review.postsTitle")}>
          <p className="set-note">{t("srv.bots.review.posts")}</p>
          <p className="set-note">{t("srv.bots.review.postsNot", { operator: isolate(app.operator.name) })}</p>
          <p className="set-note">{t("srv.bots.review.postsSeen")}</p>
        </SettingsSection>
      ) : null}

      {called ? (
        <SettingsSection title={t("srv.bots.channels")}>
          <p className="set-note">{t("srv.bots.review.channelsHelp")}</p>
          <ChannelPicker
            label={t("srv.bots.channels")}
            channels={channels}
            selected={answering}
            onChange={setAnswering}
            disabled={busy}
          />
          {posts ? null : foot}
        </SettingsSection>
      ) : null}

      {posts ? (
        <SettingsSection title={t("srv.bots.messageChannels")}>
          <p className="set-note">{t("srv.bots.review.messageChannelsHelp")}</p>
          <ChannelPicker
            label={t("srv.bots.messageChannels")}
            channels={channels}
            selected={posting}
            onChange={setPosting}
            disabled={busy}
          />
          {foot}
        </SettingsSection>
      ) : null}
    </>
  );
}
