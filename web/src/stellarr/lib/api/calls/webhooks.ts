/*
 * Incoming webhooks on the wire: the five management routes of the server's
 * owner, the shapes they answer with and how a refusal reads. Everything that
 * depends on the API's contract for them is in this file.
 */

import type {
  IssuedWebhook,
  NewWebhook,
  Webhook,
  WebhookList,
  WebhookRefusalReason,
} from "@/ports/webhooks";
import { WEBHOOK_LIMIT, WebhookRefusedError } from "@/ports/webhooks";

import { ApiError } from "../errors";
import { expectArray, expectRecord, expectString, nullableString } from "../expect";
import { getJson, route, sendJson, sendVoid, type Parse } from "./http";

export const WEBHOOKS_PATH = "/api/admin/webhooks";

/** The problem codes of a 409. */
const CONFLICT_CODES: Readonly<Record<string, WebhookRefusalReason>> = {
  "webhook-limit": "limit",
  "webhooks-disabled": "disabled",
};

/** The fields a 400 can name, in the case the server writes them. */
const FIELDS: Readonly<Record<string, WebhookRefusalReason>> = {
  name: "name",
  channelid: "channel",
};

export const parseWebhook: Parse<Webhook> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    id: expectString(record, "id", path),
    name: expectString(record, "name", path),
    channelId: expectString(record, "channelId", path),
    createdAt: expectString(record, "createdAt", path),
    rotatedAt: nullableString(record, "rotatedAt", path),
  };
};

/**
 * The list as `GET /api/admin/webhooks` answers. A missing `limit` is the
 * documented one, and a missing `enabled` is read as off, so a server that
 * does not say never invites a create it would refuse.
 */
export const parseWebhookList: Parse<WebhookList> = (value, path) => {
  const record = expectRecord(value, path);
  const limit = record["limit"];
  return {
    webhooks: expectArray(record["webhooks"], `${path}.webhooks`).map((item) =>
      parseWebhook(item, `${path}.webhooks[]`),
    ),
    limit: typeof limit === "number" && Number.isSafeInteger(limit) && limit >= 0 ? limit : WEBHOOK_LIMIT,
    enabled: record["enabled"] === true,
  };
};

/** A webhook and its URL, as create and rotate answer. The URL is required: without it the answer is useless. */
export const parseIssuedWebhook: Parse<IssuedWebhook> = (value, path) => {
  const record = expectRecord(value, path);
  return {
    webhook: parseWebhook(record["webhook"], `${path}.webhook`),
    url: expectString(record, "url", path),
  };
};

/**
 * What a refusal of a change means. A second step that is not fresh, and
 * anything this does not know, is passed on as it came.
 */
export function webhookRefusal(error: unknown): unknown {
  if (!(error instanceof ApiError)) return error;
  if (error.status === 409 && error.code !== undefined) {
    const reason = CONFLICT_CODES[error.code];
    if (reason !== undefined) return new WebhookRefusedError(reason, { cause: error });
  }
  if (error.status === 400 && error.fields !== undefined) {
    for (const field of Object.keys(error.fields)) {
      const reason = FIELDS[field.toLowerCase()];
      if (reason !== undefined) return new WebhookRefusedError(reason, { cause: error });
    }
  }
  if (error.status === 404) return new WebhookRefusedError("gone", { cause: error });
  return error;
}

async function refused<T>(call: Promise<T>): Promise<T> {
  try {
    return await call;
  } catch (error) {
    throw webhookRefusal(error);
  }
}

export interface WebhookApiClient {
  listWebhooks(signal?: AbortSignal): Promise<WebhookList>;
  createWebhook(input: NewWebhook): Promise<IssuedWebhook>;
  renameWebhook(webhookId: string, name: string): Promise<Webhook>;
  rotateWebhook(webhookId: string): Promise<IssuedWebhook>;
  deleteWebhook(webhookId: string): Promise<void>;
}

export function webhookCalls(): WebhookApiClient {
  return {
    listWebhooks: (signal) => getJson(WEBHOOKS_PATH, parseWebhookList, signal),
    createWebhook: (input) =>
      refused(sendJson("POST", WEBHOOKS_PATH, { name: input.name, channelId: input.channelId }, parseIssuedWebhook)),
    renameWebhook: (webhookId, name) =>
      refused(sendJson("PATCH", route`/api/admin/webhooks/${webhookId}`, { name }, parseWebhook)),
    rotateWebhook: (webhookId) =>
      refused(sendJson("POST", route`/api/admin/webhooks/${webhookId}/rotate`, undefined, parseIssuedWebhook)),
    deleteWebhook: (webhookId) => refused(sendVoid("DELETE", route`/api/admin/webhooks/${webhookId}`)),
  };
}
