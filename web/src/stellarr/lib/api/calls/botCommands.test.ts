import { describe, expect, it } from "vitest";

import { createRuntime } from "@/adapters";
import { BotCommandRefusedError, type BotRefusal } from "@/ports/botCommands";
import { FakeRealtimeClient } from "@/test/fakes";
import { itSendsCalls, jsonResponse, mockFetch, sentRequest } from "@/test/http";
import { fullApi } from "@/test/runtime";

import { ApiError } from "../errors";
import { rememberActiveServerId } from "../transport";
import {
  botCommandCalls,
  parseAccepted,
  parseBotCommand,
  parseChannelCommands,
  parseCommandFinished,
  parseCommandsChanged,
  parseInteractionResult,
} from "./botCommands";

const fetchMock = mockFetch();
const calls = botCommandCalls();

const DICE = {
  installationId: "n4",
  bot: { name: "Dice", slug: "dice", authorId: "a1" },
  name: "rzut",
  description: "Roll dice, for example 2d6.",
  options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
};

const HELIUM = {
  installationId: "n7",
  name: "Helium",
  slug: "helium",
  authorId: "a7",
  mentions: true,
  readsHistory: true,
  online: false,
};

const problem = (status: number, body: unknown, headers: Record<string, string> = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/problem+json", ...headers },
  });

describe("the bot command routes", () => {
  itSendsCalls(fetchMock, [
    {
      name: "the list of a channel",
      run: () => calls.listBotCommands("c8"),
      method: "GET",
      url: "/api/channels/c8/commands",
      answer: { commands: [DICE] },
    },
    {
      name: "an invocation with the installation, the name, the arguments and the request id",
      run: () =>
        calls.invokeBotCommand("c8", {
          installationId: "n4",
          name: "rzut",
          args: { dice: "2d6" },
          requestId: "r1",
        }),
      method: "POST",
      url: "/api/channels/c8/commands",
      body: { installationId: "n4", name: "rzut", args: { dice: "2d6" }, requestId: "r1" },
      answer: { interactionId: "q9", state: "pending", expiresAt: "2026-11-26T12:00:15Z" },
    },
    {
      name: "a read of an interaction",
      run: () => calls.readInteraction("q9"),
      method: "GET",
      url: "/api/interactions/q9",
      answer: { interactionId: "q9", channelId: "c8", outcome: "answered", messageId: "m5", reason: null },
    },
    {
      name: "a channel id that is more than a path segment, encoded as one",
      run: () => calls.listBotCommands("a/b?c"),
      method: "GET",
      url: "/api/channels/a%2Fb%3Fc/commands",
      answer: { commands: [] },
    },
  ]);

  it("is addressed to the active server like every other call", async () => {
    rememberActiveServerId("srv-2");
    fetchMock.mockResolvedValue(jsonResponse({ commands: [] }));

    await calls.listBotCommands("c8");

    expect(sentRequest(fetchMock).headers.get("X-Stellarr-Server")).toBe("srv-2");
  });
});

describe("reading the list of commands", () => {
  it("reads each command with its bot, its options and their types", () => {
    expect(parseChannelCommands({ commands: [DICE] }, "list").commands).toEqual([DICE]);
    const withTypes = {
      ...DICE,
      options: [
        { name: "n", description: "A count", type: "integer", required: false },
        { name: "loud", description: "Shout", type: "boolean", required: false },
      ],
    };
    expect(parseBotCommand(withTypes, "command").options.map((option) => option.type)).toEqual(["integer", "boolean"]);
  });

  it("keeps the other commands when one cannot be read", () => {
    const odd = { ...DICE, name: "odd", options: [{ name: "x", description: "d", type: "member", required: true }] };
    const unfinished = { ...DICE, name: "unfinished", bot: { name: "Dice", slug: "dice" } };

    expect(parseChannelCommands({ commands: [odd, DICE, unfinished] }, "list").commands).toEqual([DICE]);
  });

  it("reads the literal text of a manifest as it came, control characters and all", () => {
    const [command] = parseChannelCommands({ commands: [{ ...DICE, description: "a‮b" }] }, "list").commands;

    expect(command?.description).toBe("a‮b");
  });

  it("reads the bots that can be called, and leaves out one it cannot read", () => {
    const { online: _left, ...unfinished } = HELIUM;

    expect(parseChannelCommands({ commands: [], bots: [unfinished, HELIUM] }, "list").bots).toEqual([HELIUM]);
  });

  it("has the commands and no bots from an instance that does not list them", () => {
    expect(parseChannelCommands({ commands: [DICE] }, "list")).toEqual({ commands: [DICE], bots: [] });
  });

  it("refuses a body that has no list", () => {
    expect(() => parseChannelCommands({}, "list")).toThrow(ApiError);
    expect(() => parseChannelCommands(null, "list")).toThrow(ApiError);
  });
});

