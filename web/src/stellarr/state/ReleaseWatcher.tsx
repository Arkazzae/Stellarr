import { useEffect } from "react";

import { isPhoneOrTablet } from "@/lib/platform/device";
import { releaseWatcher, runningRelease, watchRelease } from "@/lib/platform/release";
import { registerWorker, removeWorker } from "@/lib/platform/worker";

import { useRuntime } from "./PortsProvider";

/**
 * Starts the check that keeps the page on the server's release
 * (`lib/platform/release.ts`) and draws nothing. On a phone or tablet it also
 * registers the service worker that keeps the shell's local copy
 * (`lib/platform/worker.ts`); on a computer it removes the one an earlier
 * release registered. The desktop client is left out of all of it: its shell
 * is its own, and reloading it would not bring it a release. So is a page
 * with no release in its document, which is the dev server's.
 */
export function ReleaseWatcher() {
  const { ports } = useRuntime();
  useEffect(() => {
    if (ports.desktop !== undefined || runningRelease() === null) return;
    if (isPhoneOrTablet()) void registerWorker();
    else void removeWorker(() => ports.notificationDelivery.releaseDevice());
    return watchRelease(releaseWatcher(), {
      connection: ports.connection,
      document,
      window,
      now: () => Date.now(),
    });
  }, [ports]);
  return null;
}
