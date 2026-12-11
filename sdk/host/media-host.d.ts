import type { HostAssets } from "./assets.js";
import type { HostFiles } from "./shared-files.js";
export type { HostAssets } from "./assets.js";
export type { HostFiles } from "./shared-files.js";
export type HostDeviceKind = "cameraTile" | "microphoneLevel";
export interface HostMediaControls {
  stopCamera(): void;
  /**
   * Stops a device the activity has open, or withdraws its pending question.
   * The activity hears `stopped`, or `device-changed` when the page says so.
   */
  stop(kind: HostDeviceKind, reason?: "stopped" | "device-changed"): void;
  /** Game audio for this listener, 0–1, for a page that draws its own control. */
  setVolume(value: number): void;
  dispose(): void;
}
/** Files that stand in for the devices, owned by a page that draws its own controls for them. */
export interface HostFixtures {
  /** The file that stands in for `kind` when the activity opens it, or none for the browser's own device. */
  file(kind: HostDeviceKind): File | undefined;
  /** Whether the stand-in microphone is muted. */
  muted(): boolean;
}
/** Owned by the parent. Tracks and streams never cross the iframe port. */
export interface ActivityCamera {
  publish(stream: MediaStream, signal: AbortSignal, ended: () => void): Promise<void>;
  watch(participant: string, show: (stream: MediaStream | null) => void): () => void;
  dispose(): void;
}
/**
 * GIF search the page supplies; the frame never reaches the source itself.
 * Each call may reject with an error whose `code` is a `GifErrorCode` from
 * `media.js`; anything else reaches the frame as `failed`. The host passes on
 * only the fields below.
 */
export interface ActivityGifs {
  search(request: { query: string; offset: number; limit: number }, signal: AbortSignal): Promise<{
    items: { id: string; alt?: string; width: number; height: number }[]; offset: number; total: number;
  }>;
  load(request: { gif: string; size: "preview" | "full"; maxBytes: number }, signal: AbortSignal): Promise<{
    bytes: ArrayBuffer; type: string; width: number; height: number; alt?: string;
  }>;
}
/**
 * The ids a frame may ask `gifs.load` for: a GIPHY id, or `c.` and a custom
 * provider's id. Anything else is `notFound` before the provider is called.
 */
export const gifId: RegExp;
/** What one frame may ask of `gifs`, enforced before the provider is called. */
export const gifLimits: {
  searchesPerMinute: number; loadsPerMinute: number; concurrentLoads: number; queuedLoads: number;
  bytes: Record<"preview" | "full", number>; pageSize: number; queryLength: number; maxOffset: number;
};
export function bindMediaHost(options: {
  frame: HTMLIFrameElement; origin: string; nonce?: string; embedHosts?: string[]; title: string; permissions?: string[];
  /** Where the host puts its own stop buttons. Without it the page draws them from `onDevices`. */
  controls?: HTMLElement;
  /** A slider the host listens to, or the starting level, 0–1 (1 without it); `setVolume` changes it later. */
  volume?: HTMLInputElement | number;
  /** Every device the activity has open, pending ones included, each time that changes. */
  onDevices?(kinds: HostDeviceKind[]): void;
  muted?: () => boolean;
  /** `true` draws a file input and a Mute in `controls`; a page with its own controls passes them instead. */
  fixtures?: boolean | HostFixtures;
  language?: string | (() => string);
  camera?: () => ActivityCamera;
  cloneLocalCamera?: () => MediaStreamTrack | undefined;
  /** Image relay for standalone development previews. */
  tile?(action: Record<string, unknown>): Promise<Record<string, string | null>>;
  /** Answers `media.gifs`; without it the activity hears `unavailable`. */
  gifs?: ActivityGifs;
  /**
   * Answers `session.assets` with the launch's release (`openAssetRelease`);
   * the page also says `assets: true` in its `open` reply. The host checks
   * every path against the release's index and the frame's limits first.
   */
  assets?: HostAssets;
  /**
   * Sends and fetches the bytes of `session.storage.files` (`httpFiles`); the
   * page also says `storageFiles: true` in its `open` reply. The host holds
   * each frame to `fileTransferLimits` first.
   */
  files?: HostFiles;
  /** Where camera images are drawn, over the frame; a positioned ancestor of it. The page's body without it. */
  overlay?: HTMLElement;
  /**
   * Asks the person before a device opens, in the page's own words; resolves
   * true to allow. The signal aborts when the activity withdraws the request.
   * Without it the host asks in a dialog of its own.
   */
  ask?(kind: "cameraTile" | "microphoneLevel", signal: AbortSignal): Promise<boolean>;
  /** The page's own words for what the host draws. */
  labels?: { stop?: Partial<Record<"cameraTile" | "microphoneLevel", string>>; camera?: string };
}): HostMediaControls;
