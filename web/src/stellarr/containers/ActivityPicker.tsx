import { useEffect, useId, useState, type CSSProperties, type ReactNode } from "react";

import { Button } from "@stellarr/ui";
import { Icon } from "@stellarr/icons";
import { ActivityIcon, toneOf } from "@/components/activities/ActivityIcon";
import { Avatar } from "@/components/primitives/Avatar";
import { useConfirm } from "@/components/primitives/ConfirmDialog";
import { DialogClose } from "@/components/primitives/DialogClose";
import { Modal } from "@/components/primitives/Modal";
import type { InterfaceLocale } from "@/i18n";
import {
  ACTIVITY_CATEGORIES,
  activitiesApi,
  ActivityRequestError,
  deviceClass,
  isFull,
  PERSONAL,
  type ActivityCategory,
  type ActivityEntry,
  type ActivityLibrary,
  type ActivityOwner,
  type ActivitySummary,
} from "@/lib/activities/api";
import { refusalText, UNSUPPORTED_ON } from "@/lib/activities/reasons";
import { initials, pluralForm } from "@/lib/format/format";
import {
  useActivities,
  useDirectory,
  useFriends,
  useLanguage,
  useSession,
  useUi,
  type PickerRequest,
} from "@/state/hooks";

/** Cockpit's page for installing activities; outside this app's router. */
const COCKPIT_ACTIVITIES = "/cockpit/activities";
/** From this many entries the list is worth searching. */
const SEARCH_FROM = 4;
/** A category of the picker's list, all of them, or what names none. */
type Group = "all" | ActivityCategory | "other";
type Translate = ReturnType<typeof useLanguage>["t"];
/** Retries after a failed list: 3, 6, 12 s and on, never more than 30 s apart. */
const retryDelayMs = (failures: number) => Math.min(3000 * 2 ** failures, 30_000);

interface Failure {
  status: number;
  /** How many tries in a row have failed. */
  count: number;
  retryAt: number;
}

/**
 * The one place an activity is picked: for the channel you are in, for
 * yourself, or, for the host, in place of the one that runs. Laid out as the
 * settings are: the categories the manifests name on the left, the cards on
 * the right.
 *
 * A card is pressed whole; it says what a press does on the pointer and to
 * assistive tech, and a card that cannot run here says why instead.
 */
export function ActivityPicker() {
  const { picker, closePicker } = useActivities();
  const titleId = useId();
  const [shown, setShown] = useState<PickerRequest | null>(picker);
  if (picker !== null && picker !== shown) setShown(picker);

  if (shown === null) return null;
  return (
    <Modal open={picker !== null} onClose={closePicker} labelledBy={titleId} className="act-modal act-picker" exitMs={200}>
      <PickerCard
        key={shown.scope === "voice" ? shown.channelId : PERSONAL}
        request={shown}
        titleId={titleId}
        onClose={closePicker}
      />
    </Modal>
  );
}

