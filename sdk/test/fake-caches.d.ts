export function fakeCaches(options?: { quota?: number }): {
  storage: CacheStorage;
  /** The URLs the named cache holds now, ledger included. */
  stored(name: string): string[];
  puts: string[];
};
export function fileServer(base: string, files: Record<string, Uint8Array>, options?: {
  answer?(url: string, init: RequestInit): Response | undefined | Promise<Response | undefined>;
}): { fetch: typeof fetch; calls: { url: string; init: RequestInit }[] };
