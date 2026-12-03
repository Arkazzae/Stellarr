import { fireEvent, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { WebhookRefusedError, type WebhookRefusalReason } from "@/ports";
import { answerConfirm, renderInConfirm, renderWithConfirm } from "@/test/confirm";
import { SECRET_URL, WEBHOOK_CHANNELS, issued, webhook, webhookList } from "@/test/webhooks";

import { WebhooksPane, type WebhooksPaneProps } from "./WebhooksPane";

function props(overrides: Partial<WebhooksPaneProps> = {}): WebhooksPaneProps {
  return {
    list: webhookList(),
    failed: false,
    channels: WEBHOOK_CHANNELS,
    onShow: vi.fn(),
    onCreate: vi.fn(async () => issued()),
    onRename: vi.fn(async () => {}),
    onRotate: vi.fn(async () => issued()),
    onDelete: vi.fn(async () => {}),
    ...overrides,
  };
}

const refusal = (reason: WebhookRefusalReason) => new WebhookRefusedError(reason);

async function fillAndCreate(user: ReturnType<typeof userEvent.setup>, name = "Wydania") {
  await user.type(screen.getByRole("textbox", { name: /^Nazwa/ }), name);
  await user.click(screen.getByRole("button", { name: "Utwórz webhook" }));
}

describe("the webhooks pane: what it shows", () => {
  it("asks for the list once when it opens, and says it is loading until the list arrives", () => {
    const p = props({ list: null });
    const { rerender } = renderInConfirm(<WebhooksPane {...p} />);

    expect(screen.getByRole("status")).toHaveTextContent("Wczytywanie webhooków…");
    expect(p.onShow).toHaveBeenCalledTimes(1);
    expect(screen.queryByRole("button", { name: "Utwórz webhook" })).toBeNull();

    rerender(<WebhooksPane {...p} list={webhookList()} />);
    expect(p.onShow).toHaveBeenCalledTimes(1);
  });

  it("says the list could not be loaded and tries again on request", async () => {
    const user = userEvent.setup();
    const p = props({ list: null, failed: true });
    renderWithConfirm(<WebhooksPane {...p} />);

    expect(screen.getByRole("alert")).toHaveTextContent("Nie udało się wczytać webhooków.");
    await user.click(screen.getByRole("button", { name: "Spróbuj ponownie" }));

    expect(p.onShow).toHaveBeenCalledTimes(2);
  });

  it("says there are none yet, and offers to make one", () => {
    renderWithConfirm(<WebhooksPane {...props({ list: webhookList({ webhooks: [] }) })} />);

    expect(screen.getByText(/^Brak webhooków\./)).toBeVisible();
    expect(screen.getByRole("button", { name: "Utwórz webhook" })).toBeDisabled();
    expect(screen.getByRole("textbox", { name: /^Nazwa/ })).toBeEnabled();
  });

  it("lists each webhook with its name, its channel and the day it was made, and counts them against the limit", () => {
    renderWithConfirm(
      <WebhooksPane
        {...props({
          list: webhookList({
            webhooks: [
              webhook(),
              webhook({ id: "w-2", name: "Alerty", channelId: "c-general", rotatedAt: "2026-12-04T12:00:00Z" }),
            ],
          }),
        })}
      />,
    );

    const list = screen.getByRole("region", { name: "Webhooki" });
    expect(within(list).getByText("Wydania")).toBeVisible();
    expect(within(list).getByText("#wydania · utworzony 3.12.2026")).toBeVisible();
    expect(within(list).getByText("Alerty")).toBeVisible();
    expect(within(list).getByText("#ogolny · utworzony 3.12.2026 · adres wymieniony 4.12.2026")).toBeVisible();
    expect(within(list).getByLabelText("Webhooki: 2 z 20")).toHaveTextContent("2 z 20");
  });

  it("does not mention a webhook's secret anywhere in the list", () => {
    renderWithConfirm(<WebhooksPane {...props()} />);

    expect(document.body.textContent).not.toContain("sekret");
    expect(document.querySelector("input[readonly]")).toBeNull();
  });
});

describe("the webhooks pane: limits and the instance's switch", () => {
  it("turns create off at the limit and says why, while the others can still be changed", async () => {
    const user = userEvent.setup();
    const webhooks = Array.from({ length: 20 }, (_, index) => webhook({ id: `w-${index}`, name: `Hak ${index}` }));
    renderWithConfirm(<WebhooksPane {...props({ list: webhookList({ webhooks }) })} />);

    await user.type(screen.getByRole("textbox", { name: /^Nazwa/ }), "Jeden za dużo");

    expect(screen.getByText("Ten serwer osiągnął limit 20 webhooków. Usuń jeden, aby utworzyć kolejny.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Utwórz webhook" })).toBeDisabled();
    expect(screen.getByLabelText("Webhooki: 20 z 20")).toBeVisible();
    expect(screen.getByRole("button", { name: "Usuń webhook Hak 3" })).toBeEnabled();
  });

  it("says the instance's owner has not turned webhooks on, and offers no create", () => {
    renderWithConfirm(<WebhooksPane {...props({ list: webhookList({ enabled: false }) })} />);

    expect(screen.getByText(/^Właściciel instancji nie włączył webhooków przychodzących\./)).toBeVisible();
    expect(screen.getByRole("textbox", { name: /^Nazwa/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Utwórz webhook" })).toBeDisabled();
  });

  it("still renames, replaces the address of and deletes a webhook while webhooks are off", async () => {
    const user = userEvent.setup();
    const p = props({ list: webhookList({ enabled: false }) });
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Zmień nazwę: Wydania" }));
    const field = screen.getByRole("textbox", { name: "Nowa nazwa dla: Wydania" });
    await user.clear(field);
    await user.type(field, "Releases");
    await user.click(screen.getByRole("button", { name: "Zapisz" }));
    expect(p.onRename).toHaveBeenCalledExactlyOnceWith("w-1", "Releases");

    await user.click(screen.getByRole("button", { name: "Wymień adres webhooka Wydania" }));
    await answerConfirm(user, "Wymień adres");
    expect(p.onRotate).toHaveBeenCalledExactlyOnceWith("w-1");
    await user.click(screen.getByRole("button", { name: "Zamknij" }));

    await user.click(screen.getByRole("button", { name: "Usuń webhook Wydania" }));
    await answerConfirm(user, "Usuń");
    expect(p.onDelete).toHaveBeenCalledExactlyOnceWith("w-1");
  });
});

describe("the webhooks pane: making one", () => {
  it("creates it for the first text channel unless another is picked, and trims the name", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await fillAndCreate(user, "  Wydania  ");

    expect(p.onCreate).toHaveBeenCalledExactlyOnceWith({ name: "Wydania", channelId: "c-releases" });
  });

  it("creates it for the channel that was picked", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("combobox", { name: "Kanał" }));
    await user.click(screen.getByRole("option", { name: "#ogolny" }));
    await fillAndCreate(user, "Alerty");

    expect(p.onCreate).toHaveBeenCalledExactlyOnceWith({ name: "Alerty", channelId: "c-general" });
  });

  it("offers only the channels it was given", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);

    await user.click(screen.getByRole("combobox", { name: "Kanał" }));

    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual(["#wydania", "#ogolny"]);
  });

  it("will not create with a blank name or one past 64 bytes, counted as the server counts them", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);
    const name = screen.getByRole("textbox", { name: /^Nazwa/ });
    const create = screen.getByRole("button", { name: "Utwórz webhook" });

    await user.type(name, "   ");
    expect(create).toBeDisabled();

    await user.clear(name);
    await user.type(name, "a".repeat(64));
    expect(create).toBeEnabled();
    await user.type(name, "a");
    expect(create).toBeDisabled();

    // Thirty-three two-byte letters are 66 bytes, though only 33 characters.
    await user.clear(name);
    await user.type(name, "ł".repeat(33));
    expect(create).toBeDisabled();
    await user.type(name, "{Backspace}");
    expect(create).toBeEnabled();
  });

  it("will not create with a control character in the name, as the server refuses one", () => {
    renderWithConfirm(<WebhooksPane {...props()} />);
    const name = screen.getByRole("textbox", { name: /^Nazwa/ });
    const create = screen.getByRole("button", { name: "Utwórz webhook" });

    fireEvent.change(name, { target: { value: "Wy\u0007dania" } });
    expect(create).toBeDisabled();
    fireEvent.change(name, { target: { value: "Wy\u0085dania" } });
    expect(create).toBeDisabled();
    // A directional character is not a control character.
    fireEvent.change(name, { target: { value: "Wy‮dania" } });
    expect(create).toBeEnabled();
  });

  it("offers no create where the server has no text channel", () => {
    renderWithConfirm(<WebhooksPane {...props({ channels: [] })} />);

    expect(screen.getByText("Na tym serwerze nie ma kanału tekstowego, na którym webhook mógłby pisać.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Utwórz webhook" })).toBeDisabled();
  });
});

