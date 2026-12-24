import type { ActivityAssets, ActivityMedia } from "./media.js";
export type { GifError, GifErrorCode, GifImage, GifItem, GifPage } from "./media.js";
export type { ActivityAssets, AssetError, AssetErrorCode, AssetFile, AssetOptions, AssetProgress, AssetStatus, AssetUrl } from "./media.js";

export type JsonValue = null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };
export type ActivityState = Record<string, JsonValue>;
export type Unsubscribe = () => void;
export interface Observable<T> {
  get(): T;
  subscribe(listener: (value: T) => void): Unsubscribe;
}
export interface Participant {
  id: string;
  username?: string;
  name: string;
  avatar: string | null;
  connected: boolean;
}
export type DeviceClass = "desktop" | "tablet" | "phone";
export function detectDevice(): DeviceClass;
export interface ActivityContext {
  standalone: boolean;
  launchMode: "voice" | "personal";
  sessionId: string;
  me: Participant;
  place: { id: string } | null;
  locale: string;
  device: DeviceClass;
}
export interface ActivityTheme {
  mode: "light" | "dark";
  colors: Record<"background" | "surface" | "text" | "muted" | "accent" | "border", string>;
}
export interface ActivityLimits {
  stateBytes: number;
  messageBytes: number;
  writesPerSecond: number;
  messagesPerSecond: number;
  graceSeconds: number;
  emptySeconds: number;
  maxParticipants: number;
}
/** Stellarr's dock over a full-screen activity, as this frame hears it. */
export interface DockState {
  /** The activity has the screen. The dock exists only then. */
  fullscreen: boolean;
  /** The dock is showing over the activity's bottom edge. */
  visible: boolean;
  /** A `hold()` is in force and the player allows it, so the edge no longer calls the dock up. */
  held: boolean;
  /** CSS pixels the visible dock takes from the bottom of the frame; 0 while hidden. */
  height: number;
}
export interface ShellDock extends Observable<DockState> {
  /**
   * Keeps the bottom edge for the activity while it is full screen: moving the
   * pointer there no longer brings the dock up, and the dock does not show on
   * entering full screen. The player keeps a small handle, the keyboard and
   * Esc, and may refuse holds altogether. Holds count; the last release ends it.
   */
  hold(): { release(): void };
  /** Shows the dock for a moment, for example after a round. Repeated calls are throttled. */
  peek(): void;
}
/** The keyboard of a full-screen activity, as this frame hears it. */
export interface KeyboardState {
  /**
   * The browser gives the activity every key while it has the screen, Esc and
   * the browser's own shortcuts included. One Esc is then the activity's, and
   * the player holds Esc to leave full screen.
   */
  locked: boolean;
}
export interface ShellKeyboard extends Observable<KeyboardState> {
  /**
   * Keeps the keys for the game while it is played, in a window as in full
   * screen. The browser's shortcuts (a combination with Ctrl, Alt or Cmd, and
   * the function keys but F11 and F12) no longer act where the browser lets a
   * page keep them, though every key still reaches the activity; in a text
   * field typing and editing work as before. Outside full screen a browser
   * keeps Ctrl+W for itself, so the page asks before it closes or reloads.
   * Holds count; the last release ends it. Release it in menus.
   */
  hold(): { release(): void };
}
export interface CommandDecision<S> {
  patch?: Partial<S>;
  result?: JsonValue;
  assignments?: Record<string, JsonValue>;
}
/**
 * A manifest permission that changes the frame itself. Once the instance owner
 * installs a release that declares it, the frame may use the browser's own API:
 * `element.requestPointerLock()` (`input.pointerLock`),
 * `navigator.clipboard.writeText()` (`clipboard.write`) and
 * `navigator.wakeLock.request("screen")` (`display.wakeLock`). The browser still
 * asks for a user gesture where it always does.
 */
export type FramePermission = "input.pointerLock" | "clipboard.write" | "display.wakeLock";
/**
 * A manifest permission an activity may declare in `stellarr.json`.
 * `input.keyboardLock` gives the activity the keyboard in full screen and opens
 * `session.shell.keyboard`.
 */
export type ActivityPermission = "media.microphoneLevel" | "media.cameraTile" | "media.gifs" | "storage.shared" | "input.keyboardLock"
  | FramePermission;
/** A name in `capabilities`: an SDK feature this host offers, or an `ActivityPermission` the frame was granted. */
export type ActivityCapability =
  | "context" | "state" | "theme" | "participants" | "messages" | "clock" | "seats" | "progress" | "storage"
  | "host" | "commands" | "assignments" | "shell.dock" | "shell.keyboard" | "assets" | "storage.files" | "storage.mine" | "storage.watch"
  | ActivityPermission;
/** Why a call on `session.storage` was refused; `aborted` only ends a transfer of a file whose `signal` aborted. */
export type StorageErrorCode =
  | "permission" | "readOnly" | "conflict" | "notFound" | "tooLarge" | "quota" | "rateLimited" | "unavailable" | "aborted" | "failed";
