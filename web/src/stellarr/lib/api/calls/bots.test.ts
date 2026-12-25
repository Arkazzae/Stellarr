import { describe, expect, it } from "vitest";

import { BotRefusedError } from "@/ports/bots";
import { createRuntime } from "@/adapters";
import { jsonResponse, itSendsCalls, mockFetch, noContent, sentRequest } from "@/test/http";
import { FakeRealtimeClient } from "@/test/fakes";
import { fullApi } from "@/test/runtime";

import { ApiError } from "../errors";
import { rememberActiveServerId } from "../transport";
import { botCalls } from "./bots";

const fetchMock = mockFetch();
const calls = botCalls();

const PARTY = { name: "Dice Club", url: "https://dice.example" };
const ENTRY = {
  app: {
    id: "a1",
    slug: "dice",
    name: "Dice",
    description: "Roll dice.",
    author: PARTY,
    operator: PARTY,
    version: "1.0.0",
    online: true,
    enabled: true,
    permissions: ["commands.respond", "messages.send"],
    commands: [],
  },
  installation: {
    id: "n1",
    permissions: ["commands.respond", "messages.send"],
    channelIds: ["c1"],
    messageChannelIds: ["c2"],
    version: "1.0.0",
    operator: PARTY,
    state: "active",
    pending: null,
  },
};

const problem = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/problem+json" } });

describe("the bot routes", () => {
  itSendsCalls(fetchMock, [
    {
      name: "the list",
      run: () => calls.listBots(),
      method: "GET",
      url: "/api/admin/bots",
      answer: { bots: [ENTRY] },
    },
    {
      name: "an install with the channels chosen",
      run: () => calls.installBot("a1", { channelIds: ["c1", "c2"] }),
      method: "POST",
      url: "/api/admin/bots/a1/install",
      body: { channelIds: ["c1", "c2"] },
      answer: ENTRY,
    },
    {
      name: "an edit of the channels, with none allowed",
      run: () => calls.setBotChannels("a1", { channelIds: [] }),
      method: "PUT",
      url: "/api/admin/bots/a1/channels",
      body: { channelIds: [] },
      answer: ENTRY,
    },
    {
      name: "an install for messages of the bot's own alone",
      run: () => calls.installBot("a1", { messageChannelIds: ["c2"] }),
      method: "POST",
      url: "/api/admin/bots/a1/install",
      body: { messageChannelIds: ["c2"] },
      answer: ENTRY,
    },
    {
      name: "an edit of the channels it posts in, which leaves the others out",
      run: () => calls.setBotChannels("a1", { messageChannelIds: ["c2"] }),
      method: "PUT",
      url: "/api/admin/bots/a1/channels",
      body: { messageChannelIds: ["c2"] },
      answer: ENTRY,
    },
    {
      name: "an accept of a revision with its version only",
      run: () => calls.acceptBot("a1", { version: "1.1.0" }),
      method: "POST",
      url: "/api/admin/bots/a1/accept",
      body: { version: "1.1.0" },
      answer: ENTRY,
    },
    {
      name: "an accept of an operator with the operator shown",
      run: () => calls.acceptBot("a1", { operator: PARTY }),
      method: "POST",
      url: "/api/admin/bots/a1/accept",
      body: { operator: PARTY },
      answer: ENTRY,
    },
    {
      name: "an accept of both",
      run: () => calls.acceptBot("a1", { version: "1.1.0", operator: PARTY }),
      method: "POST",
      url: "/api/admin/bots/a1/accept",
      body: { version: "1.1.0", operator: PARTY },
      answer: ENTRY,
    },
    {
      name: "an uninstall",
      run: () => calls.uninstallBot("a1"),
      method: "DELETE",
      url: "/api/admin/bots/a1",
    },
    {
      name: "an id that is more than a path segment, encoded as one",
      run: () => calls.uninstallBot("a/b?c"),
      method: "DELETE",
      url: "/api/admin/bots/a%2Fb%3Fc",
    },
  ]);

  it("reads what an install answers", async () => {
    fetchMock.mockResolvedValue(jsonResponse(ENTRY));

    await expect(calls.installBot("a1", { channelIds: ["c1"] })).resolves.toMatchObject({
      app: { id: "a1" },
      installation: { id: "n1", state: "active" },
    });
  });

  it("is addressed to the active server like every other call", async () => {
    rememberActiveServerId("srv-2");
    fetchMock.mockResolvedValue(jsonResponse({ bots: [] }));

    await calls.listBots();

    expect(sentRequest(fetchMock).headers.get("X-Stellarr-Server")).toBe("srv-2");
  });
});

