import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AuditEntry } from "@/ports";
import { polishAsRead as t } from "@/test/translators";

import { AuditPane } from "./AuditPane";

const MAJA = { id: "u-maja", username: "maja", displayName: "Maja", presence: "online" as const };

function entry(id: string, action: string, at: string, changes: AuditEntry["changes"] = []): AuditEntry {
  return {
    id,
    summary: `Maja did ${action}`,
    at: new Date(at).toISOString(),
    actor: MAJA,
    action,
    target: { type: "bot", id: "n-1", name: "Dice" },
    changes,
  };
}

const ENTRIES = [
  entry("a", "bot.uninstall", "2026-08-05T10:05:00"),
  entry("b", "bot.operator", "2026-08-05T10:04:00", [{ field: "operator", from: "Dice Club", to: "Dice Hosting" }]),
  entry("c", "bot.accept", "2026-08-05T10:03:00", [{ field: "version", from: "1.0.0", to: "1.1.0" }]),
  entry("d", "bot.channels", "2026-08-05T10:02:00", [{ field: "channels", added: ["games"], removed: ["general"] }]),
  entry("e", "bot.install", "2026-08-05T10:01:00", [
    { field: "channels", added: ["games"] },
    { field: "messageChannels", added: ["news"] },
  ]),
  {
    id: "f",
    summary: "Maja renamed the server",
    at: new Date("2026-08-05T10:00:00").toISOString(),
    actor: MAJA,
    action: "server.update",
    target: { type: "server", name: "Home" },
  } satisfies AuditEntry,
];

const sentence = (text: string) =>
  screen.getByText((_, node) => node?.tagName === "B" && node.textContent === text);

const said = (key: Parameters<typeof t>[0]) => t(key, { actor: "Maja", target: "Dice" });

describe("the audit log's lines for bots", () => {
  it("says each of the five actions in words, with the bot's name", () => {
    render(<AuditPane supported entries={ENTRIES} />);

    expect(sentence(said("srv.audit.a.bot.install"))).toBeVisible();
    expect(sentence(said("srv.audit.a.bot.channels"))).toBeVisible();
    expect(sentence(said("srv.audit.a.bot.accept"))).toBeVisible();
    expect(sentence(said("srv.audit.a.bot.operator"))).toBeVisible();
    expect(sentence(said("srv.audit.a.bot.uninstall"))).toBeVisible();
  });

  it("never falls back to the server's own wording for them", () => {
    render(<AuditPane supported entries={ENTRIES} />);

    expect(screen.queryByText(/Maja did bot\./)).toBeNull();
  });

  it.each([
    ["srv.audit.a.bot.channels", 3, "srv.audit.f.channels", ["+ games", "− general"]],
    ["srv.audit.a.bot.install", 4, "srv.audit.f.messageChannels", ["+ news"]],
    ["srv.audit.a.bot.accept", 2, "srv.audit.f.version", ["1.1.0"]],
    ["srv.audit.a.bot.operator", 1, "srv.audit.f.operator", ["Dice Hosting"]],
  ] as const)("opens %s to what changed, in words of its own", async (sentenceKey, index, field, values) => {
    const user = userEvent.setup();
    render(<AuditPane supported entries={[ENTRIES[index]!]} />);

    await user.click(screen.getByRole("button", { name: (label) => label.includes(said(sentenceKey)) }));

    expect(screen.getByText(t(field))).toBeVisible();
    for (const value of values) expect(screen.getByText(value)).toBeVisible();
  });

  it("files them under the Integrations filter beside webhooks, and the filter picks the five and nothing else", async () => {
    const user = userEvent.setup();
    render(<AuditPane supported entries={ENTRIES} />);

    await user.click(screen.getByRole("combobox", { name: t("srv.audit.what") }));
    await user.click(screen.getByRole("option", { name: t("srv.audit.kind.integrations") }));

    expect(screen.getAllByText((_, node) => node?.tagName === "B" && node.textContent?.includes("Dice") === true)).toHaveLength(5);
    expect(screen.queryByText(/Maja renamed the server/)).toBeNull();
  });
});
