import { useEffect, useId, useState, type FormEvent } from "react";

import { Button, Dropdown } from "@stellarr/ui";
import { Icon } from "@stellarr/icons";
import { useConfirm } from "@/components/primitives/ConfirmDialog";
import { formatShortDate } from "@/components/settings/paneFormat";
import { SettingsSection } from "@/components/settings/SettingsSection";
import type { MessageKey } from "@/i18n";
import {
  WEBHOOK_NAME_BYTES,
  WebhookRefusedError,
  webhookNameBytes,
  webhookNameHasControl,
  type IssuedWebhook,
  type NewWebhook,
  type Webhook,
  type WebhookList,
} from "@/ports";
import { useLanguage } from "@/state/hooks";

export interface WebhooksPaneProps {
  /** The last list read; null until the first one arrives. */
  list: WebhookList | null;
  /** The first read failed, so there is no list. */
  failed: boolean;
  /** The server's text channels, which a webhook can post to. */
  channels: readonly { id: string; name: string }[];
  /** Reads the list. Asked once when the pane opens, and again to retry. */
  onShow: () => void;
  /** Resolves to nothing when the person was sent to confirm a second step instead. */
  onCreate: (input: NewWebhook) => Promise<IssuedWebhook | undefined>;
  onRename: (webhookId: string, name: string) => Promise<void>;
  /** Resolves to nothing when the person was sent to confirm a second step instead. */
  onRotate: (webhookId: string) => Promise<IssuedWebhook | undefined>;
  onDelete: (webhookId: string) => Promise<void>;
}

/** A URL the server has just said, and which it will not say again. Held here and nowhere else. */
interface Issued {
  kind: "created" | "rotated";
  webhook: Webhook;
  url: string;
}

const REFUSAL_NOTICE: Record<string, MessageKey> = {
  limit: "srv.webhooks.err.limit",
  disabled: "srv.webhooks.err.disabled",
  gone: "srv.webhooks.err.gone",
};

function nameFits(name: string): boolean {
  const bytes = webhookNameBytes(name.trim());
  return bytes > 0 && bytes <= WEBHOOK_NAME_BYTES && !webhookNameHasControl(name.trim());
}

/**
 * The server's incoming webhooks: addresses that let another service post
 * text to one channel. Made, renamed, rotated and deleted here by the owner.
 *
 * A create and a rotate each answer with the address once. It is shown in a
 * card of its own with what that means, and closing the card drops it.
 */
