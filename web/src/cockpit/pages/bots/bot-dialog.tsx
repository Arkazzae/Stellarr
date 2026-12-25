import {
  Alert,
  AlertDescription,
  Button,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Label,
  Spinner,
} from "@stellarr/ui";
import { useId, useState, type ChangeEvent, type FormEvent, type ReactNode } from "react";

import { t } from "../../i18n";
import {
  botApi,
  describe,
  describeChange,
  KIND_EXPLANATION,
  operatorFault,
  optionTypeLabel,
  permissionLabel,
  readText,
  type Admitted,
  type BotCommand,
  type BotManifest,
  type BotParty,
  type BotReview,
  type CockpitBot,
  type Failure,
  type Updated,
} from "./library";

/** One attempt at a time: whether it is running, and why the last one failed. */
function useAttempt() {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [cause, setCause] = useState<unknown>(null);

  async function attempt(action: () => Promise<void>) {
    setPending(true);
    setFailure(null);
    setCause(null);
    try {
      await action();
    } catch (error) {
      setCause(error);
      setFailure(describe(error));
    } finally {
      setPending(false);
    }
  }

  return { pending, failure, cause, attempt, fail: (message: string) => setFailure({ message, detail: null }) };
}

function FailureAlert({ failure }: { failure: Failure | null }) {
  if (!failure) return null;
  return (
    <Alert variant="destructive">
      <AlertDescription>
        <p>{failure.message}</p>
        {failure.detail ? <p className="mt-1 font-mono text-xs break-words">{failure.detail}</p> : null}
      </AlertDescription>
    </Alert>
  );
}

const externalLink = "text-brand underline-offset-4 hover:underline";

/** An address as a link when it is an https one, and as plain text when it is anything else. */
function Address({ url }: { url: string }) {
  return url.startsWith("https://") ? (
    <a href={url} target="_blank" rel="noreferrer noopener" className={externalLink}>
      {url}
    </a>
  ) : (
    <span>{url}</span>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-2">
      <dt className="shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-right break-words">{children}</dd>
    </div>
  );
}

