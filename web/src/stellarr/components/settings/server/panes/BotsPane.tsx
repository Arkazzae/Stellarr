import { useEffect, useState } from "react";

import { Button } from "@stellarr/ui";
import { useConfirm } from "@/components/primitives/ConfirmDialog";
import { SettingsSection } from "@/components/settings/SettingsSection";
import type { MessageKey } from "@/i18n";
import { BotRefusedError, type BotAcceptance, type BotEntry } from "@/ports";
import { useLanguage } from "@/state/hooks";

import { BotInstallReview } from "./bots/BotInstallReview";
import { BotManage } from "./bots/BotManage";
import { STATE_LABEL, isolate, sameParty } from "./bots/botText";

export interface BotsPaneProps {
  /** The last list read; null until the first one arrives. */
  entries: readonly BotEntry[] | null;
  /** The first read failed, so there is no list. */
  failed: boolean;
  /** The server's text channels, which a bot can answer in. */
  channels: readonly { id: string; name: string }[];
  /** Reads the list. Asked once when the pane opens, and again to retry. */
  onShow: () => void;
  /** Resolves to nothing when the person was sent to confirm a second step instead. */
  onInstall: (appId: string, channelIds: string[]) => Promise<BotEntry | undefined>;
  onChannels: (appId: string, channelIds: string[]) => Promise<BotEntry>;
  /** Resolves to nothing when the person was sent to confirm a second step instead. */
  onAccept: (appId: string, acceptance: BotAcceptance) => Promise<BotEntry | undefined>;
  onUninstall: (appId: string) => Promise<void>;
}

type View = { kind: "list" } | { kind: "install"; appId: string } | { kind: "manage"; appId: string };

interface Notice {
  key: MessageKey;
  values?: Record<string, string>;
  error: boolean;
}

const REFUSAL_NOTICE: Readonly<Record<string, MessageKey>> = {
  unavailable: "srv.bots.err.unavailable",
  installed: "srv.bots.err.installed",
  "version-changed": "srv.bots.err.versionChanged",
  "operator-changed": "srv.bots.err.operatorChanged",
  channels: "srv.bots.err.channels",
  gone: "srv.bots.err.gone",
};

/**
 * The bots the instance offers this server, for its owner: what each is, who
 * wrote it and who runs it, and what it does here once installed. Installing
 * and accepting something new each go through a review first.
 */
