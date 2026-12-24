import { t } from "../../i18n";
import { CockpitApiError, cockpitRequest } from "../../lib/api";
import type { ActivityRelease, PackageReview } from "./library";

/*
 * An activity's package on its way from the owner's disk to the server. It
 * goes in parts, one after another, because it may be larger than the server
 * or a proxy in front of it takes in one request. The server keeps it until it
 * is installed, given up, or left alone for half an hour.
 */

const BASE = "/api/cockpit/activities/uploads";
const at = (upload: string, rest = "") => `${BASE}/${encodeURIComponent(upload)}${rest}`;

/** The most a package may be, as on the server; the dialog names it too. */
export const PACKAGE_LIMIT = 256 * 1024 * 1024;
/** A part is a fortieth of the package, so the progress moves, but no less than this. */
const SMALLEST_PART = 1024 * 1024;
/** How long to wait before a part is sent again, each time longer. */
const RETRY_AFTER = [1000, 3000, 9000];

/** What the upload has come to, for the dialog. */
export interface PackageProgress {
  sent: number;
  total: number;
}

/**
 * Whether sending the same part again may work: the connection broke, the part
 * timed out (a computer that slept in the middle of it), the server still
 * waits for the end of the last try, or it or a proxy was not ready.
 */
const passing = (cause: unknown) =>
  cause instanceof CockpitApiError && ([0, 408, 409].includes(cause.status) || cause.status >= 500);

/** The two refusals the server answers without words of its own. */
function named(cause: unknown): unknown {
  if (!(cause instanceof CockpitApiError)) return cause;
  if (cause.status === 404) return new Error(t("activities.file.lost"));
  if (cause.status === 413) return new Error(t("activities.file.tooLarge"));
  return cause;
}

function pause(ms: number, signal: AbortSignal): Promise<void> {
  signal.throwIfAborted();
  return new Promise((resolve, reject) => {
    const timer = setTimeout(resolve, ms);
    signal.addEventListener("abort", () => {
      clearTimeout(timer);
      reject(signal.reason as Error);
    }, { once: true });
  });
}

async function sendPart(upload: string, offset: number, part: Blob, signal: AbortSignal): Promise<void> {
  for (let attempt = 0; ; attempt++) {
    try {
      await cockpitRequest(at(upload, `/${offset}`), { method: "PUT", body: part }, signal);
      return;
    } catch (cause) {
      const wait = RETRY_AFTER[attempt];
      if (wait === undefined || !passing(cause)) throw cause;
      await pause(wait, signal);
    }
  }
}

/** What a package that has arrived is and asks for. With `update`, it must be a version of that installation. */
export async function reviewPackage(upload: string, update?: string, signal?: AbortSignal): Promise<PackageReview> {
  try {
    const read = await cockpitRequest<ActivityRelease & { update: string | null }>(
      at(upload, "/review"),
      { method: "POST", body: { update } },
      signal,
    );
    return { ...read, upload };
  } catch (cause) {
    throw named(cause);
  }
}

/** Installs exactly the package that was reviewed; the server then forgets the file. */
export async function installPackage({ upload, digest, update }: PackageReview): Promise<void> {
  try {
    await cockpitRequest(at(upload, "/install"), { method: "POST", body: { digest, update } });
  } catch (cause) {
    throw named(cause);
  }
}

/** Forgets a package on the server. One that is gone already, or cannot be reached, goes by itself. */
export async function discardPackage(upload: string): Promise<void> {
  await cockpitRequest(at(upload), { method: "DELETE" }).catch(() => undefined);
}

/** Sends the file and has the server read it. A failure or an abort leaves nothing on the server. */
export async function sendPackage(
  file: File,
  { update, signal, onProgress }: { update?: string; signal: AbortSignal; onProgress: (progress: PackageProgress) => void },
): Promise<PackageReview> {
  let upload: string | null = null;
  try {
    const begun = await cockpitRequest<{ upload: string; partBytes: number }>(
      BASE,
      { method: "POST", body: { bytes: file.size } },
      signal,
    );
    upload = begun.upload;
    const size = Math.min(begun.partBytes, Math.max(SMALLEST_PART, Math.ceil(file.size / 40)));
    onProgress({ sent: 0, total: file.size });
    for (let offset = 0; offset < file.size; offset += size) {
      const part = file.slice(offset, offset + size);
      await sendPart(upload, offset, part, signal);
      onProgress({ sent: offset + part.size, total: file.size });
    }
    return await reviewPackage(upload, update, signal);
  } catch (cause) {
    if (upload !== null) void discardPackage(upload);
    throw named(cause);
  }
}

/*
 * The package that waits for the owner's decision, remembered by this tab:
 * installing it may ask for a fresh second step, which is confirmed on the
 * sign-in page, and the way back loads this page anew. A large package is
 * not sent twice for that.
 */
const WAITING = "stellarr-cockpit-activity-package";

export function rememberPackage(upload: string): void {
  try {
    sessionStorage.setItem(WAITING, upload);
  } catch {
    // Without storage the owner sends the file again.
  }
}

/** The package that waited when the page was left, which is asked about once. */
export function takeWaitingPackage(): string | null {
  try {
    const upload = sessionStorage.getItem(WAITING);
    sessionStorage.removeItem(WAITING);
    return upload;
  } catch {
    return null;
  }
}