function PickerCard({ request, titleId, onClose }: { request: PickerRequest; titleId: string; onClose: () => void }) {
  const { t, locale } = useLanguage();
  const activities = useActivities();
  const ui = useUi();
  const friends = useFriends();
  const directory = useDirectory();
  const { connection, user } = useSession();
  const confirm = useConfirm();

  const online = connection === "connected";
  const voice = request.scope === "voice";
  const place = request.scope === "voice" ? request.channelId : PERSONAL;
  const [device] = useState(deviceClass);
  const selfId = user?.id ?? "";

  const [library, setLibrary] = useState<ActivityLibrary | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [now, setNow] = useState(() => Date.now());
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState<Group>("all");
  const [pending, setPending] = useState<string | null>(null);
  const [refused, setRefused] = useState<Readonly<Record<string, string>>>({});

  useEffect(() => {
    if (!online) return;
    const controller = new AbortController();
    activitiesApi.list(place, { device }, controller.signal).then(
      (next) => {
        if (controller.signal.aborted) return;
        setLibrary(next);
        setFailure(null);
      },
      (cause: unknown) => {
        if (controller.signal.aborted) return;
        const status = cause instanceof ActivityRequestError ? cause.status : 0;
        setFailure((previous) => {
          const count = (previous?.count ?? 0) + 1;
          return { status, count, retryAt: Date.now() + retryDelayMs(count - 1) };
        });
      },
    );
    return () => controller.abort();
  }, [place, device, online, attempt]);

  // Tries again on its own, saying when, until the server answers.
  useEffect(() => {
    if (failure === null || !online) return;
    const tick = setInterval(() => setNow(Date.now()), 1000);
    const retry = setTimeout(() => setAttempt((count) => count + 1), Math.max(0, failure.retryAt - Date.now()));
    return () => {
      clearInterval(tick);
      clearTimeout(retry);
    };
  }, [failure, online]);

  const nameOf = (id: string) =>
    id === selfId ? (user?.displayName ?? "") : (directory.members.find((member) => member.id === id)?.displayName ?? "");
  const list = (names: string[]) => new Intl.ListFormat(locale, { type: "conjunction" }).format(names);

  const live: ActivitySummary | null = voice
    ? (activities.live.get(place) ?? library?.live ?? null)
    : null;
  const channel = voice ? directory.channelName(place) : "";
  const running = voice ? live : null;
  const mine = voice ? activities.voice : activities.personal;
  const inert = !online || failure !== null;

  const entries = library?.activities ?? [];
  // The groups the manifests name, in the picker's order, and the rest.
  const groups = ACTIVITY_CATEGORIES.filter((category) => entries.some((entry) => entry.categories.includes(category)));
  const unsorted = entries.some((entry) => entry.categories.length === 0);
  const tabs: Group[] = groups.length === 0 ? [] : ["all", ...groups, ...(unsorted ? (["other"] as const) : [])];
  const current: Group = tabs.includes(group) ? group : "all";
  const inGroup = (entry: ActivityEntry, which: Group) =>
    which === "all" || (which === "other" ? entry.categories.length === 0 : entry.categories.includes(which));
  const needle = query.trim().toLocaleLowerCase(locale);
  const matches = (entry: ActivityEntry) =>
    needle === "" ||
    `${entry.name} ${entry.description} ${entry.author?.name ?? ""}`.toLocaleLowerCase(locale).includes(needle);
  const shown = entries.filter((entry) => inGroup(entry, current) && matches(entry));
  const groupName = (which: Group) => t(`activities.category.${which}`);

  const forget = (install: string) =>
    setRefused((before) => {
      const rest = { ...before };
      delete rest[install];
      return rest;
    });

  const start = async (entry: ActivityEntry, target: string, replace: boolean) => {
    setPending(entry.install);
    forget(entry.install);
    try {
      await activities.launch(
        target,
        { install: entry.install, name: entry.name, icon: entry.icon, seats: entry.seats },
        replace ? { replace: true } : {},
      );
    } catch (cause) {
      setRefused((before) => ({ ...before, [entry.install]: refusalText(t, cause, device) }));
    } finally {
      setPending(null);
    }
  };

  const showWindow = () => {
    ui.showActivityWindow();
    onClose();
  };

  const choose = async (entry: ActivityEntry) => {
    if (pending !== null || inert) return;
    if (!voice && mine?.install === entry.install) {
      showWindow();
      return;
    }
    if (voice && request.change && running !== null) {
      if (running.install === entry.install) {
        onClose();
        return;
      }
      const others = running.participants.filter((id) => id !== selfId).map(nameOf).filter(Boolean);
      const swap = await confirm({
        title: t("activities.swapTitle", { current: running.name, next: entry.name }),
        description: t("activities.swapDetail", { current: running.name, channel, next: entry.name }),
        subject: {
          kind: "item",
          name: running.name,
          detail: others.length > 0 ? t("activities.insideNames", { names: list(others) }) : t("activities.insideOnlyYou"),
          mark: running.icon === null ? { icon: "game" } : { image: running.icon },
        },
        confirmLabel: t("activities.swap"),
        cancelLabel: t("common.cancel"),
      });
      if (swap) await start(entry, place, true);
      return;
    }
    await start(entry, place, false);
  };

  // On a voice channel the Solo pill opens the activity for you alone, in its window.
  const chooseSolo = async (entry: ActivityEntry) => {
    if (pending !== null || inert) return;
    if (activities.personal?.install === entry.install) {
      showWindow();
      return;
    }
    await start(entry, PERSONAL, false);
  };

  const actionOf = (entry: ActivityEntry): string => {
    if (pending === entry.install) return t("activities.launching");
    if (!voice && mine?.install === entry.install) return t("activities.back");
    if (voice && request.change && running?.install === entry.install) return t("activities.back");
    if (voice && request.change) return t("activities.swap");
    return voice ? t("activities.launchHere", { channel }) : t("activities.launchSolo");
  };

  let top = null;
  if (voice && running !== null && request.change) {
    const others = running.participants.filter((id) => id !== selfId).map(nameOf).filter(Boolean);
    top = (
      <TopRow
        caption={t("activities.runningHere")}
        summary={running}
        detail={others.length > 0 ? t("activities.youHostWith", { names: list(others) }) : t("activities.youHost")}
      >
        <Button type="button" variant="secondary" size="sm" onClick={onClose}>
          {t("activities.back")}
        </Button>
      </TopRow>
    );
  } else if (voice && running !== null && activities.voice?.place !== place) {
    const full = isFull(running);
    top = (
      <TopRow
        caption={t("activities.runningHere")}
        summary={running}
        detail={t("activities.inside", { count: running.participants.length })}
      >
        {full ? (
          <span className="act-full" title={t("activities.fullDetail", { count: running.participants.length, seats: running.seats ?? 0 })}>
            {t("activities.full")}
          </span>
        ) : (
          <Button
            type="button"
            variant="primary"
            size="sm"
            onClick={() => {
              activities.join(place);
              onClose();
            }}
          >
            {t("activities.join")}
          </Button>
        )}
      </TopRow>
    );
  } else if (!voice && activities.personal !== null) {
    const session = activities.personal;
    top = (
      <TopRow
        summary={{ install: session.install, name: session.title, icon: session.icon }}
        detail={t("activities.runningBackground")}
      >
        <Button type="button" variant="secondary" size="sm" onClick={() => activities.leave("personal")}>
          {t("activities.close")}
        </Button>
        <Button type="button" variant="primary" size="sm" onClick={showWindow}>
          {t("activities.back")}
        </Button>
      </TopRow>
    );
  }

  let body;
  if (library === null && online && failure === null) {
    body = <Skeleton label={t("common.loading")} />;
  } else if (library !== null && entries.length === 0) {
    body = <EmptyState personal={!voice} library={library} onMessage={(owner) => {
      friends.messagePerson(owner.id);
      onClose();
    }} />;
  } else if (library !== null) {
    body =
      shown.length === 0 ? (
        <div className="asset-empty" role="status">
          <Icon name="search" size={22} />
          <b>{t("activities.noMatch", { query: query.trim() })}</b>
          <Button type="button" variant="secondary" size="sm" onClick={() => setQuery("")}>
            {t("activities.clearSearch")}
          </Button>
        </div>
      ) : (
        <ul className="act-cards" inert={inert || undefined}>
          {shown.map((entry) => (
            <li key={entry.install}>
              <ActivityCard
                entry={entry}
                action={actionOf(entry)}
                unsupported={entry.supported ? null : t(UNSUPPORTED_ON[device])}
                reason={refused[entry.install] ?? null}
                busy={pending === entry.install}
                live={voice && running?.install === entry.install ? running : null}
                onChoose={() => void choose(entry)}
                onSolo={voice && entry.solo && !request.change ? () => void chooseSolo(entry) : null}
              />
            </li>
          ))}
        </ul>
      );
  }

  return (
    <div className="am-card act-pick">
      <nav className="act-pick-nav" aria-labelledby={titleId}>
        <div className="act-pick-title">
          <h2 id={titleId}>{t("activities.title")}</h2>
          <p>{voice ? t("activities.placeVoice", { channel }) : t("activities.placeSolo")}</p>
        </div>
        {entries.length >= SEARCH_FROM ? (
          <div className="dlg-search act-pick-search">
            <span className="dlg-si" aria-hidden="true">
              <Icon name="search" size={14} />
            </span>
            <input
              className="dlg-input"
              type="search"
              aria-label={t("activities.search")}
              placeholder={t("activities.search")}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
        ) : null}
        {tabs.length === 0 ? null : (
          <div className="act-pick-groups" role="group" aria-label={t("activities.categories")}>
            <p className="sv-cap">{t("activities.categories")}</p>
            {tabs.map((which) => (
              <button
                key={which}
                type="button"
                className={which === current ? "sv-item on" : "sv-item"}
                aria-pressed={which === current}
                onClick={() => setGroup(which)}
              >
                <span className="act-pick-group-name">{groupName(which)}</span>
                <span className="act-pick-group-count">{entries.filter((entry) => inGroup(entry, which)).length}</span>
              </button>
            ))}
          </div>
        )}
      </nav>
      <section className="act-pick-main" aria-label={tabs.length === 0 ? t("activities.title") : groupName(current)}>
        <header className="act-pick-head">
          <h3>{tabs.length === 0 ? t("activities.category.all") : groupName(current)}</h3>
          <p>{voice ? t("activities.hintVoice") : t("activities.hintSolo")}</p>
          <DialogClose label={t("common.close")} onClose={onClose} />
        </header>
        <div className="act-body" data-stale={inert && library !== null ? "" : undefined}>
          {!online ? (
            <Banner title={t("activities.reconnecting")} detail={t("activities.reconnectingDetail")} />
          ) : failure !== null ? (
            <Banner
              title={t("activities.serverDown")}
              detail={
                failure.status === 0
                  ? t("activities.retryInOffline", { seconds: Math.max(1, Math.ceil((failure.retryAt - now) / 1000)) })
                  : t("activities.retryIn", {
                      seconds: Math.max(1, Math.ceil((failure.retryAt - now) / 1000)),
                      status: failure.status,
                    })
              }
              action={
                <Button type="button" variant="secondary" size="sm" onClick={() => setAttempt((count) => count + 1)}>
                  {t("activities.retryNow")}
                </Button>
              }
            />
          ) : null}
          {top}
          {body}
          {library !== null && needle !== "" ? (
            <span className="sr-only" aria-live="polite">
              {t(`activities.count.${pluralForm(locale, shown.length)}`, { count: shown.length })}
            </span>
          ) : null}
          {!voice && library !== null && library.voiceOnly.length > 0 ? (
            <p className="act-note">
              {t(`activities.voiceOnly.${pluralForm(locale, library.voiceOnly.length)}`, {
                names: list(library.voiceOnly),
              })}
            </p>
          ) : null}
        </div>
      </section>
    </div>
  );
}