describe("the address shown once", () => {
  it("shows it after a create with a copy button, and says it will not be shown again", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);

    await fillAndCreate(user);

    const card = screen.getByRole("region", { name: "Adres webhooka Wydania" });
    expect(within(card).getByRole("textbox", { name: "Adres webhooka" })).toHaveValue(SECRET_URL);
    expect(within(card).getByText("Webhook Wydania jest gotowy")).toBeVisible();
    expect(card).toHaveTextContent("nie pokażemy go ponownie");
    expect(card).toHaveTextContent("Każdy, kto go ma, może pisać na kanale #wydania jako Wydania.");

    await user.click(within(card).getByRole("button", { name: "Kopiuj adres" }));

    expect(await navigator.clipboard.readText()).toBe(SECRET_URL);
    expect(within(card).getByRole("button", { name: "Skopiowano" })).toBeVisible();
  });

  it("is gone from the page once closed", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);
    await fillAndCreate(user);
    expect(screen.getByDisplayValue(SECRET_URL)).toBeVisible();

    await user.click(within(screen.getByRole("region", { name: "Adres webhooka Wydania" })).getByRole("button", { name: "Zamknij" }));

    expect(screen.queryByRole("region", { name: "Adres webhooka Wydania" })).toBeNull();
    expect(screen.queryByDisplayValue(SECRET_URL)).toBeNull();
    expect(document.querySelector("input[readonly]")).toBeNull();
  });

  it("is dropped with the pane, when the settings are left", async () => {
    const user = userEvent.setup();
    const { unmount } = renderWithConfirm(<WebhooksPane {...props()} />);
    await fillAndCreate(user);

    unmount();
    renderWithConfirm(<WebhooksPane {...props()} />);

    expect(screen.queryByDisplayValue(SECRET_URL)).toBeNull();
  });

  it("shows the new address after a rotate, once the replacement is confirmed", async () => {
    const user = userEvent.setup();
    const p = props({ onRotate: vi.fn(async () => issued({}, "https://chat.example/api/webhooks/w-1/nowy-sekret")) });
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Wymień adres webhooka Wydania" }));
    const question = await screen.findByRole("dialog", { name: "Wymienić adres tego webhooka?" });
    expect(question).toHaveTextContent("Stary adres przestaje działać od razu.");
    expect(p.onRotate).not.toHaveBeenCalled();
    await user.click(within(question).getByRole("button", { name: "Wymień adres" }));

    const card = await screen.findByRole("region", { name: "Adres webhooka Wydania" });
    expect(within(card).getByText("Nowy adres webhooka Wydania")).toBeVisible();
    expect(within(card).getByRole("textbox", { name: "Adres webhooka" })).toHaveValue(
      "https://chat.example/api/webhooks/w-1/nowy-sekret",
    );
    expect(card).toHaveTextContent("nie pokażemy go ponownie");

    await user.click(within(card).getByRole("button", { name: "Zamknij" }));
    expect(screen.queryByDisplayValue(/nowy-sekret/)).toBeNull();
  });

  it("does not rotate when the question is cancelled", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Wymień adres webhooka Wydania" }));
    await answerConfirm(user, "Anuluj");

    expect(p.onRotate).not.toHaveBeenCalled();
    expect(screen.queryByRole("region", { name: /^Adres webhooka/ })).toBeNull();
  });

  it("shows nothing when the person was sent to confirm a second step instead", async () => {
    const user = userEvent.setup();
    const p = props({ onCreate: vi.fn(async () => undefined), onRotate: vi.fn(async () => undefined) });
    renderWithConfirm(<WebhooksPane {...p} />);

    await fillAndCreate(user);
    await user.click(screen.getByRole("button", { name: "Wymień adres webhooka Wydania" }));
    await answerConfirm(user, "Wymień adres");

    expect(screen.queryByRole("region", { name: /^Adres webhooka/ })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps the copy failure on the page, with the address still there to select", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);
    await fillAndCreate(user);
    vi.spyOn(navigator.clipboard, "writeText").mockRejectedValue(new Error("blocked"));

    await user.click(screen.getByRole("button", { name: "Kopiuj adres" }));

    expect(await screen.findByRole("alert")).toHaveTextContent("Nie udało się skopiować.");
    expect(screen.getByRole("textbox", { name: "Adres webhooka" })).toHaveValue(SECRET_URL);
  });
});

