// The device's copies of activity files (`session.assets`) live in one named
// Cache Storage cache of the page's origin. This module only names it and
// forgets it; ./assets.js reads and writes it. It stays this small because
// signing out loads it before anything else of the signed-in app.

/** The cache that holds every activity's files and the ledger that describes them. */
export const ASSET_STORE = "stellarr-activity-assets";

/**
 * Bumped by every wipe. A download that began in an older generation never
 * writes, and its controller is aborted here.
 */
export const assetStore = { generation: 0, downloads: new Set() };

/**
 * Deletes every kept file of every activity, for sign-out and for another
 * account on this browser profile. Never throws.
 */
export async function wipeAssetStore(storage = globalThis.caches) {
  assetStore.generation += 1;
  for (const controller of assetStore.downloads) controller.abort();
  assetStore.downloads.clear();
  try {
    await storage?.delete(ASSET_STORE);
  } catch {
    // Storage that cannot be reached holds nothing this page can read either.
  }
}