export function BotsPane({ entries, failed, channels, onShow, onInstall, onChannels, onAccept, onUninstall }: BotsPaneProps) {
  const { t } = useLanguage();
  const confirm = useConfirm();
  const [view, setView] = useState<View>({ kind: "list" });
  const [notice, setNotice] = useState<Notice | null>(null);
  const [busy, setBusy] = useState(false);

  // Once per opening of the pane, not per render: the list arriving would ask again.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => onShow(), []);

  const list = entries ?? [];
  const current = view.kind === "list" ? undefined : list.find((entry) => entry.app.id === view.appId);

  /** Runs a change, saying what went wrong in words the owner can act on. */
  const act = async (work: () => Promise<void>): Promise<void> => {
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } catch (error) {
      const key = error instanceof BotRefusedError ? REFUSAL_NOTICE[error.reason] : undefined;
      setNotice({ key: key ?? "srv.bots.err.failed", error: true });
    } finally {
      setBusy(false);
    }
  };

  const install = (entry: BotEntry, channelIds: string[]) =>
    act(async () => {
      const made = await onInstall(entry.app.id, channelIds);
      if (made === undefined) return;
      setView({ kind: "list" });
      setNotice({ key: "srv.bots.done.installed", values: { name: isolate(entry.app.name) }, error: false });
    });

  const saveChannels = (entry: BotEntry, channelIds: string[]) =>
    act(async () => {
      await onChannels(entry.app.id, channelIds);
      setNotice({ key: "srv.bots.done.channels", values: { name: isolate(entry.app.name) }, error: false });
    });

  const accept = (entry: BotEntry, acceptance: BotAcceptance) =>
    act(async () => {
      const done = await onAccept(entry.app.id, acceptance);
      if (done === undefined) return;
      setNotice({ key: "srv.bots.done.accepted", values: { name: isolate(entry.app.name) }, error: false });
    });

  const uninstall = async (entry: BotEntry) => {
    const confirmed = await confirm({
      title: t("srv.bots.uninstall.title"),
      description: t("srv.bots.uninstall.description"),
      subject: { kind: "item", name: entry.app.name, mark: { icon: "bot" } },
      confirmLabel: t("srv.bots.uninstall"),
      danger: true,
    });
    if (!confirmed) return;
    await act(async () => {
      await onUninstall(entry.app.id);
      setView({ kind: "list" });
      setNotice({ key: "srv.bots.done.uninstalled", values: { name: isolate(entry.app.name) }, error: false });
    });
  };

  const feedback =
    notice === null ? null : (
      <p className={notice.error ? "set-note sound-error" : "set-note"} role={notice.error ? "alert" : "status"}>
        {t(notice.key, notice.values)}
      </p>
    );

  if (view.kind === "install" && current !== undefined) {
    return (
      <>
        {feedback}
        <BotInstallReview
          app={current.app}
          channels={channels}
          busy={busy}
          onInstall={(channelIds) => void install(current, channelIds)}
          onCancel={() => setView({ kind: "list" })}
        />
      </>
    );
  }

  if (view.kind === "manage" && current?.installation) {
    const installed = { ...current, installation: current.installation };
    return (
      <>
        {feedback}
        <BotManage
          key={installed.installation.channelIds.join(",")}
          entry={installed}
          channels={channels}
          busy={busy}
          onChannels={(channelIds) => void saveChannels(current, channelIds)}
          onAccept={(acceptance) => void accept(current, acceptance)}
          onUninstall={() => void uninstall(current)}
          onBack={() => {
            setNotice(null);
            setView({ kind: "list" });
          }}
        />
      </>
    );
  }

  return (
    <>
      {feedback}
      <SettingsSection
        title={t("srv.bots.title")}
        count={entries === null ? undefined : String(list.length)}
        countLabel={t("srv.bots.countLabel", { count: list.length })}
        bodyClassName="sec-list ss-list"
      >
        {entries === null ? (
          failed ? (
            <>
              <p className="acc-security-item acc-security-empty" role="alert">
                {t("srv.bots.loadFailed")}
              </p>
              <div className="sec-row ss-foot">
                <span className="ss-foot-note" />
                <Button type="button" variant="secondary" size="sm" onClick={onShow}>
                  {t("common.retry")}
                </Button>
              </div>
            </>
          ) : (
            <p className="acc-security-item acc-security-empty" role="status">
              {t("srv.bots.loading")}
            </p>
          )
        ) : list.length === 0 ? (
          <p className="acc-security-item acc-security-empty">{t("srv.bots.empty")}</p>
        ) : (
          list.map((entry) => {
            const { app, installation } = entry;
            const parties = sameParty(app.author, app.operator)
              ? t("srv.bots.byBoth", { name: isolate(app.author.name) })
              : t("srv.bots.by", { author: isolate(app.author.name), operator: isolate(app.operator.name) });
            return (
              <div className="sec-row ss-invite" key={app.id}>
                <span className="sec-copy">
                  <b>
                    <bdi>{app.name}</bdi>
                  </b>
                  <small>
                    <bdi>{app.description}</bdi>
                  </small>
                  <small>
                    {parties}
                    {" · "}
                    {app.online ? t("srv.bots.online") : t("srv.bots.offline")}
                    {" · "}
                    {installation === null ? t("srv.bots.state.none") : t(STATE_LABEL[installation.state])}
                  </small>
                </span>
                <Button
                  type="button"
                  variant="secondary"
                  size="sm"
                  disabled={busy}
                  aria-label={t(installation === null ? "srv.bots.installLabel" : "srv.bots.manageLabel", {
                    name: isolate(app.name),
                  })}
                  onClick={() => {
                    setNotice(null);
                    setView({ kind: installation === null ? "install" : "manage", appId: app.id });
                  }}
                >
                  {installation === null ? t("srv.bots.install") : t("srv.bots.manage")}
                </Button>
              </div>
            );
          })
        )}
        <div className="sec-row ss-foot">
          <span className="ss-foot-note">{t("srv.bots.note")}</span>
        </div>
      </SettingsSection>
    </>
  );
}
