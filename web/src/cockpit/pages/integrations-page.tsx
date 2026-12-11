import { Alert, AlertDescription, AlertTitle, Badge, Button, Card, Input, Label, Spinner, Switch } from "@stellarr/ui";
import { useId, useState, type FormEvent } from "react";

import { ActivityPreviewPairing } from "../components/activity-preview-pairing";
import { CardTitleRow } from "../components/card-title-row";
import { CloudflareSettings } from "../components/cloudflare-settings";
import { PageHeader } from "../components/page-header";
import { SecretField } from "../components/secret-field";
import { t } from "../i18n";
import {
  CockpitApiError,
  cockpitApi,
  type CockpitIdentityProvider,
  type CockpitIntegrationSwitches,
  type CockpitSecret,
  type CockpitSettings,
} from "../lib/api";
import { useCockpitResource } from "../lib/use-cockpit-resource";

interface Notice {
  message: string;
  error: boolean;
}

function StateBadge({ active }: { active: boolean }) {
  return (
    <Badge variant={active ? "success" : "outline"}>
      {active ? t("integrations.active") : t("integrations.inactive")}
    </Badge>
  );
}

interface SwitchRowProps {
  id: string;
  label: string;
  description: string;
  checked: boolean;
  disabled: boolean;
  onCheckedChange: (checked: boolean) => void;
}

function SwitchRow({ id, label, description, checked, disabled, onCheckedChange }: SwitchRowProps) {
  return (
    <div className="flex items-start justify-between gap-6 border-t pt-5">
      <div>
        <Label htmlFor={id}>{label}</Label>
        <p id={`${id}-description`} className="mt-1 text-sm leading-6 text-muted-foreground">
          {description}
        </p>
      </div>
      <Switch
        id={id}
        checked={checked}
        onCheckedChange={onCheckedChange}
        aria-describedby={`${id}-description`}
        disabled={disabled}
      />
    </div>
  );
}

interface CardProps {
  settings: CockpitSettings;
  apiKey: CockpitSecret | null;
  saving: boolean;
  onToggle: (enabled: boolean) => void;
  onSecretChanged: () => void;
}

/** Resend replaces SMTP for outgoing mail while it is on. */
function ResendCard({ settings, apiKey, saving, onToggle, onSecretChanged }: CardProps) {
  return (
    <Card className="gap-0 py-0">
      <CardTitleRow icon="send" title="Resend">
        <StateBadge active={settings.resendEnabled} />
      </CardTitleRow>
      <div className="space-y-5 px-5 py-5">
        <p className="text-sm text-muted-foreground">{t("integrations.resend.description")}</p>
        <SecretField title={t("integrations.resend.key")} secret={apiKey} onChanged={onSecretChanged} />
        <SwitchRow
          id="resend-enabled"
          label={t("integrations.resend.toggle")}
          description={t("integrations.resend.toggleDescription")}
          checked={settings.resendEnabled}
          disabled={saving}
          onCheckedChange={onToggle}
        />
        <p className="border-t pt-5 text-xs text-muted-foreground">{t("integrations.resend.testHint")}</p>
      </div>
    </Card>
  );
}

type Check = { state: "idle" } | { state: "checking" } | { state: "done"; ok: boolean; message: string };

/** The sentence a refusal carries for the operator: its title when it has one. */
function refusal(cause: unknown, fallback: string): string {
  if (cause instanceof CockpitApiError) return cause.title ?? cause.message;
  return cause instanceof Error ? cause.message : fallback;
}

/** A refusal's title and its detail, when the detail adds the reason. */
function refusalWithReason(cause: unknown, fallback: string): string {
  if (cause instanceof CockpitApiError && cause.title && cause.title !== cause.message) {
    return `${cause.title} ${cause.message}`;
  }
  return refusal(cause, fallback);
}

interface GifsCardProps {
  settings: CockpitSettings;
  giphyKey: CockpitSecret | null;
  customKey: CockpitSecret | null;
  saving: boolean;
  onToggle: (enabled: boolean) => void;
  /** Reads the settings and the secrets again: the provider decides which key exists. */
  onChanged: () => Promise<void>;
}

