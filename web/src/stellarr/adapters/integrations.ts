import type { IntegrationApiClient } from "@/lib/api/calls/integrations";
import type { IntegrationsPort } from "@/ports";

/**
 * `IntegrationsPort` over HTTP. A card is read each time it is opened: it is
 * small, and whether the webhook or the installation still exists is the one
 * thing that changes under it.
 */
export function createIntegrationsAdapter(api: IntegrationApiClient): IntegrationsPort {
  return {
    card: (authorId) => api.integrationCard(authorId),
  };
}
