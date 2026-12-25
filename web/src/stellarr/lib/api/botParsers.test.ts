import { describe, expect, it } from "vitest";

import { BotRefusedError } from "@/ports/bots";

import { botRefusal, parseBotDifference, parseBotEntry, parseBotList } from "./calls/bots";
import { ApiError } from "./errors";

const party = { name: "Dice Club", url: "https://dice.example" };

const app = (extra: Record<string, unknown> = {}) => ({
  id: "a1",
  slug: "dice",
  name: "Dice",
  description: "Roll dice.",
  author: party,
  operator: party,
  version: "1.0.0",
  online: true,
  permissions: ["commands.respond"],
  commands: [
    {
      name: "roll",
      description: "Roll dice, for example 2d6.",
      options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
    },
  ],
  ...extra,
});

const installation = (extra: Record<string, unknown> = {}) => ({
  id: "n1",
  permissions: ["commands.respond"],
  channelIds: ["c1"],
  messageChannelIds: [],
  version: "1.0.0",
  operator: party,
  state: "active",
  pending: null,
  ...extra,
});

describe("a bot of the catalog as the server writes it", () => {
  it("reads one nobody installed here as having no installation", () => {
    const entry = parseBotEntry({ app: app(), installation: null }, "entry");

    expect(entry.installation).toBeNull();
    expect(entry.app).toMatchObject({ id: "a1", slug: "dice", name: "Dice", online: true, author: party, operator: party });
    expect(entry.app.commands[0]).toEqual({
      name: "roll",
      description: "Roll dice, for example 2d6.",
      options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
    });
  });

  it("reads an installation with its channels, the revision and the operator its owner accepted, and its state", () => {
    const permissions = ["commands.respond", "messages.send"];
    const wire = installation({ permissions, channelIds: ["c1", "c2"], messageChannelIds: ["c3"] });
    const entry = parseBotEntry({ app: app({ permissions }), installation: wire }, "entry");

    expect(entry.app.permissions).toEqual(permissions);
    expect(entry.installation).toEqual({
      id: "n1",
      permissions,
      channelIds: ["c1", "c2"],
      messageChannelIds: ["c3"],
      version: "1.0.0",
      operator: party,
      state: "active",
      pending: null,
    });
  });

  it.each(["active", "needs-channel", "awaiting-revision", "awaiting-operator"])("reads the state %s", (state) => {
    expect(parseBotEntry({ app: app(), installation: installation({ state }) }, "entry").installation?.state).toBe(state);
  });

  it("refuses a state it does not know, since it could be a restriction", () => {
    expect(() => parseBotEntry({ app: app(), installation: installation({ state: "suspended" }) }, "entry")).toThrow(
      ApiError,
    );
  });

  it("reads a pending revision with the date its limit runs out and the differences", () => {
    const wire = installation({
      pending: {
        version: "1.1.0",
        expiresAt: "2026-12-20T12:00:00Z",
        difference: { kind: "consent", changes: [{ what: "option.added", command: "roll", option: "sides" }] },
      },
    });

    expect(parseBotEntry({ app: app(), installation: wire }, "entry").installation?.pending).toEqual({
      version: "1.1.0",
      expiresAt: "2026-12-20T12:00:00Z",
      difference: {
        kind: "consent",
        changes: [{ what: "option.added", command: "roll", option: "sides", permission: null }],
      },
    });
  });

  it("reads whether the instance's owner has the bot enabled, and reads a missing field as enabled", () => {
    expect(parseBotEntry({ app: app({ enabled: false }), installation: installation() }, "entry").app.enabled).toBe(false);
    expect(parseBotEntry({ app: app({ enabled: true }), installation: null }, "entry").app.enabled).toBe(true);
    expect(parseBotEntry({ app: app(), installation: null }, "entry").app.enabled).toBe(true);
    expect(() => parseBotEntry({ app: app({ enabled: "no" }), installation: null }, "entry")).toThrow(ApiError);
  });

  it("reads a server from before bots could post as one whose bots answer commands and nothing else", () => {
    const old = { permissions: undefined, messageChannelIds: undefined };
    const entry = parseBotEntry({ app: app(old), installation: installation(old) }, "entry");

    expect(entry.app.permissions).toEqual(["commands.respond"]);
    expect(entry.installation).toMatchObject({ permissions: ["commands.respond"], messageChannelIds: [] });
  });

  it("refuses an entry with no app, a command with a type it does not know, or an app with no online flag", () => {
    expect(() => parseBotEntry({ installation: null }, "entry")).toThrow(ApiError);
    const odd = app({ commands: [{ name: "x", description: "y", options: [{ name: "n", description: "d", type: "float", required: false }] }] });
    expect(() => parseBotEntry({ app: odd, installation: null }, "entry")).toThrow(ApiError);
    const { online: _unused, ...rest } = app();
    expect(() => parseBotEntry({ app: rest, installation: null }, "entry")).toThrow(ApiError);
  });
});

