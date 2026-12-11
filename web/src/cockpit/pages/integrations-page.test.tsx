import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { CockpitApiError, cockpitApi, type CockpitCloudflareR2Settings, type CockpitSettings } from "../lib/api";
import { IntegrationsPage } from "./integrations-page";
import { selectPolish } from "../test/locale";
import { secret, secrets } from "../test/secrets";
import type * as ApiModule from "../lib/api";

selectPolish();

vi.mock("../lib/api", async (importOriginal) => {
  const original = await importOriginal<typeof ApiModule>();
  return {
    ...original,
    cockpitApi: {
      ...original.cockpitApi,
      settings: vi.fn(),
      updateSettings: vi.fn(),
      secrets: vi.fn(),
      setSecret: vi.fn(),
      clearSecret: vi.fn(),
      setGifProvider: vi.fn(),
      testGifs: vi.fn(),
      cloudflareR2: vi.fn(),
      updateCloudflareR2: vi.fn(),
      resetCloudflareR2: vi.fn(),
      identityProviders: vi.fn(),
      setProviderSignUp: vi.fn(),
    },
  };
});

const settingsMock = vi.mocked(cockpitApi.settings);
const updateMock = vi.mocked(cockpitApi.updateSettings);
const secretsMock = vi.mocked(cockpitApi.secrets);
const setSecretMock = vi.mocked(cockpitApi.setSecret);
const clearSecretMock = vi.mocked(cockpitApi.clearSecret);
const setGifProviderMock = vi.mocked(cockpitApi.setGifProvider);
const testGifsMock = vi.mocked(cockpitApi.testGifs);
const cloudflareMock = vi.mocked(cockpitApi.cloudflareR2);
const updateCloudflareMock = vi.mocked(cockpitApi.updateCloudflareR2);

const cloudflare: CockpitCloudflareR2Settings = {
  enabled: false, mode: "s3", endpoint: "", region: "auto", bucket: "", prefix: "stellarr", source: "environment",
};

const stored: CockpitSettings = {
  instanceName: "Domek",
  publicUrl: "https://domek.example.net",
  timeZone: "Europe/Warsaw",
  mailingEnabled: true,
  mailProvider: "smtp",
  mailFromAddress: "stellarr@example.net",
  resendApiKeyConfigured: true,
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
  botRevisionGraceDays: 30,
  inviteMailEnabled: true,
  recoveryMailEnabled: true,
  alertMailEnabled: false,
  backupRetentionDays: 14,
  logRetentionDays: 30,
  orphanObjectRetentionDays: 7,
  automaticCleanupEnabled: true,
  updatedAt: "2025-03-01T10:00:00Z",
  mfaRequirement: "optional",
  trustedDeviceDays: 14,
  authChallengeMinutes: 5,
  emailCodeMinutes: 8,
  emailCodeCooldownSeconds: 45,
  emailCodeMaxAttempts: 5,
  emailCodeSendsPerHour: 10,
  cliRecoveryMinutes: 10,
};

beforeEach(() => {
  settingsMock.mockReset();
  updateMock.mockReset();
  settingsMock.mockResolvedValue(stored);
  secretsMock.mockReset();
  secretsMock.mockResolvedValue(secrets({ "mail.resend-api-key": "environment" }));
  setSecretMock.mockReset();
  clearSecretMock.mockReset();
  setGifProviderMock.mockReset();
  testGifsMock.mockReset();
  cloudflareMock.mockReset();
  cloudflareMock.mockResolvedValue(cloudflare);
  updateCloudflareMock.mockReset();
  vi.mocked(cockpitApi.resetCloudflareR2).mockReset();
  vi.mocked(cockpitApi.identityProviders).mockReset();
  vi.mocked(cockpitApi.identityProviders).mockResolvedValue([]);
  vi.mocked(cockpitApi.setProviderSignUp).mockReset();
});