export interface StorageError extends Error {
  name: "StorageError";
  code: StorageErrorCode;
}
/** A shared JSON document. `author` is the account that wrote it last, null once that account is gone. */
export interface StoredRecord<T extends JsonValue = JsonValue> {
  key: string;
  /** Changes on every write; never given twice in one activity, so a deleted and rewritten record does not repeat one. */
  revision: number;
  value: T;
  author: string | null;
  /** Milliseconds since 1970, by the server's clock. */
  updatedAt: number;
}
/**
 * What `records.watch` hears: a record that changed, or `{ missed: true }`
 * when changes may have gone unheard, so that what the frame shows should be
 * read again. That comes first, once the room watches the scope for the
 * listener, and again after the frame was away or more changes waited than
 * it could hold. A deleted record names the revision it had. There is never a
 * value: read the record when you need it.
 */
export type RecordChange =
  | { missed?: undefined; key: string; revision: number; deleted: boolean; author: string | null; updatedAt: number }
  | { missed: true };
export interface StoredRecords {
  get<T extends JsonValue = JsonValue>(key: string): Promise<StoredRecord<T> | null>;
  /**
   * Writes a record and resolves its new revision. `expected` makes it a
   * compare-and-set (`0`: the record must not exist yet), refused with
   * `conflict`. A function gets the current value (undefined when there is
   * none) and is run again on a conflict; returning undefined cancels.
   */
  set<T extends JsonValue = JsonValue>(key: string, value: T, options?: { expected?: number }): Promise<number>;
  set<T extends JsonValue = JsonValue>(key: string, change: (current: T | undefined, record: StoredRecord<T> | null) => T | undefined): Promise<number | undefined>;
  /** Deletes a record; one that is already gone is not an error. */
  delete(key: string, options?: { expected?: number }): Promise<void>;
  /** A page in key order (UTF-8 bytes): up to `limit` (1–100, default 50) records, fewer once it holds about 1 MiB of values. Pass `next` as `after` for the next page; null at the end. */
  list(options?: { prefix?: string; after?: string | null; limit?: number }): Promise<{ items: (StoredRecord & { bytes: number })[]; next: string | null }>;
  /**
   * Hears of records of this scope, under `prefix`, that anybody changes from
   * another frame, wherever they run the activity; this frame's own writes
   * are not told back. Notices are hints that arrive within moments, one per
   * key however often it changed. Needs `"storage.watch"` in `capabilities`;
   * elsewhere it throws a `StorageError` with `unavailable`.
   */
  watch(listener: (change: RecordChange) => void, options?: { prefix?: string }): Unsubscribe;
}
/** Somebody on a board, as their profile is now. */
export interface BoardPerson {
  id: string;
  name: string;
  avatar: string | null;
}
export interface BoardEntry {
  /** 1 for the best; equal scores rank by who got there first. */
  rank: number;
  person: BoardPerson;
  score: number;
  data: JsonValue;
  updatedAt: number;
}
/** One entry per account, ranked by the server: a leaderboard. */
export interface StoredBoard {
  readonly name: string;
  /**
   * Saves your entry, or under host authority the host saves anybody's in the
   * session (`for`). `keep` lets the server keep the better of the old and new
   * score; `saved` is false when it kept the old one.
   */
  save(entry: { score: number; data?: JsonValue }, options?: { keep?: "higher" | "lower"; for?: string }):
    Promise<{ saved: boolean; score: number; data: JsonValue; updatedAt: number }>;
  /** A page of the board, best first (`order: "desc"`, the default, puts the highest score first). */
  top(options?: { order?: "desc" | "asc"; limit?: number; offset?: number }): Promise<{ items: BoardEntry[]; total: number }>;
  /** Your entry, or that person's, with its rank in that order; null when there is none. */
  get(person?: string | null, options?: { order?: "desc" | "asc" }): Promise<BoardEntry | null>;
  remove(options?: { for?: string }): Promise<void>;
}
/** A file in shared storage. `author` is the account that sent it, null once that account is gone. */
export interface StoredFile {
  /** Given by the server. */
  id: string;
  name: string;
  /** A plain media type such as `image/png`, kept as the sender said; the bytes are never checked against it. */
  type: string;
  size: number;
  author: string | null;
  /** Milliseconds since 1970, by the server's clock. */
  createdAt: number;
}
export interface FileTransferOptions {
  signal?: AbortSignal;
  onProgress?(progress: { loaded: number; total: number }): void;
}
/**
 * Files everybody who runs the activity shares, up to 16 MiB each. The page
 * around the frame sends and fetches the bytes; with `"storage.files"` in
 * `capabilities` this host does, elsewhere every call is refused with
 * `unavailable`. A frame has 4 transfers under way at a time and 32 waiting;
 * more are refused with `rateLimited`.
 */
