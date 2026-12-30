import { t } from "../../i18n";
import { formatNumber } from "../../i18n/format";
import { CockpitApiError, cockpitRequest } from "../../lib/api";

export interface ActivityManifest {
  id: string;
  name: string;
  version: string;
  description: string;
  /** What the activity may ask a participant's device for, such as `media.cameraTile`. */
  permissions: string[];
  /** Hosts outside the instance the activity talks to, and what for. */
  connects: { host: string; why: string }[];
  /** Who made it; absent from manifests older than the field. */
  author?: { name: string; url?: string | null } | null;
  /** One to three of the picker's categories, such as `games`. */
  categories?: string[] | null;
  /** How many it takes, and how many it holds. */
  minPlayers?: number | null;
  seats?: number | null;
}

export interface ActivityArtwork {
  icon: string | null;
  cover: string | null;
}

/** One version of an activity, as the server read it from its release or from the owner's file. */
export interface ActivityRelease {
  artwork?: ActivityArtwork;
  /** The repository, such as https://github.com/owner/name, or `FROM_FILE`. */
  source: string;
  /** The page of the release this version came from; null for a package from a file. */
  release: string | null;
  /** The commit the release was built from; null for a package from a file. */
  revision: string | null;
  /** The SHA-256 of the package. */
  digest: string;
  bytes: number;
  manifest: ActivityManifest;
}

/** What the last look for a newer release than the installed version found. */
export interface UpdateCheck {
  checkedAt: string;
  /** The newer version and its release page; null when the installed version is the newest. */
  version: string | null;
  release: string | null;
  /** Why the look failed; a failed look says nothing of a newer version. */
  error: string | null;
}

export interface InstalledActivity extends ActivityRelease {
  install: string;
  enabled: boolean;
  /** When the activity was first installed, and when its current version was; null for older installations. */
  installedAt: string | null;
  updatedAt: string | null;
  /** Null until the server has looked at the current version, and always for a package from a file. */
  check: UpdateCheck | null;
  /** Whether players' devices may keep its files between sessions. */
  keepFiles: boolean;
}

/** The source of every package that came from a file, which has no repository. */
export const FROM_FILE = "file";

/** A package from a file, read and waiting on the server for the owner's decision. */
export interface PackageReview extends ActivityRelease {
  /** Its name among the uploads of this account. */
  upload: string;
  /** The installation it updates; null when it is a new one. */
  update: string | null;
}

/** An activity a repository offers, before its package is read. */
export interface ActivityChoice {
  release: string;
  id: string;
  name: string;
  version: string;
  bytes: number;
}

/** What an activity keeps in one scope of its shared storage. */
export interface StoredScope {
  records: number;
  recordBytes: number;
  boards: number;
  entries: number;
  files: number;
  fileBytes: number;
}

/**
 * A file an activity keeps, with who sent it and where: on the instance, or
 * on a channel with its name and server, or in a direct call, whose people
 * stay private. A channel deleted meanwhile has no name.
 */
export interface StoredFile {
  id: string;
  name: string;
  type: string;
  size: number;
  /** Milliseconds since 1970. */
  createdAt: number;
  author: { id: string; name: string | null };
  scope: "instance" | "channel";
  channel: { id: string; name: string | null; server: string | null; direct: boolean } | null;
}

/** A page of files in a fixed order, with the cursor of the next; null at the end. */
export interface StoredFilePage {
  items: StoredFile[];
  next: string | null;
}

/**
 * What an installation keeps in shared storage: on the instance, on
 * channels, with how many channels hold any, and in people's own scopes,
 * with how many people keep any. Uninstall deletes all of it.
 */
export interface StorageUsage {
  instance: StoredScope;
  channel: StoredScope & { channels: number };
  /** Only its owner sees what a person keeps: Cockpit counts it and lists none. */
  mine: StoredScope & { accounts: number };
}

export interface ActivityLibrary {
  /** Absent on instances with the original fixed 256 MiB limit. */
  packageLimitBytes?: number;
  activities: InstalledActivity[];
  /** False when the instance cannot serve activities as it is set up. */
  hosting: boolean;
  /** How often the server looks for newer releases by itself. */
  checkHours: number;
}

const BASE = "/api/cockpit/activities";
const post = <T>(path: string, body: unknown) => cockpitRequest<T>(`${BASE}/${path}`, { method: "POST", body });

export const activityApi = {
  library: (signal?: AbortSignal) => cockpitRequest<ActivityLibrary>(BASE, {}, signal),
  /** What a repository or a release link offers. */
  discover: (url: string) => post<{ source: string; entries: ActivityChoice[] }>("discover", { url }),
  /**
   * Reads one activity's package without installing it. With `update`, the
   * installation to compare with, the answer is `current` unless the release
   * is newer than what is installed.
   */
  review: (url: string, id: string, update?: string) =>
    post<ActivityRelease | { current: true }>("review", { url, id, update }),
  /** Installs exactly the reviewed package; the server refuses when the release changed since. */
  install: (reviewed: ActivityRelease, update?: string) =>
    post<ActivityRelease>("install", {
      url: reviewed.release ?? reviewed.source,
      id: reviewed.manifest.id,
      digest: reviewed.digest,
      revision: reviewed.revision,
      update,
    }),
  manage: (install: string, action: "enable" | "disable" | "uninstall" | "keepFiles" | "dropFiles") =>
    post<{ ok: true }>(`${encodeURIComponent(install)}/manage`, { action }),
  /**
   * Looks for a newer release now and keeps what it found, as the server does
   * by itself every `checkHours`. GitHub's request limit is a 429.
   */
  check: (install: string) =>
    cockpitRequest<UpdateCheck>(`${BASE}/${encodeURIComponent(install)}/check`, { method: "POST" }),
  /** What the installation keeps in shared storage. */
  storage: (install: string, signal?: AbortSignal) =>
    cockpitRequest<StorageUsage>(`${BASE}/${encodeURIComponent(install)}/storage`, {}, signal),
  /** Deletes everything it keeps in shared storage, on the instance and on every channel; answers with what is left. */
  wipeStorage: (install: string) => post<StorageUsage>(`${encodeURIComponent(install)}/storage/wipe`, {}),
  /** A page of the files it keeps, after the cursor of the page before. */
  storedFiles: (install: string, after: string | null, signal?: AbortSignal) =>
    cockpitRequest<StoredFilePage>(
      `${BASE}/${encodeURIComponent(install)}/storage/files?${new URLSearchParams({ limit: "50", ...(after ? { after } : {}) }).toString()}`,
      {},
      signal,
    ),
  /** Deletes one file it keeps; answers with what it keeps now. */
  deleteStoredFile: (install: string, file: string) =>
    post<StorageUsage>(`${encodeURIComponent(install)}/storage/files/${encodeURIComponent(file)}/delete`, {}),
};