describe("reading what an invocation answers and how an interaction ended", () => {
  it("reads the 202, and a repeat that found the interaction already answered", () => {
    expect(parseAccepted({ interactionId: "q9", state: "pending", expiresAt: "2026-11-26T12:00:15Z" }, "p")).toEqual({
      interactionId: "q9",
      state: "pending",
      expiresAt: "2026-11-26T12:00:15Z",
      messageId: null,
    });
    expect(
      parseAccepted({ interactionId: "q9", state: "answered", expiresAt: "x", messageId: "m5" }, "p"),
    ).toMatchObject({ state: "answered", messageId: "m5" });
  });

  it("refuses a state it does not know", () => {
    expect(() => parseAccepted({ interactionId: "q9", state: "weird", expiresAt: "x" }, "p")).toThrow(ApiError);
  });

  it("reads an interaction with its explicit nulls and with a decline's reason", () => {
    expect(
      parseInteractionResult(
        { interactionId: "q9", channelId: "c8", outcome: "declined", messageId: null, reason: "Not that one" },
        "p",
      ),
    ).toEqual({
      interactionId: "q9",
      channelId: "c8",
      conversationId: null,
      outcome: "declined",
      messageId: null,
      reason: "Not that one",
      kind: "command",
      sourceMessageId: null,
      bot: null,
    });
    expect(
      parseInteractionResult({ interactionId: "q9", channelId: "c8", outcome: "pending", messageId: null, reason: null }, "p")
        .outcome,
    ).toBe("pending");
  });

  it("decodes CommandFinished for each ending, and drops one that says pending or is malformed", () => {
    for (const outcome of ["answered", "declined", "timeout", "invalid", "unavailable"] as const) {
      expect(
        parseCommandFinished({ interactionId: "q9", channelId: "c8", outcome, messageId: null, reason: null }),
      ).toMatchObject({ outcome });
    }
    expect(parseCommandFinished({ interactionId: "q9", channelId: "c8", outcome: "pending", messageId: null, reason: null }))
      .toBeNull();
    expect(parseCommandFinished({ interactionId: "q9", outcome: "answered" })).toBeNull();
    expect(parseCommandFinished("nope")).toBeNull();
  });

  it("reads which bot was called, how and by which message, and drops a way it does not know", () => {
    const ended = { interactionId: "q9", channelId: "c8", outcome: "unavailable", messageId: null, reason: null };
    const bot = { name: "Helium", slug: "helium", authorId: "a-helium" };

    expect(parseCommandFinished({ ...ended, kind: "mention", sourceMessageId: "m1", bot })).toMatchObject({
      kind: "mention",
      sourceMessageId: "m1",
      bot,
    });
    // The bot has left the server since.
    expect(parseCommandFinished({ ...ended, kind: "mention", sourceMessageId: "m1", bot: null })?.bot).toBeNull();
    expect(parseCommandFinished({ ...ended, kind: "reply", sourceMessageId: "m1" })).toMatchObject({ kind: "reply" });
    expect(parseCommandFinished({ ...ended, kind: "wave", sourceMessageId: "m1" })).toBeNull();
  });

  it("reads the conversation of a call made in private, and drops an end that does not say where it was", () => {
    const ended = { interactionId: "q9", outcome: "timeout", messageId: null, reason: null, sourceMessageId: "m1" };

    expect(parseCommandFinished({ ...ended, kind: "direct", channelId: null, conversationId: "dm-1" })).toMatchObject({
      kind: "direct",
      channelId: null,
      conversationId: "dm-1",
    });
    expect(parseCommandFinished({ ...ended, kind: "direct", channelId: "c8" })).toBeNull();
    expect(parseCommandFinished({ ...ended, kind: "mention", channelId: null, conversationId: "dm-1" })).toBeNull();
  });

  it("decodes ChannelCommandsChanged as the server and nothing else", () => {
    expect(parseCommandsChanged({ serverId: "s2" })).toEqual({ serverId: "s2" });
    expect(parseCommandsChanged({ serverId: 2 })).toBeNull();
    expect(parseCommandsChanged({ serverId: "" })).toBeNull();
    expect(parseCommandsChanged(null)).toBeNull();
  });
});

