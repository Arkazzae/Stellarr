import { describe, expect, it } from "vitest";

import { WebhookRefusedError } from "@/ports/webhooks";

import { parseIssuedWebhook, parseWebhook, parseWebhookList, webhookRefusal } from "./calls/webhooks";
import { ApiError } from "./errors";

const wire = (extra: Record<string, unknown> = {}) => ({
  id: "w1",
  name: "Deploys",
  channelId: "c1",
  createdAt: "2026-12-03T10:00:00Z",
  rotatedAt: null,
  ...extra,
});

describe("a webhook as the server writes it", () => {
  it("reads every field, and a webhook that was never rotated as null", () => {
    expect(parseWebhook(wire(), "webhook")).toEqual(wire());
  });

  it("reads the time of a rotation", () => {
    expect(parseWebhook(wire({ rotatedAt: "2026-12-04T08:00:00Z" }), "webhook").rotatedAt).toBe(
      "2026-12-04T08:00:00Z",
    );
  });

  it("reads a missing rotatedAt as null", () => {
    const { rotatedAt: _unused, ...rest } = wire();
    expect(parseWebhook(rest, "webhook").rotatedAt).toBeNull();
  });

  it("refuses a webhook with no id, no name, no channel or no creation date", () => {
    for (const field of ["id", "name", "channelId", "createdAt"]) {
      expect(() => parseWebhook(wire({ [field]: undefined }), "webhook")).toThrow(ApiError);
    }
  });

  it("refuses a rotatedAt that is not a string", () => {
    expect(() => parseWebhook(wire({ rotatedAt: 5 }), "webhook")).toThrow(ApiError);
  });
});

describe("the list of webhooks", () => {
  it("reads the webhooks, the limit and whether the instance allows them", () => {
    expect(parseWebhookList({ webhooks: [wire()], limit: 20, enabled: true }, "list")).toEqual({
      webhooks: [wire()],
      limit: 20,
      enabled: true,
    });
  });

  it("reads an empty list that the instance has switched off", () => {
    expect(parseWebhookList({ webhooks: [], limit: 20, enabled: false }, "list")).toEqual({
      webhooks: [],
      limit: 20,
      enabled: false,
    });
  });

  it("takes a list that does not say whether it is enabled as off", () => {
    expect(parseWebhookList({ webhooks: [], limit: 20 }, "list").enabled).toBe(false);
  });

  it("takes the documented limit when the server sends none or a bad one", () => {
    expect(parseWebhookList({ webhooks: [] }, "list").limit).toBe(20);
    expect(parseWebhookList({ webhooks: [], limit: "many" }, "list").limit).toBe(20);
  });

  it("refuses an answer with no webhooks array", () => {
    expect(() => parseWebhookList({ limit: 20, enabled: true }, "list")).toThrow(ApiError);
  });
});

describe("what create and rotate answer", () => {
  it("reads the webhook and its URL", () => {
    const url = "https://chat.example/api/webhooks/w1/s3cr3t";
    expect(parseIssuedWebhook({ webhook: wire(), url }, "issued")).toEqual({ webhook: wire(), url });
  });

  it("refuses an answer with no URL, which would leave nothing to show", () => {
    expect(() => parseIssuedWebhook({ webhook: wire() }, "issued")).toThrow(ApiError);
  });
});

describe("how a refusal reads", () => {
  const problem = (status: number, extra: ConstructorParameters<typeof ApiError>[3] = {}) =>
    new ApiError("server", "refused", status, extra);

  const reasonOf = (error: unknown) => (error instanceof WebhookRefusedError ? error.reason : null);

  it("names a twenty-first webhook", () => {
    expect(reasonOf(webhookRefusal(problem(409, { code: "webhook-limit" })))).toBe("limit");
  });

  it("names a create while the instance has webhooks off", () => {
    expect(reasonOf(webhookRefusal(problem(409, { code: "webhooks-disabled" })))).toBe("disabled");
  });

  it("names the field of a 400", () => {
    expect(reasonOf(webhookRefusal(problem(400, { fields: { name: "Too long" } })))).toBe("name");
    expect(reasonOf(webhookRefusal(problem(400, { fields: { channelId: "Not a text channel" } })))).toBe(
      "channel",
    );
  });

  it("names a webhook that is gone", () => {
    expect(reasonOf(webhookRefusal(problem(404)))).toBe("gone");
  });

  it("passes on a missing fresh second step, which has its own handling", () => {
    const needsStep = problem(403, { code: "fresh-mfa-required" });
    expect(webhookRefusal(needsStep)).toBe(needsStep);
  });

  it("passes on a 409 with a code it does not know, and an error that is not the API's", () => {
    const other = problem(409, { code: "something-else" });
    expect(webhookRefusal(other)).toBe(other);
    const plain = new Error("boom");
    expect(webhookRefusal(plain)).toBe(plain);
  });
});