export function WebhooksPane({ list, failed, channels, onShow, onCreate, onRename, onRotate, onDelete }: WebhooksPaneProps) {
  const { locale, t } = useLanguage();
  const confirm = useConfirm();
  const nameId = useId();
  const hintId = useId();
  const [name, setName] = useState("");
  const [picked, setPicked] = useState("");
  const [fieldError, setFieldError] = useState<"name" | "channel" | null>(null);
  const [renaming, setRenaming] = useState<{ id: string; draft: string; error: boolean } | null>(null);
  const [issued, setIssued] = useState<Issued | null>(null);
  const [copied, setCopied] = useState<"yes" | "failed" | null>(null);
  const [notice, setNotice] = useState<MessageKey | null>(null);
  const [busy, setBusy] = useState(false);

  // Once per opening of the pane, not per render: the list arriving would ask again.
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => onShow(), []);

  const channelName = (id: string) => channels.find((channel) => channel.id === id)?.name;
  const channel = channels.some((item) => item.id === picked) ? picked : (channels[0]?.id ?? "");

  const webhooks = list?.webhooks ?? [];
  const limit = list?.limit ?? 0;
  const enabled = list?.enabled === true;
  const atLimit = list !== null && webhooks.length >= limit;
  const creatable = enabled && !atLimit && channels.length > 0;
  const canCreate = creatable && !busy;

  /** Runs a change, saying what went wrong in words the owner can act on. */
  const act = async (work: () => Promise<void>, atField?: (reason: "name" | "channel") => boolean): Promise<void> => {
    setBusy(true);
    setNotice(null);
    try {
      await work();
    } catch (error) {
      if (error instanceof WebhookRefusedError) {
        if ((error.reason === "name" || error.reason === "channel") && atField?.(error.reason) === true) return;
        setNotice(REFUSAL_NOTICE[error.reason] ?? "srv.webhooks.err.failed");
      } else {
        setNotice("srv.webhooks.err.failed");
      }
    } finally {
      setBusy(false);
    }
  };

  const create = (event: FormEvent) => {
    event.preventDefault();
    if (!canCreate || !nameFits(name) || channel === "") return;
    setFieldError(null);
    void act(
      async () => {
        const made = await onCreate({ name: name.trim(), channelId: channel });
        if (made === undefined) return;
        setName("");
        setCopied(null);
        setIssued({ kind: "created", webhook: made.webhook, url: made.url });
      },
      (reason) => {
        setFieldError(reason);
        return true;
      },
    );
  };

  const saveRename = () => {
    if (renaming === null || !nameFits(renaming.draft)) return;
    const { id, draft } = renaming;
    void act(
      async () => {
        await onRename(id, draft.trim());
        setRenaming(null);
      },
      () => {
        setRenaming({ id, draft, error: true });
        return true;
      },
    );
  };

  const rotate = async (webhook: Webhook) => {
    const confirmed = await confirm({
      title: t("srv.webhooks.rotate.title"),
      description: t("srv.webhooks.rotate.description"),
      subject: { kind: "item", name: webhook.name, mark: { icon: "plug" } },
      confirmLabel: t("srv.webhooks.rotate.confirm"),
      danger: true,
    });
    if (!confirmed) return;
    await act(async () => {
      const made = await onRotate(webhook.id);
      if (made === undefined) return;
      setCopied(null);
      setIssued({ kind: "rotated", webhook: made.webhook, url: made.url });
    });
  };

  const remove = async (webhook: Webhook) => {
    const confirmed = await confirm({
      title: t("srv.webhooks.delete.title"),
      description: t("srv.webhooks.delete.description"),
      subject: { kind: "item", name: webhook.name, mark: { icon: "plug" } },
      confirmLabel: t("common.remove"),
      danger: true,
    });
    if (!confirmed) return;
    await act(async () => {
      await onDelete(webhook.id);
      // Its URL, if still on screen, no longer goes anywhere.
      setIssued((current) => (current?.webhook.id === webhook.id ? null : current));
    });
  };

  const copy = async () => {
    if (issued === null) return;
    try {
      await navigator.clipboard.writeText(issued.url);
      setCopied("yes");
    } catch {
      setCopied("failed");
    }
  };

  const close = () => {
    setIssued(null);
    setCopied(null);
  };

  return (
    <>
      {list !== null && !enabled ? <p className="set-note">{t("srv.webhooks.off")}</p> : null}
      {notice === null ? null : (
        <p className="set-note sound-error" role="alert">
          {t(notice)}
        </p>
      )}

      {issued === null ? null : (
        <section className="sc" aria-label={t("srv.webhooks.issued.label", { name: issued.webhook.name })}>
          <header className="sc-h">
            {t(issued.kind === "created" ? "srv.webhooks.issued.created" : "srv.webhooks.issued.rotated", {
              name: issued.webhook.name,
            })}
          </header>
          <div className="sc-b">
            <div className="frm">
              <div className="frm-row">
                <div className="frm-ctl">
                  <input
                    className="set-input ss-mono"
                    type="text"
                    readOnly
                    value={issued.url}
                    aria-label={t("srv.webhooks.issued.url")}
                    onFocus={(event) => event.currentTarget.select()}
                  />
                </div>
              </div>
            </div>
            <p className="fld-note">
              {t("srv.webhooks.issued.once", {
                name: issued.webhook.name,
                channel: `#${channelName(issued.webhook.channelId) ?? t("srv.webhooks.channelUnknown")}`,
              })}
            </p>
            {copied === "failed" ? (
              <p className="set-note sound-error" role="alert">
                {t("srv.webhooks.issued.copyFailed")}
              </p>
            ) : null}
            <div className="sec-row ss-foot">
              <span className="ss-foot-note" />
              <Button type="button" variant="secondary" size="sm" onClick={() => void copy()}>
                <Icon name={copied === "yes" ? "tick" : "copy"} size={14} />
                {copied === "yes" ? t("invite.copied") : t("srv.webhooks.issued.copy")}
              </Button>
              <Button type="button" variant="secondary" size="sm" onClick={close}>
                {t("common.close")}
              </Button>
            </div>
          </div>
        </section>
      )}

      {list === null ? (
        <SettingsSection title={t("srv.webhooks.title")} bodyClassName="sec-list ss-list">
          {failed ? (
            <>
              <p className="acc-security-item acc-security-empty" role="alert">
                {t("srv.webhooks.loadFailed")}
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
              {t("srv.webhooks.loading")}
            </p>
          )}
        </SettingsSection>
      ) : (
        <SettingsSection
          title={t("srv.webhooks.title")}
          count={t("srv.webhooks.count", { count: webhooks.length, limit })}
          countLabel={t("srv.webhooks.countLabel", { count: webhooks.length, limit })}
          bodyClassName="sec-list ss-list"
        >
          {webhooks.length === 0 ? (
            <p className="acc-security-item acc-security-empty">{t("srv.webhooks.empty")}</p>
          ) : (
            webhooks.map((webhook) => {
              const where = `#${channelName(webhook.channelId) ?? t("srv.webhooks.channelUnknown")}`;
              const made = formatShortDate(webhook.createdAt, locale);
              const editing = renaming?.id === webhook.id ? renaming : null;
              return (
                <div className="sec-row ss-invite" key={webhook.id}>
                  {editing === null ? (
                    <span className="sec-copy">
                      <b>{webhook.name}</b>
                      <small>
                        {webhook.rotatedAt === null
                          ? t("srv.webhooks.meta", { channel: where, date: made })
                          : t("srv.webhooks.metaRotated", {
                              channel: where,
                              date: made,
                              rotated: formatShortDate(webhook.rotatedAt, locale),
                            })}
                      </small>
                    </span>
                  ) : (
                    <form
                      className="sec-copy"
                      onSubmit={(event) => {
                        event.preventDefault();
                        saveRename();
                      }}
                    >
                      <input
                        className="set-input"
                        type="text"
                        autoFocus
                        value={editing.draft}
                        aria-label={t("srv.webhooks.renameField", { name: webhook.name })}
                        aria-invalid={editing.error}
                        disabled={busy}
                        onChange={(event) => setRenaming({ id: webhook.id, draft: event.target.value, error: false })}
                      />
                      {editing.error ? (
                        <small className="sound-error" role="alert">
                          {t("srv.webhooks.err.name", { bytes: WEBHOOK_NAME_BYTES })}
                        </small>
                      ) : null}
                    </form>
                  )}
                  {editing === null ? (
                    <>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy}
                        aria-label={t("srv.webhooks.renameLabel", { name: webhook.name })}
                        onClick={() => setRenaming({ id: webhook.id, draft: webhook.name, error: false })}
                      >
                        {t("srv.webhooks.rename")}
                      </Button>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy}
                        aria-label={t("srv.webhooks.rotateLabel", { name: webhook.name })}
                        onClick={() => void rotate(webhook)}
                      >
                        {t("srv.webhooks.rotate")}
                      </Button>
                      <Button
                        type="button"
                        variant="danger"
                        size="sm"
                        disabled={busy}
                        aria-label={t("srv.webhooks.deleteLabel", { name: webhook.name })}
                        onClick={() => void remove(webhook)}
                      >
                        {t("common.remove")}
                      </Button>
                    </>
                  ) : (
                    <>
                      <Button
                        type="button"
                        variant="secondary"
                        size="sm"
                        disabled={busy || !nameFits(editing.draft)}
                        onClick={saveRename}
                      >
                        {t("common.save")}
                      </Button>
                      <Button type="button" variant="secondary" size="sm" disabled={busy} onClick={() => setRenaming(null)}>
                        {t("common.cancel")}
                      </Button>
                    </>
                  )}
                </div>
              );
            })
          )}
          <div className="sec-row ss-foot">
            <span className="ss-foot-note">{t("srv.webhooks.note")}</span>
          </div>
        </SettingsSection>
      )}

      {list === null ? null : (
        <SettingsSection title={t("srv.webhooks.new")}>
          {atLimit ? <p className="set-note">{t("srv.webhooks.limitReached", { limit })}</p> : null}
          {channels.length === 0 ? <p className="set-note">{t("srv.webhooks.noChannels")}</p> : null}
          <form className="frm" onSubmit={create} noValidate>
            <div className="frm-row">
              <label className="frm-lab" htmlFor={nameId}>
                {t("srv.webhooks.name")}
                <span id={hintId}>{t("srv.webhooks.nameHelp", { bytes: WEBHOOK_NAME_BYTES })}</span>
              </label>
              <div className="frm-ctl">
                <input
                  id={nameId}
                  className="set-input"
                  type="text"
                  value={name}
                  disabled={!creatable}
                  aria-describedby={hintId}
                  aria-invalid={fieldError === "name"}
                  onChange={(event) => {
                    setName(event.target.value);
                    if (fieldError === "name") setFieldError(null);
                  }}
                />
                {fieldError === "name" ? (
                  <p className="set-note sound-error" role="alert">
                    {t("srv.webhooks.err.name", { bytes: WEBHOOK_NAME_BYTES })}
                  </p>
                ) : null}
              </div>
            </div>
            <div className="frm-row">
              <span className="frm-lab">{t("srv.webhooks.channel")}</span>
              <div className="frm-ctl">
                <Dropdown
                  options={channels.map((item) => ({ value: item.id, label: `#${item.name}` }))}
                  value={channel}
                  onChange={(value) => {
                    setPicked(value);
                    if (fieldError === "channel") setFieldError(null);
                  }}
                  label={t("srv.webhooks.channel")}
                />
                {fieldError === "channel" ? (
                  <p className="set-note sound-error" role="alert">
                    {t("srv.webhooks.err.channel")}
                  </p>
                ) : null}
              </div>
            </div>
            <div className="sec-row ss-foot">
              <span className="ss-foot-note" />
              <Button type="submit" variant="secondary" size="sm" disabled={!canCreate || !nameFits(name)}>
                <Icon name="plus" size={15} />
                {t("srv.webhooks.create")}
              </Button>
            </div>
          </form>
        </SettingsSection>
      )}
    </>
  );
}
