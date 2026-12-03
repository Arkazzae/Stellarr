import type { WebhookApiClient } from "@/lib/api/calls/webhooks";
import type { WebhooksPort } from "@/ports";

/**
 * `WebhooksPort` over HTTP. Nothing is kept: the pane reads the list when it
 * opens and again after each change, and the one URL a create or a rotate
 * answers with goes to the caller and nowhere else.
 */
export function createWebhooksAdapter(api: WebhookApiClient): WebhooksPort {
  return {
    list: () => api.listWebhooks(),
    create: (input) => api.createWebhook(input),
    rename: (webhookId, name) => api.renameWebhook(webhookId, name),
    rotate: (webhookId) => api.rotateWebhook(webhookId),
    remove: (webhookId) => api.deleteWebhook(webhookId),
  };
}
