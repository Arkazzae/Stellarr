import {
  Alert,
  AlertDescription,
  Badge,
  Button,
  Card,
  cx,
  Dialog,
  DialogContent,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  Spinner,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@stellarr/ui";
import { useState } from "react";

import { CardTitleRow } from "../components/card-title-row";
import { Icon } from "../components/icons/icon";
import { PageHeader } from "../components/page-header";
import { t } from "../i18n";
import { useCockpitResource } from "../lib/use-cockpit-resource";
import { AdmitStep, CredentialStep, OperatorStep, RemoveStep, RotateStep, UpdateStep } from "./bots/bot-dialog";
import { GraceCard } from "./bots/grace-card";
import { botApi, describe, type CockpitBot } from "./bots/library";

/** What the dialog shows. Its content stays while the dialog fades out, so the step is kept apart from `open`. */
type Flow =
  | { step: "admit" }
  | { step: "update"; bot: CockpitBot }
  | { step: "operator"; bot: CockpitBot }
  | { step: "rotate"; bot: CockpitBot }
  | { step: "remove"; bot: CockpitBot }
  /** A credential that was just made. It is held here until the dialog closes, and then dropped. */
  | { step: "credential"; name: string; token: string; replaced: boolean };

interface Notice {
  message: string;
  error: boolean;
}

/** How long a cell's text may run before it is cut, with the whole of it in its title. */
const fit = "max-w-48 min-[100rem]:max-w-64";

function State({ on, yes, no, warn = false }: { on: boolean; yes: string; no: string; warn?: boolean }) {
  return <Badge variant={on ? "success" : warn ? "warning" : "outline"}>{on ? yes : no}</Badge>;
}

interface BotRowProps {
  bot: CockpitBot;
  toggling: boolean;
  onToggle: (enabled: boolean) => void;
  onUpdate: () => void;
  onOperator: () => void;
  onRotate: () => void;
  onRemove: () => void;
}

function BotRow({ bot, toggling, onToggle, onUpdate, onOperator, onRotate, onRemove }: BotRowProps) {
  return (
    <TableRow>
      <TableCell>
        <p className="font-medium">
          <bdi>{bot.name}</bdi>
          <span className="ml-2 font-mono text-xs font-normal text-muted-foreground">{bot.slug}</span>
        </p>
        <p className={cx(fit, "truncate text-xs text-muted-foreground")} title={bot.description}>
          <bdi>{bot.description}</bdi>
        </p>
      </TableCell>
      <TableCell className="tabular-nums">{bot.version}</TableCell>
      <TableCell>
        <p className={cx(fit, "truncate")} title={bot.author.url}>
          <bdi>{bot.author.name}</bdi>
        </p>
      </TableCell>
      <TableCell>
        <p className={cx(fit, "truncate")}>
          <bdi>{bot.operator.name}</bdi>
        </p>
        <p className={cx(fit, "truncate text-xs text-muted-foreground")} title={bot.operator.url}>
          {bot.operator.url}
        </p>
      </TableCell>
      <TableCell>
        <div className="flex items-center gap-2.5">
          <Switch
            checked={bot.enabled}
            disabled={toggling}
            onCheckedChange={onToggle}
            aria-label={t("bots.toggle", { name: bot.name })}
          />
          <span className={bot.enabled ? undefined : "text-muted-foreground"}>
            {bot.enabled ? t("bots.enabled") : t("bots.disabled")}
          </span>
        </div>
      </TableCell>
      <TableCell>
        <div className="flex flex-wrap gap-1.5">
          <State on={bot.paired} yes={t("bots.paired")} no={t("bots.notPaired")} />
          <State on={bot.online} yes={t("bots.online")} no={t("bots.offline")} />
          <State on={bot.answering} yes={t("bots.answering")} no={t("bots.notAnswering")} warn={bot.online} />
        </div>
      </TableCell>
      <TableCell className="tabular-nums">{bot.installations}</TableCell>
      <TableCell className="text-right">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="quiet" size="icon-sm" aria-label={t("bots.actions", { name: bot.name })}>
              <Icon name="dots" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            <DropdownMenuItem onSelect={onUpdate}>{t("bots.update")}</DropdownMenuItem>
            <DropdownMenuItem onSelect={onOperator}>{t("bots.editOperator")}</DropdownMenuItem>
            <DropdownMenuItem onSelect={onRotate}>{t("bots.rotate")}</DropdownMenuItem>
            <DropdownMenuItem variant="destructive" onSelect={onRemove}>
              {t("bots.remove")}
            </DropdownMenuItem>
          </DropdownMenuContent>
        </DropdownMenu>
      </TableCell>
    </TableRow>
  );
}

export function BotsPage() {
  const { data, error, loading, refresh } = useCockpitResource(botApi.list, t("bots.failed"));
  const [dialog, setDialog] = useState<{ open: boolean; flow: Flow }>({ open: false, flow: { step: "admit" } });
  const [notice, setNotice] = useState<Notice | null>(null);
  const [toggling, setToggling] = useState<string | null>(null);
  const bots = data ?? [];
  const { open, flow } = dialog;

  const show = (next: Flow) => setDialog({ open: true, flow: next });
  /** Closing drops a credential: it was shown once, and nothing may keep it. */
  const close = () =>
    setDialog((current) => ({
      open: false,
      flow: current.flow.step === "credential" ? { step: "admit" } : current.flow,
    }));

  async function toggle(bot: CockpitBot, enabled: boolean) {
    setToggling(bot.id);
    try {
      await botApi.edit(bot.id, { enabled });
      await refresh();
      setNotice(null);
    } catch (cause) {
      setNotice({ message: describe(cause).message, error: true });
    } finally {
      setToggling(null);
    }
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col gap-6">
      <PageHeader
        title={t("nav.bots")}
        description={t("bots.intro")}
        actions={<Button onClick={() => show({ step: "admit" })}>{t("bots.admit")}</Button>}
      />

      {error ? (
        <Alert variant="destructive">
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
          {t("bots.loading")}
        </div>
      ) : null}

      {data ? (
        <Card className="min-h-0 flex-1 gap-0 py-0">
          <CardTitleRow icon="bot" title={t("bots.list")} />
          <div className="relative min-h-0 flex-1 overflow-auto px-3 pb-2 sm:px-5">
            <Table containerClassName="overflow-visible">
              <TableHeader>
                <TableRow>
                  <TableHead>{t("bots.col.bot")}</TableHead>
                  <TableHead>{t("bots.col.version")}</TableHead>
                  <TableHead>{t("bots.author")}</TableHead>
                  <TableHead>{t("bots.operator")}</TableHead>
                  <TableHead>{t("bots.col.state")}</TableHead>
                  <TableHead>{t("bots.col.connection")}</TableHead>
                  <TableHead>{t("bots.col.installations")}</TableHead>
                  <TableHead>
                    <span className="sr-only">{t("bots.col.actions")}</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {bots.map((bot) => (
                  <BotRow
                    key={bot.id}
                    bot={bot}
                    toggling={toggling === bot.id}
                    onToggle={(enabled) => void toggle(bot, enabled)}
                    onUpdate={() => show({ step: "update", bot })}
                    onOperator={() => show({ step: "operator", bot })}
                    onRotate={() => show({ step: "rotate", bot })}
                    onRemove={() => show({ step: "remove", bot })}
                  />
                ))}
                {bots.length === 0 ? (
                  <TableRow>
                    <TableCell colSpan={8} className="h-28 text-center whitespace-normal text-muted-foreground">
                      {t("bots.empty")}
                    </TableCell>
                  </TableRow>
                ) : null}
              </TableBody>
            </Table>
          </div>
        </Card>
      ) : null}

      <GraceCard />

      <Dialog open={open} onOpenChange={(next) => !next && close()}>
        <DialogContent
          closeLabel={t("common.close")}
          className={
            flow.step === "remove" || flow.step === "rotate" || flow.step === "credential"
              ? undefined
              : "max-h-[85dvh] overflow-y-auto sm:max-w-xl"
          }
        >
          {flow.step === "admit" ? (
            <AdmitStep
              onAdmitted={({ bot, token }) => {
                void refresh();
                if (token === null) {
                  setNotice({ message: t("bots.admit.already", { name: bot.name }), error: false });
                  close();
                  return;
                }
                setNotice({ message: t("bots.admitted", { name: bot.name }), error: false });
                show({ step: "credential", name: bot.name, token, replaced: false });
              }}
              onCancel={close}
            />
          ) : flow.step === "update" ? (
            <UpdateStep
              bot={flow.bot}
              onUpdated={({ bot }) => {
                setNotice({ message: t("bots.updated", { name: bot.name, version: bot.version }), error: false });
                void refresh();
              }}
              onClose={close}
            />
          ) : flow.step === "operator" ? (
            <OperatorStep
              bot={flow.bot}
              onSaved={(token) => {
                void refresh();
                if (token === null) {
                  close();
                  return;
                }
                setNotice({ message: t("bots.operator.saved", { name: flow.bot.name }), error: false });
                show({ step: "credential", name: flow.bot.name, token, replaced: true });
              }}
              onCancel={close}
            />
          ) : flow.step === "rotate" ? (
            <RotateStep
              bot={flow.bot}
              onRotated={(token) => {
                setNotice({ message: t("bots.rotated", { name: flow.bot.name }), error: false });
                show({ step: "credential", name: flow.bot.name, token, replaced: true });
              }}
              onCancel={close}
            />
          ) : flow.step === "remove" ? (
            <RemoveStep
              bot={flow.bot}
              onRemoved={() => {
                setNotice({ message: t("bots.removed", { name: flow.bot.name }), error: false });
                close();
                void refresh();
              }}
              onCancel={close}
            />
          ) : (
            <CredentialStep name={flow.name} token={flow.token} replaced={flow.replaced} onClose={close} />
          )}
        </DialogContent>
      </Dialog>
    </div>
  );
}
