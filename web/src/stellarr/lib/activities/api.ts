import { detectDevice, type DeviceClass } from "../../../../../sdk/client.js";
import { isRecord, stringArray } from "@/lib/api/expect";
import { problemCode, request } from "@/lib/api/transport";
import { parseActivitySummary } from "@/lib/realtime/hubPayloads";
import type { VoiceActivitySummary } from "@/lib/realtime/types";

/*
 * The activities API, in one place: the requests, what their answers say, and
 * why a refused one was refused. Every screen that starts, joins or lists an
 * activity goes through here, so a field the server renames is renamed once.
 */

export type ActivitySummary = VoiceActivitySummary;

/** The path segment of a session's place: a voice channel's id, or this one. */
export const PERSONAL = "personal";

export type { DeviceClass };

/** What kind of device this is, as an activity's manifest names devices. */
export const deviceClass: () => DeviceClass = detectDevice;

/** What a manifest may say an activity is; the picker groups by it, in this order. */
export const ACTIVITY_CATEGORIES = ["games", "party", "drawing", "media", "quiz", "tools"] as const;
export type ActivityCategory = (typeof ACTIVITY_CATEGORIES)[number];

/** Who made an activity, as its manifest names them. */
export interface ActivityAuthor {
  name: string;
  url: string | null;
}

/** One installed activity this place may run. */
export interface ActivityEntry {
  install: string;
  name: string;
  version: string;
  description: string;
  icon: string | null;
  cover: string | null;
  running: boolean;
  /** Whether it runs on this device; `devices` says where it does. */
  supported: boolean;
  devices: string[] | null;
  seats: number | null;
  /** How many it takes; with `seats`, the card's player count. */
  minPlayers: number | null;
  /** What it is, main one first; empty when the manifest does not say. */
  categories: ActivityCategory[];
  author: ActivityAuthor | null;
  /** Whether it also runs on your own, in a window. */
  solo: boolean;
  /** Manifest permissions, such as `media.cameraTile`. */
  permissions: string[];
}

export interface ActivityOwner {
  id: string;
  name: string;
  avatar: string | null;
}

/** One release of an installation whose files this device may keep. */
export interface InstalledRelease {
  install: string;
  digest: string;
}

/** What a place may run, and who installs more. */
export interface ActivityLibrary {
  activities: ActivityEntry[];
  /** What runs on the voice channel right now; always null for yourself. */
  live: ActivitySummary | null;
  /** The instance's owner, who installs activities; null when unknown. */
  owner: ActivityOwner | null;
  viewerIsOwner: boolean;
  /** For yourself: the names of activities that run only on a voice channel. */
  voiceOnly: string[];
  /**
   * Every release whose files this device may keep: each enabled
   * installation's current one, and the ones your running sessions use. Null
   * from a server that does not say, which is not an empty list.
   */
  installed: InstalledRelease[] | null;
}

/** A seat in a running activity: the frame to open and the lease that keeps it. */
export interface ActivityLaunch {
  install: string;
  access: string;
  src: string;
  title: string;
  permissions: string[];
  /** Who hosts it after this launch; null when the server did not say. */
  host: string | null;
  /** External embed domains approved in the activity manifest. */
  embedHosts: string[];
  /** The release this launch runs; null from a server that does not say. */
  digest: string | null;
  /** Whether this device may keep the release's files after the frame closes, which the owner switches. */
  keepFiles: boolean;
}

/** The files of a launch's release, as its file index lists them. */
export interface ActivityFileIndex {
  digest: string;
  files: { path: string; bytes: number }[];
}

/** Why the server refused, by the `code` of its problem body. */
export type ActivityRefusal =
  | "activity-running"
  | "not-host"
  | "full"
  | "unsupported-device"
  | "not-found";

const REFUSALS: readonly ActivityRefusal[] = [
  "activity-running",
  "not-host",
  "full",
  "unsupported-device",
  "not-found",
];

/**
 * A refused or failed activities request. `status` is 0 when no answer came;
 * `message` is the body's text, or a problem's title, which a frame's own
 * requests hand on to the activity. `reason` is the problem's code as the
 * server gave it, such as `conflict` or `quota` for shared storage, which the
 * activity reads as `error.code`.
 */
export class ActivityRequestError extends Error {
  readonly status: number;
  readonly code: ActivityRefusal | null;
  readonly reason: string | null;