describe("renaming and deleting", () => {
  it("renames in place and goes back to the row", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Zmień nazwę: Wydania" }));
    const field = screen.getByRole("textbox", { name: "Nowa nazwa dla: Wydania" });
    expect(field).toHaveValue("Wydania");
    await user.clear(field);
    await user.type(field, "Releases{Enter}");

    expect(p.onRename).toHaveBeenCalledExactlyOnceWith("w-1", "Releases");
    expect(screen.queryByRole("textbox", { name: /^Nowa nazwa/ })).toBeNull();
  });

  it("drops a rename on cancel without asking the server", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Zmień nazwę: Wydania" }));
    await user.type(screen.getByRole("textbox", { name: /^Nowa nazwa/ }), "x");
    await user.click(screen.getByRole("button", { name: "Anuluj" }));

    expect(p.onRename).not.toHaveBeenCalled();
    expect(screen.getByText("Wydania")).toBeVisible();
  });

  it("asks before deleting, says what it does, and deletes only once confirmed", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Usuń webhook Wydania" }));
    const question = await screen.findByRole("dialog", { name: "Usunąć ten webhook?" });
    expect(question).toHaveTextContent("Wiadomości, które już wysłał, zostają na kanale.");
    expect(p.onDelete).not.toHaveBeenCalled();
    await user.click(within(question).getByRole("button", { name: "Usuń" }));

    expect(p.onDelete).toHaveBeenCalledExactlyOnceWith("w-1");
  });

  it("does not delete when the question is cancelled", async () => {
    const user = userEvent.setup();
    const p = props();
    renderWithConfirm(<WebhooksPane {...p} />);

    await user.click(screen.getByRole("button", { name: "Usuń webhook Wydania" }));
    await answerConfirm(user, "Anuluj");

    expect(p.onDelete).not.toHaveBeenCalled();
  });

  it("takes the address of a deleted webhook off the page", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props()} />);
    await fillAndCreate(user);

    await user.click(screen.getByRole("button", { name: "Usuń webhook Wydania" }));
    await answerConfirm(user, "Usuń");

    expect(screen.queryByRole("region", { name: /^Adres webhooka/ })).toBeNull();
  });
});