describe("IntegrationsPage", () => {
  /** The Resend card, once the page has loaded. */
  const resend = async () => within((await screen.findByText("Resend")).closest(".ui-card") as HTMLElement);

  it("shows Resend off, with its key from the environment", async () => {
    render(<IntegrationsPage />);

    const card = await resend();
    expect(card.getByText("Wyłączona")).toBeTruthy();
    expect(await card.findByText("Ze środowiska")).toBeTruthy();
    expect(card.getByText("STELLARR_RESEND_API_KEY")).toBeTruthy();
    expect(screen.getByRole("switch", { name: "Wysyłaj pocztę przez Resend" }).getAttribute("aria-checked")).toBe("false");
  });

  it("turns Resend on by saving the settings with it chosen", async () => {
    const user = userEvent.setup();
    updateMock.mockResolvedValue({ ...stored, resendEnabled: true, mailProvider: "resend" });
    render(<IntegrationsPage />);
    const card = await resend();

    settingsMock.mockResolvedValue({ ...stored, resendEnabled: true, mailProvider: "resend" });
    await user.click(screen.getByRole("switch", { name: "Wysyłaj pocztę przez Resend" }));

    expect(updateMock).toHaveBeenCalledWith(stored, { resendEnabled: true });
    expect(await screen.findByText("Poczta idzie teraz przez Resend.")).toBeTruthy();
    expect(card.getByText("Aktywna")).toBeTruthy();
  });

  it("says why the change was not saved", async () => {
    const user = userEvent.setup();
    updateMock.mockRejectedValue(new Error("Adres nadawcy jest niepoprawny."));
    render(<IntegrationsPage />);
    const card = await resend();

    await user.click(screen.getByRole("switch", { name: "Wysyłaj pocztę przez Resend" }));

    expect(await screen.findByText("Adres nadawcy jest niepoprawny.")).toBeTruthy();
    expect(card.getByText("Wyłączona")).toBeTruthy();
  });

  it("tells when the Resend key is missing", async () => {
    settingsMock.mockResolvedValue({ ...stored, resendApiKeyConfigured: false });
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);

    const card = await resend();
    expect(await card.findByText("Nie ustawiony")).toBeTruthy();
    expect((card.getByLabelText("Klucz API") as HTMLInputElement).placeholder).toBe("Wklej wartość");
  });

  it("sets the key from the panel, clears the field and reads the state again", async () => {
    const user = userEvent.setup();
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);
    const card = await resend();
    const field = card.getByLabelText("Klucz API") as HTMLInputElement;
    await card.findByText("Nie ustawiony");

    setSecretMock.mockResolvedValue(secret("mail.resend-api-key", "panel"));
    secretsMock.mockResolvedValue(secrets({ "mail.resend-api-key": "panel" }));
    await user.type(field, "re_from_panel");
    await user.click(card.getByRole("button", { name: "Zapisz" }));

    expect(setSecretMock).toHaveBeenCalledWith("mail.resend-api-key", "re_from_panel");
    expect(await card.findByText("Ustawiony tutaj")).toBeTruthy();
    expect(field.value).toBe("");
    expect(settingsMock).toHaveBeenCalledTimes(2);
  });

  it("removes a key set in the panel", async () => {
    const user = userEvent.setup();
    secretsMock.mockResolvedValue(secrets({ "mail.resend-api-key": "panel" }));
    render(<IntegrationsPage />);
    const card = await resend();
    await card.findByText("Ustawiony tutaj");

    clearSecretMock.mockResolvedValue(secret("mail.resend-api-key", "environment"));
    secretsMock.mockResolvedValue(secrets({ "mail.resend-api-key": "environment" }));
    await user.click(card.getByRole("button", { name: "Usuń" }));

    expect(clearSecretMock).toHaveBeenCalledWith("mail.resend-api-key");
    expect(await card.findByText("Ze środowiska")).toBeTruthy();
    expect(card.queryByRole("button", { name: "Usuń" })).toBeNull();
  });

  it("says why a key was not saved", async () => {
    const user = userEvent.setup();
    secretsMock.mockResolvedValue(secrets());
    setSecretMock.mockRejectedValue(new Error("Wpisz wartość o długości najwyżej 4096 znaków."));
    render(<IntegrationsPage />);
    const card = await resend();
    await card.findByText("Nie ustawiony");

    await user.type(card.getByLabelText("Klucz API"), "x");
    await user.click(card.getByRole("button", { name: "Zapisz" }));

    expect((await screen.findByRole("alert")).textContent).toBe("Wpisz wartość o długości najwyżej 4096 znaków.");
  });
});