function Commands({ commands }: { commands: readonly BotCommand[] }) {
  return (
    <ul className="space-y-2" aria-label={t("bots.commands")}>
      {commands.map((command) => (
        <li key={command.name}>
          <p>
            <span className="font-medium">
              /<bdi>{command.name}</bdi>
            </span>{" "}
            <bdi className="text-muted-foreground">{command.description}</bdi>
          </p>
          {command.options.length > 0 ? (
            <ul className="mt-1 space-y-1 pl-4 text-muted-foreground">
              {command.options.map((option) => (
                <li key={option.name}>
                  <bdi className="text-foreground">{option.name}</bdi>{" "}
                  <span className="text-xs">
                    {optionTypeLabel(option.type)}, {option.required ? t("bots.option.required") : t("bots.option.optional")}
                  </span>
                  {": "}
                  <bdi>{option.description}</bdi>
                </li>
              ))}
            </ul>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

/** What a manifest says: who wrote it, what it may do and what it answers to. */
function ManifestFacts({ manifest, previous }: { manifest: BotManifest; previous?: string }) {
  return (
    <>
      <dl className="divide-y border-y text-sm">
        <Fact label={t("bots.col.slug")}>
          <span className="font-mono text-xs">{manifest.id}</span>
        </Fact>
        <Fact label={t("bots.col.version")}>
          <span className="tabular-nums">
            {previous === undefined ? "" : `${previous} → `}
            {manifest.version}
          </span>
        </Fact>
        <Fact label={t("bots.author")}>
          <bdi>{manifest.author.name}</bdi>
          {" · "}
          <Address url={manifest.author.url} />
        </Fact>
      </dl>
      <section className="space-y-2 text-sm">
        <h3 className="font-medium">{t("bots.permissions")}</h3>
        {manifest.permissions.length > 0 ? (
          <ul className="space-y-2">
            {manifest.permissions.map((name) => {
              const { label, more } = permissionLabel(name, manifest.id);
              return (
                <li key={name}>
                  {label}
                  {more ? <p className="text-muted-foreground">{more}</p> : null}
                </li>
              );
            })}
          </ul>
        ) : (
          <p className="text-muted-foreground">{t("bots.none")}</p>
        )}
      </section>
      <section className="space-y-2 text-sm">
        <h3 className="font-medium">{t("bots.commands")}</h3>
        {manifest.commands.length > 0 ? (
          <Commands commands={manifest.commands} />
        ) : (
          <p className="text-muted-foreground">{t("bots.none")}</p>
        )}
      </section>
    </>
  );
}

function ManifestHeader({ manifest, title }: { manifest: BotManifest; title: string }) {
  return (
    <DialogHeader>
      <DialogTitle>{title}</DialogTitle>
      <DialogDescription>
        <bdi>{manifest.name}</bdi>
        {": "}
        <bdi>{manifest.description}</bdi>
      </DialogDescription>
    </DialogHeader>
  );
}

/** A manifest file to choose, or its text to paste: both end as one piece of text. */
function ManifestInput({
  text,
  onText,
  disabled,
}: {
  text: string;
  onText: (text: string) => void;
  disabled: boolean;
}) {
  const fileId = useId();
  const textId = useId();
  const [unreadable, setUnreadable] = useState(false);

  async function choose(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    setUnreadable(false);
    try {
      onText(await readText(file));
    } catch {
      setUnreadable(true);
    }
  }

  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <Label htmlFor={fileId}>{t("bots.file")}</Label>
        <Input id={fileId} type="file" accept=".json,application/json" disabled={disabled} onChange={(e) => void choose(e)} />
        {unreadable ? <p className="text-xs text-danger">{t("bots.file.unreadable")}</p> : null}
      </div>
      <div className="space-y-2">
        <Label htmlFor={textId}>{t("bots.paste")}</Label>
        <textarea
          id={textId}
          className="ui-input h-40 w-full py-2 font-mono text-xs"
          spellCheck={false}
          autoComplete="off"
          value={text}
          disabled={disabled}
          onChange={(event) => onText(event.target.value)}
        />
      </div>
    </div>
  );
}

/** The credential a bot's worker connects with. Shown here once and kept nowhere. */
export function CredentialStep({
  name,
  token,
  replaced,
  onClose,
}: {
  name: string;
  token: string;
  /** An earlier credential stopped working when this one was made. */
  replaced: boolean;
  onClose: () => void;
}) {
  const id = useId();
  const [copied, setCopied] = useState<"yes" | "failed" | null>(null);

  async function copy() {
    try {
      await navigator.clipboard.writeText(token);
      setCopied("yes");
    } catch {
      setCopied("failed");
    }
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("bots.credential.title", { name })}</DialogTitle>
        <DialogDescription>{t("bots.credential.once")}</DialogDescription>
      </DialogHeader>
      <div className="space-y-2">
        <Label htmlFor={id}>{t("bots.credential.label")}</Label>
        <div className="flex gap-2">
          <Input
            id={id}
            readOnly
            value={token}
            className="font-mono text-xs"
            autoComplete="off"
            onFocus={(event) => event.currentTarget.select()}
          />
          <Button type="button" variant="secondary" onClick={() => void copy()}>
            {copied === "yes" ? t("bots.credential.copied") : t("bots.credential.copy")}
          </Button>
        </div>
        {copied === "failed" ? <p className="text-xs text-danger">{t("bots.credential.copyFailed")}</p> : null}
      </div>
      <p className="text-sm">{t("bots.credential.private")}</p>
      {replaced ? <p className="text-sm text-muted-foreground">{t("bots.credential.replaced")}</p> : null}
      <DialogFooter>
        <Button type="button" onClick={onClose} autoFocus>
          {t("bots.credential.done")}
        </Button>
      </DialogFooter>
    </>
  );
}

/** A name and an address for whoever runs a bot. */
function OperatorFields({
  value,
  onChange,
  cause,
  disabled,
}: {
  value: BotParty;
  onChange: (value: BotParty) => void;
  cause: unknown;
  disabled: boolean;
}) {
  const nameId = useId();
  const urlId = useId();
  const nameFault = operatorFault(cause, "name");
  const urlFault = operatorFault(cause, "url");
  return (
    <div className="space-y-4">
      <div className="space-y-2">
        <Label htmlFor={nameId}>{t("bots.operator.name")}</Label>
        <Input
          id={nameId}
          required
          value={value.name}
          disabled={disabled}
          aria-invalid={nameFault !== null}
          autoComplete="off"
          onChange={(event) => onChange({ ...value, name: event.target.value })}
        />
        {nameFault ? <p className="text-xs text-danger">{nameFault}</p> : null}
      </div>
      <div className="space-y-2">
        <Label htmlFor={urlId}>{t("bots.operator.url")}</Label>
        <Input
          id={urlId}
          required
          type="url"
          value={value.url}
          disabled={disabled}
          aria-invalid={urlFault !== null}
          autoComplete="off"
          placeholder="https://"
          onChange={(event) => onChange({ ...value, url: event.target.value })}
        />
        {urlFault ? <p className="text-xs text-danger">{urlFault}</p> : null}
      </div>
    </div>
  );
}

/**
 * Admitting a bot: a manifest file, a review of what it says, who is to run
 * it, and then the credential. Nothing is stored before the last step.
 */
export function AdmitStep({
  onAdmitted,
  onCancel,
}: {
  /** The bot is in the catalog. The token is null when the same file had been admitted before. */
  onAdmitted: (admitted: Admitted) => void;
  onCancel: () => void;
}) {
  const [text, setText] = useState("");
  const [review, setReview] = useState<{ read: BotReview; text: string } | null>(null);
  const [operator, setOperator] = useState<BotParty>({ name: "", url: "" });
  const { pending, failure, cause, attempt } = useAttempt();

  function read(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void attempt(async () => {
      const found = await botApi.review(text);
      // The operator starts as the author, and the owner changes it when somebody else runs the worker.
      setOperator({ name: found.manifest.author.name, url: found.manifest.author.url });
      setReview({ read: found, text });
    });
  }

  if (review === null) {
    return (
      <>
        <DialogHeader>
          <DialogTitle>{t("bots.admit")}</DialogTitle>
          <DialogDescription>{t("bots.admit.intro")}</DialogDescription>
        </DialogHeader>
        <form className="space-y-4" onSubmit={read}>
          <ManifestInput text={text} onText={setText} disabled={pending} />
          <FailureAlert failure={failure} />
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onCancel}>
              {t("bots.cancel")}
            </Button>
            <Button type="submit" disabled={pending || text.trim() === ""}>
              {pending ? <Spinner /> : null}
              {t("bots.review")}
            </Button>
          </DialogFooter>
        </form>
      </>
    );
  }

  const { manifest, existing } = review.read;
  return (
    <>
      <ManifestHeader manifest={manifest} title={t("bots.admit.review")} />
      <ManifestFacts manifest={manifest} />
      {existing ? (
        <Alert>
          <AlertDescription>{t("bots.admit.exists", { version: existing.version })}</AlertDescription>
        </Alert>
      ) : null}
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          void attempt(async () => {
            onAdmitted(await botApi.admit(review.text, { name: operator.name.trim(), url: operator.url.trim() }));
          });
        }}
      >
        <section className="space-y-3 text-sm">
          <h3 className="font-medium">{t("bots.operator")}</h3>
          <p className="text-muted-foreground">{t("bots.operator.why")}</p>
          <OperatorFields value={operator} onChange={setOperator} cause={cause} disabled={pending} />
        </section>
        <FailureAlert failure={failure} />
        <DialogFooter>
          <Button type="button" variant="secondary" disabled={pending} onClick={() => setReview(null)}>
            {t("bots.back")}
          </Button>
          <Button type="submit" disabled={pending || existing !== null}>
            {pending ? <Spinner /> : null}
            {t("bots.admit.confirm")}
          </Button>
        </DialogFooter>
      </form>
    </>
  );
}

/**
 * A newer revision of a bot: its differences against the approved one, what
 * kind of update that makes, and what the owner has to do first.
 */
export function UpdateStep({
  bot,
  onUpdated,
  onClose,
}: {
  bot: CockpitBot;
  /** The revision was approved; the list has to be read again. */
  onUpdated: (updated: Updated) => void;
  onClose: () => void;
}) {
  const [text, setText] = useState("");
  const [review, setReview] = useState<{ read: BotReview; text: string } | null>(null);
  const [done, setDone] = useState<Updated | null>(null);
  const { pending, failure, attempt, fail } = useAttempt();

  function read(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void attempt(async () => {
      const found = await botApi.review(text);
      // The review does not say whose file this is: only that a bot with its slug exists, or not.
      if (found.existing?.id !== bot.id) {
        fail(t("bots.err.slugMismatch"));
        return;
      }
      setReview({ read: found, text });
    });
  }

  if (done !== null) {
    return (
      <>
        <DialogHeader>
          <DialogTitle>{t("bots.update.done", { name: bot.name, version: done.bot.version })}</DialogTitle>
          <DialogDescription>{t("bots.update.result", { moved: done.moved, pinned: done.pinned })}</DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button type="button" onClick={onClose} autoFocus>
            {t("bots.credential.done")}
          </Button>
        </DialogFooter>
      </>
    );
  }

  if (review === null || review.read.existing === null) {
    return (
      <>
        <DialogHeader>
          <DialogTitle>{t("bots.update.title", { name: bot.name })}</DialogTitle>
          <DialogDescription>{t("bots.update.intro", { version: bot.version })}</DialogDescription>
        </DialogHeader>
        <form className="space-y-4" onSubmit={read}>
          <ManifestInput text={text} onText={setText} disabled={pending} />
          <FailureAlert failure={failure} />
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose}>
              {t("bots.cancel")}
            </Button>
            <Button type="submit" disabled={pending || text.trim() === ""}>
              {pending ? <Spinner /> : null}
              {t("bots.review")}
            </Button>
          </DialogFooter>
        </form>
      </>
    );
  }

  const { manifest, existing } = review.read;
  return (
    <>
      <ManifestHeader manifest={manifest} title={t("bots.update.review", { name: bot.name })} />
      <ManifestFacts manifest={manifest} previous={existing.version} />
      <section className="space-y-2 text-sm">
        <h3 className="font-medium">{t("bots.update.differences")}</h3>
        {existing.difference.changes.length > 0 ? (
          <ul className="list-disc space-y-1 pl-5" aria-label={t("bots.update.differences")}>
            {existing.difference.changes.map((change, index) => (
              <li key={index}>{describeChange(change, manifest.id)}</li>
            ))}
          </ul>
        ) : (
          <p className="text-muted-foreground">{t("bots.update.noDifferences")}</p>
        )}
        <p>{t(KIND_EXPLANATION[existing.difference.kind])}</p>
      </section>
      <Alert>
        <AlertDescription>{t("bots.update.order")}</AlertDescription>
      </Alert>
      <FailureAlert failure={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" disabled={pending} onClick={() => setReview(null)} autoFocus>
          {t("bots.back")}
        </Button>
        <Button
          type="button"
          disabled={pending}
          onClick={() =>
            void attempt(async () => {
              const updated = await botApi.update(bot.id, review.text);
              setDone(updated);
              onUpdated(updated);
            })
          }
        >
          {pending ? <Spinner /> : null}
          {t("bots.update.approve", { version: manifest.version })}
        </Button>
      </DialogFooter>
    </>
  );
}

/** Another operator for a bot: what it suspends, and that the credential is replaced. */
export function OperatorStep({
  bot,
  onSaved,
  onCancel,
}: {
  bot: CockpitBot;
  /** The operator was changed. The token is the new credential, shown once. */
  onSaved: (token: string | null) => void;
  onCancel: () => void;
}) {
  const [operator, setOperator] = useState<BotParty>(bot.operator);
  const { pending, failure, cause, attempt } = useAttempt();
  const unchanged = operator.name.trim() === bot.operator.name && operator.url.trim() === bot.operator.url;

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("bots.operator.title", { name: bot.name })}</DialogTitle>
        <DialogDescription>{t("bots.operator.why")}</DialogDescription>
      </DialogHeader>
      <form
        className="space-y-4"
        onSubmit={(event) => {
          event.preventDefault();
          void attempt(async () => {
            const { token } = await botApi.edit(bot.id, { operator: { name: operator.name.trim(), url: operator.url.trim() } });
            onSaved(token);
          });
        }}
      >
        <OperatorFields value={operator} onChange={setOperator} cause={cause} disabled={pending} />
        <Alert>
          <AlertDescription>
            <p>{t("bots.operator.suspends", { count: bot.installations })}</p>
            <p className="mt-1">{t("bots.operator.rotates")}</p>
          </AlertDescription>
        </Alert>
        <FailureAlert failure={failure} />
        <DialogFooter>
          <Button type="button" variant="secondary" onClick={onCancel}>
            {t("bots.cancel")}
          </Button>
          <Button type="submit" variant="danger-solid" disabled={pending || unchanged}>
            {pending ? <Spinner /> : null}
            {t("bots.operator.save")}
          </Button>
        </DialogFooter>
      </form>
    </>
  );
}