describe("the webhooks pane: refusals", () => {
  it("says the limit was reached when a create is refused for it", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props({ onCreate: vi.fn().mockRejectedValue(refusal("limit")) })} />);

    await fillAndCreate(user);

    expect(await screen.findByRole("alert")).toHaveTextContent("Serwer osiągnął limit webhooków. Najpierw usuń któryś.");
    expect(screen.queryByRole("region", { name: /^Adres webhooka/ })).toBeNull();
  });

  it("says webhooks are not turned on when a create is refused for it", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props({ onCreate: vi.fn().mockRejectedValue(refusal("disabled")) })} />);

    await fillAndCreate(user);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Webhooki przychodzące nie są włączone na tej instancji, więc nie można tworzyć nowych.",
    );
  });

  it("shows a refused name at the name field, and clears it when the name is edited", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props({ onCreate: vi.fn().mockRejectedValue(refusal("name")) })} />);

    await fillAndCreate(user);

    const field = screen.getByRole("textbox", { name: /^Nazwa/ });
    expect(await screen.findByRole("alert")).toHaveTextContent("Podaj nazwę do 64 bajtów, bez znaków sterujących.");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field.closest(".frm-ctl")).toContainElement(screen.getByRole("alert"));

    await user.type(field, "x");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(field).toHaveAttribute("aria-invalid", "false");
  });

  it("shows a refused channel at the channel field", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props({ onCreate: vi.fn().mockRejectedValue(refusal("channel")) })} />);

    await fillAndCreate(user);

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Wybierz kanał tekstowy tego serwera.");
    expect(screen.getByRole("combobox", { name: "Kanał" }).closest(".frm-ctl")).toContainElement(alert);
  });

  it("shows a refused rename at the rename field and keeps it open", async () => {
    const user = userEvent.setup();
    renderWithConfirm(<WebhooksPane {...props({ onRename: vi.fn().mockRejectedValue(refusal("name")) })} />);

    await user.click(screen.getByRole("button", { name: "Zmień nazwę: Wydania" }));
    await user.type(screen.getByRole("textbox", { name: /^Nowa nazwa/ }), "x{Enter}");

    expect(await screen.findByRole("alert")).toHaveTextContent("Podaj nazwę do 64 bajtów, bez znaków sterujących.");
    expect(screen.getByRole("textbox", { name: /^Nowa nazwa/ })).toHaveAttribute("aria-invalid", "true");
  });

  it("says a webhook that is gone is gone, whichever change found it out", async () => {
    const user = userEvent.setup();
    const gone = () => vi.fn().mockRejectedValue(refusal("gone"));
    renderWithConfirm(<WebhooksPane {...props({ onRotate: gone(), onDelete: gone(), onRename: gone() })} />);

    await user.click(screen.getByRole("button", { name: "Wymień adres webhooka Wydania" }));
    await answerConfirm(user, "Wymień adres");
    expect(await screen.findByRole("alert")).toHaveTextContent("Tego webhooka już nie ma. Lista została wczytana ponownie.");

    await user.click(screen.getByRole("button", { name: "Usuń webhook Wydania" }));
    await answerConfirm(user, "Usuń");
    expect(await screen.findByRole("alert")).toHaveTextContent("Tego webhooka już nie ma.");

    await user.click(screen.getByRole("button", { name: "Zmień nazwę: Wydania" }));
    await user.type(screen.getByRole("textbox", { name: /^Nowa nazwa/ }), "x{Enter}");
    expect(await screen.findByRole("alert")).toHaveTextContent("Tego webhooka już nie ma.");
  });

  it("says a change failed for any other reason, and clears the line on the next try", async () => {
    const user = userEvent.setup();
    const onCreate = vi.fn().mockRejectedValueOnce(new Error("boom")).mockResolvedValue(issued());
    renderWithConfirm(<WebhooksPane {...props({ onCreate })} />);

    await fillAndCreate(user);
    expect(await screen.findByRole("alert")).toHaveTextContent("Nie udało się wprowadzić zmiany. Spróbuj ponownie.");

    await user.click(screen.getByRole("button", { name: "Utwórz webhook" }));
    expect(await screen.findByRole("region", { name: /^Adres webhooka/ })).toBeVisible();
    expect(screen.queryByText("Nie udało się wprowadzić zmiany. Spróbuj ponownie.")).toBeNull();
  });
});
