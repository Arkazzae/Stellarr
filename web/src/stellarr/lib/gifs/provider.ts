import type { SupportedLocale } from "@/i18n";

import type { CustomGifProvider, GifConfig, GifProviderKind } from "./config";
import { customGifMediaUrl, customGifPageUrl, searchCustomGifs } from "./custom";
import { fetchGiphyPage, resolveGiphyApiKey, trackGiphyAction, type GiphyAnalytics } from "./giphy/giphy";

/**
 * The GIF picker's view of a provider: one seam with GIPHY and the instance's
 * custom provider behind it.
 *
 * GIPHY is asked by this browser directly, under GIPHY's terms (its key, its
 * analytics, its mark). A custom provider is asked through this instance, and
 * its tiles are this instance's own addresses.
 */

/** One search result, as the picker shows and sends it. */
export interface PickerGif {
  id: string;
  /** The page address the message carries when this GIF is sent. */
  pageUrl: string;
  /** What the GIF shows, when the provider said. */
  alt?: string;
  /** Who made it, when the provider credits a person. */
  username?: string;
  previewUrl: string;
  /** One frame for readers who asked for reduced motion. */
  stillUrl?: string;
  /** GIPHY's pingbacks; a custom provider has none. */
  analytics?: GiphyAnalytics;
}

export interface PickerPage {
  items: PickerGif[];
  /** How many results there are in all. */
  total: number;
}

export interface PickerSearch {
  locale: SupportedLocale;
  query: string;
  offset?: number;
  limit: number;
  signal?: AbortSignal;
}

/** What the picker tells a provider a person did with a GIF. */
export type PickerAction = "view" | "click" | "send";

export interface GifProvider {
  kind: GifProviderKind;
  search(request: PickerSearch): Promise<PickerPage>;
  /** Reports a view, click or send, to a provider that asks for them. */
  report(gif: PickerGif, action: PickerAction): void;
}

const GIPHY_ACTION = { view: "onload", click: "onclick", send: "onsent" } as const;

/** GIPHY, asked by this browser with the key the instance hands out. */
export const giphyProvider: GifProvider = {
  kind: "giphy",
  async search({ locale, query, offset, limit, signal }) {
    const apiKey = await resolveGiphyApiKey();
    const page = await fetchGiphyPage({ apiKey, locale, query, ...(offset === undefined ? {} : { offset }), limit, signal });
    return { items: page.items, total: page.totalCount };
  },
  report(gif, action) {
    void trackGiphyAction(gif.analytics?.[GIPHY_ACTION[action]]);
  },
};

/** The instance's custom provider, asked through the instance. */
export function customProvider(custom: CustomGifProvider): GifProvider {
  return {
    kind: "custom",
    async search({ locale, query, offset, limit, signal }) {
      const page = await searchCustomGifs({ locale, query, ...(offset === undefined ? {} : { offset }), limit, signal });
      return {
        items: page.items.map(({ id, alt, hasStill }) => ({
          id,
          pageUrl: customGifPageUrl(custom.link, id),
          ...(alt === undefined ? {} : { alt }),
          previewUrl: customGifMediaUrl(id, "preview"),
          ...(hasStill ? { stillUrl: customGifMediaUrl(id, "still") } : {}),
        })),
        total: page.total,
      };
    },
    report() {
      // A custom provider is not told what people look at.
    },
  };
}

/**
 * The provider the picker uses. Until the configuration is known this is
 * GIPHY, which asks for its key first and so contacts nobody unless GIPHY
 * turns out to be the instance's provider.
 */
export function pickerProvider(config: GifConfig | undefined): GifProvider {
  return config?.provider === "custom" ? customProvider(config.custom) : giphyProvider;
}
