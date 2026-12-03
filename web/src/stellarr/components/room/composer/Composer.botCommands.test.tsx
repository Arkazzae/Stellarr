import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { translateMessage, type MessageKey } from "@/i18n";
import { BotCommandRefusedError, type BotCommand, type BotRefusal } from "@/ports/botCommands";
import { botCommand } from "@/test/botCommands";

import { Composer, type ComposerCommandHost, type ComposerProps } from "./Composer";

const DICE = botCommand({
  options: [
    { name: "dice", description: "Dice expression", type: "string", required: true },
    { name: "times", description: "How many times", type: "integer", required: false },
    { name: "loud", description: "Shout it", type: "boolean", required: false },
  ],
});
/** Declares `status`, a name the client has too, and takes nothing. */
const BOT_STATUS = botCommand({
  installationId: "n5",
  name: "status",
  description: "How the dice are doing",
  options: [],
  bot: { name: "Dice", slug: "dice", authorId: "a-dice" },
});
/** Declares `kod`, the Polish name of the client's code block. */
const BOT_KOD = botCommand({
  installationId: "n6",
  name: "kod",
  description: "A code for the door",
  options: [{ name: "digits", description: "How many digits", type: "integer", required: false }],
  bot: { name: "Doorman", slug: "doorman", authorId: "a-door" },
});
const OTHER_RZUT = botCommand({
  installationId: "n7",
  bot: { name: "Casino", slug: "casino", authorId: "a-casino" },
});

function setup(bots: readonly BotCommand[], host: Partial<ComposerCommandHost> = {}, props: Partial<ComposerProps> = {}) {
  const user = userEvent.setup();
  const onSubmit = vi.fn();
  const invokeBot = vi.fn<NonNullable<ComposerCommandHost["invokeBot"]>>(async () => {});
  const openBot = vi.fn();
  const view = render(
    <Composer
      channelName="general"
      chips={[]}
      onSubmit={onSubmit}
      onRemoveChip={vi.fn()}
      onRetryChip={vi.fn()}
      onReorderChips={vi.fn()}
      commandHost={{ bots, invokeBot, openBot, ...host }}
      {...props}
    />,
  );
  // Hidden while a command is in the field in its place.
  const field = screen.getByRole("combobox", { name: /general/, hidden: true }) as HTMLTextAreaElement;
  return { user, onSubmit, invokeBot, openBot, field, ...view };
}

const commandList = () => screen.queryByRole("listbox", { name: /^(Komendy|Commands)$/ });
const options = () => (commandList() === null ? [] : within(commandList()!).getAllByRole("option"));
/** The name and the bot of each row. */
const listed = () => options().map((option) => option.textContent?.replace(/\s+/g, " ").trim());
const run = () => screen.getByRole("button", { name: "Dalej" });
const nextFrame = () => act(() => new Promise<void>((resolve) => requestAnimationFrame(() => resolve())));

