import { describe, expect, it } from "vitest";

import { callableBot } from "@/test/botCommands";

import { botMentionCandidates, botMentionTargets } from "./botMentions";
import { matchMentions, type MentionCandidate } from "./composerMentions";
import { inlineText, parseInline, type InlineNode } from "./inline";

const HELIUM = callableBot();
const member = (username: string) => ({ username });

describe("the bots a message calls by their name", () => {
  const named = (bots = [HELIUM], members = [member("ada")]) => [
    [...botMentionTargets(bots, members).keys()],
    botMentionCandidates(bots, members).map(({ username }) => username),
  ];

  it("are those that answer to it, whether they are there now or not", () => {
    expect(named([HELIUM, callableBot({ slug: "neon", online: false })])).toEqual([
      ["helium", "neon"],
      ["helium", "neon"],
    ]);
  });

  it("are not one that only takes commands", () => {
    expect(named([callableBot({ mentions: false })])).toEqual([[], []]);
  });

  it("are not one whose name is a member's or a group's, which is who the message means then", () => {
    expect(named([HELIUM], [member("Helium")])).toEqual([[], []]);
    expect(named([callableBot({ slug: "everyone" })])).toEqual([[], []]);
  });
});

describe("a bot's name in a message", () => {
  const options = {
    bots: botMentionTargets([HELIUM], []),
    mentions: new Map([["ada", { userId: "u-ada", username: "ada", displayName: "Ada" }]]),
  };
  const pill = { kind: "bot-mention", slug: "helium", authorId: "a-helium", name: "Helium" };
  const pills = (nodes: readonly InlineNode[]) => nodes.filter(({ kind }) => kind === "bot-mention");

  it("is a mention that leads to the bot, in any case and at the end of a sentence", () => {
    expect(parseInline("@helium", options)).toEqual([{ ...pill, text: "@helium" }]);

    const sentence = parseInline("ask @Helium.", options);
    expect(pills(sentence)).toEqual([{ ...pill, text: "@Helium" }]);
    expect(inlineText(sentence)).toBe("ask @Helium.");
  });

  it("is text inside a longer word, an address or code, and in what a bot wrote", () => {
    for (const text of ["@heliumish", "@helium.x", "mail@helium", "`@helium`"]) {
      expect(pills(parseInline(text, options))).toEqual([]);
    }
    expect(pills(parseInline("@helium", { ...options, marked: true }))).toEqual([]);
  });

  it("is a member's when a member has it too", () => {
    const mentions = new Map([["helium", { userId: "u-9", username: "helium", displayName: "Hel" }]]);

    expect(parseInline("@helium", { ...options, mentions })).toMatchObject([{ kind: "mention" }]);
  });
});

describe("the bots in the list after @", () => {
  const people: MentionCandidate[] = Array.from({ length: 12 }, (_, index) => ({
    id: `u-${index}`,
    username: `anna${index}`,
    displayName: `Anna ${index}`,
  }));
  const bots = botMentionCandidates(
    [
      callableBot({ installationId: "n1", slug: "argon", name: "Argon", online: false }),
      callableBot({ installationId: "n2", slug: "helium", name: "Helium" }),
      callableBot({ installationId: "n3", slug: "xenon", name: "Assistant" }),
    ],
    [],
  );
  const offered = (query: string) => matchMentions(people, query, "en", [], bots).map(({ username }) => username);

  it("come after the people however many of those match, and one that is away comes last", () => {
    const names = offered("");
    expect(names.slice(0, -3).every((name) => name.startsWith("anna"))).toBe(true);
    expect(names.slice(-3)).toEqual(["helium", "xenon", "argon"]);
  });

  it("are found by their id and by their name", () => {
    expect(offered("hel")).toEqual(["helium"]);
    expect(offered("assist")).toEqual(["xenon"]);
  });
});