describe("a refused bot change", () => {
  const reasonOf = async (answer: Response, run: () => Promise<unknown>) => {
    fetchMock.mockResolvedValue(answer);
    const error = await run().catch((cause: unknown) => cause);
    return error instanceof BotRefusedError ? error.reason : error;
  };
  const install = () => calls.installBot("a1", { channelIds: ["c1"] });
  const accept = () => calls.acceptBot("a1", { version: "1.1.0" });

  it("names an install of a bot that is not available, and one that is installed with other channels", async () => {
    expect(await reasonOf(problem(409, { code: "bot-not-ready" }), install)).toBe("unavailable");
    expect(await reasonOf(problem(409, { code: "bot-installed" }), install)).toBe("installed");
  });

  it("names an accept of something that is no longer current", async () => {
    expect(await reasonOf(problem(409, { code: "bot-version-changed" }), accept)).toBe("version-changed");
    expect(await reasonOf(problem(409, { code: "bot-operator-changed" }), accept)).toBe("operator-changed");
  });

  it("names the channels of a 400, from an install and from an edit", async () => {
    const body = { errors: { channelIds: ["Choose at least one text channel"] } };

    expect(await reasonOf(problem(400, body), install)).toBe("channels");
    expect(await reasonOf(problem(400, body), () => calls.setBotChannels("a1", { channelIds: ["nope"] }))).toBe("channels");
    const posting = { errors: { messageChannelIds: ["Choose text channels of this server"] } };
    expect(await reasonOf(problem(400, posting), () => calls.setBotChannels("a1", { messageChannelIds: ["nope"] }))).toBe(
      "channels",
    );
  });

  it("names a bot that is gone, from an edit, an accept and an uninstall", async () => {
    expect(await reasonOf(problem(404, {}), () => calls.setBotChannels("a1", { channelIds: [] }))).toBe("gone");
    expect(await reasonOf(problem(404, {}), accept)).toBe("gone");
    expect(await reasonOf(problem(404, {}), () => calls.uninstallBot("a1"))).toBe("gone");
  });

  it("passes on a missing second step as the API's own error, for the second-step handling", async () => {
    const error = await reasonOf(problem(403, { code: "fresh-mfa-required" }), install);

    expect(error).toBeInstanceOf(ApiError);
    expect(error).toMatchObject({ status: 403, code: "fresh-mfa-required" });
  });

  it("passes on a refusal because the caller is not the owner, and a failure it has no word for", async () => {
    expect(await reasonOf(problem(403, {}), () => calls.listBots())).toBeInstanceOf(ApiError);
    expect(await reasonOf(problem(500, {}), install)).toBeInstanceOf(ApiError);
    fetchMock.mockRejectedValue(new TypeError("offline"));
    expect(await install().catch((cause: unknown) => cause)).toMatchObject({ kind: "network" });
  });

  it("lets an uninstall that the server answered with 204 through", async () => {
    fetchMock.mockResolvedValue(noContent());
    await expect(calls.uninstallBot("a1")).resolves.toBeUndefined();
  });
});

describe("the bots port of the runtime", () => {
  it("is backed by the routes, and is there without anyone passing it in", async () => {
    fetchMock.mockResolvedValue(jsonResponse({ bots: [ENTRY] }));
    const runtime = createRuntime({ api: fullApi(), realtime: new FakeRealtimeClient() });

    try {
      const list = await runtime.ports.bots.list();
      expect(list).toHaveLength(1);
      expect(sentRequest(fetchMock).url).toBe("/api/admin/bots");
    } finally {
      runtime.dispose();
    }
  });

  it("takes the routes it is given, as the polls do", async () => {
    const runtime = createRuntime({
      api: fullApi(),
      realtime: new FakeRealtimeClient(),
      bots: {
        listBots: async () => [],
        installBot: async () => ({ app: ENTRY.app, installation: null }),
        setBotChannels: async () => {
          throw new Error("unused");
        },
        acceptBot: async () => {
          throw new Error("unused");
        },
        uninstallBot: async () => {},
      },
    });

    try {
      await expect(runtime.ports.bots.list()).resolves.toEqual([]);
      expect(fetchMock).not.toHaveBeenCalled();
    } finally {
      runtime.dispose();
    }
  });
});