describe("the bots' commands in the composer's list", () => {
  it("are a fourth group after the client's own three, with the bot's name and slug in each line", async () => {
    const { user } = setup([DICE], { openPinned: vi.fn() }, { onAttach: vi.fn() });

    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));

    const groups = within(commandList()!).getAllByRole("group");
    expect(groups).toHaveLength(4);
    ["Dodaj", "Wiadomość", "Serwer", "Boty"].forEach((name, index) => {
      expect(groups[index]).toHaveAccessibleName(name);
    });
    const bots = within(groups[3]!).getAllByRole("option");
    expect(bots).toHaveLength(1);
    // The manifest's own words and the bot, without an English name beside them.
    expect(bots[0]).toHaveTextContent("/rzut");
    expect(bots[0]).toHaveTextContent("Roll dice, for example 2d6.");
    expect(bots[0]).toHaveTextContent("dice, times, loud");
    expect(bots[0]).toHaveTextContent("Dice · dice");
  });

  it("are not a group where the list has none", async () => {
    const { user } = setup([], { openPinned: vi.fn() });

    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));

    expect(within(commandList()!).queryByRole("group", { name: "Boty" })).toBeNull();
  });

  it("are not offered where the composer was given no way to invoke them", async () => {
    const { user, field } = setup([DICE], { invokeBot: undefined });

    await user.type(field, "/rz");

    expect(commandList()).toBeNull();
  });

  it("are found by the typed name as the client's own are, without case and diacritics", async () => {
    const { user, field } = setup([botCommand({ name: "zolw", description: "Slow one", options: [] })]);

    await user.type(field, "/ZO");

    expect(listed()).toEqual([expect.stringMatching(/^\/zolw /)]);
  });

  it("have no English alias beside the name", async () => {
    const { user, field } = setup([DICE]);

    await user.type(field, "/rzu");

    const row = options()[0]!;
    expect(row.querySelectorAll("mark")).toHaveLength(1);
    expect(row).not.toHaveTextContent(/\/rzut\s*\/rzut/);
  });

  it("show the manifest's literal text as it came, without a translation or markup", async () => {
    const odd = botCommand({ name: "x", description: "<b>bold</b> & {name}", options: [] });
    const { user, field } = setup([odd]);

    await user.type(field, "/x");

    expect(options()[0]).toHaveTextContent("<b>bold</b> & {name}");
    expect(options()[0]!.querySelector("b")).toBeNull();
  });
});

describe("a bot's command in the field", () => {
  it("has one field for each option, in the manifest's order, and Tab moves between them", async () => {
    const { user, field } = setup([DICE]);

    await user.type(field, "/rzut ");
    await nextFrame();

    const group = screen.getByRole("group", { name: "Komenda /rzut" });
    const fields = Array.from(group.querySelectorAll("input"));
    expect(fields.map((input) => input.closest("label")?.textContent?.trim())).toEqual(["dice", "times", "loud"]);
    expect(fields[0]).toHaveFocus();
    await user.keyboard("2d6 + 1{Tab}3{Tab}");
    expect(fields[2]).toHaveFocus();
    expect(fields[0]).toHaveValue("2d6 + 1");
    expect(fields[1]).toHaveValue("3");
  });

  it("takes a value that holds spaces whole: nothing is split out of a typed line", async () => {
    const { user, field, invokeBot } = setup([DICE]);

    await user.type(field, "/rzut ");
    await user.keyboard("two words here");
    await user.click(run());

    const [command, input] = invokeBot.mock.calls[0]!;
    expect(command).toBe(DICE);
    expect(input.text("dice")).toBe("two words here");
    expect(input.text("times")).toBe("");
  });

  it("types an integer as a whole number, and says what else is not one", async () => {
    const { user, field } = setup([DICE]);
    await user.type(field, "/rzut ");
    await user.keyboard("2d6{Tab}");
    const times = screen.getByRole("textbox", { name: "times" });
    // Not a numeric keypad: an integer may be negative.
    expect(times).not.toHaveAttribute("inputmode");

    await user.type(times, "1.5");

    expect(screen.getByText("Wpisz liczbę całkowitą.")).toBeInTheDocument();
    expect(times).toBeInvalid();
    expect(run()).toBeDisabled();
    await user.clear(times);
    await user.type(times, "4");
    expect(run()).toBeEnabled();
  });

  it("types a boolean as true or false, offered as the two words in every language, and refuses the rest", async () => {
    const { user, field, container } = setup([DICE]);
    await user.type(field, "/rzut ");
    await user.keyboard("2d6{Tab}{Tab}");
    const loud = screen.getByRole("combobox", { name: "loud" });

    expect(Array.from(container.querySelectorAll(`datalist#${CSS.escape(loud.getAttribute("list") ?? "")} option`)).map(
      (option) => option.getAttribute("value"),
    )).toEqual(["true", "false"]);
    await user.type(loud, "tak");
    expect(screen.getByText("Wpisz true albo false.")).toBeInTheDocument();
    expect(run()).toBeDisabled();
    await user.clear(loud);
    await user.type(loud, "true");
    expect(run()).toBeEnabled();
  });

  it("refuses a control character before it sends", async () => {
    const { user, field, invokeBot } = setup([DICE]);
    await user.type(field, "/rzut ");
    const dice = screen.getByRole("textbox", { name: "dice" });

    await user.type(dice, "2d6");
    await user.paste("\u0007");

    expect(screen.getByText("Usuń znaki sterujące.")).toBeInTheDocument();
    expect(run()).toBeDisabled();
    expect(invokeBot).not.toHaveBeenCalled();
  });

  it("blocks sending while a required option is empty, and counts white space alone as empty", async () => {
    const { user, field, invokeBot } = setup([DICE]);
    await user.type(field, "/rzut ");
    const dice = screen.getByRole("textbox", { name: "dice" });

    expect(run()).toBeDisabled();
    await user.type(dice, "   ");
    expect(run()).toBeDisabled();
    await user.keyboard("{Enter}");
    expect(invokeBot).not.toHaveBeenCalled();
    await user.type(dice, "2d6");
    expect(run()).toBeEnabled();
  });

  it("goes with the arguments, leaves the field once the instance has taken it, and leaves the draft as it found it", async () => {
    const { user, field, invokeBot } = setup([DICE]);
    await user.type(field, "hej");
    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));
    await user.keyboard("{Escape}");
    await user.clear(field);
    await user.type(field, "/rzut ");
    await user.keyboard("2d6{Enter}");

    await waitFor(() => expect(invokeBot).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(screen.queryByRole("group", { name: "Komenda /rzut" })).toBeNull());
    await nextFrame();
    expect(field).toHaveValue("");
  });

  it("is sent once while the instance has not answered", async () => {
    let answer: () => void = () => {};
    const slow = vi.fn(() => new Promise<void>((resolve) => (answer = resolve)));
    const { user, field } = setup([DICE], { invokeBot: slow });
    await user.type(field, "/rzut ");
    await user.keyboard("2d6");

    await user.click(run());
    await user.click(run());
    await user.keyboard("{Enter}");

    expect(screen.getByRole("textbox", { name: "dice" })).toHaveAttribute("readonly");
    await act(async () => answer());
    expect(screen.queryByRole("group", { name: "Komenda /rzut" })).toBeNull();
    expect(slow).toHaveBeenCalledTimes(1);
  });
});