export interface StoredFiles {
  /** Keeps a file; `name` defaults to the File's own and `type` to the Blob's, without parameters. */
  put(blob: Blob, options?: FileTransferOptions & { name?: string; type?: string }): Promise<StoredFile>;
  /** The file's bytes, typed as it was kept. */
  get(id: string, options?: FileTransferOptions): Promise<Blob>;
  /** A `blob:` address made in this frame; `release()` frees it, and closing the session frees them all. */
  url(id: string, options?: FileTransferOptions): Promise<{ url: string; type: string; size: number; release(): void }>;
  /** What the server keeps about a file; null when there is none. */
  info(id: string): Promise<StoredFile | null>;
  /** A page in id order: up to `limit` (1–100, default 50) files. Pass `next` as `after` for the next page; null at the end. */
  list(options?: { after?: string | null; limit?: number }): Promise<{ items: StoredFile[]; next: string | null }>;
  /**
   * Deletes a file. Its author may, whatever their seat (a spectator, a player
   * who gave up their seat, a former host), and under host authority so may
   * the host, any file. One that is already gone is not an error.
   */
  delete(id: string): Promise<void>;
}
/** One scope of shared storage. */
export interface StorageScope {
  records: StoredRecords;
  /** A named board: 1–64 characters of `a-z`, `0-9`, `.`, `_` and `-`. */
  board(name: string): StoredBoard;
  files: StoredFiles;
}
/**
 * Records and files of one account alone, from any server, call or solo
 * window: nobody else reads or writes them, the instance's owner sees only
 * how much there is, and they go with the account. Needs `"storage.mine"` in
 * `capabilities`; elsewhere every call is refused with `unavailable`.
 */
export interface OwnStorage {
  records: StoredRecords;
  files: StoredFiles;
}
/**
 * Data every launch of the activity on this instance shares, from any server,
 * call or solo window, kept until the owner uninstalls it or deletes its data.
 * Needs the `storage.shared` permission; without it every call is refused
 * with `permission`, and a host without storage refuses with `unavailable`.
 */
export interface SharedStorage extends StorageScope {
  /** The same, for this voice channel or call alone; null in a solo launch. */
  channel: StorageScope | null;
  /** This account's own, whatever its seat and whoever hosts. */
  mine: OwnStorage;
}
export interface DevSession<S extends ActivityState> {
  context: ActivityContext;
  limits: ActivityLimits;
  /**
   * What this session offers, including each granted permission, so code can
   * adapt before it calls: `capabilities.includes("input.pointerLock")`.
   * Newer hosts may add names.
   */
  capabilities: (ActivityCapability | (string & {}))[];
  now(): number;
  close(): Promise<void>;
  connection: Observable<"connected" | "reconnecting" | "closed">;
  theme: Observable<ActivityTheme>;
  locale: Observable<string>;
  device: Observable<DeviceClass>;
  progress: {
    load(): Promise<{ revision: number; data: ActivityState | null }>;
    save(data: ActivityState, expectedRevision: number): Promise<number>;
  };
  media: ActivityMedia;
  storage: SharedStorage;
  /**
   * The release's own files. With `"assets"` in `capabilities` the host keeps
   * them on this device between sessions and hands them over as Blobs;
   * anywhere else they are fetched from the package. An SDK from before this
   * API has none: test `"assets" in session`.
   */
  assets: ActivityAssets;
  /**
   * The page around the activity. Without a host that draws a dock, it stays
   * hidden and `hold()` does nothing. The same goes for the keyboard without
   * `"shell.keyboard"` in `capabilities`: it takes a host since `0.6.4` and the
   * `input.keyboardLock` permission.
   */
  shell: { dock: ShellDock; keyboard: ShellKeyboard };
  participants: Observable<Participant[]>;
  send(kind: string, data: JsonValue | ArrayBuffer | ArrayBufferView, options?: { to?: string; latest?: boolean }): boolean;
  on(kind: string, listener: (data: JsonValue | Uint8Array, meta: { from: string }) => void): Unsubscribe;
  state: {
    get(): S;
    subscribe(listener: (state: S, revision: number) => void): Unsubscribe;
    set(patch: Partial<S>): Promise<number>;
    set(change: (current: S) => Partial<S> | void): Promise<number | undefined>;
  };
  seats: Observable<string[]> & { claim(): Promise<void>; release(): Promise<void> };
  assignments: Observable<JsonValue> & {
    checkpoint(): Promise<{ revision: number; state: S; assignments: Record<string, JsonValue> }>;
  };
  host: Observable<string | null> & { transfer(id: string): Promise<void> };
  commands: {
    handle(kind: string, handler: (
      data: JsonValue, meta: { id: string; from: string }, currentState: S,
      privateState: { assignments: Record<string, JsonValue> },
    ) => CommandDecision<S> | void | Promise<CommandDecision<S> | void>): Unsubscribe;
    submit(kind: string, data: JsonValue, options?: { id?: string }): Promise<JsonValue | undefined>;
  };
}
export function connect<S extends ActivityState = ActivityState>(options?: { initialState?: S }): Promise<DevSession<S>>;