/** What the server recognised in the saved address, and what that means for members and the key. */
function GifProviderSummary({ settings }: { settings: CockpitSettings }) {
  if (settings.gifProvider === "giphy") {
    return (
      <div className="space-y-2 text-sm">
        <p>{t("integrations.gifs.giphy")}</p>
        <p className="text-muted-foreground">{t("integrations.gifs.giphyFact")}</p>
        <p className="text-muted-foreground">{t("integrations.gifs.giphyPrivacy")}</p>
      </div>
    );
  }
  if (settings.gifProvider === "custom") {
    return (
      <div className="space-y-2 text-sm">
        <p>{t("integrations.gifs.custom", { name: settings.gifProviderName ?? settings.gifProviderAddress })}</p>
        {settings.gifProviderMediaHosts.length > 0 ? (
          <p className="text-muted-foreground">
            {t("integrations.gifs.customHosts", { hosts: settings.gifProviderMediaHosts.join(", ") })}
          </p>
        ) : null}
        <p className="text-muted-foreground">{t("integrations.gifs.customFact")}</p>
      </div>
    );
  }
  return <p className="text-sm text-muted-foreground">{t("integrations.gifs.none")}</p>;
}

/**
 * The instance's one GIF provider: GIPHY, or a custom provider that speaks
 * Stellarr's protocol. The operator types an address and the server works out
 * which it is. Everything below the field follows what the server last
 * recognised, never an unsaved edit: the key belongs to the saved provider.
 */
function GifsCard({ settings, giphyKey, customKey, saving, onToggle, onChanged }: GifsCardProps) {
  const fieldId = useId();
  const saved = settings.gifProviderAddress;
  const [address, setAddress] = useState(saved);
  const [savingAddress, setSavingAddress] = useState(false);
  const [addressError, setAddressError] = useState<string | null>(null);
  const [check, setCheck] = useState<Check>({ state: "idle" });
  const [shownSaved, setShownSaved] = useState(saved);

  // A new saved address (this save, or one made elsewhere) replaces the field's text.
  if (shownSaved !== saved) {
    setShownSaved(saved);
    setAddress(saved);
  }

  const custom = settings.gifProvider === "custom";
  const giphy = settings.gifProvider === "giphy";
  // With nothing chosen the server falls back to GIPHY once its key is set, so that is the key offered.
  const key = custom ? customKey : giphyKey;
  // GIPHY cannot answer without a key; a custom provider may not need one.
  const usable = custom || (giphy && settings.gifProviderKeyConfigured);
  const changed = address.trim() !== saved;

  async function saveAddress(event: FormEvent) {
    event.preventDefault();
    if (!changed || savingAddress) return;
    setSavingAddress(true);
    setAddressError(null);
    setCheck({ state: "idle" });
    try {
      const answer = await cockpitApi.setGifProvider(address.trim());
      // The field shows the address as the server keeps it, even when that is what was saved before.
      setAddress(answer.gifProviderAddress);
      // Another provider may have taken the previous one's key with it.
      await onChanged();
    } catch (cause) {
      setAddressError(refusal(cause, t("integrations.gifs.providerFailed")));
    } finally {
      setSavingAddress(false);
    }
  }

  async function runCheck() {
    setCheck({ state: "checking" });
    try {
      const answer = await cockpitApi.testGifs();
      setCheck({
        state: "done",
        ok: true,
        message:
          answer.provider === "custom"
            ? t("integrations.gifs.connectedCustom", { name: answer.name ?? settings.gifProviderName ?? "" })
            : t("integrations.gifs.connectedGiphy"),
      });
      // A custom provider's manifest was read again and may name other hosts now.
      if (answer.provider === "custom") await onChanged();
    } catch (cause) {
      setCheck({ state: "done", ok: false, message: refusalWithReason(cause, t("integrations.gifs.checkFailed")) });
    }
  }

  return (
    <Card className="gap-0 py-0">
      <CardTitleRow icon="smiley" title={t("integrations.gifs.title")}>
        <StateBadge active={settings.gifsEnabled} />
      </CardTitleRow>
      <div className="space-y-5 px-5 py-5">
        <p className="text-sm text-muted-foreground">{t("integrations.gifs.description")}</p>
        <form className="space-y-3" onSubmit={(event) => void saveAddress(event)}>
          <div>
            <Label htmlFor={fieldId}>{t("integrations.gifs.provider")}</Label>
            <p id={`${fieldId}-hint`} className="mt-1 text-sm leading-6 text-muted-foreground">
              {t("integrations.gifs.providerHint")}
            </p>
          </div>
          <div className="flex gap-2">
            <Input
              id={fieldId}
              type="text"
              inputMode="url"
              autoComplete="off"
              spellCheck={false}
              value={address}
              placeholder={t("integrations.gifs.providerPlaceholder")}
              onChange={(event) => setAddress(event.target.value)}
              disabled={savingAddress}
              aria-describedby={addressError ? `${fieldId}-hint ${fieldId}-error` : `${fieldId}-hint`}
              aria-invalid={Boolean(addressError)}
              className="min-w-0 flex-1"
            />
            <Button type="submit" variant="secondary" disabled={!changed || savingAddress}>
              {savingAddress ? <Spinner /> : null}
              {t("integrations.gifs.saveProvider")}
            </Button>
          </div>
          {addressError ? (
            <p id={`${fieldId}-error`} role="alert" className="text-xs text-danger">
              {addressError}
            </p>
          ) : null}
        </form>
        <div aria-live="polite">
          <GifProviderSummary settings={settings} />
        </div>
        <SecretField
          key={custom ? "custom" : "giphy"}
          title={t("integrations.gifs.key")}
          secret={key}
          hint={custom ? t("integrations.gifs.keyCustom") : t("integrations.gifs.keyGiphy")}
          onChanged={() => {
            setCheck({ state: "idle" });
            void onChanged();
          }}
        />
        <div className="space-y-2 border-t pt-5">
          <div className="flex items-center justify-between gap-4">
            <p className="text-sm text-muted-foreground">{t("integrations.gifs.checkDescription")}</p>
            <Button
              type="button"
              variant="secondary"
              disabled={!usable || check.state === "checking"}
              onClick={() => void runCheck()}
            >
              {check.state === "checking" ? <Spinner /> : null}
              {t("integrations.gifs.check")}
            </Button>
          </div>
          {check.state === "done" ? (
            <p role={check.ok ? "status" : "alert"} className={check.ok ? "text-sm text-success" : "text-sm text-danger"}>
              {check.message}
            </p>
          ) : null}
        </div>
        <SwitchRow
          id="gifs-enabled"
          label={t("integrations.gifs.toggle")}
          description={
            usable
              ? t("integrations.gifs.toggleDescription")
              : giphy
                ? t("integrations.gifs.toggleNeedsKey")
                : t("integrations.gifs.toggleNeedsProvider")
          }
          checked={settings.gifsEnabled}
          disabled={saving || !usable}
          onCheckedChange={onToggle}
        />
      </div>
    </Card>
  );
}

