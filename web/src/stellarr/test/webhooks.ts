import { vi } from "vitest";

import type { IssuedWebhook, Webhook, WebhookList, WebhooksPort } from "@/ports";

/** The text channels of the server the webhook tests are about. */
export const WEBHOOK_CHANNELS = [
  { id: "c-releases", name: "wydania" },
  { id: "c-general", name: "ogolny" },
] as const;

export function webhook(overrides: Partial<Webhook> = {}): Webhook {
  return {
    id: "w-1",
    name: "Wydania",
    channelId: "c-releases",
    // Midday UTC, so the day it falls on does not depend on the zone the tests run in.
    createdAt: "2026-12-03T12:00:00Z",
    rotatedAt: null,
    ...overrides,
  };
}

export function webhookList(overrides: Partial<WebhookList> = {}): WebhookList {
  return { webhooks: [webhook()], limit: 20, enabled: true, ...overrides };
}

/** The address the server says once, with a secret that no test should ever find on a page afterwards. */
export const SECRET_URL = "https://chat.example/api/webhooks/w-1/sekret-only-seen-once";

export function issued(overrides: Partial<Webhook> = {}, url = SECRET_URL): IssuedWebhook {
  return { webhook: webhook(overrides), url };
}

/**
 * A webhooks port that answers every call with a success. A test overrides
 * only the calls it is about.
 */
export function fakeWebhooksPort(overrides: Partial<WebhooksPort> = {}): WebhooksPort {
  return {
    list: vi.fn(async () => webhookList()),
    create: vi.fn(async () => issued()),
    rename: vi.fn(async (_id, name) => webhook({ name })),
    rotate: vi.fn(async () => issued()),
    remove: vi.fn(async () => {}),
    ...overrides,
  };
}
