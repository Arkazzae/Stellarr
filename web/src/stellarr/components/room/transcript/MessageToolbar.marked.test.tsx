import { fireEvent, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { renderWithConfirm } from "@/test/confirm";

import { MessageEntry, type MessageEntryProps } from "./MessageEntry";

function renderMessage(actions: MessageEntryProps["actions"]) {
  renderWithConfirm(
    <MessageEntry actions={{ onReact: vi.fn(), onAction: vi.fn(), ...actions }}>
      <p>wiadomość</p>
    </MessageEntry>,
  );
  fireEvent.mouseOver(screen.getByText("wiadomość"));
}

const has = (name: string) => screen.queryByRole("button", { name }) !== null;

describe("the toolbar of a message that no member wrote", () => {
  it("never offers edit, even when the block reads as the reader's own", () => {
    renderMessage({ marked: true, own: true });

    expect(has("Edytuj")).toBe(false);
  });

  it("offers delete to a reader with manageMessages", () => {
    renderMessage({ marked: true, canModerate: true });

    expect(has("Usuń")).toBe(true);
    expect(has("Edytuj")).toBe(false);
  });

  it("offers delete to the member whose command a bot answered", () => {
    renderMessage({ marked: true, invokedByYou: true });

    expect(has("Usuń")).toBe(true);
  });

  it("offers delete to nobody else, and still offers reply and thread", () => {
    renderMessage({ marked: true });

    expect(has("Usuń")).toBe(false);
    expect(has("Odpowiedz")).toBe(true);
  });

  it("gives a webhook's post no delete for being the invoker of nothing", () => {
    renderMessage({ marked: false, invokedByYou: true });

    expect(has("Usuń")).toBe(false);
  });
});
