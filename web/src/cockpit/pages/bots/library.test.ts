import { describe, expect, it } from "vitest";

import { t } from "../../i18n";
import { CockpitApiError } from "../../lib/api";
import {
  describe as describeFailure,
  describeChange,
  isolate,
  parseAdmitted,
  parseBot,
  parseBots,
  parseDifference,
  parseEdited,
  parseReview,
  parseToken,
  parseUpdated,
  permissionLabel,
  type ChangeKind,
} from "./library";

const party = { name: "Dice Club", url: "https://dice.example" };
const command = {
  name: "roll",
  description: "Roll dice.",
  options: [{ name: "dice", description: "Dice expression", type: "string", required: true }],
};

const wireBot = (extra: Record<string, unknown> = {}) => ({
  id: "a1",
  slug: "dice",
  name: "Dice",
  description: "Roll dice in a channel.",
  author: party,
  operator: party,
  version: "1.0.0",
  enabled: true,
  paired: true,
  online: true,
  answering: false,
  installations: 3,
  commands: [command],
  ...extra,
});

const wireManifest = {
  protocol: 1,
  id: "dice",
  version: "1.1.0",
  name: "Dice",
  description: "Roll dice in a channel.",
  author: party,
  permissions: ["commands.respond"],
  commands: [command],
};

const refusal = (status: number, errors: Record<string, string[]> = {}, code: string | null = null) =>
  new CockpitApiError(status, "refused", errors, code);

describe("a bot of the catalog as the server writes it", () => {
  it("reads every field of an entry", () => {
    expect(parseBot(wireBot())).toEqual({
      id: "a1",
      slug: "dice",
      name: "Dice",
      description: "Roll dice in a channel.",
      author: party,
      operator: party,
      version: "1.0.0",
      enabled: true,
      paired: true,
      online: true,
      answering: false,
      installations: 3,
      commands: [command],
    });
  });

  it("reads a list, and an empty one", () => {
    expect(parseBots({ bots: [wireBot(), wireBot({ id: "a2" })] }).map((bot) => bot.id)).toEqual(["a1", "a2"]);
    expect(parseBots({ bots: [] })).toEqual([]);
  });

  it.each(["id", "slug", "name", "enabled", "paired", "online", "answering", "installations", "commands", "operator"])(
    "refuses an entry without %s",
    (field) => {
      expect(() => parseBot(wireBot({ [field]: undefined }))).toThrow();
    },
  );

  it("refuses a negative or fractional installation count, and an option of a type it does not know", () => {
    expect(() => parseBot(wireBot({ installations: -1 }))).toThrow();
    expect(() => parseBot(wireBot({ installations: 1.5 }))).toThrow();
    const odd = { ...command, options: [{ name: "n", description: "d", type: "float", required: false }] };
    expect(() => parseBot(wireBot({ commands: [odd] }))).toThrow();
  });

  it("refuses an answer that is not a list of bots", () => {
    expect(() => parseBots({})).toThrow();
    expect(() => parseBots([])).toThrow();
  });
});

describe("what reading a manifest answers", () => {
  it("reads a manifest that is new to the catalog", () => {
    const review = parseReview({ manifest: wireManifest, digest: "abc", existing: null });

    expect(review.existing).toBeNull();
    expect(review.digest).toBe("abc");
    expect(review.manifest).toMatchObject({ id: "dice", version: "1.1.0", permissions: ["commands.respond"] });
    expect(review.manifest.author).toEqual(party);
    expect(review.manifest.commands[0]?.options[0]).toMatchObject({ name: "dice", type: "string", required: true });
  });

  it("reads the bot that exists and what the file would change against it", () => {
    const review = parseReview({
      manifest: wireManifest,
      digest: "abc",
      existing: {
        id: "a1",
        version: "1.0.0",
        difference: { kind: "consent", changes: [{ what: "command.added", command: "coin", option: null }] },
      },
    });

    expect(review.existing).toEqual({
      id: "a1",
      version: "1.0.0",
      difference: { kind: "consent", changes: [{ what: "command.added", command: "coin", option: null, permission: null }] },
    });
  });

  it("refuses an answer with no manifest or no digest", () => {
    expect(() => parseReview({ digest: "abc", existing: null })).toThrow();
    expect(() => parseReview({ manifest: wireManifest, existing: null })).toThrow();
  });
});

describe("the differences of a revision", () => {
  it("reads a kind it does not know as the one that asks the server owners, and a change it does not know as another", () => {
    const difference = parseDifference({
      kind: "new",
      changes: [{ what: "scope.widened", command: null, option: null }],
    });

    expect(difference).toEqual({ kind: "consent", changes: [{ what: "other", command: null, option: null, permission: null }] });
  });

  it("reads the three kinds", () => {
    for (const kind of ["display", "removal", "consent"]) {
      expect(parseDifference({ kind, changes: [] }).kind).toBe(kind);
    }
  });
});

describe("what a change answers", () => {
  it("reads an admission with its credential, and the same file admitted again with none", () => {
    expect(parseAdmitted({ bot: wireBot(), token: "secret" }).token).toBe("secret");
    expect(parseAdmitted({ bot: wireBot(), token: null }).token).toBeNull();
  });

  it("reads the counts of an update", () => {
    expect(parseUpdated({ bot: wireBot(), moved: 3, pinned: 2 })).toMatchObject({ moved: 3, pinned: 2 });
    expect(() => parseUpdated({ bot: wireBot(), moved: 3 })).toThrow();
  });

  it("reads an edit that made a credential and one that did not", () => {
    expect(parseEdited({ bot: wireBot(), token: "fresh" }).token).toBe("fresh");
    expect(parseEdited({ bot: wireBot(), token: null }).token).toBeNull();
  });

  it("requires the credential of a rotation", () => {
    expect(parseToken({ token: "fresh" })).toBe("fresh");
    expect(() => parseToken({})).toThrow();
  });
});