describe("IntegrationsPage GIFs", () => {
  const gifsCard = async () => within((await screen.findByText("GIF-y")).closest(".ui-card") as HTMLElement);
  const gifsSwitch = () => screen.getByRole("switch", { name: "Pokazuj GIF-y w kliencie web" });
  const testButton = () => screen.getByRole("button", { name: "Sprawdź połączenie" }) as HTMLButtonElement;

  const giphy: Partial<CockpitSettings> = { gifProvider: "giphy", gifProviderAddress: "giphy" };
  const custom: Partial<CockpitSettings> = {
    gifProvider: "custom",
    gifProviderAddress: "https://gifs.example.com",
    gifProviderName: "Moje GIF-y",
    gifProviderMediaHosts: ["gifs.example.com", "cdn.example.com"],
  };
  /** What the server answers once an address is saved: the six fields of the provider. */
  const provider = (settings: CockpitSettings) => ({
    gifsEnabled: settings.gifsEnabled,
    gifProvider: settings.gifProvider,
    gifProviderAddress: settings.gifProviderAddress,
    gifProviderName: settings.gifProviderName,
    gifProviderMediaHosts: settings.gifProviderMediaHosts,
    gifProviderKeyConfigured: settings.gifProviderKeyConfigured,
  });

  it("offers nothing to switch on or test while no provider is chosen", async () => {
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);
    const card = await gifsCard();

    expect(card.getByText("Nie wybrano dostawcy, więc instancja nie oferuje GIF-ów.")).toBeTruthy();
    expect((card.getByLabelText("Dostawca") as HTMLInputElement).value).toBe("");
    expect(gifsSwitch().hasAttribute("disabled")).toBe(true);
    expect(card.getByText("Najpierw wybierz dostawcę.")).toBeTruthy();
    expect(testButton().disabled).toBe(true);
    // The GIF keys have no variable to name; the field says it is set here only.
    expect(await card.findByText("Ustaw go tutaj; nie ma zmiennej środowiskowej.")).toBeTruthy();
  });

  it("says that with GIPHY browsers call it and the key is public, and waits for the key", async () => {
    settingsMock.mockResolvedValue({ ...stored, ...giphy });
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);
    const card = await gifsCard();

    const text = card.getByText("Rozpoznano GIPHY.").closest("div")?.textContent ?? "";
    expect(text).toContain("Przeglądarki członków łączą się bezpośrednio z GIPHY");
    expect(text).toContain("więc jest publiczny");
    expect(text).toContain("adres IP");
    expect(text).toContain("Każdy może wyłączyć GIPHY u siebie");
    expect(card.getByText("Wymagany dla GIPHY.")).toBeTruthy();
    expect(gifsSwitch().hasAttribute("disabled")).toBe(true);
    expect(card.getByText("Najpierw ustaw klucz GIPHY.")).toBeTruthy();
    expect(testButton().disabled).toBe(true);
  });

  it("sets the GIPHY key through the GIPHY secret", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...giphy });
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);
    const card = await gifsCard();
    await card.findByText("Nie ustawiony");

    setSecretMock.mockResolvedValue(secret("giphy.api-key", "panel"));
    await user.type(card.getByLabelText("Klucz"), "giphy-key");
    // The first Save is the Provider field's.
    await user.click(card.getAllByRole("button", { name: "Zapisz" })[1]!);

    expect(setSecretMock).toHaveBeenCalledExactlyOnceWith("giphy.api-key", "giphy-key");
  });

  it("switches GIFs on by saving the settings with them chosen", async () => {
    const user = userEvent.setup();
    const withKey = { ...stored, ...giphy, gifProviderKeyConfigured: true };
    settingsMock.mockResolvedValue(withKey);
    updateMock.mockResolvedValue({ ...withKey, gifsEnabled: true });
    render(<IntegrationsPage />);
    await gifsCard();

    settingsMock.mockResolvedValue({ ...withKey, gifsEnabled: true });
    await user.click(gifsSwitch());

    expect(updateMock).toHaveBeenCalledWith(withKey, { gifsEnabled: true });
    expect(await screen.findByText("Klient web pokazuje teraz GIF-y.")).toBeTruthy();
    expect(gifsSwitch().getAttribute("aria-checked")).toBe("true");
  });

  it("says when GIPHY accepts the key", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...giphy, gifProviderKeyConfigured: true });
    testGifsMock.mockResolvedValue({ connected: true, provider: "giphy" });
    render(<IntegrationsPage />);
    const card = await gifsCard();

    await user.click(testButton());

    expect(testGifsMock).toHaveBeenCalledOnce();
    expect(await card.findByText("GIPHY przyjęło klucz.")).toBeTruthy();
  });

  it("says why the provider refused, with the reason", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...giphy, gifProviderKeyConfigured: true });
    testGifsMock.mockRejectedValue(
      new CockpitApiError(502, "HTTP 403", {}, null, "GIPHY odrzuciło klucz."),
    );
    render(<IntegrationsPage />);
    await gifsCard();

    await user.click(testButton());

    expect((await screen.findByRole("alert")).textContent).toBe("GIPHY odrzuciło klucz. HTTP 403");
  });

  it("names a custom provider and its media hosts, says the key stays here, and binds the custom key", async () => {
    settingsMock.mockResolvedValue({ ...stored, ...custom, gifsEnabled: true });
    secretsMock.mockResolvedValue(secrets({ "gifs.custom.api-key": "panel" }));
    render(<IntegrationsPage />);
    const card = await gifsCard();

    expect(card.getByText("Rozpoznano własnego dostawcę: Moje GIF-y.")).toBeTruthy();
    expect(card.getByText("Media są pobierane z: gifs.example.com, cdn.example.com.")).toBeTruthy();
    expect(card.getByText(/Łączy się z nim tylko ten serwer, a klucz zostaje na serwerze/)).toBeTruthy();
    expect(card.getByText(/zapisanie adresu innego dostawcy go usuwa/)).toBeTruthy();
    expect(await card.findByText("Ustawiony tutaj")).toBeTruthy();
    expect(card.getByText(/Nie ma zmiennej środowiskowej, więc po usunięciu nie będzie ustawiony/)).toBeTruthy();
  });

  it("lets a custom provider without a key be switched on and tested", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...custom });
    secretsMock.mockResolvedValue(secrets());
    testGifsMock.mockResolvedValue({ connected: true, provider: "custom", name: "Moje GIF-y" });
    render(<IntegrationsPage />);
    const card = await gifsCard();

    expect(gifsSwitch().hasAttribute("disabled")).toBe(false);
    await user.click(testButton());

    expect(await card.findByText("Dostawca Moje GIF-y odpowiedział na wyszukiwanie.")).toBeTruthy();
    // The test read the manifest again, so the card reads what was stored.
    expect(settingsMock).toHaveBeenCalledTimes(2);
  });

  it("saves another provider's address and shows its key empty again", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...custom });
    secretsMock.mockResolvedValue(secrets({ "gifs.custom.api-key": "panel" }));
    render(<IntegrationsPage />);
    const card = await gifsCard();
    await card.findByText("Ustawiony tutaj");

    const next = {
      ...stored,
      ...custom,
      gifProviderAddress: "https://other.example.org/gifs",
      gifProviderName: "Inne",
      gifProviderMediaHosts: ["other.example.org"],
    };
    setGifProviderMock.mockResolvedValue(provider(next));
    settingsMock.mockResolvedValue(next);
    secretsMock.mockResolvedValue(secrets());
    const field = card.getByLabelText("Dostawca") as HTMLInputElement;
    await user.clear(field);
    await user.type(field, "  https://other.example.org/gifs ");
    await user.click(card.getByRole("button", { name: "Zapisz" }));

    expect(setGifProviderMock).toHaveBeenCalledExactlyOnceWith("https://other.example.org/gifs");
    expect(await card.findByText("Rozpoznano własnego dostawcę: Inne.")).toBeTruthy();
    expect(await card.findByText("Nie ustawiony")).toBeTruthy();
    expect(card.queryByRole("button", { name: "Usuń" })).toBeNull();
    expect(field.value).toBe("https://other.example.org/gifs");
  });

  it("keeps the key of the saved provider while an address is only typed", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...giphy });
    secretsMock.mockResolvedValue(secrets());
    render(<IntegrationsPage />);
    const card = await gifsCard();
    await card.findByText("Nie ustawiony");

    const field = card.getByLabelText("Dostawca");
    await user.clear(field);
    await user.type(field, "https://gifs.example.com");
    setSecretMock.mockResolvedValue(secret("giphy.api-key", "panel"));
    await user.type(card.getByLabelText("Klucz"), "still-giphy");
    await user.click(card.getAllByRole("button", { name: "Zapisz" })[1]!);

    expect(setSecretMock).toHaveBeenCalledExactlyOnceWith("giphy.api-key", "still-giphy");
    expect(card.getByText("Rozpoznano GIPHY.")).toBeTruthy();
  });

  it("shows the server's sentence beside the field when it refuses an address", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, ...giphy });
    setGifProviderMock.mockRejectedValue(
      new CockpitApiError(502, "connection refused", {}, null, "Pod tym adresem nie ma dostawcy GIF-ów Stellarr."),
    );
    render(<IntegrationsPage />);
    const card = await gifsCard();

    const field = card.getByLabelText("Dostawca") as HTMLInputElement;
    await user.clear(field);
    await user.type(field, "https://nothing.example.com{Enter}");

    const alert = await card.findByRole("alert");
    expect(alert.textContent).toBe("Pod tym adresem nie ma dostawcy GIF-ów Stellarr.");
    expect(field.getAttribute("aria-describedby")).toContain(alert.id);
    expect(field.value).toBe("https://nothing.example.com");
    expect(card.getByText("Rozpoznano GIPHY.")).toBeTruthy();
  });
});