describe("a bot's command the instance refused", () => {
  const refuse = async (refusal: BotRefusal, expected: string | RegExp) => {
    const invokeBot = vi.fn<NonNullable<ComposerCommandHost["invokeBot"]>>(async () => {
      throw new BotCommandRefusedError(refusal);
    });
    const view = setup([DICE], { invokeBot });
    await view.user.type(view.field, "/rzut ");
    await view.user.keyboard("2d6");
    await view.user.click(run());

    expect(await screen.findByRole("alert")).toHaveTextContent(expected);
    // The command stays in the field with what was typed, to be sent again.
    expect(screen.getByRole("textbox", { name: "dice" })).toHaveValue("2d6");
    expect(run()).toBeEnabled();
    return { ...view, invokeBot };
  };

  it("says the bot is unavailable on a 503, and keeps the command", async () => {
    const { invokeBot, user } = await refuse({ reason: "unavailable" }, "Bot jest teraz niedostępny. Spróbuj za chwilę.");

    // Sent again, it goes: the refusal was not the end of the command.
    invokeBot.mockResolvedValueOnce();
    await user.click(run());
    await waitFor(() => expect(screen.queryByRole("group", { name: "Komenda /rzut" })).toBeNull());
    expect(invokeBot).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it.each([
    ["slow mode", { reason: "wait", cause: "slow-mode", seconds: 7 }, "Na tym kanale działa tryb powolny. Spróbuj za 7 s."],
    ["the rate", { reason: "wait", cause: "rate", seconds: 3 }, "Za dużo komend naraz. Spróbuj za 3 s."],
    ["the pending limit", { reason: "wait", cause: "pending", seconds: 10 }, "Ten bot wciąż pracuje nad innymi komendami. Spróbuj za 10 s."],
    ["a limit the instance does not name", { reason: "wait", cause: "unknown", seconds: 5 }, "Odczekaj 5 s i spróbuj jeszcze raz."],
    ["a limit that gives no wait", { reason: "wait", cause: "unknown", seconds: null }, "Odczekaj chwilę i spróbuj jeszcze raz."],
  ] as [string, BotRefusal, string][])("says how long to wait on a 429 for %s", async (_name, refusal, text) => {
    await refuse(refusal, text);
  });

  it("names the option a 400 named, and puts the focus on it", async () => {
    await refuse({ reason: "option", fields: ["args.times"] }, "Bot nie przyjął wartości pola times.");

    expect(screen.getByRole("textbox", { name: "times" })).toHaveFocus();
  });

  it("says the values were not accepted when the 400 names no option of the command", async () => {
    await refuse({ reason: "option", fields: ["requestId"] }, "Bot nie przyjął wartości.");
  });

  it("says a request id was already used for other values on a 409", async () => {
    await refuse({ reason: "reused" }, "Ta komenda została już wysłana z innymi wartościami.");
  });

  it("says the command is gone on a 404", async () => {
    await refuse({ reason: "gone" }, "Ta komenda nie jest już tu dostępna.");
  });

  it("says it could not be sent for any other failure", async () => {
    const invokeBot = vi.fn<NonNullable<ComposerCommandHost["invokeBot"]>>(async () => {
      throw new Error("offline");
    });
    const { user, field } = setup([DICE], { invokeBot });
    await user.type(field, "/rzut ");
    await user.keyboard("2d6");
    await user.click(run());

    expect(await screen.findByRole("alert")).toHaveTextContent("Nie udało się wysłać komendy.");
  });

  it("clears the refusal when the value is changed or the command is left", async () => {
    const { user } = await refuse({ reason: "unavailable" }, "Bot jest teraz niedostępny.");

    await user.type(screen.getByRole("textbox", { name: "dice" }), "x");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("goes when the draft is edited or the commands are opened again, so a refusal is never left standing", async () => {
    const invokeBot = vi.fn<NonNullable<ComposerCommandHost["invokeBot"]>>(async () => {
      throw new BotCommandRefusedError({ reason: "unavailable" });
    });
    const { user, field } = setup([BOT_STATUS], { invokeBot });
    await user.type(field, "/status{Enter}");
    expect(await screen.findByRole("alert")).toBeInTheDocument();

    await user.type(field, "x");
    expect(screen.queryByRole("alert")).toBeNull();

    await user.clear(field);
    await user.type(field, "/status{Enter}");
    expect(await screen.findByRole("alert")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("keeps a command with no option in the list, with the refusal, when the instance refuses it", async () => {
    const invokeBot = vi.fn<NonNullable<ComposerCommandHost["invokeBot"]>>(async () => {
      throw new BotCommandRefusedError({ reason: "unavailable" });
    });
    const { user, field } = setup([BOT_STATUS], { invokeBot });

    await user.type(field, "/status{Enter}");

    expect(await screen.findByRole("alert")).toHaveTextContent("Bot jest teraz niedostępny.");
    expect(field).toHaveValue("/status");
  });
});

describe("a name the client's own command and a bot's both answer to", () => {
  it("Type `/status` on a server where Dice also declares `status`: nothing runs; the list shows the client's command and Dice's, and the member picks one.", async () => {
    const openStatus = vi.fn();
    const { user, field, invokeBot } = setup([BOT_STATUS], { openStatus });

    await user.type(field, "/status");

    // Both are listed, the client's first, and neither is chosen for the member.
    expect(listed()).toEqual([
      expect.stringMatching(/^\/status Ustaw dostępność i status/),
      expect.stringMatching(/^\/status How the dice are doing .*Dice · dice$/),
    ]);
    expect(screen.getByRole("status")).toHaveTextContent("Więcej niż jedna komenda nazywa się /status.");
    expect(field).not.toHaveAttribute("aria-activedescendant");
    await user.keyboard("{Enter}");
    await user.keyboard("{Tab}");
    expect(openStatus).not.toHaveBeenCalled();
    expect(invokeBot).not.toHaveBeenCalled();
    expect(field).toHaveValue("/status");

    // The member picks Dice's.
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await waitFor(() => expect(invokeBot).toHaveBeenCalledTimes(1));
    expect(invokeBot.mock.calls[0]?.[0]).toBe(BOT_STATUS);
    expect(openStatus).not.toHaveBeenCalled();
  });

  it("lets the member pick the client's command from the same list", async () => {
    const openStatus = vi.fn();
    const { user, field, invokeBot } = setup([BOT_STATUS], { openStatus });

    await user.type(field, "/status");
    await user.click(options()[0]!);

    expect(openStatus).toHaveBeenCalledTimes(1);
    expect(invokeBot).not.toHaveBeenCalled();
  });

  it("lets the member pick with the arrow keys from either end", async () => {
    const openStatus = vi.fn();
    const { user, field } = setup([BOT_STATUS], { openStatus });

    await user.type(field, "/status");
    await user.keyboard("{ArrowUp}");

    expect(options()[1]).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowUp}{Enter}");
    expect(openStatus).toHaveBeenCalledTimes(1);
  });

  it("is a clash by the Polish name too, as with a bot's kod against the client's code block", async () => {
    const { user, field, invokeBot } = setup([BOT_KOD]);

    await user.type(field, "/kod");

    expect(listed()).toEqual([
      expect.stringMatching(/^\/kod Wyślij jako blok kodu/),
      expect.stringMatching(/^\/kod A code for the door .*Doorman · doorman$/),
    ]);
    await user.keyboard("{Enter}");
    expect(invokeBot).not.toHaveBeenCalled();
    expect(screen.queryByRole("group", { name: /Komenda/ })).toBeNull();
  });

  it("is a clash by the English name of the client's command as well", async () => {
    const { user, field } = setup([botCommand({ name: "code", description: "Door code", options: [] })]);

    await user.type(field, "/code");

    expect(options()).toHaveLength(2);
    expect(screen.getByRole("status")).toBeInTheDocument();
  });

  it("does not take the command up for a space after the name, since more than one answers to it", async () => {
    const { user, field } = setup([BOT_KOD]);

    await user.type(field, "/kod ");

    // Neither the client's /kod nor the bot's is in the field with its arguments.
    expect(screen.queryByRole("group", { name: /Komenda/ })).toBeNull();
    expect(field).toHaveValue("/kod ");
  });

  it("is a clash between two bots, which show under their own names and slugs", async () => {
    const { user, field, invokeBot } = setup([DICE, OTHER_RZUT]);

    await user.type(field, "/rzut ");

    expect(screen.queryByRole("group", { name: /Komenda/ })).toBeNull();
    await user.clear(field);
    await user.type(field, "/rzut");
    expect(listed().map((row) => row?.match(/(\S+ · \S+)$/)?.[1])).toEqual(["Dice · dice", "Casino · casino"]);
    await user.keyboard("{Enter}");
    expect(invokeBot).not.toHaveBeenCalled();
  });

  it("is no clash for a name that only one command answers to: the first is chosen as ever", async () => {
    const { user, field } = setup([DICE]);

    await user.type(field, "/rzut");

    expect(screen.queryByRole("status")).toBeNull();
    expect(options()[0]).toHaveAttribute("aria-selected", "true");
  });

  it("takes a bot's command up for a space after its name when it alone answers to it and has options", async () => {
    const { user, field } = setup([DICE]);

    await user.type(field, "/rzut ");

    expect(screen.getByRole("group", { name: "Komenda /rzut" })).toBeInTheDocument();
  });
});

describe("the same clash in English", () => {
  const english = (text: string, values?: Record<string, string | number>) => translateMessage("en", text as MessageKey, values);
  const inEnglish = (bots: readonly BotCommand[]) => setup(bots, { openStatus: vi.fn() }, { locale: "en", t: english });

  it("lists the client's status and a bot's status for the member to pick from, and runs neither", async () => {
    const { user, field, invokeBot } = inEnglish([BOT_STATUS]);

    await user.type(field, "/status");

    expect(options()).toHaveLength(2);
    expect(screen.getByRole("status")).toHaveTextContent("More than one command is called /status.");
    await user.keyboard("{Enter}");
    expect(invokeBot).not.toHaveBeenCalled();
  });

  it("is no clash for a bot's kod, which is only the Polish name of the client's code block", async () => {
    const { user, field } = inEnglish([BOT_KOD]);

    await user.type(field, "/kod");
    expect(options()).toHaveLength(1);
    expect(screen.queryByRole("status")).toBeNull();
    await user.keyboard(" ");

    // Alone in its name, it is taken up for the space, with its field.
    expect(await screen.findByRole("group", { name: "Command /kod" })).toBeInTheDocument();
  });

  it("is a clash for a bot's code, which is the client's English name", async () => {
    const { user, field } = inEnglish([botCommand({ name: "code", description: "Door code", options: [] })]);

    await user.type(field, "/code");

    expect(options()).toHaveLength(2);
  });
});

describe("a slash word that matches nothing", () => {
  it("is sent as typed, bots or no bots", async () => {
    const { user, field, onSubmit, invokeBot } = setup([DICE, BOT_STATUS]);

    await user.type(field, "/rzutt 2d6");
    expect(commandList()).toBeNull();
    await user.keyboard("{Enter}");

    expect(onSubmit).toHaveBeenLastCalledWith("/rzutt 2d6");
    expect(invokeBot).not.toHaveBeenCalled();
  });
});

describe("the bot's card from the command list", () => {
  it("opens from the bot's line in the hint of its command, beside the control that was pressed", async () => {
    const { user, field, openBot } = setup([DICE]);
    await user.type(field, "/rzut");

    const card = screen.getByRole("button", { name: "Otwórz kartę bota Dice" });
    await user.click(card);

    expect(openBot).toHaveBeenCalledExactlyOnceWith(DICE.bot, card);
    // The list stays and the field keeps the focus, so nothing was sent or lost.
    expect(field).toHaveFocus();
    expect(commandList()).not.toBeNull();
  });

  it("opens from the command in the field too, before anything is sent", async () => {
    const { user, field, openBot, invokeBot } = setup([DICE]);
    await user.type(field, "/rzut ");

    await user.click(screen.getByRole("button", { name: "Otwórz kartę bota Dice" }));

    expect(openBot).toHaveBeenCalledTimes(1);
    expect(invokeBot).not.toHaveBeenCalled();
  });

  it("is reached from the command in the field by the keyboard: Shift+Tab from the first field, and Escape leaves", async () => {
    const { user, field, openBot } = setup([DICE]);
    await user.type(field, "/rzut ");
    await nextFrame();
    expect(screen.getByRole("textbox", { name: "dice" })).toHaveFocus();

    await user.keyboard("{Shift>}{Tab}{/Shift}");
    const card = screen.getByRole("button", { name: "Otwórz kartę bota Dice" });
    expect(card).toHaveFocus();
    await user.keyboard("{Enter}");
    expect(openBot).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(screen.queryByRole("group", { name: "Komenda /rzut" })).toBeNull();
  });

  it("has no hint button for the client's own commands", async () => {
    const { user, field } = setup([DICE]);

    await user.type(field, "/kod");

    expect(screen.queryByRole("button", { name: /Otwórz kartę bota/ })).toBeNull();
  });
});

describe("a command put back after it ended without an answer", () => {
  it("is in the field again with what was typed, and the host is told it was taken", async () => {
    const onPutBack = vi.fn();
    const { field } = setup([DICE], {
      putBack: { key: "q9", installationId: "n4", name: "rzut", values: { dice: "2d6", times: "3", loud: "" } },
      onPutBack,
    });

    expect(await screen.findByRole("group", { name: "Komenda /rzut" })).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "dice" })).toHaveValue("2d6");
    expect(screen.getByRole("textbox", { name: "times" })).toHaveValue("3");
    expect(onPutBack).toHaveBeenCalledExactlyOnceWith("q9");
    expect(field).toHaveValue("");
  });

  it("is dropped, and still taken, when the list has come and the bot no longer offers the command", async () => {
    const onPutBack = vi.fn();
    setup([BOT_KOD], {
      putBack: { key: "q9", installationId: "n4", name: "rzut", values: { dice: "2d6" } },
      onPutBack,
    });

    await waitFor(() => expect(onPutBack).toHaveBeenCalledWith("q9"));
    expect(screen.queryByRole("group", { name: /Komenda/ })).toBeNull();
  });

  it("waits for the list of a channel just opened, and goes back into the field once the command is in it", async () => {
    const onPutBack = vi.fn();
    const putBack = { key: "q9", installationId: "n4", name: "rzut", values: { dice: "2d6" } };
    const { rerender } = setup([], { putBack, onPutBack });
    await nextFrame();
    expect(onPutBack).not.toHaveBeenCalled();

    rerender(
      <Composer
        channelName="general"
        chips={[]}
        onSubmit={vi.fn()}
        onRemoveChip={vi.fn()}
        onRetryChip={vi.fn()}
        onReorderChips={vi.fn()}
        commandHost={{ bots: [DICE], invokeBot: vi.fn(), putBack, onPutBack }}
      />,
    );

    expect(await screen.findByRole("textbox", { name: "dice" })).toHaveValue("2d6");
    expect(onPutBack).toHaveBeenCalledExactlyOnceWith("q9");
  });

  it("goes back as text when the command takes nothing, so Enter takes it from the list", async () => {
    const onPutBack = vi.fn();
    const { field, invokeBot, user } = setup([BOT_STATUS], {
      putBack: { key: "q9", installationId: "n5", name: "status", values: {} },
      onPutBack,
    });

    await waitFor(() => expect(field).toHaveValue("/status"));
    expect(onPutBack).toHaveBeenCalledExactlyOnceWith("q9");
    expect(screen.queryByRole("group", { name: /Komenda/ })).toBeNull();
    await nextFrame();
    expect(field).toHaveFocus();
    await user.keyboard("{ArrowDown}{ArrowDown}{Enter}");
    await waitFor(() => expect(invokeBot).toHaveBeenCalledTimes(1));
  });
});

describe("the bots' commands on the phone", () => {
  it("are rows of a group in the sheet, and a tap opens the command in the field", async () => {
    const { user, field, invokeBot } = setup([DICE, BOT_STATUS], { openPinned: vi.fn() });
    screen.getByRole("button", { name: "Formatowanie" }).style.display = "none";

    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));
    const sheet = screen.getByRole("dialog", { name: "Komendy i dodawanie" });
    const rows = within(within(sheet).getByRole("group", { name: "Boty" })).getAllByRole("button");
    expect(rows.map((row) => row.textContent?.replace(/\s+/g, " ").trim())).toEqual([
      "/rzut Dice · dice",
      "/status Dice · dice",
    ]);

    await user.click(rows[1]!);
    // Even a command with nothing to fill in shows who gets it before it is sent.
    expect(await screen.findByRole("group", { name: "Komenda /status" })).toBeInTheDocument();
    expect(invokeBot).not.toHaveBeenCalled();
    await user.click(run());
    await waitFor(() => expect(invokeBot).toHaveBeenCalledTimes(1));
    expect(field).toBeInTheDocument();
  });

  it("are found by the sheet's search by name, description, bot and slug", async () => {
    const { user } = setup([DICE, BOT_KOD]);
    screen.getByRole("button", { name: "Formatowanie" }).style.display = "none";
    await user.click(screen.getByRole("button", { name: "Komendy i dodawanie" }));
    const sheet = screen.getByRole("dialog", { name: "Komendy i dodawanie" });
    // The sheet takes the focus itself a frame after it opens; typing waits for that.
    await nextFrame();

    await user.type(within(sheet).getByRole("searchbox"), "doorman");

    const rows = within(within(sheet).getByRole("group", { name: "Boty" })).getAllByRole("button");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent("/kod");
  });
});
