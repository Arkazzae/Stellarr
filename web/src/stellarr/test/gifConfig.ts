import type * as ConfigModule from "@/lib/gifs/config";
import type { GifConfig } from "@/lib/gifs/config";

/**
 * Replaces `@/lib/gifs/config` for component tests, so a test says which GIF
 * provider the instance has without serving `/api/config/gifs`:
 *
 *     vi.mock("@/lib/gifs/config", async (importOriginal) => ({
 *       ...(await importOriginal<typeof ConfigModule>()),
 *       ...(await import("@/test/gifConfig")).gifConfigModule,
 *     }));
 *
 * `setGifConfig` changes the answer and tells every reader, as the arrival of
 * the real one does; undefined is "not answered yet".
 */
let current: GifConfig | undefined;
const listeners = new Set<() => void>();

export function setGifConfig(config: GifConfig | undefined): void {
  current = config;
  for (const listener of listeners) listener();
}

export const GIPHY_CONFIG: GifConfig = { provider: "giphy", apiKey: "key" };

export const gifConfigModule: Pick<typeof ConfigModule, "readGifConfig" | "answeredGifConfig" | "subscribeGifConfig"> = {
  // Never settles while unanswered, as a request still on its way.
  readGifConfig: () => (current === undefined ? new Promise<GifConfig>(() => undefined) : Promise.resolve(current)),
  answeredGifConfig: () => current,
  subscribeGifConfig: (listener) => {
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  },
};