/**
 * Incoming webhooks are the server owners' to make; this is the instance's
 * switch for them. Turning it on is a security change, so the server may ask
 * for a fresh second step first, and the dialog that offers it is the app's.
 */
function WebhooksCard({ settings, saving, onToggle }: Pick<CardProps, "settings" | "saving" | "onToggle">) {
  return (
    <Card className="gap-0 py-0">
      <CardTitleRow icon="link" title={t("integrations.webhooks.title")}>
        <StateBadge active={settings.incomingWebhooksEnabled} />
      </CardTitleRow>
      <div className="space-y-5 px-5 py-5">
        <p className="text-sm text-muted-foreground">{t("integrations.webhooks.description")}</p>
        <SwitchRow
          id="incoming-webhooks-enabled"
          label={t("integrations.webhooks.toggle")}
          description={t("integrations.webhooks.toggleDescription")}
          checked={settings.incomingWebhooksEnabled}
          disabled={saving}
          onCheckedChange={onToggle}
        />
      </div>
    </Card>
  );
}

/**
 * The sign-in providers come from the environment; whether each may create
 * accounts for people with an invite is the owner's call, here. A switch is a
 * security change, so the server may ask for a fresh second step first.
 */
function SignInProvidersCard() {
  const { data, error, refresh } = useCockpitResource(
    cockpitApi.identityProviders,
    t("integrations.providers.loadFailed"),
  );
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);

  async function toggle(provider: CockpitIdentityProvider, signUp: boolean) {
    setSaving(true);
    setNotice(null);
    try {
      await cockpitApi.setProviderSignUp(provider.id, signUp);
      await refresh();
      setNotice({
        message: t(signUp ? "integrations.providers.on" : "integrations.providers.off", {
          provider: provider.displayName,
        }),
        error: false,
      });
    } catch (cause) {
      setNotice({
        message: cause instanceof Error ? cause.message : t("integrations.providers.saveFailed"),
        error: true,
      });
    } finally {
      setSaving(false);
    }
  }

  return (
    <Card className="gap-0 py-0">
      <CardTitleRow icon="login" title={t("integrations.providers.title")}>
        {data && data.length > 0 ? (
          <Badge variant="outline">{t("integrations.providers.count", { count: data.length })}</Badge>
        ) : null}
      </CardTitleRow>
      <div className="space-y-5 px-5 py-5">
        <p className="text-sm text-muted-foreground">{t("integrations.providers.description")}</p>
        {error ? <p role="alert" className="text-sm text-danger">{error}</p> : null}
        {data && data.length === 0 ? (
          <p className="text-sm text-muted-foreground">{t("integrations.providers.none")}</p>
        ) : null}
        {data?.map((provider) => (
          <SwitchRow
            key={provider.id}
            id={`provider-${provider.id}-sign-up`}
            label={t("integrations.providers.signUp", { provider: provider.displayName })}
            description={t("integrations.providers.signUpDescription")}
            checked={provider.signUp}
            disabled={saving}
            onCheckedChange={(signUp) => void toggle(provider, signUp)}
          />
        ))}
        {notice ? (
          <p role={notice.error ? "alert" : "status"} className={notice.error ? "text-sm text-danger" : "text-sm text-success"}>
            {notice.message}
          </p>
        ) : null}
      </div>
    </Card>
  );
}

