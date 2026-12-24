import {
  claimAssets,
  openAssetRelease,
  retainAssets,
  type HostAssets,
} from "../../../../../sdk/host/assets.js";

import { activitiesApi, type InstalledRelease } from "./api";

/*
 * The copies of activity files this device keeps between sessions
 * (`session.assets`, docs/sdk/large-assets.md). They live in this page's own
 * Cache Storage, apart from the frame, which receives each file as a Blob over
 * the media port and never names an installation, a release or a URL. The
 * rules of the bridge (paths of the launch's own release only, below the
 * launch's package address, no credentials, no redirects, lengths checked)
 * and the store (one account's, a budget, clean-up) are in
 * `sdk/host/assets.js`, which `stellarr dev` runs too.
 *
 * Signing out deletes everything (`./assetWipe`), as does another account
 * signing in on this browser profile. The activity list says which releases
 * may stay; the rest go once it is read (Disable, Uninstall, Update, and an
 * installation whose owner lets devices keep none).
 */

/** The package address of a launch on this instance's own address, or null for any other frame. */
export function launchBase(src: string): string | null {
  let url: URL;
  try {
    url = new URL(src, globalThis.location.href);
  } catch {
    return null;
  }
  const base = new URL("./", url).href;
  const own = `${globalThis.location.origin}/_activity/`;
  return base.startsWith(own) && /^[0-9a-f-]{36}\/$/i.test(base.slice(own.length)) ? base : null;
}

export interface LaunchedRelease {
  place: string;
  install: string;
  access: string;
  digest: string;
  src: string;
  /** False keeps nothing on the device: every request of the frame downloads its file. */
  keep: boolean;
  /** The signed-in account, whose store this is. */
  account: string;
}

/**
 * The store of one launch for `bindMediaHost({ assets })`, or undefined where
 * the frame is not the default opaque one on this instance's address: a
 * dedicated origin gets no copies until per-file hashes (stage 2).
 */
export function createActivityAssets(launch: LaunchedRelease): HostAssets | undefined {
  const base = launchBase(launch.src);
  if (base === null || launch.account === "" || launch.digest === "") return undefined;
  const lease = { install: launch.install, access: launch.access };
  return openAssetRelease({
    base,
    release: { install: launch.install, digest: launch.digest },
    account: launch.account,
    keep: launch.keep,
    index: () => activitiesApi.files(launch.place, lease),
  });
}

/** Deletes the releases the activity list no longer names. */
export function keepActivityAssets(installed: readonly InstalledRelease[]): Promise<boolean> {
  return retainAssets({ keep: installed }).catch(() => false);
}

/** Makes the store this account's, emptying another account's first. */
export async function claimActivityAssets(account: string): Promise<void> {
  await claimAssets({ account }).catch(() => null);
}