describe("IntegrationsPage Cloudflare R2", () => {
  it("keeps the offsite connection on the integrations page and saves it there", async () => {
    const user = userEvent.setup();
    updateCloudflareMock.mockImplementation(async (value) => ({ ...value, source: "panel" }));
    render(<IntegrationsPage />);

    const card = (await screen.findByText("Cloudflare R2")).closest(".ui-card") as HTMLElement;
    await user.type(within(card).getByLabelText("Nazwa bucketu"), "private-backups");
    await user.click(within(card).getByRole("button", { name: "Zapisz połączenie" }));

    expect(updateCloudflareMock).toHaveBeenCalledWith({ ...cloudflare, bucket: "private-backups" });
    expect(await within(card).findByText("Zapisano. Następna wysyłka kopii użyje tego połączenia.")).toBeTruthy();
  });

});

describe("IntegrationsPage sign-in providers", () => {
  it("lets a sign-in provider create accounts for people with an invite, and says so", async () => {
    const user = userEvent.setup();
    const providersMock = vi.mocked(cockpitApi.identityProviders);
    providersMock.mockResolvedValue([
      { id: "default", displayName: "Authentik", signUp: false },
      { id: "work", displayName: "Praca", signUp: false },
    ]);
    vi.mocked(cockpitApi.setProviderSignUp).mockResolvedValue({ id: "work", displayName: "Praca", signUp: true });
    render(<IntegrationsPage />);

    const toggle = await screen.findByRole("switch", { name: /^Dostawca Praca zakłada konta/ });
    providersMock.mockResolvedValue([
      { id: "default", displayName: "Authentik", signUp: false },
      { id: "work", displayName: "Praca", signUp: true },
    ]);
    await user.click(toggle);

    expect(cockpitApi.setProviderSignUp).toHaveBeenCalledExactlyOnceWith("work", true);
    expect((await screen.findByRole("status")).textContent).toContain("Dostawca Praca zakłada teraz konta");
    expect(toggle.getAttribute("aria-checked")).toBe("true");
  });
});

