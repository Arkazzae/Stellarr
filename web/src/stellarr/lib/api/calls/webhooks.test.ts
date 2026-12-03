import { describe, expect, it } from "vitest";

import { WebhookRefusedError } from "@/ports/webhooks";
import { createRuntime } from "@/adapters";
import { jsonResponse, itSendsCalls, mockFetch, noContent, sentRequest } from "@/test/http";
import { FakeRealtimeClient } from "@/test/fakes";
import { fullApi } from "@/test/runtime";

import { ApiError } from "../errors";
import { rememberActiveServerId } from "../transport";
import { webhookCalls } from "./webhooks";

const fetchMock = mockFetch();
const calls = webhookCalls();

const WEBHOOK = {
  id: "w1",
  name: "Deploys",
  channelId: "c1",
  createdAt: "2026-12-03T12:00:00Z",
  rotatedAt: null,
};

const problem = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/problem+json" } });

describe("the webhook routes", () => {
  itSendsCalls(fetchMock, [
    {
      name: "the list",
      run: () => calls.listWebhooks(),
      method: "GET",
      url: "/api/admin/webhooks",
      answer: { webhooks: [WEBHOOK], limit: 20, enabled: true },
    },
    {
      name: "a create with the name and the channel",
      run: () => calls.createWebhook({ name: "Deploys", channelId: "c1" }),
      method: "POST",
      url: "/api/admin/webhooks",
      body: { name: "Deploys", channelId: "c1" },
      answer: { webhook: WEBHOOK, url: "https://chat.example/api/webhooks/w1/s" },
    },
    {
      name: "a rename with the name only",
      run: () => calls.renameWebhook("w1", "Releases"),
      method: "PATCH",
      url: "/api/admin/webhooks/w1",
      body: { name: "Releases" },
      answer: WEBHOOK,
    },
    {
      name: "a rotate with no body",
      run: () => calls.rotateWebhook("w1"),
      method: "POST",
      url: "/api/admin/webhooks/w1/rotate",
      answer: { webhook: WEBHOOK, url: "https://chat.example/api/webhooks/w1/s2" },
    },
    {
      name: "a delete",
      run: () => calls.deleteWebhook("w1"),
      method: "DELETE",
      url: "/api/admin/webhooks/w1",
    },
    {
      name: "an id that is more than a path segment, encoded as one",
      run: () => calls.deleteWebhook("a/b?c"),
      method: "DELETE",
      url: "/api/admin/webhooks/a%2Fb%3Fc",
    },
  ]);

  it("reads what a create answers, the URL included", async () => {
    fetchMock.mockResolvedValue(jsonResponse({ webhook: WEBHOOK, url: "https://chat.example/api/webhooks/w1/s" }, 201));

    await expect(calls.createWebhook({ name: "Deploys", channelId: "c1" })).resolves.toEqual({
      webhook: WEBHOOK,
      url: "https://chat.example/api/webhooks/w1/s",
    });
  });

  it("is addressed to the active server like every other call", async () => {
    rememberActiveServerId("srv-2");
    fetchMock.mockResolvedValue(jsonResponse({ webhooks: [], limit: 20, enabled: true }));

    await calls.listWebhooks();

    expect(sentRequest(fetchMock).headers.get("X-Stellarr-Server")).toBe("srv-2");
  });
});

describe("a refused webhook change", () => {
  const reasonOf = async (answer: Response, run: () => Promise<unknown>) => {
    fetchMock.mockResolvedValue(answer);
    const error = await run().catch((cause: unknown) => cause);
    return error instanceof WebhookRefusedError ? error.reason : error;
  };
  const create = () => calls.createWebhook({ name: "x", channelId: "c1" });

  it("names the limit and the instance's switch from the code of a 409", async () => {
    expect(await reasonOf(problem(409, { code: "webhook-limit" }), create)).toBe("limit");
    expect(await reasonOf(problem(409, { code: "webhooks-disabled" }), create)).toBe("disabled");
  });

  it("names the field of a 400", async () => {
    expect(await reasonOf(problem(400, { errors: { name: ["too long"] } }), create)).toBe("name");
    expect(await reasonOf(problem(400, { errors: { channelId: ["not a text channel"] } }), create)).toBe("channel");
    expect(await reasonOf(problem(400, { errors: { name: ["bad"] } }), () => calls.renameWebhook("w1", "x"))).toBe("name");
  });

  it("names a webhook that is gone, from a rename, a rotate and a delete", async () => {
    expect(await reasonOf(problem(404, {}), () => calls.renameWebhook("w1", "x"))).toBe("gone");
    expect(await reasonOf(problem(404, {}), () => calls.rotateWebhook("w1"))).toBe("gone");
    expect(await reasonOf(problem(404, {}), () => calls.deleteWebhook("w1"))).toBe("gone");
  });

  it("passes on a missing second step as the API's own error, for the second-step handling", async () => {
    const error = await reasonOf(problem(403, { code: "fresh-mfa-required" }), create);

    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 403, code: "fresh-mfa-required" });
  });

  it("passes on a failure it has no word for", async () => {
    expect(await reasonOf(problem(500, {}), create)).toBeInstanceOf(ApiError);
    fetchMock.mockRejectedValue(new TypeError("offline"));
    expect(await create().catch((cause: unknown) => cause)).toMatchObject({ kind: "network" });
  });

  it("lets a delete that the server answered with 204 through", async () => {
    fetchMock.mockResolvedValue(noContent());
    await expect(calls.deleteWebhook("w1")).resolves.toBeUndefined();
  });
});

describe("the webhooks port of the runtime", () => {
  it("is backed by the routes, and is there without anyone passing it in", async () => {
    fetchMock.mockResolvedValue(jsonResponse({ webhooks: [WEBHOOK], limit: 20, enabled: false }));
    const runtime = createRuntime({ api: fullApi(), realtime: new FakeRealtimeClient() });

    try {
      await expect(runtime.ports.webhooks.list()).resolves.toEqual({
        webhooks: [WEBHOOK],
        limit: 20,
        enabled: false,
      });
      expect(sentRequest(fetchMock).url).toBe("/api/admin/webhooks");
    } finally {
      runtime.dispose();
    }
  });

  it("takes the routes it is given, as the polls do", async () => {
    const created = { webhook: { ...WEBHOOK, id: "w9" }, url: "https://chat.example/api/webhooks/w9/s" };
    const runtime = createRuntime({
      api: fullApi(),
      realtime: new FakeRealtimeClient(),
      webhooks: {
        listWebhooks: async () => ({ webhooks: [], limit: 3, enabled: true }),
        createWebhook: async () => created,
        renameWebhook: async () => WEBHOOK,
        rotateWebhook: async () => created,
        deleteWebhook: async () => {},
      },
    });

    try {
      await expect(runtime.ports.webhooks.list()).resolves.toMatchObject({ limit: 3 });
      await expect(runtime.ports.webhooks.create({ name: "x", channelId: "c1" })).resolves.toBe(created);
      expect(fetchMock).not.toHaveBeenCalled();
    } finally {
      runtime.dispose();
    }
  });
});
