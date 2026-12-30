import {
  Alert,
  AlertDescription,
  Badge,
  Button,
  cx,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  Label,
  Spinner,
  Switch,
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from "@stellarr/ui";
import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";

import { t } from "../../i18n";
import { formatNumber, formatShortDateTime } from "../../i18n/format";
import {
  activityApi,
  categoryLabel,
  explain,
  filePlace,
  formatSize,
  formatStoredSize,
  FROM_FILE,
  permissionLabel,
  playersLabel,
  releaseTag,
  repositoryName,
  storedScopes,
  storesAnything,
  type ActivityArtwork,
  type ActivityChoice,
  type ActivityRelease,
  type InstalledActivity,
  type PackageReview,
  type StorageUsage,
  type StoredFile,
  type StoredScope,
} from "./library";
import { sendPackage, type PackageProgress } from "./package-upload";

/** An activity's icon, or its initial where the package ships none. */
export function ActivityIcon({
  artwork,
  name,
  className,
}: {
  artwork?: ActivityArtwork;
  name: string;
  className?: string;
}) {
  return (
    <span
      aria-hidden="true"
      className={cx(
        "flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-md border bg-background text-sm font-semibold",
        className,
      )}
    >
      {artwork?.icon ? <img src={artwork.icon} alt="" loading="lazy" className="size-full object-cover" /> : name.slice(0, 1)}
    </span>
  );
}

/** One attempt at a time: whether it is running, and why the last one failed. */
function useAttempt() {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  async function attempt(action: () => Promise<void>) {
    setPending(true);
    setFailure(null);
    try {
      await action();
    } catch (cause) {
      setFailure(explain(cause));
    } finally {
      setPending(false);
    }
  }

  return { pending, failure, attempt };
}

function Failure({ message }: { message: string | null }) {
  if (!message) return null;
  return (
    <Alert variant="destructive">
      <AlertDescription>{message}</AlertDescription>
    </Alert>
  );
}

const externalLink = "text-brand underline-offset-4 hover:underline";

/** A repository or release link, then the activity to take when it offers several. */
function RepositoryForm({ onReview, onCancel }: { onReview: (release: ActivityRelease) => void; onCancel: () => void }) {
  const [url, setUrl] = useState("");
  const [choices, setChoices] = useState<ActivityChoice[] | null>(null);
  const { pending, failure, attempt } = useAttempt();

  async function read(choice: ActivityChoice) {
    const result = await activityApi.review(choice.release, choice.id);
    if (!("current" in result)) onReview(result);
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    void attempt(async () => {
      setChoices(null);
      const found = await activityApi.discover(url);
      const only = found.entries.length === 1 ? found.entries[0] : undefined;
      // A repository with one activity goes straight to its review.
      if (only) await read(only);
      else setChoices(found.entries);
    });
  }

  return (
    <form className="space-y-4" onSubmit={submit}>
      <div className="space-y-2">
        <Label htmlFor="activity-url">{t("activities.url")}</Label>
        <Input
          id="activity-url"
          required
          type="url"
          value={url}
          onChange={(event) => setUrl(event.target.value)}
          placeholder="https://github.com/owner/repository"
          autoComplete="off"
          autoFocus
        />
      </div>
      {choices ? (
        <div className="space-y-2">
          <h3 className="text-sm font-medium">{t("activities.choose")}</h3>
          <ul className="divide-y rounded-md border">
            {choices.map((choice) => (
              <li key={choice.id}>
                <button
                  type="button"
                  disabled={pending}
                  onClick={() => void attempt(() => read(choice))}
                  className="flex w-full items-baseline gap-3 px-3 py-2.5 text-left text-sm outline-none hover:bg-accent focus-visible:bg-accent disabled:opacity-50"
                >
                  <span className="mr-auto font-medium">{choice.name}</span>
                  <span className="tabular-nums">{choice.version}</span>
                  <span className="w-20 text-right text-muted-foreground tabular-nums">
                    {formatSize(choice.bytes)}
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      <Failure message={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onCancel}>
          {t("activities.cancel")}
        </Button>
        <Button type="submit" disabled={pending}>
          {pending ? <Spinner /> : null}
          {t("activities.find")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** How much of the package is on the server, then that the server is reading it. */
function SendingPackage({ sent, total }: PackageProgress) {
  const share = Math.round((sent / total) * 100);
  return (
    <div className="space-y-2" role="status">
      <div className="h-1.5 overflow-hidden rounded-full bg-chart-track" aria-hidden="true">
        <div className="h-full bg-chart-1 transition-[width]" style={{ width: `${share}%` }} />
      </div>
      <p className="text-xs text-muted-foreground tabular-nums">
        {sent < total
          ? t("activities.file.sending", { done: formatSize(sent), total: formatSize(total) })
          : t("activities.file.reading")}
      </p>
    </div>
  );
}

/**
 * The ZIP `stellarr pack` writes, for an activity whose repository is private
 * or that has none. It is sent when the owner says so; closing the dialog or
 * leaving the form gives it up.
 */
function PackageForm({
  packageLimitBytes,
  update,
  onReview,
  onCancel,
}: {
  packageLimitBytes: number;
  /** The installation it must be a version of. */
  update?: InstalledActivity;
  onReview: (reviewed: PackageReview) => void;
  onCancel: () => void;
}) {
  const id = useId();
  const [file, setFile] = useState<File | null>(null);
  const [progress, setProgress] = useState<PackageProgress | null>(null);
  const { pending, failure, attempt } = useAttempt();
  const sending = useRef<AbortController | null>(null);
  useEffect(() => () => sending.current?.abort(), []);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!file) return;
    const controller = new AbortController();
    sending.current = controller;
    void attempt(async () => {
      try {
        if (file.size > packageLimitBytes) {
          throw new Error(t("activities.file.tooLarge"));
        }
        onReview(await sendPackage(file, { update: update?.install, signal: controller.signal, onProgress: setProgress }));
      } finally {
        setProgress(null);
      }
    });
  }

  return (
    <form className="space-y-4" onSubmit={submit}>
      <div className="space-y-2">
        <Label htmlFor={id}>{t("activities.file")}</Label>
        <Input
          id={id}
          type="file"
          accept=".zip,application/zip"
          disabled={pending}
          aria-describedby={`${id}-hint`}
          onChange={(event) => setFile(event.target.files?.[0] ?? null)}
        />
        <p id={`${id}-hint`} className="text-xs text-muted-foreground">
          {t("activities.file.hint", { limit: packageLimitBytes / 1024 / 1024 })}
        </p>
      </div>
      {progress ? <SendingPackage {...progress} /> : null}
      <Failure message={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onCancel}>
          {t("activities.cancel")}
        </Button>
        <Button type="submit" disabled={pending || !file}>
          {pending ? <Spinner /> : null}
          {t("activities.file.send")}
        </Button>
      </DialogFooter>
    </form>
  );
}

/** Where a new activity comes from: a repository on GitHub, or a file. */
export function AddStep({
  packageLimitBytes,
  onReview,
  onPackage,
  onCancel,
}: {
  onReview: (release: ActivityRelease) => void;
  packageLimitBytes: number;
  onPackage: (reviewed: PackageReview) => void;
  onCancel: () => void;
}) {
  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("activities.add")}</DialogTitle>
        <DialogDescription>{t("activities.intro")}</DialogDescription>
      </DialogHeader>
      <Tabs defaultValue="github">
        <TabsList aria-label={t("activities.from")}>
          <TabsTrigger value="github">{t("activities.from.github")}</TabsTrigger>
          <TabsTrigger value="file">{t("activities.from.file")}</TabsTrigger>
        </TabsList>
        <TabsContent value="github">
          <RepositoryForm onReview={onReview} onCancel={onCancel} />
        </TabsContent>
        <TabsContent value="file">
          <PackageForm packageLimitBytes={packageLimitBytes} onReview={onPackage} onCancel={onCancel} />
        </TabsContent>
      </Tabs>
    </>
  );
}

/** A newer package for an installation that came from a file. */
export function UpdateStep({
  packageLimitBytes,
  entry,
  onPackage,
  onCancel,
}: {
  entry: InstalledActivity;
  packageLimitBytes: number;
  onPackage: (reviewed: PackageReview) => void;
  onCancel: () => void;
}) {
  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("activities.file.updateTitle", { name: entry.manifest.name })}</DialogTitle>
        <DialogDescription>{t("activities.file.updateIntro", { version: entry.manifest.version })}</DialogDescription>
      </DialogHeader>
      <PackageForm packageLimitBytes={packageLimitBytes} update={entry} onReview={onPackage} onCancel={onCancel} />
    </>
  );
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-6 py-2">
      <dt className="shrink-0 text-muted-foreground">{label}</dt>
      <dd className="min-w-0 truncate text-right">{children}</dd>
    </div>
  );
}

/**
 * What a version is and what it may reach: its release, and the permissions
 * and hosts it asks for. Beside an installed version, `previous`, each
 * difference is named. For an installation, `history` says when it came and
 * when the server last looked for a newer release.
 */
function ReleaseFacts({
  release,
  previous,
  history,
}: {
  release: ActivityRelease;
  previous: InstalledActivity | null;
  history?: InstalledActivity;
}) {
  const { manifest } = release;
  const before = previous?.manifest;
  const droppedPermissions = before?.permissions.filter((name) => !manifest.permissions.includes(name)) ?? [];
  const droppedHosts = before?.connects.filter((old) => !manifest.connects.some((next) => next.host === old.host)) ?? [];
  const players = playersLabel(manifest.minPlayers, manifest.seats);
  const categories = manifest.categories ?? [];

  return (
    <>
      {release.artwork?.cover ? (
        <img src={release.artwork.cover} alt="" loading="lazy" className="h-28 w-full rounded-md object-cover" />
      ) : null}
      <dl className="divide-y border-y text-sm">
        <Fact label={t("activities.col.version")}>
          <span className="tabular-nums">
            {before ? `${before.version} → ` : ""}
            {manifest.version}
          </span>
        </Fact>
        {manifest.author ? (
          <Fact label={t("activities.author")}>
            {manifest.author.url ? (
              <a href={manifest.author.url} target="_blank" rel="noreferrer" className={externalLink}>
                {manifest.author.name}
              </a>
            ) : (
              manifest.author.name
            )}
          </Fact>
        ) : null}
        {categories.length > 0 ? (
          <Fact label={t("activities.categories")}>{categories.map(categoryLabel).join(", ")}</Fact>
        ) : null}
        {players === null ? null : (
          <Fact label={t("activities.players")}>
            <span className="tabular-nums">{players}</span>
          </Fact>
        )}
        <Fact label={t("activities.col.source")}>
          {release.source === FROM_FILE ? (
            t("activities.from.file")
          ) : (
            <a href={release.source} target="_blank" rel="noreferrer" className={externalLink}>
              {repositoryName(release.source)}
            </a>
          )}
        </Fact>
        {release.release ? (
          <Fact label={t("activities.release")}>
            <a href={release.release} target="_blank" rel="noreferrer" className={externalLink}>
              {releaseTag(release.release)}
            </a>
          </Fact>
        ) : null}
        {release.revision ? (
          <Fact label={t("activities.commit")}>
            <span className="font-mono text-xs" title={release.revision}>
              {release.revision.slice(0, 7)}
            </span>
          </Fact>
        ) : (
          // The same sixteen characters `stellarr pack` puts in the file's name.
          <Fact label="SHA-256">
            <span className="font-mono text-xs" title={release.digest}>
              {release.digest.slice(0, 16)}
            </span>
          </Fact>
        )}
        <Fact label={t("activities.col.size")}>
          <span className="tabular-nums">{formatSize(release.bytes)}</span>
        </Fact>
        {history?.installedAt ? (
          <Fact label={t("activities.installedAt")}>{formatShortDateTime(history.installedAt)}</Fact>
        ) : null}
        {history?.updatedAt && history.updatedAt !== history.installedAt ? (
          <Fact label={t("activities.updatedAt")}>{formatShortDateTime(history.updatedAt)}</Fact>
        ) : null}
        {history?.check ? (
          <Fact label={t("activities.checkedAt")}>{formatShortDateTime(history.check.checkedAt)}</Fact>
        ) : null}
      </dl>

      <section className="space-y-2 text-sm">
        <h3 className="font-medium">{t("activities.permissions")}</h3>
        {manifest.permissions.length > 0 || droppedPermissions.length > 0 ? (
          <ul className="space-y-2">
            {manifest.permissions.map((name) => (
              <li key={name} className="flex items-start justify-between gap-3">
                <span>{permissionLabel(name)}</span>
                {before && !before.permissions.includes(name) ? (
                  <Badge variant="warning">{t("activities.added")}</Badge>
                ) : null}
              </li>
            ))}
            {droppedPermissions.map((name) => (
              <li key={name} className="flex items-start justify-between gap-3 text-muted-foreground">
                <span>{permissionLabel(name)}</span>
                <Badge variant="outline">{t("activities.removed")}</Badge>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-muted-foreground">{t("activities.none")}</p>
        )}
      </section>

      <section className="space-y-2 text-sm">
        <h3 className="font-medium">{t("activities.hosts")}</h3>
        {manifest.connects.length > 0 || droppedHosts.length > 0 ? (
          <ul className="space-y-2">
            {manifest.connects.map(({ host, why }) => (
              <li key={host} className="flex items-start justify-between gap-3">
                <span className="min-w-0">
                  <span className="block font-medium break-all">{host}</span>
                  <span className="block text-muted-foreground">{why}</span>
                </span>
                {before && !before.connects.some((old) => old.host === host && old.why === why) ? (
                  <Badge variant="warning">{t("activities.changed")}</Badge>
                ) : null}
              </li>
            ))}
            {droppedHosts.map(({ host }) => (
              <li key={host} className="flex items-start justify-between gap-3 text-muted-foreground">
                <span className="min-w-0 break-all">{host}</span>
                <Badge variant="outline">{t("activities.removed")}</Badge>
              </li>
            ))}
          </ul>
        ) : (
          <p className="text-muted-foreground">{t("activities.none")}</p>
        )}
      </section>
    </>
  );
}

function ReleaseHeader({ release }: { release: ActivityRelease }) {
  return (
    <DialogHeader>
      <div className="flex items-center gap-3">
        <ActivityIcon artwork={release.artwork} name={release.manifest.name} className="size-11 text-base" />
        <DialogTitle>{release.manifest.name}</DialogTitle>
      </div>
      <DialogDescription>{release.manifest.description}</DialogDescription>
    </DialogHeader>
  );
}

/** The review before a first install, or before an update of `current`. */
export function ReviewStep({
  release,
  current,
  onConfirm,
  onCancel,
}: {
  release: ActivityRelease;
  current: InstalledActivity | null;
  /** Installs the release; rejects with the reason when the server refuses. */
  onConfirm: () => Promise<void>;
  onCancel: () => void;
}) {
  const { pending, failure, attempt } = useAttempt();

  return (
    <>
      <ReleaseHeader release={release} />
      <ReleaseFacts release={release} previous={current} />
      <Failure message={failure} />
      <DialogFooter>
        {/* Focus starts on the way out, so Enter alone never installs. */}
        <Button type="button" variant="secondary" onClick={onCancel} autoFocus>
          {t("activities.cancel")}
        </Button>
        <Button type="button" disabled={pending} onClick={() => void attempt(onConfirm)}>
          {pending ? <Spinner /> : null}
          {current ? t("activities.update") : t("activities.install")}
        </Button>
      </DialogFooter>
    </>
  );
}

/** What an installation keeps in shared storage; null until the server answers, and when it cannot. */
function useStorageUsage(install: string) {
  const [usage, setUsage] = useState<StorageUsage | null>(null);
  const [unread, setUnread] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    activityApi.storage(install, controller.signal).then(setUsage, () => {
      if (!controller.signal.aborted) setUnread(true);
    });
    return () => controller.abort();
  }, [install]);

  return { usage, unread, setUsage };
}

/**
 * The files an activity keeps, a page at a time in a fixed order, each with
 * who sent it, where, and a delete of its own that asks first.
 */
function StoredFiles({ install, onUsage }: { install: string; onUsage: (usage: StorageUsage) => void }) {
  const [files, setFiles] = useState<StoredFile[]>([]);
  const [next, setNext] = useState<string | null>(null);
  const [read, setRead] = useState<"loading" | "failed" | "ready">("loading");
  const [deleting, setDeleting] = useState<string | null>(null);
  const { pending, failure, attempt } = useAttempt();

  useEffect(() => {
    const controller = new AbortController();
    activityApi.storedFiles(install, null, controller.signal).then(
      (page) => {
        setFiles(page.items);
        setNext(page.next);
        setRead("ready");
      },
      () => {
        if (!controller.signal.aborted) setRead("failed");
      },
    );
    return () => controller.abort();
  }, [install]);

  async function more(after: string) {
    const page = await activityApi.storedFiles(install, after);
    setFiles((current) => [...current, ...page.items]);
    setNext(page.next);
  }

  if (read !== "ready") {
    return <p className="text-muted-foreground">{t(read === "failed" ? "activities.storage.file.failed" : "activities.storage.file.loading")}</p>;
  }
  return (
    <div className="space-y-2">
      <h4 className="font-medium">{t("activities.storage.files")}</h4>
      <Table>
        <TableHeader>
          <TableRow>
            <TableHead>{t("activities.storage.file.name")}</TableHead>
            <TableHead>{t("activities.storage.file.author")}</TableHead>
            <TableHead>{t("activities.storage.file.place")}</TableHead>
            <TableHead className="text-right">{t("activities.col.size")}</TableHead>
            <TableHead>{t("activities.storage.file.added")}</TableHead>
            <TableHead>
              <span className="sr-only">{t("activities.storage.file.delete")}</span>
            </TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {files.map((file) => (
            <TableRow key={file.id}>
              <TableCell className="max-w-48 truncate" title={file.name}>
                {file.name}
              </TableCell>
              <TableCell>{file.author.name ?? file.author.id}</TableCell>
              <TableCell>{filePlace(file)}</TableCell>
              <TableCell className="text-right tabular-nums">{formatStoredSize(file.size)}</TableCell>
              <TableCell>{formatShortDateTime(new Date(file.createdAt).toISOString())}</TableCell>
              <TableCell className="text-right">
                {deleting === file.id ? (
                  <span className="flex justify-end gap-1">
                    <Button type="button" size="sm" variant="secondary" onClick={() => setDeleting(null)}>
                      {t("activities.cancel")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="danger-solid"
                      disabled={pending}
                      aria-label={t("activities.storage.file.deleteNamed", { name: file.name })}
                      onClick={() =>
                        void attempt(async () => {
                          onUsage(await activityApi.deleteStoredFile(install, file.id));
                          setFiles((current) => current.filter((item) => item.id !== file.id));
                          setDeleting(null);
                        })
                      }
                    >
                      {pending ? <Spinner /> : null}
                      {t("activities.storage.file.delete")}
                    </Button>
                  </span>
                ) : (
                  <Button
                    type="button"
                    size="sm"
                    variant="quiet"
                    aria-label={t("activities.storage.file.deleteNamed", { name: file.name })}
                    onClick={() => setDeleting(file.id)}
                  >
                    {t("activities.storage.file.delete")}
                  </Button>
                )}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
      {next === null ? null : (
        <Button type="button" size="sm" variant="secondary" disabled={pending} onClick={() => void attempt(() => more(next))}>
          {t("activities.storage.file.more")}
        </Button>
      )}
      <Failure message={failure} />
    </div>
  );
}

/**
 * What the activity keeps for everyone, on the instance and on channels, and
 * a way to delete all of it. Shown when the activity asks for shared storage,
 * or still keeps some after a version that no longer asks.
 */
function StoredData({ entry }: { entry: InstalledActivity }) {
  const { usage, unread, setUsage } = useStorageUsage(entry.install);
  const [confirming, setConfirming] = useState(false);
  const { pending, failure, attempt } = useAttempt();
  const kept = usage !== null && storesAnything(usage);
  if (!entry.manifest.permissions.includes("storage.shared") && !kept) return null;

  const rows: [string, StoredScope][] = usage
    ? [
        [t("activities.storage.instance"), usage.instance],
        [t("activities.storage.channels", { count: formatNumber(usage.channel.channels) }), usage.channel],
        [t("activities.storage.mine", { count: formatNumber(usage.mine.accounts) }), usage.mine],
      ]
    : [];

  return (
    <section className="space-y-2 text-sm">
      <h3 className="font-medium">{t("activities.storage")}</h3>
      {usage === null ? (
        <p className="text-muted-foreground">{t(unread ? "activities.storage.failed" : "activities.storage.loading")}</p>
      ) : !kept ? (
        <p className="text-muted-foreground">{t("activities.storage.empty")}</p>
      ) : (
        <>
          <Table className="tabular-nums">
            <TableHeader>
              <TableRow>
                <TableHead>{t("activities.storage.scope")}</TableHead>
                <TableHead className="text-right">{t("activities.storage.records")}</TableHead>
                <TableHead className="text-right">{t("activities.col.size")}</TableHead>
                <TableHead className="text-right">{t("activities.storage.boards")}</TableHead>
                <TableHead className="text-right">{t("activities.storage.entries")}</TableHead>
                <TableHead className="text-right">{t("activities.storage.files")}</TableHead>
                <TableHead className="text-right">{t("activities.storage.fileSize")}</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {rows.map(([label, scope]) => (
                <TableRow key={label}>
                  <TableHead scope="row">{label}</TableHead>
                  <TableCell className="text-right">{formatNumber(scope.records)}</TableCell>
                  <TableCell className="text-right">{formatStoredSize(scope.recordBytes)}</TableCell>
                  <TableCell className="text-right">{formatNumber(scope.boards)}</TableCell>
                  <TableCell className="text-right">{formatNumber(scope.entries)}</TableCell>
                  <TableCell className="text-right">{formatNumber(scope.files)}</TableCell>
                  <TableCell className="text-right">{formatStoredSize(scope.fileBytes)}</TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
          {usage.mine.accounts > 0 ? <p className="text-muted-foreground">{t("activities.storage.mineNote")}</p> : null}
          {usage.instance.files + usage.channel.files > 0 ? <StoredFiles install={entry.install} onUsage={setUsage} /> : null}
          {confirming ? (
            <Alert variant="destructive">
              <AlertDescription className="space-y-3">
                <p>{t("activities.storage.wipeConfirm")}</p>
                <span className="flex justify-end gap-2">
                  <Button type="button" size="sm" variant="secondary" onClick={() => setConfirming(false)}>
                    {t("activities.cancel")}
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    variant="danger-solid"
                    disabled={pending}
                    onClick={() =>
                      void attempt(async () => {
                        setUsage(await activityApi.wipeStorage(entry.install));
                        setConfirming(false);
                      })
                    }
                  >
                    {pending ? <Spinner /> : null}
                    {t("activities.storage.wipe")}
                  </Button>
                </span>
              </AlertDescription>
            </Alert>
          ) : (
            <Button type="button" size="sm" variant="danger" onClick={() => setConfirming(true)}>
              {t("activities.storage.wipe")}
            </Button>
          )}
          <Failure message={failure} />
        </>
      )}
    </section>
  );
}

/** Whether players' devices may keep the activity's files between sessions. */
function KeptFiles({ entry, onChange }: { entry: InstalledActivity; onChange: () => void }) {
  const id = useId();
  const [keep, setKeep] = useState(entry.keepFiles);
  const { pending, failure, attempt } = useAttempt();

  function change(next: boolean) {
    void attempt(async () => {
      await activityApi.manage(entry.install, next ? "keepFiles" : "dropFiles");
      setKeep(next);
      onChange();
    });
  }

  return (
    <section className="space-y-2 text-sm">
      <div className="flex items-start justify-between gap-6">
        <Label htmlFor={id}>{t("activities.keepFiles")}</Label>
        <Switch id={id} checked={keep} disabled={pending} onCheckedChange={change} aria-describedby={`${id}-note`} />
      </div>
      <p id={`${id}-note`} className="text-muted-foreground">
        {t("activities.keepFiles.note")}
      </p>
      <Failure message={failure} />
    </section>
  );
}

/** What is installed, in full: the table has room for a summary only. */
export function DetailsStep({
  entry,
  onChange,
  onClose,
}: {
  entry: InstalledActivity;
  /** The installation changed, so the library is out of date. */
  onChange: () => void;
  onClose: () => void;
}) {
  return (
    <>
      <ReleaseHeader release={entry} />
      <ReleaseFacts release={entry} previous={null} history={entry} />
      <KeptFiles entry={entry} onChange={onChange} />
      <StoredData entry={entry} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onClose} autoFocus>
          {t("common.close")}
        </Button>
      </DialogFooter>
    </>
  );
}

export function UninstallStep({
  entry,
  onConfirm,
  onCancel,
}: {
  entry: InstalledActivity;
  onConfirm: () => Promise<void>;
  onCancel: () => void;
}) {
  const { pending, failure, attempt } = useAttempt();
  const { usage } = useStorageUsage(entry.install);
  const total = (field: keyof StoredScope) => (usage ? storedScopes(usage).reduce((sum, scope) => sum + scope[field], 0) : 0);
  const records = total("records");
  const bytes = total("recordBytes");
  const entries = total("entries");
  const files = total("files");
  const fileBytes = total("fileBytes");

  return (
    <>
      <DialogHeader>
        <DialogTitle>{t("activities.uninstall.title", { name: entry.manifest.name })}</DialogTitle>
        <DialogDescription>{t("activities.confirmRemove")}</DialogDescription>
      </DialogHeader>
      {usage && storesAnything(usage) ? (
        <p className="text-sm">
          {t("activities.uninstall.storage", {
            records: formatNumber(records),
            size: formatStoredSize(bytes),
            entries: formatNumber(entries),
            files: formatNumber(files),
            fileSize: formatStoredSize(fileBytes),
          })}
        </p>
      ) : null}
      <Failure message={failure} />
      <DialogFooter>
        <Button type="button" variant="secondary" onClick={onCancel} autoFocus>
          {t("activities.cancel")}
        </Button>
        <Button type="button" variant="danger-solid" disabled={pending} onClick={() => void attempt(onConfirm)}>
          {pending ? <Spinner /> : null}
          {t("activities.uninstall")}
        </Button>
      </DialogFooter>
    </>
  );
}
