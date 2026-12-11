import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { FreshSecondStepDialog } from "../components/fresh-second-step-dialog";
import type { CockpitSettings } from "../lib/api";
import { selectPolish } from "../test/locale";
import { secrets } from "../test/secrets";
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
  gifsEnabled: true,
  gifProvider: "giphy",
  gifProviderAddress: "giphy",
  gifProviderName: null,
  gifProviderMediaHosts: [],
  gifProviderKeyConfigured: true,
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

/** The server as the page meets it; the PUT of the GIF provider is answered by `save`. */
function serve(save: (body: Record<string, unknown>) => Response) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input);
    if (url === "/api/cockpit/integrations/gifs/provider" && init?.method === "PUT") {
      return save(JSON.parse(String(init.body)) as Record<string, unknown>);
    }
    if (url === "/api/cockpit/settings") return json(settings);
    if (url === "/api/cockpit/secrets") return json(secrets({ "giphy.api-key": "panel" }));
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

async function typeAddress(address: string) {
  const user = userEvent.setup();
  const card = within((await screen.findByText("GIF-y")).closest(".ui-card") as HTMLElement);
  const field = card.getByLabelText("Dostawca");
  await user.clear(field);
  await user.type(field, `${address}{Enter}`);
  return card;
}

describe("the GIF provider on the wire", () => {
  it("sends the typed address alone to the provider route", async () => {
    const sent: Record<string, unknown>[] = [];
    serve((body) => {
      sent.push(body);
      return json({
        gifsEnabled: true,
        gifProvider: "custom",
        gifProviderAddress: "https://gifs.example.com",
        gifProviderName: "Moje GIF-y",
        gifProviderMediaHosts: ["gifs.example.com"],
        gifProviderKeyConfigured: false,
      });
    });
    page();

    await typeAddress("https://gifs.example.com");

    await vi.waitFor(() => expect(sent).toEqual([{ address: "https://gifs.example.com" }]));
  });

  it("shows the title of a refused address beside the field, not its detail", async () => {
    serve(() =>
      json({ status: 422, title: "To nie jest adres dostawcy GIF-ów.", detail: "scheme ftp is not allowed" }, 422),
    );
    page();

    const card = await typeAddress("ftp://gifs.example.com");

    expect((await card.findByRole("alert")).textContent).toBe("To nie jest adres dostawcy GIF-ów.");
  });

  it("asks for the second step when the server wants one", async () => {
    serve(() => json({ status: 403, title: "Ta operacja wymaga drugiego kroku.", code: "fresh-mfa-required" }, 403));
    page();

    await typeAddress("https://gifs.example.com");

    expect(await screen.findByText("Potwierdź drugi krok")).toBeTruthy();
    expect(screen.getByRole("link", { name: "Potwierdź drugim krokiem" }).getAttribute("href")).toContain("fresh=1");
  });
});
