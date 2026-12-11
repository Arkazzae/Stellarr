import type { SupportedLocale } from "@/i18n";

/**
 * The instance's custom GIF provider, as the browser reaches it: only through
 * its own Stellarr server (`/api/gifs/*`), with the session cookie, never the
 * provider itself. The server holds the provider's key and its media
 * addresses; the browser knows a GIF by its id alone.
 */

/** A custom provider's GIF id. */
export const CUSTOM_GIF_ID = /^[A-Za-z0-9_-]{1,64}$/;

const MAX_QUERY_LENGTH = 50;
const MAX_PAGE_SIZE = 50;
const MAX_OFFSET = 4999;

/** The renditions the instance serves for a GIF. */
export type CustomGifRendition = "preview" | "full" | "still";

export interface CustomGif {
  id: string;
  alt?: string;
  /** The size of the `full` rendition. */
  width: number;
  height: number;
  /** Whether the instance serves a `still` rendition for it. */
  hasStill: boolean;
}

export interface CustomGifPage {
  items: CustomGif[];
  offset: number;
  total: number;
}

/**
 * A request to the instance that did not succeed. `status` is the answer's
 * status code, or null when no answer came.
 */
export class CustomGifError extends Error {
  constructor(readonly status: number | null) {
    super(status === null ? "The instance could not be reached." : `The instance answered ${status}.`);
    this.name = "CustomGifError";
  }
}

/** Where the instance serves one rendition of a GIF; usable in a plain `<img src>`. */
export function customGifMediaUrl(id: string, rendition: CustomGifRendition): string {
  return `/api/gifs/${id}/${rendition}`;
}

/** The page address a chat message carries for this GIF (ids need no escaping). */
export function customGifPageUrl(link: string, id: string): string {
  return link.replace("{id}", id);
}

/**
 * The GIF id of a page address made from `link`, or null. Text before and
 * after `{id}` must match exactly, so neither another host nor a longer path
 * counts; the id between them follows the provider protocol's rule.
 */
export function customGifIdFromUrl(link: string | undefined, value: string): string | null {
  if (link === undefined) return null;
  const at = link.indexOf("{id}");
  if (at < 0) return null;
  const before = link.slice(0, at);
  const after = link.slice(at + "{id}".length);
  if (value.length <= before.length + after.length) return null;
  if (!value.startsWith(before) || !value.endsWith(after)) return null;
  const id = value.slice(before.length, value.length - after.length);
  return CUSTOM_GIF_ID.test(id) ? id : null;
}

type JsonRecord = Record<string, unknown>;

function isRecord(value: unknown): value is JsonRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function positive(value: unknown): number | undefined {
  return typeof value === "number" && Number.isSafeInteger(value) && value > 0 ? value : undefined;
}

function whole(value: unknown, fallback: number): number {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : fallback;
}

/** One GIF of the instance's answer, or null when it breaks the contract. */
export function parseCustomGif(value: unknown): CustomGif | null {
  if (!isRecord(value)) return null;
  const id = value["id"];
  const width = positive(value["width"]);
  const height = positive(value["height"]);
  if (typeof id !== "string" || !CUSTOM_GIF_ID.test(id) || width === undefined || height === undefined) return null;
  const alt = typeof value["alt"] === "string" && value["alt"].trim() !== "" ? value["alt"] : undefined;
  // Only `true` says there is a still; anything else, or nothing, says there is none.
  const hasStill = value["hasStill"] === true;
  return { id, ...(alt === undefined ? {} : { alt }), width, height, hasStill };
}

async function getJson(path: string, signal: AbortSignal | undefined): Promise<unknown> {
  let response: Response;
  try {
    response = await fetch(path, {
      method: "GET",
      credentials: "same-origin",
      headers: { Accept: "application/json" },
      signal,
    });
  } catch (error) {
    if (signal?.aborted === true) throw error;
    throw new CustomGifError(null);
  }
  if (!response.ok) throw new CustomGifError(response.status);
  return (await response.json().catch(() => null)) as unknown;
}

export interface CustomGifSearchOptions {
  /** The interface language, which the provider searches in. */
  locale: SupportedLocale;
  /** Empty asks for the provider's popular list. */
  query?: string;
  offset?: number;
  limit?: number;
  signal?: AbortSignal;
}

/** One page of a search, or of the popular list for an empty query. */
export async function searchCustomGifs({
  locale,
  query = "",
  offset = 0,
  limit = 24,
  signal,
}: CustomGifSearchOptions): Promise<CustomGifPage> {
  const params = new URLSearchParams({
    q: query.trim().slice(0, MAX_QUERY_LENGTH),
    offset: String(Math.min(MAX_OFFSET, Math.max(0, Math.floor(offset)))),
    limit: String(Math.min(MAX_PAGE_SIZE, Math.max(1, Math.floor(limit)))),
    locale,
  });
  const payload = await getJson(`/api/gifs/search?${params.toString()}`, signal);
  if (!isRecord(payload) || !Array.isArray(payload["items"])) throw new CustomGifError(502);
  const items: unknown[] = payload["items"];
  return {
    items: items.flatMap((item) => parseCustomGif(item) ?? []),
    offset: whole(payload["offset"], offset),
    total: whole(payload["total"], items.length),
  };
}

/** What the instance knows about one GIF. */
export async function fetchCustomGif(id: string, signal?: AbortSignal): Promise<CustomGif> {
  if (!CUSTOM_GIF_ID.test(id)) throw new CustomGifError(404);
  const gif = parseCustomGif(await getJson(`/api/gifs/${id}`, signal));
  if (gif === null || gif.id !== id) throw new CustomGifError(502);
  return gif;
}