function TopRow({
  caption,
  summary,
  detail,
  children,
}: {
  caption?: string;
  summary: Pick<ActivitySummary, "install" | "name" | "icon">;
  detail: string;
  children: ReactNode;
}) {
  return (
    <section className="act-top">
      {caption === undefined ? null : <h3 className="fld-lab">{caption}</h3>}
      <div className="act-top-row">
        <ActivityIcon install={summary.install} name={summary.name} icon={summary.icon} size={36} />
        <span className="dlg-who">
          <b>{summary.name}</b>
          <span>{detail}</span>
        </span>
        <span className="act-top-acts">{children}</span>
      </div>
    </section>
  );
}

function Banner({ title, detail, action }: { title: string; detail: string; action?: ReactNode }) {
  return (
    <div className="act-banner" role="status">
      <Icon name={action === undefined ? "refresh" : "warning"} size={16} />
      <span className="act-banner-text">
        <b>{title}</b>
        <span>{detail}</span>
      </span>
      {action}
    </div>
  );
}

function Skeleton({ label }: { label: string }) {
  return (
    <ul className="act-cards act-skeleton" role="status" aria-live="polite">
      <li className="sr-only">{label}</li>
      {[0, 1, 2].map((card) => (
        <li key={card} aria-hidden="true">
          <div className="act-card">
            <span className="act-card-art" />
            <span className="act-card-head">
              <span className="act-card-icon" />
              <span className="act-skeleton-lines">
                <b />
                <em />
              </span>
            </span>
          </div>
        </li>
      ))}
    </ul>
  );
}

