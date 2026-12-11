/**
 * Which GIF provider this instance has, as Stellarr's API says
 * (`GET /api/config/gifs`).
 *
 * At most one provider is active. GIPHY is reached by each browser directly
 * with the public key handed out here; a custom provider is reached only by
 * the server, so the browser learns its name, the shape of its GIF pages and
 * its attribution, and asks its own instance for everything else.
 */

/** The credit a custom provider asks for next to its GIFs. */
export interface GifAttribution {
  text: string;
  /** An `https:` address the credit links to, when the provider gave one. */
  url?: string;
}

/** What the browser knows of a custom provider. */
export interface CustomGifProvider {
  name: string;
  /** The address of one GIF's page, with `{id}` where the id goes. */
  link: string;
  attribution?: GifAttribution;
}

export type GifConfig =
  | { provider: "giphy"; apiKey: string }
  | { provider: "custom"; custom: CustomGifProvider }
  | { provider: null };

/** The provider types the client knows. */
export type GifProviderKind = "giphy" | "custom";

/** The API could not be asked, or did not answer. */
export class GifConfigError extends Error {
  constructor() {
    super("The GIF configuration could not be read.");
    this.name = "GifConfigError";
  }
}

const NONE: GifConfig = { provider: null };

type JsonRecord = Record<string, unknown>;

function isRecord(value: unknown): value is JsonRecord {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function trimmed(value: unknown): string | undefined {
  if (typeof value !== "string") return undefined;
  const text = value.trim();
  return text === "" ? undefined : text;
}

function httpsAddress(value: unknown): string | undefined {
  const raw = trimmed(value);
  if (raw === undefined) return undefined;
  try {
    return new URL(raw).protocol === "https:" ? raw : undefined;
  } catch {
    return undefined;
  }
}

/** A page template the server vouched for: `https:`, with `{id}` once and not in the host. */
function pageTemplate(value: unknown): string | undefined {
  const link = httpsAddress(value);
  if (link === undefined || link.split("{id}").length !== 2) return undefined;
  // Whatever comes before the id must already have ended the host.
  const beforeId = link.slice("https://".length, link.indexOf("{id}"));
  return /[/?]/.test(beforeId) ? link : undefined;
}

function readAttribution(value: unknown): GifAttribution | undefined {
  if (!isRecord(value)) return undefined;
  const text = trimmed(value["text"]);
  if (text === undefined) return undefined;
  const url = httpsAddress(value["url"]);
  return url === undefined ? { text } : { text, url };
}

/** Reads the API's answer. Anything it does not recognise means no GIFs. */
export function parseGifConfig(value: unknown): GifConfig {
  if (!isRecord(value)) return NONE;
  if (value["provider"] === "giphy") {
    const giphy = isRecord(value["giphy"]) ? value["giphy"] : {};
    const apiKey = trimmed(giphy["apiKey"]);
    return apiKey === undefined ? NONE : { provider: "giphy", apiKey };
  }
  if (value["provider"] === "custom" && isRecord(value["custom"])) {
    const custom = value["custom"];
    const name = trimmed(custom["name"]);
    const link = pageTemplate(custom["link"]);
    if (name === undefined || link === undefined) return NONE;
    const attribution = readAttribution(custom["attribution"]);
    return { provider: "custom", custom: { name, link, ...(attribution === undefined ? {} : { attribution }) } };
  }
  return NONE;
}

let pending: Promise<GifConfig> | null = null;
let answered: GifConfig | undefined;
const listeners = new Set<() => void>();

async function request(): Promise<GifConfig> {
  let response: Response;
  try {
    response = await fetch("/api/config/gifs", { method: "GET", headers: { Accept: "application/json" } });
  } catch {
    throw new GifConfigError();
  }
  if (!response.ok) throw new GifConfigError();
  return parseGifConfig(await response.json().catch(() => null));
}

/**
 * Asks Stellarr's API once per page load which provider is in effect. A change
 * in Cockpit therefore reaches a tab when it is reloaded. A failed request is
 * asked again by the next caller rather than remembered.
 */
export function readGifConfig(): Promise<GifConfig> {
  if (pending === null) {
    const asking = request();
    pending = asking;
    asking.then(
      (config) => {
        answered = config;
        for (const listener of listeners) listener();
      },
      () => {
        if (pending === asking) pending = null;
      },
    );
  }
  return pending;
}

/**
 * The API's answer once it has come, so that a component mounted later starts
 * from it instead of rendering one frame without it.
 */
export function answeredGifConfig(): GifConfig | undefined {
  return answered;
}

/** Hears the answer arrive, whoever asked for it. */
export function subscribeGifConfig(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