/** Whether an installation keeps anything in shared storage. */
export function storesAnything(usage: StorageUsage): boolean {
  return storedScopes(usage).some((scope) => scope.records > 0 || scope.entries > 0 || scope.files > 0);
}

/** Every scope of an installation's usage. */
export function storedScopes(usage: StorageUsage): StoredScope[] {
  return [usage.instance, usage.channel, usage.mine];
}

/** Where a file is kept, in words: the instance, a channel and its server, a direct call, or a channel that is gone. */
export function filePlace(file: StoredFile): string {
  const channel = file.channel;
  if (file.scope === "instance" || channel === null) return t("activities.storage.instance");
  if (channel.direct) return t("activities.storage.file.direct");
  if (channel.name === null) return t("activities.storage.file.gone");
  return channel.server === null
    ? t("activities.storage.file.channel", { channel: channel.name })
    : t("activities.storage.file.channelOn", { channel: channel.name, server: channel.server });
}

/** Bytes of stored data: kilobytes below a megabyte, so a few records do not read as nothing. */
export function formatStoredSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return formatSize(bytes);
  return formatNumber(bytes / 1024, { style: "unit", unit: "kilobyte", maximumFractionDigits: 1 });
}

/** When the installed version came, and whether it came by an update; null when the server never kept it. */
export function versionSince(entry: InstalledActivity): { at: string; updated: boolean } | null {
  const { installedAt, updatedAt } = entry;
  if (updatedAt && (!installedAt || Date.parse(updatedAt) > Date.parse(installedAt))) {
    return { at: updatedAt, updated: true };
  }
  const at = installedAt ?? updatedAt;
  return at ? { at, updated: false } : null;
}

/** Why a request failed, in the server's words for the activity where it gave them. */
export function explain(cause: unknown): string {
  if (cause instanceof CockpitApiError) return cause.errors.activity?.[0] ?? cause.message;
  return cause instanceof Error ? cause.message : t("activities.failed");
}

/** A permission as a sentence, for the review before an install. */
export function permissionLabel(name: string): string {
  if (name === "media.microphoneLevel") return t("activities.mic");
  if (name === "media.cameraTile") return t("activities.camera");
  if (name === "media.gifs") return t("activities.gifs");
  if (name === "storage.shared") return t("activities.storageShared");
  if (name === "input.keyboardLock") return t("activities.keyboardLock");
  if (name === "input.pointerLock") return t("activities.pointerLock");
  if (name === "clipboard.write") return t("activities.clipboardWrite");
  if (name === "display.wakeLock") return t("activities.wakeLock");
  return name;
}

/** A permission as a word or two, for a table cell. */
export function permissionShort(name: string): string {
  if (name === "media.microphoneLevel") return t("activities.short.mic");
  if (name === "media.cameraTile") return t("activities.short.camera");
  if (name === "media.gifs") return t("activities.short.gifs");
  if (name === "storage.shared") return t("activities.short.storageShared");
  if (name === "input.keyboardLock") return t("activities.short.keyboardLock");
  if (name === "input.pointerLock") return t("activities.short.pointerLock");
  if (name === "clipboard.write") return t("activities.short.clipboardWrite");
  if (name === "display.wakeLock") return t("activities.short.wakeLock");
  return name;
}

/** A category a manifest names, in the words the picker sorts by. */
export function categoryLabel(name: string): string {
  if (name === "games") return t("activities.category.games");
  if (name === "party") return t("activities.category.party");
  if (name === "drawing") return t("activities.category.drawing");
  if (name === "media") return t("activities.category.media");
  if (name === "quiz") return t("activities.category.quiz");
  if (name === "tools") return t("activities.category.tools");
  return name;
}

/** How many players it takes and holds; null when the manifest says neither. */
export function playersLabel(min: number | null | undefined, max: number | null | undefined): string | null {
  if (min != null && max != null) return min === max ? String(max) : t("activities.players.range", { min, max });
  if (max != null) return t("activities.players.upTo", { max });
  if (min != null) return t("activities.players.from", { min });
  return null;
}

/** A package's size in megabytes, always to one decimal so a column of them lines up. */
export function formatSize(bytes: number): string {
  return formatNumber(bytes / 1024 / 1024, {
    style: "unit",
    unit: "megabyte",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

/** `owner/name` of a GitHub repository address; any other address as it is. */
export function repositoryName(source: string): string {
  return source.replace(/^https:\/\/github\.com\//, "");
}

/** The tag a release page is for; the whole address when it names none. */
export function releaseTag(release: string): string {
  const tag = release.split("/releases/tag/")[1];
  if (!tag) return release;
  try {
    return decodeURIComponent(tag);
  } catch {
    return tag;
  }
}
