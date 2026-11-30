export { ASSET_STORE, wipeAssetStore } from "./asset-store.js";
export { assetPath, assetUrl } from "../media.js";

export const assetLimits: {
  concurrent: number; queued: number; stallMs: number; progressMs: number; files: number; deviceBytes: number; idleMs: number;
};
/** One (installation, release) whose files a device may keep, as the activity list's `installed` names it. */
export interface AssetRelease { install: string; digest: string }
/** The release's files, as the server's file index lists them. */
export interface AssetIndex { digest?: string; files: { path: string; bytes: number }[] }
/** One launch's files, as `bindMediaHost({ assets })` asks for them. */
export interface HostAssets {
  /** Whether copies outlive the session. */
  readonly persistent: boolean;
  /** The release's files by path, with their lengths. */
  files(): Promise<Map<string, number>>;
  get(path: string, options?: { signal?: AbortSignal; onProgress?(progress: { loaded: number; total: number }): void }): Promise<Blob>;
  /** True once the file is kept on the device. */
  preload(path: string, options?: { signal?: AbortSignal; onProgress?(progress: { loaded: number; total: number }): void }): Promise<boolean>;
  cached(): Promise<Set<string>>;
  dispose(): void;
}
export function openAssetRelease(options: {
  /** The launch's package address below the page's own origin, ending with `/`. */
  base: string;
  release: AssetRelease;
  /** Whose store it is; another account's store is emptied first. */
  account: string;
  index(): Promise<AssetIndex>;
  storage?: CacheStorage;
  /** Where the store's keys live; `<origin>/_stellarr/activity-assets/` by default. */
  scope?: string;
  fetch?: typeof fetch;
  /** Every activity's files together; `assetLimits.deviceBytes` by default. */
  budget?: number;
  stallMs?: number;
  now?: () => number;
  /** False keeps nothing: files are fetched for the frame each time. */
  keep?: boolean;
}): HostAssets;
/** Empties a store that another account, or nobody, claimed. Null where there is no Cache Storage. */
export function claimAssets(options: { account: string; storage?: CacheStorage; scope?: string }): Promise<unknown>;
/**
 * Deletes every kept release that is not in `keep` and no open frame of this
 * tab uses, and every release unused for `idleMs`. Without `keep` nothing is
 * deleted. Resolves true when it looked.
 */
export function retainAssets(options: {
  keep: readonly AssetRelease[] | null | undefined; account?: string; storage?: CacheStorage; scope?: string; now?: number; idleMs?: number;
}): Promise<boolean>;
/** One frame's requests: path checks against the index, and the frame's limits. */
export function createAssetBridge(assets: HostAssets | undefined): {
  request(data: unknown, send: (message: Record<string, unknown>) => void): void;
  cancel(id: number): void;
  reset(): void;
};
