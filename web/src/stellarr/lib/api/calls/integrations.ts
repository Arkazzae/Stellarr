/*
 * Webhooks and bots on the wire: the card behind the name of an author that is
 * not a member. Everything that depends on the API's contract for it is in
 * this file.
 */

import type { IntegrationCard } from "@/ports/integrations";

import { ApiError } from "../errors";
import { expectRecord, expectString, isRecord, optionalString } from "../expect";
import { getJson, route, type Parse } from "./http";

/**
 * A card as `GET /api/integrations/{id}` answers. A webhook has no slug or
 * operator, and a bot has none until its installation says, so both read as
 * null when they are missing or are not what they should be.
 */
export const parseIntegrationCard: Parse<IntegrationCard> = (value, path) => {
  const record = expectRecord(value, path);
  const kind = record["kind"];
  if (kind !== "webhook" && kind !== "bot") {
    throw new ApiError("malformed", `${path}.kind is not a kind of integration`);
  }
  const operator = record["operator"];
  const operatorName = isRecord(operator) ? optionalString(operator, "name") : undefined;
  const operatorUrl = isRecord(operator) ? optionalString(operator, "url") : undefined;
  return {
    id: expectString(record, "id", path),
    kind,
    name: expectString(record, "name", path),
    slug: optionalString(record, "slug") ?? null,
    operator:
      operatorName !== undefined && operatorUrl !== undefined
        ? { name: operatorName, url: operatorUrl }
        : null,
    active: record["active"] !== false,
    // An instance that does not say so has no bot that does either.
    mentions: record["mentions"] === true,
    readsHistory: record["readsHistory"] === true,
    direct: record["direct"] === true,
  };
};

export interface IntegrationApiClient {
  integrationCard(authorId: string): Promise<IntegrationCard>;
}

export function integrationCalls(): IntegrationApiClient {
  return {
    integrationCard: (authorId) => getJson(route`/api/integrations/${authorId}`, parseIntegrationCard),
  };
}
