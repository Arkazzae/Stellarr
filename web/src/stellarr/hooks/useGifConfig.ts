import { useEffect, useSyncExternalStore } from "react";

import { answeredGifConfig, readGifConfig, subscribeGifConfig, type GifConfig } from "@/lib/gifs/config";
import { giphyChoice, type GiphyAccess } from "@/lib/gifs/giphy/giphyChoice";

/**
 * The instance's GIF configuration as Stellarr's API says; undefined until it
 * has answered, and while it cannot be asked. Every component reading it
 * hears the answer at once, whichever of them asked.
 */
export function useGifConfig(): GifConfig | undefined {
  const config = useSyncExternalStore(subscribeGifConfig, answeredGifConfig, answeredGifConfig);

  useEffect(() => {
    if (config !== undefined) return;
    // A refusal is not remembered; the next component to mount asks again.
    readGifConfig().catch(() => undefined);
  }, [config]);

  return config;
}

/**
 * The page template of the instance's custom provider, which turns a message
 * into a GIF; undefined with GIPHY, with none, and until the API has answered.
 */
export function useCustomGifLink(): string | undefined {
  const config = useGifConfig();
  return config?.provider === "custom" ? config.custom.link : undefined;
}

/** What the person's own switch lets this browser send to GIPHY now. */
export function useGiphyAccess(): GiphyAccess {
  return useSyncExternalStore(giphyChoice.subscribe, giphyChoice.access, giphyChoice.access);
}

/** The person's switch as the settings show it. */
export function useGiphyEnabled(): boolean {
  return useSyncExternalStore(giphyChoice.subscribe, giphyChoice.isEnabled, giphyChoice.isEnabled);
}