  constructor(status: number, code: ActivityRefusal | null, message: string, reason: string | null = code) {
    super(message);
    this.name = "ActivityRequestError";
    this.status = status;
    this.code = code;
    this.reason = reason;
  }
}

function refusalOf(code: string | null): ActivityRefusal | null {
  return REFUSALS.find((candidate) => candidate === code) ?? null;
}

async function failure(response: Response): Promise<ActivityRequestError> {
  const reason = await problemCode(response);
  let text = "";
  try {
    text = await response.text();
  } catch {
    // The status and the code say enough.
  }
  // A problem says what went wrong in its title; its whole body is no message.
  if (reason !== null) {
    try {
      const problem = JSON.parse(text) as unknown;
      if (isRecord(problem) && typeof problem["title"] === "string") text = problem["title"];
    } catch {
      // The body read as JSON for its code, so this does not happen.
    }
  }
  return new ActivityRequestError(
    response.status,
    refusalOf(reason),
    text || `Activity request failed (${response.status}).`,
    reason,
  );
}

async function send(path: string, init: RequestInit, signal?: AbortSignal): Promise<Response> {
  let response: Response;
  try {
    response = await request(path, init, signal);
  } catch (cause) {
    if (isRecord(cause) && cause["name"] === "AbortError") throw cause;
    throw new ActivityRequestError(0, null, "The activities request got no answer.");
  }
  if (!response.ok) throw await failure(response);
  return response;
}

async function post(place: string, action: string, input: object | undefined, signal?: AbortSignal): Promise<unknown> {
  const response = await send(
    `/api/activities/${encodeURIComponent(place)}/${action}`,
    {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(input ?? {}),
    },
    signal,
  );
  try {
    return (await response.json()) as unknown;
  } catch {
    return null;
  }
}

const text = (value: unknown, fallback = ""): string => (typeof value === "string" ? value : fallback);
const nullableText = (value: unknown): string | null => (typeof value === "string" && value !== "" ? value : null);
/** A head count as the manifest gives one: a whole number from one up. */
const count = (value: unknown): number | null =>
  typeof value === "number" && Number.isInteger(value) && value > 0 ? value : null;

const isCategory = (value: string): value is ActivityCategory =>
  (ACTIVITY_CATEGORIES as readonly string[]).includes(value);

function parseAuthor(value: unknown): ActivityAuthor | null {
  if (!isRecord(value) || typeof value["name"] !== "string" || value["name"].trim() === "") return null;
  const url = nullableText(value["url"]);
  return { name: value["name"], url: url !== null && url.startsWith("https://") ? url : null };
}

function parseEntry(value: unknown): ActivityEntry | null {
  if (!isRecord(value) || typeof value["install"] !== "string" || typeof value["name"] !== "string") return null;
  const artwork = isRecord(value["artwork"]) ? value["artwork"] : {};
  const devices = value["devices"];
  return {
    install: value["install"],
    name: value["name"],
    version: text(value["version"]),
    description: text(value["description"]),
    icon: nullableText(artwork["icon"]),
    cover: nullableText(artwork["cover"]),
    running: value["running"] === true,
    supported: value["supported"] !== false,
    devices: Array.isArray(devices) ? stringArray(devices) : null,
    seats: count(value["seats"]),
    minPlayers: count(value["minPlayers"]),
    categories: stringArray(value["categories"]).filter(isCategory),
    author: parseAuthor(value["author"]),
    solo: value["solo"] === true,
    permissions: stringArray(value["permissions"]),
  };
}

function parseOwner(value: unknown): ActivityOwner | null {
  if (!isRecord(value) || typeof value["id"] !== "string" || value["id"] === "") return null;
  return { id: value["id"], name: text(value["name"]), avatar: nullableText(value["avatar"]) };
}

function parseInstalled(value: unknown): InstalledRelease[] | null {
  if (!Array.isArray(value)) return null;
  return value.flatMap((entry) =>
    isRecord(entry) && typeof entry["install"] === "string" && typeof entry["digest"] === "string"
      ? [{ install: entry["install"], digest: entry["digest"] }]
      : [],
  );
}

export function parseLibrary(value: unknown): ActivityLibrary {
  const record = isRecord(value) ? value : {};
  const entries = Array.isArray(record["activities"]) ? record["activities"] : [];
  return {
    installed: parseInstalled(record["installed"]),
    activities: entries.map(parseEntry).filter((entry): entry is ActivityEntry => entry !== null),
    live: parseActivitySummary(record["live"]),
    owner: parseOwner(record["owner"]),
    viewerIsOwner: record["viewerIsOwner"] === true,
    voiceOnly: stringArray(record["voiceOnly"]),
  };
}