describe("how a failure reads", () => {
  it.each([
    ["bot-exists", "bots.err.exists"],
    ["bot-slug-mismatch", "bots.err.slugMismatch"],
    ["bot-digest-mismatch", "bots.err.digestMismatch"],
    ["bot-version-not-higher", "bots.err.versionNotHigher"],
  ] as const)("says %s in words of the panel's own", (code, key) => {
    expect(describeFailure(refusal(409, {}, code))).toEqual({ message: t(key), detail: null });
  });

  it("puts the server's English sentence of a manifest fault under a heading of the panel's", () => {
    expect(describeFailure(refusal(400, { manifest: ["commands[0].name: must match ^[a-z]"] }))).toEqual({
      message: t("bots.err.manifest"),
      detail: "commands[0].name: must match ^[a-z]",
    });
  });

  it("says that an operator was refused, with the server's sentence for the field", () => {
    expect(describeFailure(refusal(400, { "operator.url": ["Must be an https address."] }))).toEqual({
      message: t("bots.err.operator"),
      detail: "Must be an https address.",
    });
  });

  it("asks for the second step when it is what is missing", () => {
    expect(describeFailure(refusal(403, {}, "fresh-mfa-required")).message).toBe(t("bots.err.fresh"));
  });

  it("passes on the server's own words for anything else, and a plain error's", () => {
    expect(describeFailure(refusal(500)).message).toBe("refused");
    expect(describeFailure(new Error("offline")).message).toBe("offline");
    expect(describeFailure("odd").message).toBe(t("bots.failed"));
  });
});

describe("the words for a change", () => {
  const change = (
    what: ChangeKind,
    command: string | null = null,
    option: string | null = null,
    permission: string | null = null,
  ) => ({ what, command, option, permission });

  it.each([
    [change("name"), "bots.change.name", {}],
    [change("description"), "bots.change.description", {}],
    [change("description", "roll"), "bots.change.descriptionCommand", { command: isolate("/roll") }],
    [
      change("description", "roll", "dice"),
      "bots.change.descriptionOption",
      { command: isolate("/roll"), option: isolate("dice") },
    ],
    [change("author"), "bots.change.author", {}],
    [change("command.added", "coin"), "bots.change.commandAdded", { command: isolate("/coin") }],
    [change("command.removed", "roll"), "bots.change.commandRemoved", { command: isolate("/roll") }],
    [
      change("option.added", "roll", "sides"),
      "bots.change.optionAdded",
      { command: isolate("/roll"), option: isolate("sides") },
    ],
    [
      change("option.removed", "roll", "dice"),
      "bots.change.optionRemoved",
      { command: isolate("/roll"), option: isolate("dice") },
    ],
    [
      change("option.type", "roll", "dice"),
      "bots.change.optionType",
      { command: isolate("/roll"), option: isolate("dice") },
    ],
    [
      change("option.required", "roll", "dice"),
      "bots.change.optionRequired",
      { command: isolate("/roll"), option: isolate("dice") },
    ],
    [change("permission.added"), "bots.change.permissionAdded", {}],
    [change("permission.removed"), "bots.change.permissionRemoved", {}],
    [change("permission.added", null, null, "voice.join"), "bots.change.permissionAdded", {}],
    [change("permission.added", null, null, "commands.respond"), "bots.change.mayAnswer", {}],
    [change("permission.removed", null, null, "commands.respond"), "bots.change.mayNotAnswer", {}],
    [change("permission.added", null, null, "messages.send"), "bots.change.mayPost", {}],
    [change("permission.removed", null, null, "messages.send"), "bots.change.mayNotPost", {}],
    [
      change("permission.added", null, null, "mentions.respond"),
      "bots.change.permissionGained",
      { permission: t("bots.permission.mentions", { id: "dice" }) },
    ],
    [
      change("permission.removed", null, null, "history.read"),
      "bots.change.permissionLost",
      { permission: t("bots.permission.history") },
    ],
    [
      change("permission.added", null, null, "direct.respond"),
      "bots.change.permissionGained",
      { permission: t("bots.permission.direct") },
    ],
    [change("other"), "bots.change.other", {}],
  ] as const)("words %j", (what, key, values) => {
    expect(describeChange(what, "dice")).toBe(t(key, values));
  });

  it("calls a permission by what it lets the bot do, and one it does not know by its name", () => {
    expect(permissionLabel("commands.respond", "dice")).toEqual({ label: t("bots.permission.respond"), more: null });
    expect(permissionLabel("messages.send", "dice")).toEqual({
      label: t("bots.permission.send"),
      more: t("bots.permission.sendMore"),
    });
    expect(permissionLabel("mentions.respond", "dice").label).toBe(
      "Answer when somebody writes @dice or replies to it",
    );
    expect(permissionLabel("history.read", "dice").label).toBe(
      "Read the recent messages of the channel when somebody calls it there, with names, times and attachments",
    );
    expect(permissionLabel("direct.respond", "dice").label).toBe("Answer members who write to it in private");
    expect(permissionLabel("voice.join", "dice")).toEqual({ label: "voice.join", more: null });
  });
});
