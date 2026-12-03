/*
 * Incoming webhooks: a URL that lets another service post text to one channel
 * of the server. The server's owner makes them, renames them, replaces their
 * secret and deletes them; this port is what that takes.
 */

/** How many a server may have, until the list says otherwise. */
export const WEBHOOK_LIMIT = 20;

/** The longest name, in UTF-8 bytes (not characters). */
export const WEBHOOK_NAME_BYTES = 64;

export interface Webhook {
  id: string;
  name: string;
  channelId: string;
  /** ISO 8601. */
  createdAt: string;
  /** ISO 8601, once its secret was replaced. */
  rotatedAt: string | null;
}

export interface WebhookList {
  webhooks: Webhook[];
  /** How many the server may have. */
  limit: number;
  /** Whether the instance's owner has turned incoming webhooks on; off, none can be made. */
  enabled: boolean;
}

/** A webhook with the URL that posts to it, which the server says once and never again. */
export interface IssuedWebhook {
  webhook: Webhook;
  url: string;
}

export interface NewWebhook {
  name: string;
  channelId: string;
}

/** Why a change was refused. `name` and `channel` say which field the server did not accept. */
export type WebhookRefusalReason = "limit" | "disabled" | "gone" | "name" | "channel";

export class WebhookRefusedError extends Error {
  readonly reason: WebhookRefusalReason;

  constructor(reason: WebhookRefusalReason, options?: ErrorOptions) {
    super(`Webhook change refused: ${reason}`, options);
    this.name = "WebhookRefusedError";
    this.reason = reason;
  }
}

/** The length of a name as the server counts it. */
export function webhookNameBytes(name: string): number {
  return new TextEncoder().encode(name).length;
}

/** Whether a name holds a control character (U+0000 to U+001F, U+007F to U+009F), which the server refuses. */
export function webhookNameHasControl(name: string): boolean {
  return /\p{Cc}/u.test(name);
}

export interface WebhooksPort {
  list(): Promise<WebhookList>;
  /** Makes a webhook; asks for a fresh second step. */
  create(input: NewWebhook): Promise<IssuedWebhook>;
  rename(webhookId: string, name: string): Promise<Webhook>;
  /** Replaces the secret at once, so the old URL stops working; asks for a fresh second step. */
  rotate(webhookId: string): Promise<IssuedWebhook>;
  remove(webhookId: string): Promise<void>;
}
