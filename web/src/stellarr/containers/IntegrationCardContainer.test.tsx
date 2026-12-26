import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { IntegrationCard } from "@/ports";
import { resetStubs, setStubs, stubs } from "@/test/hookStubs";

import { IntegrationCardContainer } from "./IntegrationCardContainer";
import { MiniProfileContainer } from "./MiniProfileContainer";

vi.mock("@/state/hooks", async () => (await import("@/test/hookStubs")).hooksModule);

const DICE: IntegrationCard = {
  id: "a-dice",
  kind: "bot",
  name: "Dice",
  slug: "dice",
  operator: { name: "Dice Club", url: "https://dice.example" },
  active: true,
  mentions: false,
  readsHistory: false,
  direct: false,
};

function open(kind: "bot" | "webhook", name: string, card: () => Promise<IntegrationCard>) {
  const anchor = document.createElement("button");
  document.body.append(anchor);
  const ask = vi.fn(card);
  setStubs({
    profile: { integration: { authorId: "a-dice", kind, name, anchor, autoFocus: true } },
    ports: { integrations: { card: ask } } as never,
  });
  return ask;
}

async function show() {
  const view = render(<IntegrationCardContainer />);
  await act(async () => {});
  return view;
}

beforeEach(() => resetStubs());

describe("the card of a webhook or a bot", () => {
  it("renders nothing while no integration card is open", async () => {
    const { container } = await show();
    expect(container).toBeEmptyDOMElement();
  });

  it("opens a card of the bot instead of a profile: name, label, slug and operator", async () => {
    const ask = open("bot", "Dice", async () => DICE);
    await show();

    expect(ask).toHaveBeenCalledExactlyOnceWith("a-dice");
    const card = screen.getByRole("dialog", { name: "Integracja: Dice" });
    expect(card).toHaveTextContent("Dice");
    expect(card).toHaveTextContent("Bot");
    expect(card).toHaveTextContent("dice");
    expect(card).toHaveTextContent("Dice Club");
    expect(screen.getByRole("link", { name: "https://dice.example" })).toHaveAttribute(
      "href",
      "https://dice.example",
    );
  });

  it("says how a bot that answers to its name is called, and that it reads the channel then", async () => {
    open("bot", "Dice", async () => ({ ...DICE, mentions: true, readsHistory: true }));
    await show();

    const card = screen.getByRole("dialog", { name: "Integracja: Dice" });
    expect(card).toHaveTextContent("Napisz @dice albo odpowiedz na jego wiadomość, żeby go zawołać.");
    expect(card).toHaveTextContent("Czyta ostatnie wiadomości, gdy go zawołasz");
  });

  it("opens the private conversation with a bot that may be written to, and closes", async () => {
    open("bot", "Dice", async () => ({ ...DICE, direct: true }));
    await show();

    fireEvent.click(screen.getByRole("button", { name: "Napisz wiadomość" }));

    expect(stubs.friends.messagePerson).toHaveBeenCalledExactlyOnceWith("a-dice");
    expect(stubs.profile.close).toHaveBeenCalledOnce();
  });

  it("offers no message and no invite, as a person's card does", async () => {
    open("bot", "Dice", async () => DICE);
    await show();

    expect(screen.queryByRole("textbox")).toBeNull();
    expect(screen.queryByRole("button", { name: /zaproszenie|Wyślij|Napisz/ })).toBeNull();
    expect(screen.queryByRole("dialog", { name: /^Profil:/ })).toBeNull();
  });

  it("leaves the person's card closed, whatever the directory knows", async () => {
    setStubs({ directory: { members: [{ id: "a-dice", username: "dice", displayName: "Dice", presence: "online" }] } });
    open("bot", "Dice", async () => DICE);
    const { container } = render(<MiniProfileContainer />);
    await act(async () => {});

    expect(container).toBeEmptyDOMElement();
  });

  it("says what the message said when the server refuses, and for a webhook names no slug or operator", async () => {
    open("webhook", "CI", async () => {
      throw new Error("404");
    });
    await show();

    const card = screen.getByRole("dialog", { name: "Integracja: CI" });
    expect(card).toHaveTextContent("Webhook");
    expect(screen.getByRole("alert")).toHaveTextContent("Nie udało się wczytać szczegółów.");
    expect(screen.queryByText("Dice Club")).toBeNull();
  });

  it("does not turn an operator's address that is not http or https into a link", async () => {
    open("bot", "Dice", async () => ({ ...DICE, operator: { name: "Dice Club", url: "javascript:alert(1)" } }));
    await show();

    expect(screen.queryByRole("link")).toBeNull();
    expect(screen.getByText("javascript:alert(1)")).toBeInTheDocument();
  });

  it("reads a bot whose installation has not said who runs it", async () => {
    open("bot", "Dice", async () => ({ ...DICE, slug: null, operator: null, active: false, mentions: true, readsHistory: true }));
    await show();

    expect(screen.getByText("Nie jest już skonfigurowany na tym serwerze.")).toBeInTheDocument();
    // Nothing is said of calling one that is gone.
    expect(screen.queryByText(/zawołasz|zawołać/)).toBeNull();
    expect(stubs.profile.integration?.kind).toBe("bot");
  });
});