/** How many it takes and holds, from the manifest's `minPlayers` and `seats`. */
function players(t: Translate, locale: InterfaceLocale, min: number | null, max: number | null): string {
  if (min !== null && max !== null) {
    return min === max
      ? t(`activities.players.exact.${pluralForm(locale, max)}`, { count: max })
      : t("activities.players.range", { min, max });
  }
  if (max !== null) return t(`activities.players.upTo.${pluralForm(locale, max)}`, { count: max });
  if (min !== null) return t(`activities.players.from.${pluralForm(locale, min)}`, { count: min });
  return t("activities.players.any");
}

interface CardProps {
  entry: ActivityEntry;
  /** What a press does, in words, for assistive tech and the pointer's note. */
  action: string;
  /** Why it cannot run on this device, in words; null when it can. */
  unsupported: string | null;
  /** Why the server refused it a moment ago. */
  reason: string | null;
  busy: boolean;
  /** What runs of it on the channel, for the one that does. */
  live: ActivitySummary | null;
  onChoose: () => void;
  /** Opens it for you alone; null where the Solo pill only says it can. */
  onSolo: (() => void) | null;
}

/**
 * One activity, all of it from its manifest: the cover, the icon, the name
 * and who made it, the description, and pills for how many it takes and
 * whether it runs on your own. The whole card is the button; on a voice
 * channel the Solo pill is a second one, for you alone.
 */