/** Replacing a bot's credential: the old one stops working at once. */
export function RotateStep({
  bot,
  onRotated,
  onCancel,
}: {
  bot: CockpitBot;
  onRotated: (token: string) => void;
  onCancel: () => void;
}) {
  const { pending, failure, attempt } = useAttempt();

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("bots.rotate.title", { name: bot.name })}</DialogTitle>
        <DialogDescription>{t("bots.rotate.description")}</DialogDescription>
      </DialogHeader>
      <FailureAlert failure={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onCancel} autoFocus>
          {t("bots.cancel")}
        </Button>
        <Button
          type="button"
          variant="danger-solid"
          disabled={pending}
          onClick={() => void attempt(async () => onRotated(await botApi.rotate(bot.id)))}
        >
          {pending ? <Spinner /> : null}
          {t("bots.rotate")}
        </Button>
      </DialogFooter>
    </>
  );
}

/** Removing a bot, naming how many installations it retires. */
export function RemoveStep({
  bot,
  onRemoved,
  onCancel,
}: {
  bot: CockpitBot;
  onRemoved: () => void;
  onCancel: () => void;
}) {
  const { pending, failure, attempt } = useAttempt();

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("bots.remove.title", { name: bot.name })}</DialogTitle>
        <DialogDescription>{t("bots.remove.description", { count: bot.installations })}</DialogDescription>
      </DialogHeader>
      <FailureAlert failure={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onCancel} autoFocus>
          {t("bots.cancel")}
        </Button>
        <Button
          type="button"
          variant="danger-solid"
          disabled={pending}
          onClick={() =>
            void attempt(async () => {
              await botApi.remove(bot.id);
              onRemoved();
            })
          }
        >
          {pending ? <Spinner /> : null}
          {t("bots.remove")}
        </Button>
      </DialogFooter>
    </>
  );
}
