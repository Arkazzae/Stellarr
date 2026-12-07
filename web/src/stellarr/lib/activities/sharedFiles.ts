import { httpFiles, type HostFiles } from "../../../../../sdk/host/shared-files.js";
import { clientHeaders, request } from "@/lib/api/transport";
import type { Lease } from "./api";

/**
 * The bytes of `session.storage.files` for one launch: this page sends and
 * fetches them with the account's session and the launch's lease, and the
 * SDK host hands them to the frame. `frame` is the id this page gave the
 * frame that is connected now; the server checks the call against it.
 */
export function createActivityFiles(place: string, lease: Lease, frame: () => string | undefined): HostFiles {
  const base = `/api/activities/${encodeURIComponent(place)}/storage`;
  const connected = () => {
    const id = frame();
    if (id === undefined) throw Object.assign(new Error("The activity is not connected."), { code: "unavailable" });
    return id;
  };
  return httpFiles({
    put: ({ scope, name, type }) => ({
      url: `${base}/files?${new URLSearchParams({ scope, name, type }).toString()}`,
      headers: {
        ...clientHeaders(base),
        "X-Stellarr-Install": lease.install,
        "X-Stellarr-Access": lease.access,
        "X-Stellarr-Frame": connected(),
      },
    }),
    get: ({ scope, file }) => ({
      url: `${base}/file`,
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ install: lease.install, access: lease.access, action: { call: "fileGet", scope, file, frame: connected() } }),
    }),
    fetch: (url, init) => request(String(url), init ?? {}),
  });
}