describe("the differences of a revision", () => {
  const change = (what: string, extra: Record<string, unknown> = {}) => ({ what, command: null, option: null, ...extra });

  it.each([
    "name",
    "description",
    "author",
    "command.added",
    "command.removed",
    "option.added",
    "option.removed",
    "option.type",
    "option.required",
    "permission.added",
    "permission.removed",
  ])("reads %s", (what) => {
    const difference = parseBotDifference({ kind: "consent", changes: [change(what)] }, "difference");

    expect(difference.changes).toEqual([{ what, command: null, option: null, permission: null }]);
  });

  it("reads which permission came or went", () => {
    const wire = { kind: "consent", changes: [change("permission.added", { permission: "messages.send" })] };

    expect(parseBotDifference(wire, "difference").changes[0]?.permission).toBe("messages.send");
  });

  it("tells the three scopes of a description apart by the command and the option it names", () => {
    const difference = parseBotDifference(
      {
        kind: "display",
        changes: [change("description"), change("description", { command: "roll" }), change("description", { command: "roll", option: "dice" })],
      },
      "difference",
    );

    expect(difference.changes.map(({ command, option }) => [command, option])).toEqual([
      [null, null],
      ["roll", null],
      ["roll", "dice"],
    ]);
  });

  it("reads a difference it does not know as an unknown change that still has to be reviewed", () => {
    expect(parseBotDifference({ kind: "consent", changes: [change("scope.widened")] }, "difference").changes[0]?.what).toBe(
      "other",
    );
  });

  it("reads the kinds, and a kind it does not know as the one that asks for consent", () => {
    expect(parseBotDifference({ kind: "display", changes: [] }, "d").kind).toBe("display");
    expect(parseBotDifference({ kind: "removal", changes: [] }, "d").kind).toBe("removal");
    expect(parseBotDifference({ kind: "consent", changes: [] }, "d").kind).toBe("consent");
    expect(parseBotDifference({ kind: "new", changes: [] }, "d").kind).toBe("consent");
  });
});

describe("the list of bots", () => {
  it("reads the entries in order", () => {
    const list = parseBotList({ bots: [{ app: app(), installation: null }, { app: app({ id: "a2" }), installation: installation() }] }, "list");

    expect(list.map((entry) => entry.app.id)).toEqual(["a1", "a2"]);
  });

  it("reads an empty catalog", () => {
    expect(parseBotList({ bots: [] }, "list")).toEqual([]);
  });

  it("refuses an answer with no bots array", () => {
    expect(() => parseBotList({}, "list")).toThrow(ApiError);
  });
});

describe("how a refusal reads", () => {
  const problem = (status: number, extra: ConstructorParameters<typeof ApiError>[3] = {}) =>
    new ApiError("server", "refused", status, extra);

  const reasonOf = (error: unknown) => (error instanceof BotRefusedError ? error.reason : null);

  it.each([
    ["bot-not-ready", "unavailable"],
    ["bot-installed", "installed"],
    ["bot-version-changed", "version-changed"],
    ["bot-operator-changed", "operator-changed"],
  ])("names %s", (code, reason) => {
    expect(reasonOf(botRefusal(problem(409, { code })))).toBe(reason);
  });

  it("names the channels of a 400, however the field is cased", () => {
    expect(reasonOf(botRefusal(problem(400, { fields: { channelIds: "Choose a channel" } })))).toBe("channels");
    expect(reasonOf(botRefusal(problem(400, { fields: { channelids: "Choose a channel" } })))).toBe("channels");
  });

  it("names a bot or installation that is gone", () => {
    expect(reasonOf(botRefusal(problem(404)))).toBe("gone");
  });

  it("passes on a missing fresh second step, which has its own handling", () => {
    const needsStep = problem(403, { code: "fresh-mfa-required" });
    expect(botRefusal(needsStep)).toBe(needsStep);
  });

  it("passes on a 409 with a code it does not know, a 400 about another field and an error that is not the API's", () => {
    const other = problem(409, { code: "something-else" });
    expect(botRefusal(other)).toBe(other);
    const field = problem(400, { fields: { operator: "no" } });
    expect(botRefusal(field)).toBe(field);
    const plain = new Error("boom");
    expect(botRefusal(plain)).toBe(plain);
  });
});