function ActivityCard({ entry, action, unsupported, reason, busy, live, onChoose, onSolo }: CardProps) {
  const { t, locale } = useLanguage();
  const id = useId();
  const art = entry.cover ?? entry.icon;
  const category = entry.categories[0];

  return (
    <div
      className="act-card"
      data-unsupported={unsupported === null ? undefined : ""}
      data-live={live === null ? undefined : ""}
    >
      <button
        type="button"
        className="act-card-main"
        title={unsupported ?? action}
        aria-disabled={unsupported !== null || undefined}
        aria-busy={busy || undefined}
        aria-labelledby={`${id}-name ${id}-action`}
        aria-describedby={`${id}-description${reason === null ? "" : ` ${id}-reason`}`}
        onClick={unsupported === null ? onChoose : undefined}
      >
        <span className="sr-only" id={`${id}-action`}>
          {unsupported ?? action}
        </span>
      </button>
      <span className="act-card-art" style={{ "--act-hue": toneOf(entry.install) } as CSSProperties}>
        {art === null ? (
          <span className="act-card-initials" aria-hidden="true">
            {initials(entry.name)}
          </span>
        ) : (
          <img src={art} alt="" loading="lazy" />
        )}
      </span>
      <span className="act-card-head">
        <ActivityIcon className="act-card-icon" install={entry.install} name={entry.name} icon={entry.icon} size={32} />
        <span className="act-card-who">
          <b className="act-card-name" id={`${id}-name`}>
            {entry.name}
          </b>
          {entry.author === null ? null : <span className="act-card-author">{entry.author.name}</span>}
        </span>
      </span>
      <span className="act-card-description" id={`${id}-description`}>
        {entry.description}
      </span>
      <span className="act-card-pills">
        {busy ? <span className="act-pill live">{t("activities.launching")}</span> : null}
        {live === null ? null : (
          <span className="act-pill live">{t("activities.inside", { count: live.participants.length })}</span>
        )}
        <span className="act-pill">
          <Icon name="users" size={13} />
          {players(t, locale, entry.minPlayers, entry.seats)}
        </span>
        {onSolo === null ? null : (
          <button
            type="button"
            className="act-pill act-pill-solo"
            aria-label={t("activities.soloStart", { name: entry.name })}
            title={t("activities.soloStart", { name: entry.name })}
            onClick={onSolo}
          >
            {t("activities.soloPill")}
          </button>
        )}
        {category === undefined ? null : <span className="act-card-category">{t(`activities.category.${category}`)}</span>}
      </span>
      {unsupported === null ? null : <span className="act-card-unsupported">{unsupported}</span>}
      {reason === null ? null : (
        <span className="act-card-reason" id={`${id}-reason`} role="alert">
          <Icon name="warning" size={14} />
          {reason}
        </span>
      )}
    </div>
  );
}

function OwnerRow({ owner, onMessage }: { owner: ActivityOwner; onMessage: (owner: ActivityOwner) => void }) {
  const { t } = useLanguage();
  return (
    <div className="dlg-row act-owner">
      <Avatar id={owner.id} displayName={owner.name} avatarUrl={owner.avatar ?? undefined} size="md" />
      <span className="dlg-who">
        <b>{owner.name}</b>
        <span>{t("activities.owner")}</span>
      </span>
      <Button type="button" variant="secondary" size="sm" onClick={() => onMessage(owner)}>
        {t("activities.message")}
      </Button>
    </div>
  );
}

function EmptyState({ library, personal, onMessage }: {
  library: ActivityLibrary;
  personal: boolean;
  onMessage: (owner: ActivityOwner) => void;
}) {
  const { t } = useLanguage();
  return (
    <div className="act-state">
      <Icon name="game" size={26} />
      <h3>{t(personal ? "activities.emptySolo" : "activities.emptyTitle")}</h3>
      {library.viewerIsOwner ? (
        <>
          <p>{t(personal ? "activities.emptySoloOwner" : "activities.emptyOwner")}</p>
          <a className="act-link" href={COCKPIT_ACTIVITIES}>
            {t("activities.openCockpit")}
          </a>
        </>
      ) : (
        <>
          <p>{t("activities.emptyOther")}</p>
          {library.owner === null ? null : <OwnerRow owner={library.owner} onMessage={onMessage} />}
        </>
      )}
    </div>
  );
}