describe("IntegrationsPage incoming webhooks", () => {
  const webhooksSwitch = () => screen.getByRole("switch", { name: "Zezwalaj na webhooki przychodzące" });

  it("reads the switch from the settings: off on a new instance, on when the owner has allowed them", async () => {
    const { unmount } = render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");
    expect(webhooksSwitch().getAttribute("aria-checked")).toBe("false");
    unmount();

    settingsMock.mockResolvedValue({ ...stored, incomingWebhooksEnabled: true });
    render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");
    expect(webhooksSwitch().getAttribute("aria-checked")).toBe("true");
  });

  it("says under the switch what it allows", async () => {
    render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");

    expect(webhooksSwitch().getAttribute("aria-describedby")).toBe("incoming-webhooks-enabled-description");
    expect(document.getElementById("incoming-webhooks-enabled-description")?.textContent).toContain(
      "Właściciele serwerów mogą tworzyć adresy, które wysyłają tekst na kanał.",
    );
  });

  it("saves the settings with webhooks allowed, and nothing else flipped", async () => {
    const user = userEvent.setup();
    updateMock.mockResolvedValue({ ...stored, incomingWebhooksEnabled: true });
    render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");

    settingsMock.mockResolvedValue({ ...stored, incomingWebhooksEnabled: true });
    await user.click(webhooksSwitch());

    expect(updateMock).toHaveBeenCalledExactlyOnceWith(stored, { incomingWebhooksEnabled: true });
    expect(await screen.findByText("Webhooki przychodzące są teraz dozwolone.")).toBeTruthy();
    expect(webhooksSwitch().getAttribute("aria-checked")).toBe("true");
  });

  it("saves the settings with webhooks forbidden again", async () => {
    const user = userEvent.setup();
    settingsMock.mockResolvedValue({ ...stored, incomingWebhooksEnabled: true });
    updateMock.mockResolvedValue(stored);
    render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");

    settingsMock.mockResolvedValue(stored);
    await user.click(webhooksSwitch());

    expect(updateMock).toHaveBeenCalledExactlyOnceWith(
      { ...stored, incomingWebhooksEnabled: true },
      { incomingWebhooksEnabled: false },
    );
    expect(await screen.findByText("Webhooki przychodzące nie są już dozwolone.")).toBeTruthy();
  });

  it("leaves the switch where it was when the server refuses, and says why", async () => {
    const user = userEvent.setup();
    updateMock.mockRejectedValue(new CockpitApiError(403, "Ta operacja wymaga drugiego kroku.", {}, "fresh-mfa-required"));
    render(<IntegrationsPage />);
    await screen.findByText("Webhooki przychodzące");

    await user.click(webhooksSwitch());

    expect(await screen.findByText("Ta operacja wymaga drugiego kroku.")).toBeTruthy();
    expect(webhooksSwitch().getAttribute("aria-checked")).toBe("false");
  });
});
