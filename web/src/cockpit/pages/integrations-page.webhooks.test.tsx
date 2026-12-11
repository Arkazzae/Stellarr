import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FreshSecondStepDialog } from "../components/fresh-second-step-dialog";
import type { CockpitSettings } from "../lib/api";
import { selectPolish } from "../test/locale";
import { IntegrationsPage } from "./integrations-page";

selectPolish();

afterEach(() => {
  vi.unstubAllGlobals();
});

const settings = {
  instanceName: "Domek",
  publicUrl: "https://domek.example.net",
  timeZone: "Europe/Warsaw",
  mailingEnabled: true,
  mailProvider: "smtp",
  mailFromAddress: "stellarr@example.net",
  resendApiKeyConfigured: false,
  resendEnabled: false,
  smtpHost: "smtp.example.net",
  smtpPort: 587,
  smtpSecurity: "starttls",
  smtpUsername: "",
  smtpPasswordConfigured: false,
  mailReady: true,
  gifsEnabled: false,
  gifProvider: null,
  gifProviderAddress: "",
  gifProviderName: null,
  gifProviderMediaHosts: [],
  gifProviderKeyConfigured: false,
  incomingWebhooksEnabled: false,
  inviteMailEnabled: true,
  recoveryMailEnabled: true,
  alertMailEnabled: false,
  backupRetentionDays: 14,
  logRetentionDays: 30,
  orphanObjectRetentionDays: 7,
  automaticCleanupEnabled: true,
  updatedAt: "2025-03-01T10:00:00Z",
} as unknown as CockpitSettings;

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": status === 200 ? "application/json" : "application/problem+json" },
  });
}

/** The server as the page meets it; the PUT of the settings is answered by `save`. */
function serve(save: (body: Record<string, unknown>) => Response) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    if (url === "/api/cockpit/settings" && init?.method === "PUT") {
      return save(JSON.parse(String(init.body)) as Record<string, unknown>);
    }
    if (url === "/api/cockpit/settings") return json(settings);
    if (url === "/api/cockpit/secrets") return json([]);
    if (url === "/api/cockpit/integrations/identity-providers") return json([]);
    if (url === "/api/cockpit/integrations/cloudflare/r2") {
      return json({ enabled: false, mode: "s3", endpoint: "", region: "auto", bucket: "", prefix: "stellarr", source: "environment" });
    }
    return json({}, 404);
  });
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

function page() {
  return render(
    <>
      <IntegrationsPage />
      <FreshSecondStepDialog />
    </>,
  );
}

describe("the incoming webhooks switch and the second step", () => {
  it("sends only the switch, and takes the answer as saved", async () => {
    const user = userEvent.setup();
    const sent: Record<string, unknown>[] = [];
    serve((body) => {
      sent.push(body);
      return json({ ...settings, incomingWebhooksEnabled: true });
    });
    page();

    await user.click(await screen.findByRole("switch", { name: "Zezwalaj na webhooki przychodzące" }));

    expect(await screen.findByText("Webhooki przychodzące są teraz dozwolone.")).toBeTruthy();
    expect(sent[0]).toMatchObject({ incomingWebhooksEnabled: true });
    expect(sent[0]).not.toHaveProperty("gifsEnabled");
    expect(sent[0]).not.toHaveProperty("resendEnabled");
    expect(screen.queryByText("Potwierdź drugi krok")).toBeNull();
  });

  it("asks for the second step when the server wants one, and leads to confirming it", async () => {
    const user = userEvent.setup();
    serve(() => json({ status: 403, title: "Ta operacja wymaga drugiego kroku.", code: "fresh-mfa-required" }, 403));
    page();

    await user.click(await screen.findByRole("switch", { name: "Zezwalaj na webhooki przychodzące" }));

    expect(await screen.findByText("Potwierdź drugi krok")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Potwierdź drugim krokiem" }).getAttribute("href")).toContain("fresh=1");
    // The dialog hides the page behind it from the tree, so the switch is looked up as hidden.
    expect(
      screen.getByRole("switch", { name: "Zezwalaj na webhooki przychodzące", hidden: true }).getAttribute("aria-checked"),
    ).toBe("false");
  });
});
