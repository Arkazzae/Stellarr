import { Alert, AlertDescription, Button, Card, CardContent, CardDescription, CardHeader, CardTitle, Input, Label, Spinner } from "@stellarr/ui";
import { useId, useState, type FormEvent } from "react";

import { t } from "../../i18n";
import { CockpitApiError, cockpitApi, type CockpitSettings } from "../../lib/api";
import { useCockpitResource } from "../../lib/use-cockpit-resource";

export const MIN_GRACE_DAYS = 1;
export const MAX_GRACE_DAYS = 365;

/**
 * How many days a superseded revision of a bot stays supported. The setting
 * belongs to the settings the panel already saves, so it is read and written
 * through them.
 */
export function GraceCard() {
  const id = useId();
  const { data, error } = useCockpitResource(cockpitApi.settings, t("bots.failed"));
  // What the last save answered, which is newer than what the page read.
  const [kept, setKept] = useState<number | null>(null);
  const [draft, setDraft] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [fault, setFault] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);

  const stored = kept ?? data?.botRevisionGraceDays;
  const shown = draft ?? (stored === undefined ? "" : String(stored));
  const days = Number(shown);
  const fits = shown.trim() !== "" && Number.isInteger(days) && days >= MIN_GRACE_DAYS && days <= MAX_GRACE_DAYS;

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!data || !fits) return;
    setPending(true);
    setFault(null);
    setSaved(false);
    try {
      const next: CockpitSettings = await cockpitApi.updateSettings(data, { botRevisionGraceDays: days });
      setKept(next.botRevisionGraceDays);
      setDraft(null);
      setSaved(true);
    } catch (cause) {
      setFault(
        cause instanceof CockpitApiError
          ? (cause.errors["botRevisionGraceDays"]?.[0] ?? cause.message)
          : t("bots.failed"),
      );
    } finally {
      setPending(false);
    }
  }

  return (
    <Card>
      <CardHeader>
        <CardTitle>{t("bots.grace.title")}</CardTitle>
        <CardDescription>{t("bots.grace.description")}</CardDescription>
      </CardHeader>
      <CardContent>
        {error && !data ? (
          <Alert variant="destructive">
            <AlertDescription>{error}</AlertDescription>
          </Alert>
        ) : (
          <form className="flex flex-wrap items-end gap-3" onSubmit={(event) => void save(event)}>
            <div className="space-y-2">
              <Label htmlFor={id}>{t("bots.grace.label")}</Label>
              <Input
                id={id}
                type="number"
                inputMode="numeric"
                min={MIN_GRACE_DAYS}
                max={MAX_GRACE_DAYS}
                step={1}
                className="w-28"
                value={shown}
                disabled={!data || pending}
                aria-invalid={fault !== null || (draft !== null && !fits)}
                onChange={(event) => {
                  setDraft(event.target.value);
                  setSaved(false);
                }}
              />
            </div>
            <Button type="submit" disabled={!data || pending || !fits || draft === null}>
              {pending ? <Spinner /> : null}
              {t("bots.grace.save")}
            </Button>
            <p className="basis-full text-xs text-muted-foreground">
              {t("bots.grace.range", { min: MIN_GRACE_DAYS, max: MAX_GRACE_DAYS })}
            </p>
            {fault ? <p className="basis-full text-xs text-danger">{fault}</p> : null}
            {saved ? (
              <p className="basis-full text-xs text-muted-foreground" role="status">
                {t("bots.grace.saved")}
              </p>
            ) : null}
          </form>
        )}
      </CardContent>
    </Card>
  );
}