describe("a refused invocation", () => {
  const invoke = () =>
    calls.invokeBotCommand("c8", { installationId: "n4", name: "rzut", args: {}, requestId: "r1" });
  const refusal = async (answer: Response): Promise<BotRefusal | unknown> => {
    fetchMock.mockResolvedValue(answer);
    const error = await invoke().catch((cause: unknown) => cause);
    return error instanceof BotCommandRefusedError ? error.refusal : error;
  };

  it("keeps the code of a 503, which the shared refusal drops", async () => {
    expect(await refusal(problem(503, { code: "bot_unavailable" }))).toEqual({ reason: "unavailable" });
  });

  it("passes on a 503 with no such code as the API's own error", async () => {
    expect(await refusal(problem(503, {}))).toMatchObject({ status: 503, kind: "server" });
    expect(await refusal(problem(503, { code: "something-else" }))).toBeInstanceOf(ApiError);
  });

  it("keeps the wait of a 429 and says which kind it was when the instance says", async () => {
    expect(await refusal(problem(429, { code: "slow_mode" }, { "Retry-After": "7" }))).toEqual({
      reason: "wait",
      cause: "slow-mode",
      seconds: 7,
    });
    expect(await refusal(problem(429, { code: "rate_limited" }, { "Retry-After": "3" }))).toEqual({
      reason: "wait",
      cause: "rate",
      seconds: 3,
    });
    expect(await refusal(problem(429, { code: "pending_limit" }, { "Retry-After": "10" }))).toEqual({
      reason: "wait",
      cause: "pending",
      seconds: 10,
    });
    expect(await refusal(problem(429, { code: "bot_saturated" }, { "Retry-After": "12" }))).toEqual({
      reason: "wait",
      cause: "saturated",
      seconds: 12,
    });
  });

  it("is an unknown kind of wait when the 429 names none, and has no wait when it gives none", async () => {
    expect(await refusal(problem(429, {}, { "Retry-After": "5" }))).toEqual({
      reason: "wait",
      cause: "unknown",
      seconds: 5,
    });
    expect(await refusal(new Response(null, { status: 429 }))).toEqual({
      reason: "wait",
      cause: "unknown",
      seconds: null,
    });
    expect(await refusal(problem(429, {}, { "Retry-After": "Wed, 21 Oct 2026 07:28:00 GMT" }))).toMatchObject({
      seconds: null,
    });
  });

  it("names the fields of a 400, to find the option", async () => {
    expect(await refusal(problem(400, { errors: { "args.dice": ["required"] } }))).toEqual({
      reason: "option",
      fields: ["args.dice"],
    });
  });

  it("passes on a 400 that names nothing", async () => {
    expect(await refusal(problem(400, {}))).toMatchObject({ status: 400, kind: "invalid" });
  });

  it("names a request id reused for another command as a 409, and a missing thing as a 404", async () => {
    expect(await refusal(problem(409, { code: "request_reused" }))).toEqual({ reason: "reused" });
    expect(await refusal(problem(409, {}))).toEqual({ reason: "reused" });
    expect(await refusal(problem(404, {}))).toEqual({ reason: "gone" });
  });

  it("passes on what it has no word for", async () => {
    expect(await refusal(problem(500, {}))).toBeInstanceOf(ApiError);
    expect(await refusal(problem(401, {}))).toMatchObject({ kind: "unauthorized" });
    fetchMock.mockRejectedValue(new TypeError("offline"));
    expect(await invoke().catch((cause: unknown) => cause)).toMatchObject({ kind: "network" });
  });

  it("reads the same refusals from the list and from an interaction", async () => {
    fetchMock.mockResolvedValue(problem(404, {}));
    expect(await calls.listBotCommands("c8").catch((cause: unknown) => cause)).toMatchObject({
      refusal: { reason: "gone" },
    });
    expect(await calls.readInteraction("q9").catch((cause: unknown) => cause)).toMatchObject({
      refusal: { reason: "gone" },
    });
  });
});

describe("the bot commands port of the runtime", () => {
  it("is backed by the routes, and is there without anyone passing it in", async () => {
    fetchMock.mockResolvedValue(jsonResponse({ commands: [DICE] }));
    const runtime = createRuntime({ api: fullApi(), realtime: new FakeRealtimeClient() });

    await expect(runtime.ports.botCommands.list("c8")).resolves.toEqual({ commands: [DICE], bots: [] });
    expect(sentRequest(fetchMock).url).toBe("/api/channels/c8/commands");
    runtime.dispose();
  });
});
