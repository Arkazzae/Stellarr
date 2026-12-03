import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { AuditEntry } from "@/ports";

import { AuditPane } from "./AuditPane";

const MAJA = { id: "u-maja", username: "maja", displayName: "Maja", presence: "online" as const };

function entry(id: string, action: string, at: string): AuditEntry {
  return {
    id,
    summary: `Maja did ${action}`,
    at: new Date(at).toISOString(),
    actor: MAJA,
    action,
    target: { type: "webhook", id: "w-1", name: "Wydania" },
    changes: [{ field: "channel", to: "wydania" }],
  };
}

const ENTRIES = [
  entry("a", "webhook.delete", "2026-08-05T10:04:00"),
  entry("b", "webhook.rotate", "2026-08-05T10:03:00"),
  entry("c", "webhook.update", "2026-08-05T10:02:00"),
  entry("d", "webhook.create", "2026-08-05T10:01:00"),
  {
    id: "e",
    summary: "Maja zmieniła nazwę serwera",
    at: new Date("2026-08-05T10:00:00").toISOString(),
    actor: MAJA,
    action: "server.update",
    target: { type: "server", name: "Dom" },
  } satisfies AuditEntry,
];

const sentence = (text: string) =>
  screen.getByText((_, node) => node?.tagName === "B" && node.textContent === text);

describe("the audit log's lines for webhooks", () => {
  it("says each of the four actions in words, with the webhook's name", () => {
    render(<AuditPane supported entries={ENTRIES} />);

    expect(sentence("Maja usunął(-ęła) webhook Wydania")).toBeVisible();
    expect(sentence("Maja wymienił(a) adres webhooka Wydania")).toBeVisible();
    expect(sentence("Maja zmienił(a) nazwę webhooka Wydania")).toBeVisible();
    expect(sentence("Maja utworzył(a) webhook Wydania")).toBeVisible();
  });

  it("never falls back to the server's own wording for them", () => {
    render(<AuditPane supported entries={ENTRIES} />);

    expect(screen.queryByText(/Maja did webhook\./)).toBeNull();
  });

  it("names the channel among the changes of a webhook line", async () => {
    const user = userEvent.setup();
    render(<AuditPane supported entries={[entry("d", "webhook.create", "2026-08-05T10:01:00")]} />);

    await user.click(screen.getByRole("button", { name: /Maja utworzył\(a\) webhook Wydania/ }));

    expect(screen.getByText("Kanał")).toBeVisible();
    expect(screen.getByText("wydania")).toBeVisible();
  });

  it("has a filter for them, and it picks the four and nothing else", async () => {
    const user = userEvent.setup();
    render(<AuditPane supported entries={ENTRIES} />);

    await user.click(screen.getByRole("combobox", { name: "Filtruj po akcji" }));
    await user.click(screen.getByRole("option", { name: "Integracje" }));

    expect(screen.getAllByText((_, node) => node?.tagName === "B" && /webhook/.test(node.textContent ?? ""))).toHaveLength(4);
    expect(screen.queryByText(/zmieniła nazwę serwera/)).toBeNull();
  });

  it("offers the filter only when the log holds such a line", async () => {
    const user = userEvent.setup();
    render(<AuditPane supported entries={[ENTRIES[4]!]} />);

    await user.click(screen.getByRole("combobox", { name: "Filtruj po akcji" }));

    expect(screen.queryByRole("option", { name: "Integracje" })).toBeNull();
  });
});
