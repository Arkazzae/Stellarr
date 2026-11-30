import { wipeAssetStore } from "../../../../../sdk/host/asset-store.js";

/**
 * Deletes every activity file this device keeps, for good: both sign-out
 * paths call it. It is its own small module because the sign-in page loads
 * it before any of the signed-in app, so that signing out never waits on a
 * chunk that may not load. Never throws.
 */
export function wipeActivityAssets(): Promise<void> {
  return wipeAssetStore();
}
