import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { translateMessage } from "@/i18n";
import type { Translator } from "@/i18n";

import { CommandNotice } from "./CommandNotice";
import { isolatedMessage } from "./isolatedText";
import type { CommandNoticeData } from "./MessageGroup";

const en: Translator = (key, values) => translateMessage("en", key, values);
const pl: Translator = (key, values) => translateMessage("pl", key, values);

const notice = (overrides: Partial<CommandNoticeData> = {}): CommandNoticeData => ({
  id: "q9",
  command: "/rzut 2d6",
  bot: "Dice",
  phase: "pending",
  reason: null,
  ...overrides,
});

function show(data: CommandNoticeData, t: Translator = pl) {
  const onDismiss = vi.fn();
  render(<CommandNotice notice={data} onDismiss={onDismiss} t={t} />);
  return onDismiss;
}

describe("the line of a command that is pending", () => {
  it("names the command as typed and the bot, says only the reader sees it, and cannot be dismissed", () => {
    show(notice());

    const line = screen.getByRole("status");
    expect(line).toHaveTextContent("Oczekiwanie na odpowiedź bota Dice: /rzut 2d6");
    expect(line).toHaveTextContent("Widzisz to tylko ty");
    expect(line).toHaveAttribute("aria-busy", "true");
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("the private notice of a command that ended without an answer", () => {
  it("says the bot declined, with the bot's reason as literal text attributed to the bot, and can be dismissed", async () => {
    const onDismiss = show(notice({ phase: "declined", reason: "<b>Not</b> {bot} that one" }));

    const line = screen.getByRole("note");
    expect(line).toHaveTextContent("Bot Dice odrzucił komendę /rzut 2d6");
    expect(line).toHaveTextContent("Powód podany przez bota: <b>Not</b> {bot} that one");
    expect(line.querySelector("b")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(onDismiss).toHaveBeenCalledTimes(1);
  });

  it("says nothing of a reason when the bot gave none", () => {
    show(notice({ phase: "declined" }));

    expect(screen.getByRole("note")).not.toHaveTextContent("Powód");
  });

  it("says the bot did not answer in time, and that the command is back in the field", () => {
    show(notice({ phase: "timeout" }));

    expect(screen.getByRole("note")).toHaveTextContent(
      "Bot Dice nie odpowiedział na komendę /rzut 2d6 na czas. Wróciła do pola wiadomości",
    );
    expect(screen.getByRole("button", { name: "Zamknij" })).toBeInTheDocument();
  });

  it("says, in neutral words, that the server's settings changed, and never that the reader lost access", () => {
    show(notice({ phase: "invalid" }), en);

    const line = screen.getByRole("note");
    expect(line).toHaveTextContent("The server's settings changed while /rzut 2d6 was running.");
    expect(line).toHaveTextContent("you can send it again");
    expect(line.textContent).not.toMatch(/access|permission|banned|removed|kicked/i);
  });
});

describe("what a manifest or a bot says in a notice", () => {
  it("is drawn in a run isolated for direction, so characters in it cannot reorder what is beside it", () => {
    show(notice({ phase: "declined", bot: "Dice ‮⁦", command: "/rzut ‮x", reason: "‮evil" }));

    const runs = Array.from(screen.getByRole("note").querySelectorAll("bdi")).map((run) => run.textContent);
    expect(runs).toEqual(["Dice ‮⁦", "/rzut ‮x", "‮evil"]);
  });

  it("never reaches the translator, so a value cannot turn into a placeholder or a marker", () => {
    const seen: string[] = [];
    const spy: Translator = (key, values) => {
      seen.push(JSON.stringify(values));
      return pl(key, values);
    };
    show(notice({ bot: "{command}0", command: "/x {bot}" }), spy);

    expect(seen.join()).not.toContain("{command}");
    expect(screen.getByRole("status").querySelectorAll("bdi")[0]).toHaveTextContent("{command}0");
  });
});

describe("a sentence with its values isolated", () => {
  it("keeps the words of the catalog as text around each isolated value, in any language", () => {
    const parts = isolatedMessage(en, "integration.command.declined", { bot: "Dice", command: "/rzut" });

    const { container } = render(<p>{parts}</p>);

    expect(container.textContent).toBe("Dice declined /rzut");
    expect(Array.from(container.querySelectorAll("bdi")).map((run) => run.textContent)).toEqual(["Dice", "/rzut"]);
  });
});
