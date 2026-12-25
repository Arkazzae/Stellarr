import { describe, expect, it } from "vitest";

import { parseMessage } from "./chatParsers";
import { parseIntegrationCard } from "./calls/integrations";

const wire = (extra: Record<string, unknown> = {}) => ({
  id: "m1",
  channelId: "c1",
  author: { id: "a1", displayName: "Deploys" },
  content: "Version 1.4 deployed",
  createdAt: "2026-12-03T10:00:00Z",
  ...extra,
});

describe("the marker of a message that no member wrote", () => {
  it("reads a message with no integration field as integration null, as today's server sends it", () => {
    expect(parseMessage(wire()).integration).toBeNull();
  });

  it("reads an explicit null as integration null", () => {
    expect(parseMessage(wire({ integration: null })).integration).toBeNull();
  });

  it("reads a webhook's post", () => {
    const parsed = parseMessage(wire({ integration: { kind: "webhook", invoker: null, command: null } }));
    expect(parsed.integration).toEqual({ kind: "webhook", invoker: null, command: null });
  });

  it("reads a bot's reply with the invoker and the command", () => {
    const parsed = parseMessage(
      wire({ integration: { kind: "bot", invoker: { id: "u3", displayName: "Ada" }, command: "rzut" } }),
    );
    expect(parsed.integration).toEqual({
      kind: "bot",
      invoker: { id: "u3", displayName: "Ada" },
      command: "rzut",
    });
  });

  it("reads a malformed marker as null and never throws", () => {
    for (const integration of ["bot", 7, [], true, { kind: "robot" }, { kind: 3 }, {}]) {
      expect(() => parseMessage(wire({ integration }))).not.toThrow();
      expect(parseMessage(wire({ integration })).integration).toBeNull();
    }
  });

  it("keeps the kind of a bot reply whose invoker or command it cannot read, so the rules of the kind still hold", () => {
    const parsed = parseMessage(wire({ integration: { kind: "bot", invoker: "Ada", command: 4 } }));
    expect(parsed.integration).toEqual({ kind: "bot", invoker: null, command: null });
  });

  it("names an invoker by the id when the server sends no display name", () => {
    const parsed = parseMessage(wire({ integration: { kind: "bot", invoker: { id: "u3" }, command: "rzut" } }));
    expect(parsed.integration?.invoker).toEqual({ id: "u3", displayName: "u3" });
  });
});

describe("the card of a webhook or a bot", () => {
  it("reads a bot's slug and operator", () => {
    expect(
      parseIntegrationCard(
        {
          id: "a1",
          kind: "bot",
          name: "Dice",
          slug: "dice",
          operator: { name: "Dice Club", url: "https://dice.example" },
          active: true,
          mentions: true,
          readsHistory: true,
          direct: true,
        },
        "card",
      ),
    ).toEqual({
      id: "a1",
      kind: "bot",
      name: "Dice",
      slug: "dice",
      operator: { name: "Dice Club", url: "https://dice.example" },
      active: true,
      mentions: true,
      readsHistory: true,
      direct: true,
    });
  });

  it("reads a webhook's null slug and operator, and a bot's before its installation says", () => {
    const card = parseIntegrationCard(
      { id: "a2", kind: "webhook", name: "CI", slug: null, operator: null, active: false },
      "card",
    );
    expect(card).toMatchObject({ slug: null, operator: null, active: false });
    expect(parseIntegrationCard({ id: "a3", kind: "bot", name: "Dice", active: true }, "card")).toMatchObject({
      slug: null,
      operator: null,
    });
  });

  it("reads a card that says nothing of calls as one of a bot that takes none, as an older server sends it", () => {
    expect(parseIntegrationCard({ id: "a1", kind: "bot", name: "Dice", active: true }, "card")).toMatchObject({
      mentions: false,
      readsHistory: false,
      direct: false,
    });
  });

  it("refuses a kind it does not know", () => {
    expect(() => parseIntegrationCard({ id: "a1", kind: "robot", name: "X", active: true }, "card")).toThrow();
  });
});