export function IntegrationsPage() {
  const { data, error, loading, refresh } = useCockpitResource(cockpitApi.settings, t("integrations.loadFailed"));
  const secrets = useCockpitResource(cockpitApi.secrets, t("secret.loadFailed"));
  const [saving, setSaving] = useState(false);
  const [notice, setNotice] = useState<Notice | null>(null);
  const secret = (name: CockpitSecret["name"]) => secrets.data?.find((item) => item.name === name) ?? null;

  // A key changes whether an integration can work, so the settings are read again with it.
  async function readAgain() {
    await Promise.all([refresh(), secrets.refresh()]);
  }
  function secretChanged() {
    void readAgain();
  }

  async function save(change: CockpitIntegrationSwitches, done: string) {
    if (!data) return;
    setSaving(true);
    setNotice(null);
    try {
      await cockpitApi.updateSettings(data, change);
      await refresh();
      setNotice({ message: done, error: false });
    } catch (cause) {
      setNotice({ message: cause instanceof Error ? cause.message : t("integrations.saveFailed"), error: true });
    } finally {
      setSaving(false);
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-6">
      <PageHeader title={t("integrations.title")} description={t("integrations.description")} />

      {error ? (
        <Alert variant="destructive">
          <AlertTitle>{t("integrations.error")}</AlertTitle>
          <AlertDescription>{error}</AlertDescription>
        </Alert>
      ) : null}
      {notice ? (
        <Alert variant={notice.error ? "destructive" : "default"}>
          <AlertDescription>{notice.message}</AlertDescription>
        </Alert>
      ) : null}

      {!data && loading ? (
        <div role="status" className="flex min-h-48 items-center justify-center gap-2 text-sm text-muted-foreground">
          <Spinner />
          {t("integrations.loading")}
        </div>
      ) : null}

      {data ? (
        <div className="relative min-h-0 flex-1 overflow-y-auto">
          <div className="grid items-start gap-6 lg:grid-cols-2">
            {data.pushReady !== undefined && (
              <Card className="gap-0 py-0">
                <CardTitleRow icon="bell" title="Web Push"><StateBadge active={data.pushReady} /></CardTitleRow>
                <p className="px-5 py-5 text-sm text-muted-foreground">
                  {t(data.pushReady ? "integrations.push.ready" : "integrations.push.configure")}
                </p>
              </Card>
            )}
            <ResendCard
              settings={data}
              apiKey={secret("mail.resend-api-key")}
              saving={saving}
              onToggle={(enabled) =>
                void save(
                  { resendEnabled: enabled },
                  enabled ? t("integrations.resend.on") : t("integrations.resend.off"),
                )
              }
              onSecretChanged={secretChanged}
            />
            <GifsCard
              settings={data}
              giphyKey={secret("giphy.api-key")}
              customKey={secret("gifs.custom.api-key")}
              saving={saving}
              onToggle={(enabled) =>
                void save({ gifsEnabled: enabled }, enabled ? t("integrations.gifs.on") : t("integrations.gifs.off"))
              }
              onChanged={readAgain}
            />
            <WebhooksCard
              settings={data}
              saving={saving}
              onToggle={(enabled) =>
                void save(
                  { incomingWebhooksEnabled: enabled },
                  enabled ? t("integrations.webhooks.on") : t("integrations.webhooks.off"),
                )
              }
            />
            <SignInProvidersCard />
            <CloudflareSettings secrets={secrets.data ?? []} onSecretChanged={secretChanged} />
            {typeof __ACTIVITY_PREVIEW__ !== "undefined" && __ACTIVITY_PREVIEW__ ? <ActivityPreviewPairing /> : null}
          </div>
        </div>
      ) : null}
    </div>
  );
}
