export interface DeviceHandle {
  stop(): void;
  onEnded(listener: (reason: string) => void): () => void;
}
export interface CameraTileMount {
  (): void;
  setVisible(visible: boolean): void;
}
export interface EmbedOptions {
  title?: string;
  onLoad?(): void;
  onMessage?(data: unknown): void;
}
export interface EmbedHandle {
  setVisible(visible: boolean): void;
  postMessage(data: unknown): void;
  destroy(): void;
}
/**
 * Why a `media.gifs` call was refused, as `error.code`: `permission` (the
 * manifest lacks `media.gifs`), `unavailable` (the instance offers no GIFs),
 * `declined` (this player turned GIPHY off), `rateLimited` (this frame or the
 * instance's key asked too often), `notFound` (no such GIF) or `failed`.
 */
export type GifErrorCode = "permission" | "unavailable" | "declined" | "rateLimited" | "notFound" | "failed";
export interface GifError extends Error { code: GifErrorCode }
export interface GifItem { id: string; alt?: string; width: number; height: number }
export interface GifPage { items: GifItem[]; offset: number; total: number }
export interface GifImage {
  /** A `blob:` URL made in this frame from bytes the host sent. */
  url: string;
  type: string;
  width: number;
  height: number;
  alt?: string;
  /** Revokes `url`. Closing the session revokes the rest. */
  release(): void;
}
/**
 * Why a `session.assets` call was refused, as `error.code`: `notFound` (the
 * release has no such file, or the path breaks the path rules), `unavailable`
 * (no open session), `ended` (the launch's lease ended: the player left, the
 * host ended the session, or the owner disabled the activity), `rateLimited`
 * (more than 64 requests waiting in this frame), `aborted` (the caller's
 * signal), `integrity` (reserved for per-file hashes) or `failed`.
 */
export type AssetErrorCode = "notFound" | "unavailable" | "ended" | "rateLimited" | "aborted" | "integrity" | "failed";
export interface AssetError extends Error { name: "AssetError"; code: AssetErrorCode }
/** At most every 50 ms while files arrive, and once at the end. */
export interface AssetProgress {
  /** Bytes of the asked files that have arrived. */
  loaded: number;
  total: number;
  files: { done: number; total: number };
}
export interface AssetOptions {
  signal?: AbortSignal;
  onProgress?(progress: AssetProgress): void;
}
export interface AssetFile {
  path: string;
  /** The file's length; null where the host does not know the release's files. */
  bytes: number | null;
  /** Whether this device keeps a copy. */
  cached: boolean;
}
export interface AssetStatus {
  /** The host keeps files for this frame; false on a host without `assets` in `capabilities`. */
  supported: boolean;
  /** Copies outlive this session. */
  persistent: boolean;
  files: AssetFile[];
  cachedBytes: number;
  /** Null where the host does not know the release's files. */
  totalBytes: number | null;
}
export interface AssetUrl {
  /** A `blob:` URL made in this frame, for `<img>`, `<audio>`, `<video>`, `fetch()` or `createImageBitmap`. */
  url: string;
  type: string;
  size: number;
  /** Revokes `url`. Closing the session revokes the rest. */
  release(): void;
}
/**
 * The release's own files by package-relative path (`"packs/world.bin"`): no
 * leading `/` or `./`, no `%`, `?`, `#`, `:` or `\`, no empty segment or
 * name starting with a dot. A host with `"assets"` in `capabilities` keeps
 * them on the device between sessions; anywhere else they are fetched from
 * the package each time. Rejections are `AssetError`s.
 */
export interface ActivityAssets {
  /** The file, typed by its extension, from the device when kept. Concurrent calls for one file share one download. */
  get(path: string, options?: AssetOptions): Promise<Blob>;
  url(path: string, options?: AssetOptions): Promise<AssetUrl>;
  /** Puts the files on the device without bringing their bytes into the frame. */
  preload(paths: readonly string[], options?: AssetOptions): Promise<AssetStatus>;
  /** Every file of the release without `paths`. */
  status(paths?: readonly string[]): Promise<AssetStatus>;
}
export interface ActivityMedia {
  volume: { get(): number; subscribe(listener: (value: number) => void): () => void };
  embed: { mount(url: string, element: Element, options?: EmbedOptions): EmbedHandle };
  microphoneLevel: { open(): Promise<DeviceHandle & { subscribe(listener: (level: number) => void): () => void }> };
  cameraTile: { open(): Promise<DeviceHandle>; mount(participantId: string, element: Element): CameraTileMount };
  /** Requires `media.gifs`. An empty query lists trending GIFs. Rejections are `GifError`s. */
  gifs: {
    search(query?: string, options?: { offset?: number; limit?: number }): Promise<GifPage>;
    load(id: string, size?: "preview" | "full"): Promise<GifImage>;
  };
}
/** A storage code a transfer of a shared file may end with. */
export type FileErrorCode = "permission" | "readOnly" | "notFound" | "tooLarge" | "quota" | "rateLimited" | "unavailable" | "aborted" | "failed";
export interface FileError extends Error { name: "StorageError"; code: FileErrorCode }
/** The transfers of `session.storage.files`, which the SDK calls and an activity does not. */
export interface FileTransfers {
  put(scope: "instance" | "channel", blob: Blob, meta: { name: string; type: string },
    options?: { signal?: AbortSignal; onProgress?(progress: { loaded: number; total: number }): void }): Promise<Record<string, unknown>>;
  get(scope: "instance" | "channel", file: string, options?: { signal?: AbortSignal; onProgress?(progress: { loaded: number; total: number }): void }): Promise<Blob>;
  url(scope: "instance" | "channel", file: string, options?: { signal?: AbortSignal; onProgress?(progress: { loaded: number; total: number }): void }):
    Promise<{ url: string; type: string; size: number; release(): void }>;
}
export function createMedia(options: {context: unknown; permissions?: string[]; volume?: number; embedHosts?: string[]; hostedEmbeds?: boolean; assets?: boolean;
  files?: boolean}): ActivityMedia & {assets: ActivityAssets; fileTransfers: FileTransfers; dispose(): void};
/** Every `AssetErrorCode`. */
export const assetCodes: readonly AssetErrorCode[];
export function assetError(code: AssetErrorCode, message: string): AssetError;
/** Every `FileErrorCode`. */
export const fileCodes: readonly FileErrorCode[];
export function fileError(code: FileErrorCode, message: string): FileError;
/** The path if `session.assets` accepts it, else null. */
export function assetPath(value: unknown): string | null;
/** The file's address below `base` (ending with `/`), each segment escaped; null if it would leave `base`. */
export function assetUrl(base: string, path: string): string | null;
/** Used by the host bootstrap to mount a frame in the provider’s parent window. */
export function attachEmbed(container: Element, url: URL, options: EmbedOptions): EmbedHandle;