function parseLaunch(value: unknown, install: string | undefined): ActivityLaunch {
  const record = isRecord(value) ? value : {};
  const resolved = text(record["install"], install ?? "");
  const access = text(record["access"]);
  const src = text(record["src"]);
  if (resolved === "" || access === "" || src === "") {
    throw new ActivityRequestError(200, null, "The launch answer is missing its frame.");
  }
  return {
    install: resolved,
    access,
    src,
    title: text(record["title"]),
    permissions: stringArray(record["permissions"]),
    host: nullableText(record["host"]),
    embedHosts: stringArray(record["embedHosts"]),
    digest: nullableText(record["digest"]),
    // A server that does not say lets every device keep them.
    keepFiles: record["keepFiles"] !== false,
  };
}

function parseFileIndex(value: unknown): ActivityFileIndex {
  const record = isRecord(value) ? value : {};
  const files = Array.isArray(record["files"]) ? record["files"] : [];
  return {
    digest: text(record["digest"]),
    files: files.flatMap((file) =>
      isRecord(file) && typeof file["path"] === "string" && typeof file["bytes"] === "number"
        ? [{ path: file["path"], bytes: file["bytes"] }]
        : [],
    ),
  };
}

export interface Lease {
  install: string;
  access: string;
}

export const activitiesApi = {
  /**
   * What the place may run. With a lease it also keeps that seat alive. Each
   * answer also tells the device which activities' files it may keep, and the
   * rest are deleted (Disable, Uninstall and Update).
   */
  async list(place: string, input: { device: DeviceClass; lease?: Lease }, signal?: AbortSignal) {
    const library = parseLibrary(await post(place, "list", input, signal));
    if (library.installed !== null) {
      const installed = library.installed;
      void import("./assets").then((store) => store.keepActivityAssets(installed)).catch(() => undefined);
    }
    return library;
  },

  /** The files of a launch's release with their lengths, for the copies the device keeps. */
  async files(place: string, lease: Lease, signal?: AbortSignal): Promise<ActivityFileIndex> {
    const response = await send(
      `/api/activities/${encodeURIComponent(place)}/files/${encodeURIComponent(lease.install)}`,
      { method: "GET", headers: { Accept: "application/json", "X-Stellarr-Access": lease.access } },
      signal,
    );
    let body: unknown = null;
    try {
      body = await response.json();
    } catch {
      // An unreadable index lists nothing.
    }
    return parseFileIndex(body);
  },

  /** Starts one, or with no install joins what runs on the channel. */
  async launch(
    place: string,
    input: { install?: string; device: DeviceClass; replace?: boolean },
    signal?: AbortSignal,
  ): Promise<ActivityLaunch> {
    return parseLaunch(await post(place, "launch", input, signal), input.install);
  },

  async leave(place: string, lease: Lease): Promise<void> {
    await post(place, "leave", lease);
  },

  /** Ends it for everyone; on a voice channel only its host may. */
  async end(place: string, input?: { install: string }): Promise<void> {
    await post(place, "end", input);
  },

  /** A request a frame makes of its own activity. */
  async act(
    place: string,
    kind: "room",
    input: Lease & { action: Record<string, unknown> },
    signal?: AbortSignal,
  ): Promise<Record<string, unknown>> {
    const value = await post(place, kind, input, signal);
    return isRecord(value) ? value : {};
  },

  /** Every running activity on one server's voice channels, by channel. */
  async live(serverId: string, signal?: AbortSignal): Promise<Map<string, ActivitySummary>> {
    const response = await send(
      `/api/activities/live?server=${encodeURIComponent(serverId)}`,
      { method: "GET", headers: { Accept: "application/json" } },
      signal,
    );
    let body: unknown = null;
    try {
      body = await response.json();
    } catch {
      // An unreadable answer is an empty one.
    }
    const running = new Map<string, ActivitySummary>();
    for (const row of Array.isArray(body) ? body : []) {
      if (!isRecord(row) || typeof row["channelId"] !== "string") continue;
      const activity = parseActivitySummary(row["activity"]);
      if (activity !== null) running.set(row["channelId"], activity);
    }
    return running;
  },
};

/** Whether a summary has no seat left for somebody outside it. */
export function isFull(summary: ActivitySummary | null | undefined): boolean {
  return summary?.seats != null && summary.participants.length >= summary.seats;
}
