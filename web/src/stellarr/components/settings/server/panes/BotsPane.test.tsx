import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { formatShortDate } from "@/components/settings/paneFormat";
import { ANSWERS, BotRefusedError, DIRECT, MENTIONS, POSTS, READS, type BotChange, type BotRefusalReason } from "@/ports";
import { answerConfirm, renderInConfirm, renderWithConfirm } from "@/test/confirm";
import {
  BOT_CHANNELS,
  availableBot,
  installedBot,
  pending,
} from "@/test/bots";
import { polishAsRead as t } from "@/test/translators";

import { BotsPane, type BotsPaneProps } from "./BotsPane";
import { isolate } from "./bots/botText";

function props(overrides: Partial<BotsPaneProps> = {}): BotsPaneProps {
  return {
    entries: [availableBot()],
    failed: false,
    channels: BOT_CHANNELS,
    onShow: vi.fn(),
    onInstall: vi.fn(async () => installedBot()),
    onChannels: vi.fn(async () => installedBot()),
    onAccept: vi.fn(async () => installedBot()),
    onUninstall: vi.fn(async () => {}),
    ...overrides,
  };
}

const NAME = isolate("Dice");
const WAITING_OPERATOR = { name: "Dice Hosting", url: "https://hosting.example" };

describe("the bots pane: the catalog", () => {
  it("asks for the list once when it opens, and says it is loading until the list arrives", () => {
    const p = props({ entries: null });
    const { rerender } = renderInConfirm(<BotsPane {...p} />);

    expect(screen.getByRole("status")).toHaveTextContent(t("srv.bots.loading"));
    expect(p.onShow).toHaveBeenCalledTimes(1);

    rerender(<BotsPane {...p} entries={[availableBot()]} />);
    expect(p.onShow).toHaveBeenCalledTimes(1);
  });

  it("says the list could not be loaded and tries again on request", async () => {
    const user = userEvent.setup();
    const p = props({ entries: null, failed: true });
    renderWithConfirm(<BotsPane {...p} />);

    expect(screen.getByRole("alert")).toHaveTextContent(t("srv.bots.loadFailed"));
    await user.click(screen.getByRole("button", { name: t("common.retry") }));

    expect(p.onShow).toHaveBeenCalledTimes(2);
  });

  it("says that the instance's owner has admitted no bot, when the catalog is empty", () => {
    renderWithConfirm(<BotsPane {...props({ entries: [] })} />);

    expect(screen.getByText(t("srv.bots.empty"))).toBeVisible();
    expect(screen.queryByRole("button", { name: /Install|Zainstaluj/ })).toBeNull();
  });

  it("lists a bot that is not installed with its name, description, author and operator, whether it is online, and an install button", () => {
    renderWithConfirm(<BotsPane {...props()} />);

    expect(screen.getByText("Dice")).toBeVisible();
    expect(screen.getByText("Roll dice in a channel.")).toBeVisible();
    expect(screen.getByText(new RegExp(t("srv.bots.byBoth", { name: isolate("Dice Club") })))).toBeVisible();
    expect(screen.getByText(new RegExp(t("srv.bots.online")))).toBeVisible();
    expect(screen.getByText(new RegExp(t("srv.bots.state.none")))).toBeVisible();
    expect(screen.getByRole("button", { name: t("srv.bots.installLabel", { name: NAME }) })).toBeEnabled();
  });

  it("names both the author and the operator in the list when they differ, and says a bot that is offline is", () => {
    renderWithConfirm(
      <BotsPane {...props({ entries: [availableBot({ operator: WAITING_OPERATOR, online: false })] })} />,
    );

    expect(
      screen.getByText(
        new RegExp(t("srv.bots.by", { author: isolate("Dice Club"), operator: isolate("Dice Hosting") })),
      ),
    ).toBeVisible();
    expect(screen.getByText(new RegExp(t("srv.bots.offline")))).toBeVisible();
  });

  it("says in the list that an installed bot the instance's owner turned off is turned off, not offline", () => {
    renderWithConfirm(<BotsPane {...props({ entries: [installedBot({}, { enabled: false, online: false })] })} />);

    expect(screen.getByText(new RegExp(t("srv.bots.disabled")))).toBeVisible();
    expect(screen.queryByText(new RegExp(t("srv.bots.offline")))).toBeNull();
  });

  it("still says offline for an enabled bot that is installed and has no worker", () => {
    renderWithConfirm(<BotsPane {...props({ entries: [installedBot({}, { enabled: true, online: false })] })} />);

    expect(screen.getByText(new RegExp(t("srv.bots.offline")))).toBeVisible();
    expect(screen.queryByText(new RegExp(t("srv.bots.disabled")))).toBeNull();
  });

  it.each([
    ["active", "srv.bots.state.active"],
    ["needs-channel", "srv.bots.state.needsChannel"],
    ["awaiting-revision", "srv.bots.state.awaitingRevision"],
    ["awaiting-operator", "srv.bots.state.awaitingOperator"],
  ] as const)("says in the list that an installation is %s", (state, label) => {
    renderWithConfirm(<BotsPane {...props({ entries: [installedBot({ state })] })} />);

    expect(screen.getByText(new RegExp(t(label)))).toBeVisible();
    expect(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) })).toBeEnabled();
  });
});

describe("the bots pane: the install review", () => {
  async function openReview(overrides: Partial<BotsPaneProps> = {}, app = {}) {
    const user = userEvent.setup();
    const p = props({ entries: [availableBot(app)], ...overrides });
    renderWithConfirm(<BotsPane {...p} />);
    await user.click(screen.getByRole("button", { name: t("srv.bots.installLabel", { name: NAME }) }));
    return { user, p };
  }

  it("shows the review before anything is sent, with the commands and their options", async () => {
    const { p } = await openReview();

    expect(screen.getByRole("region", { name: t("srv.bots.review.title", { name: NAME }) })).toBeVisible();
    const commands = screen.getByRole("list", { name: t("srv.bots.commands") });
    expect(within(commands).getByText("roll")).toBeVisible();
    expect(within(commands).getByText("Roll dice, for example 2d6.")).toBeVisible();
    expect(within(commands).getByText("dice")).toBeVisible();
    expect(within(commands).getByText("Dice expression")).toBeVisible();
    expect(within(commands).getByText(new RegExp(t("srv.bots.type.string")))).toBeVisible();
    expect(p.onInstall).not.toHaveBeenCalled();
  });

  it("says what a command sends to the operator, what it does not, and that the reply is visible to the channel", async () => {
    await openReview();

    expect(screen.getByText(t("srv.bots.review.sends", { operator: isolate("Dice Club") }))).toBeVisible();
    expect(screen.getByText(t("srv.bots.review.sendsNot"))).toBeVisible();
    expect(screen.getByText(t("srv.bots.review.reply"))).toBeVisible();
  });

  it("shows one line for who made it and runs it when they are the same", async () => {
    await openReview();

    expect(screen.getByText(t("srv.bots.review.madeAndRunBy"))).toBeVisible();
    expect(screen.queryByText(t("srv.bots.review.runBy"))).toBeNull();
    expect(screen.getByRole("link", { name: "https://dice.example" })).toHaveAttribute("href", "https://dice.example");
  });

  it("shows the author and the operator both, visibly, when they differ, and warns about the operator", async () => {
    await openReview({}, { operator: WAITING_OPERATOR });

    expect(screen.getByText(t("srv.bots.review.madeBy"))).toBeVisible();
    expect(screen.getByText(t("srv.bots.review.runBy"))).toBeVisible();
    expect(screen.getByText("Dice Club")).toBeVisible();
    expect(screen.getByText("Dice Hosting")).toBeVisible();
    expect(screen.getByRole("link", { name: "https://hosting.example" })).toBeVisible();
    expect(screen.getByRole("note")).toHaveTextContent(
      t("srv.bots.review.differs", { operator: isolate("Dice Hosting") }),
    );
    expect(screen.getByText(t("srv.bots.review.sends", { operator: isolate("Dice Hosting") }))).toBeVisible();
  });

  it("never links an address that is not https", async () => {
    await openReview({}, { operator: { name: "Odd", url: "javascript:alert(1)" } });

    expect(screen.queryByRole("link", { name: /javascript/ })).toBeNull();
    expect(screen.getByText("javascript:alert(1)")).toBeVisible();
  });

  it("starts with no channel chosen and cannot install until one is", async () => {
    const { user, p } = await openReview();
    const install = screen.getByRole("button", { name: t("srv.bots.install") });

    expect(screen.getAllByRole("checkbox")).toHaveLength(2);
    for (const box of screen.getAllByRole("checkbox")) expect(box).not.toBeChecked();
    expect(install).toBeDisabled();

    await user.click(screen.getByRole("checkbox", { name: "#general" }));
    expect(install).toBeEnabled();
    await user.click(screen.getByRole("checkbox", { name: "#general" }));
    expect(install).toBeDisabled();
    expect(p.onInstall).not.toHaveBeenCalled();
  });

  it("installs for the channels chosen, in the server's order, and says it is done", async () => {
    const { user, p } = await openReview();

    await user.click(screen.getByRole("checkbox", { name: "#general" }));
    await user.click(screen.getByRole("checkbox", { name: "#games" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: ["c-games", "c-general"] });
    expect(await screen.findByText(t("srv.bots.done.installed", { name: NAME }))).toBeVisible();
    expect(screen.getByRole("region", { name: t("srv.bots.title") })).toBeVisible();
  });

  it("says nothing of messages of its own for a bot that only answers", async () => {
    await openReview();

    expect(screen.queryByRole("region", { name: t("srv.bots.review.postsTitle") })).toBeNull();
    expect(screen.queryByRole("region", { name: t("srv.bots.messageChannels") })).toBeNull();
  });

  it("says what a bot that posts on its own may do, and installs it for the channels chosen for that", async () => {
    const { user, p } = await openReview({}, { permissions: [POSTS], commands: [] });

    const posts = screen.getByRole("region", { name: t("srv.bots.review.postsTitle") });
    expect(within(posts).getByText(t("srv.bots.review.posts"))).toBeVisible();
    expect(within(posts).getByText(t("srv.bots.review.postsNot", { operator: isolate("Dice Club") }))).toBeVisible();
    // It has no commands, so nothing is said of them.
    expect(screen.queryByRole("region", { name: t("srv.bots.commands") })).toBeNull();
    expect(screen.queryByRole("region", { name: t("srv.bots.review.sendsTitle") })).toBeNull();
    expect(screen.queryByRole("region", { name: t("srv.bots.channels") })).toBeNull();

    const install = screen.getByRole("button", { name: t("srv.bots.install") });
    expect(install).toBeDisabled();
    expect(screen.getByText(t("srv.bots.review.needsChannel"))).toBeVisible();
    await user.click(screen.getByRole("checkbox", { name: "#general" }));
    expect(screen.queryByText(t("srv.bots.review.needsChannel"))).toBeNull();
    await user.click(install);

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", { messageChannelIds: ["c-general"] });
  });

  it("lets a bot that does both answer in some channels and post in others", async () => {
    const { user, p } = await openReview({}, { permissions: [ANSWERS, POSTS] });
    const answers = screen.getByRole("region", { name: t("srv.bots.channels") });
    const posts = screen.getByRole("region", { name: t("srv.bots.messageChannels") });

    await user.click(within(answers).getByRole("checkbox", { name: "#games" }));
    expect(within(posts).getByRole("checkbox", { name: "#games" })).not.toBeChecked();
    await user.click(within(posts).getByRole("checkbox", { name: "#general" }));
    // The first list is out of sight beside the button, so the count of both is there.
    await user.click(within(posts).getByRole("checkbox", { name: "#games" }));
    expect(screen.getByText(t("srv.bots.review.chosen", { commands: 1, messages: 2 }))).toBeVisible();
    await user.click(within(posts).getByRole("checkbox", { name: "#games" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", {
      channelIds: ["c-games"],
      messageChannelIds: ["c-general"],
    });
  });

  it("names what a bot that is talked to may do in the words every client uses, and installs it where it can be called", async () => {
    const { user, p } = await openReview({}, { permissions: [MENTIONS, READS], commands: [] });

    const asks = screen.getByRole("list", { name: t("srv.bots.review.callsAsks") });
    expect(within(asks).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Odpowiadać, gdy ktoś napisze @dice albo odpowie na jego wiadomość",
      "Czytać ostatnie wiadomości z kanału, gdy ktoś go tam zawoła, razem z imionami, godzinami i załącznikami",
    ]);
    // It has no commands, so nothing is said of them.
    expect(screen.queryByRole("region", { name: t("srv.bots.commands") })).toBeNull();

    const channels = screen.getByRole("region", { name: "Kanały, na których można go zawołać" });
    await user.click(within(channels).getByRole("checkbox", { name: "#general" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: ["c-general"] });
  });

  it("installs a bot that only answers in private without a channel, once it was said what it receives there", async () => {
    const { user, p } = await openReview({}, { permissions: [DIRECT], commands: [] });

    const asks = screen.getByRole("list", { name: t("srv.bots.review.callsAsks") });
    expect(within(asks).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Odpowiadać członkom, którzy napiszą do niego prywatnie",
    ]);
    expect(screen.getByText(t("srv.bots.review.direct", { operator: isolate("Dice Club") }))).toBeVisible();
    expect(screen.queryByRole("checkbox")).toBeNull();
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", {});
  });

  it("lets a bot that also answers in private be installed with no channel, and says what that means", async () => {
    const { user, p } = await openReview({}, { permissions: [MENTIONS, DIRECT], commands: [] });

    expect(screen.getByText(t("srv.bots.review.onlyPrivate"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(p.onInstall).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: [] });
  });

  it("does not say of a bot that reads the channel that a command keeps other messages from it", async () => {
    await openReview({}, { permissions: [ANSWERS, READS] });

    expect(screen.queryByText(t("srv.bots.review.sendsNot"))).toBeNull();
    expect(screen.getByText(t("srv.bots.review.sendsNotReads"))).toBeVisible();
  });

  it("stays on the review when the person was sent to confirm a second step instead", async () => {
    const onInstall = vi.fn(async () => undefined);
    const { user } = await openReview({ onInstall });

    await user.click(screen.getByRole("checkbox", { name: "#games" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(onInstall).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("region", { name: t("srv.bots.review.title", { name: NAME }) })).toBeVisible();
    expect(screen.queryByText(t("srv.bots.done.installed", { name: NAME }))).toBeNull();
    expect(screen.getByRole("button", { name: t("srv.bots.install") })).toBeEnabled();
  });

  it("goes back to the list without sending anything when cancelled", async () => {
    const { user, p } = await openReview();

    await user.click(screen.getByRole("button", { name: t("common.cancel") }));

    expect(screen.getByRole("region", { name: t("srv.bots.title") })).toBeVisible();
    expect(p.onInstall).not.toHaveBeenCalled();
  });

  it("says there is no channel to choose when the server has no text channel", async () => {
    await openReview({ channels: [] });

    expect(screen.getByText(t("srv.bots.noChannels"))).toBeVisible();
    expect(screen.getByRole("button", { name: t("srv.bots.install") })).toBeDisabled();
  });

  it("keeps every note out of the box of rows: a note in it is a row of its own, not a bare paragraph", async () => {
    await openReview({}, { operator: WAITING_OPERATOR });

    expect(document.querySelector(".sec-list > .set-note")).toBeNull();
    const rows = screen.getByRole("region", { name: t("srv.bots.review.title", { name: NAME }) });
    expect(within(rows).getByRole("note").className).toContain("acc-security-item");
    expect(within(rows).getByText("Roll dice in a channel.").closest("p")?.className).toContain("acc-security-item");
  });
});

describe("the bots pane: an installed bot", () => {
  async function openManage(entry = installedBot(), overrides: Partial<BotsPaneProps> = {}) {
    const user = userEvent.setup();
    const p = props({ entries: [entry], ...overrides });
    renderWithConfirm(<BotsPane {...p} />);
    await user.click(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) }));
    return { user, p };
  }

  it("explains that a bot the instance's owner turned off has no commands until it is turned on again", async () => {
    await openManage(installedBot({}, { enabled: false, online: false }));

    expect(screen.getByText(t("srv.bots.explain.disabled"))).toBeVisible();
    expect(screen.getByText(t("srv.bots.disabled"))).toBeVisible();
    expect(screen.queryByText(t("srv.bots.offline"))).toBeNull();
  });

  it("does not explain a disabled bot for one that is enabled", async () => {
    await openManage(installedBot({}, { enabled: true, online: false }));

    expect(screen.queryByText(t("srv.bots.explain.disabled"))).toBeNull();
    expect(screen.getByText(t("srv.bots.offline"))).toBeVisible();
  });

  it("shows the channels it answers in ticked, and the revision and operator that were accepted", async () => {
    await openManage();

    expect(screen.getByRole("checkbox", { name: "#games" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "#general" })).not.toBeChecked();
    expect(screen.getByText(t("srv.bots.explain.active"))).toBeVisible();
    expect(screen.getByText("1.0.0")).toBeVisible();
  });

  it("explains an installation that needs a channel, and lets the owner save an empty selection", async () => {
    const { user, p } = await openManage(installedBot({ state: "active", channelIds: ["c-games"] }));

    await user.click(screen.getByRole("checkbox", { name: "#games" }));

    expect(screen.getByText(t("srv.bots.manage.channelsEmpty"))).toBeVisible();
    await user.click(screen.getByRole("button", { name: t("srv.bots.manage.saveChannels") }));

    expect(p.onChannels).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: [] });
    expect(await screen.findByText(t("srv.bots.done.channels", { name: NAME }))).toBeVisible();
  });

  it("shows and saves the channels a bot posts in apart from the ones it answers in", async () => {
    const { user, p } = await openManage(
      installedBot({ permissions: [ANSWERS, POSTS], channelIds: ["c-games"], messageChannelIds: ["c-general"] }),
    );
    const posts = screen.getByRole("region", { name: t("srv.bots.messageChannels") });

    expect(within(posts).getByRole("checkbox", { name: "#general" })).toBeChecked();
    expect(within(posts).getByRole("checkbox", { name: "#games" })).not.toBeChecked();
    await user.click(within(posts).getByRole("checkbox", { name: "#general" }));
    expect(within(posts).getByText(t("srv.bots.manage.messageChannelsEmpty"))).toBeVisible();
    await user.click(within(posts).getByRole("button", { name: t("srv.bots.manage.saveChannels") }));

    expect(p.onChannels).toHaveBeenCalledExactlyOnceWith("a-dice", { messageChannelIds: [] });
  });

  it("says what an installed bot that is talked to may do, and saves the channels it can be called in", async () => {
    const { user, p } = await openManage(
      installedBot({ permissions: [MENTIONS], channelIds: ["c-games"] }, { permissions: [MENTIONS], commands: [] }),
    );

    const may = screen.getByRole("list", { name: t("srv.bots.manage.callsMay") });
    expect(within(may).getAllByRole("listitem").map((item) => item.textContent)).toEqual([
      "Odpowiadać, gdy ktoś napisze @dice albo odpowie na jego wiadomość",
    ]);
    const channels = screen.getByRole("region", { name: t("srv.bots.channels") });
    await user.click(within(channels).getByRole("checkbox", { name: "#general" }));
    await user.click(within(channels).getByRole("button", { name: t("srv.bots.manage.saveChannels") }));

    expect(p.onChannels).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: ["c-games", "c-general"] });
  });

  it("speaks of no channel for a bot that works without one, since members write to it in private", async () => {
    await openManage(
      installedBot({ permissions: [DIRECT], channelIds: [] }, { permissions: [DIRECT], commands: [] }),
    );

    expect(screen.getByText(t("srv.bots.explain.activeDirect"))).toBeVisible();
    expect(screen.queryByRole("region", { name: t("srv.bots.channels") })).toBeNull();
  });

  it("offers only the channels for what the accepted revision may do", async () => {
    await openManage(installedBot({}, { permissions: [ANSWERS, POSTS] }));

    expect(screen.getByRole("region", { name: t("srv.bots.channels") })).toBeVisible();
    expect(screen.queryByRole("region", { name: t("srv.bots.messageChannels") })).toBeNull();
  });

  it("explains needs-channel: the bot stays installed and exposes nothing", async () => {
    await openManage(installedBot({ state: "needs-channel", channelIds: [] }));

    expect(screen.getByRole("status")).toHaveTextContent(t("srv.bots.explain.needsChannel"));
  });

  it("explains awaiting-revision, says when the revision stopped, and offers to accept the newer one", async () => {
    const { user, p } = await openManage(installedBot({ state: "awaiting-revision", pending: pending() }));

    expect(screen.getByRole("status")).toHaveTextContent(t("srv.bots.explain.awaitingRevision"));
    expect(
      screen.getByText(
        t("srv.bots.revision.stopped", { version: "1.0.0", date: formatShortDate("2026-12-20T12:00:00Z", "pl") }),
      ),
    ).toBeVisible();

    await user.click(screen.getByRole("button", { name: t("srv.bots.revision.accept", { version: "1.1.0" }) }));
    expect(p.onAccept).toHaveBeenCalledExactlyOnceWith("a-dice", { version: "1.1.0" });
  });

  it("explains awaiting-operator, and shows the new operator's name and address beside the one that was accepted", async () => {
    await openManage(
      installedBot({ state: "awaiting-operator" }, { operator: WAITING_OPERATOR }),
    );

    expect(screen.getByRole("status")).toHaveTextContent(t("srv.bots.explain.awaitingOperator"));
    const card = screen.getByRole("region", { name: t("srv.bots.operator.title") });
    expect(within(card).getByText("Dice Hosting")).toBeVisible();
    expect(within(card).getByText("https://hosting.example")).toBeVisible();
    expect(within(card).getByText("Dice Club")).toBeVisible();
  });

  it("accepts the operator that was shown, and nothing else", async () => {
    const { user, p } = await openManage(
      installedBot({ state: "awaiting-operator" }, { operator: WAITING_OPERATOR }),
    );

    await user.click(screen.getByRole("button", { name: t("srv.bots.operator.accept") }));

    expect(p.onAccept).toHaveBeenCalledExactlyOnceWith("a-dice", { operator: WAITING_OPERATOR });
    expect(await screen.findByText(t("srv.bots.done.accepted", { name: NAME }))).toBeVisible();
  });

  it("shows a revision that waits before its limit, with the day it stops working, though the bot still works", async () => {
    await openManage(installedBot({ state: "active", pending: pending() }));

    expect(screen.getByText(t("srv.bots.explain.active"))).toBeVisible();
    const card = screen.getByRole("region", { name: t("srv.bots.revision.title", { version: "1.1.0" }) });
    expect(
      within(card).getByText(
        t("srv.bots.revision.stops", { version: "1.0.0", date: formatShortDate("2026-12-20T12:00:00Z", "pl") }),
      ),
    ).toBeVisible();
  });

  it("shows both the operator and the revision that wait when the state is the operator's", async () => {
    await openManage(
      installedBot({ state: "awaiting-operator", pending: pending() }, { operator: WAITING_OPERATOR }),
    );

    expect(screen.getByRole("region", { name: t("srv.bots.operator.title") })).toBeVisible();
    expect(screen.getByRole("region", { name: t("srv.bots.revision.title", { version: "1.1.0" }) })).toBeVisible();
  });

  const CHANGES: readonly [string, BotChange, string][] = [
    ["a new name", { what: "name", command: null, option: null, permission: null }, t("srv.bots.change.name")],
    ["the bot's description", { what: "description", command: null, option: null, permission: null }, t("srv.bots.change.description")],
    [
      "a command's description",
      { what: "description", command: "roll", option: null, permission: null },
      t("srv.bots.change.descriptionCommand", { command: isolate("/roll") }),
    ],
    [
      "an option's description",
      { what: "description", command: "roll", option: "dice", permission: null },
      t("srv.bots.change.descriptionOption", { command: isolate("/roll"), option: isolate("dice") }),
    ],
    ["the author's details", { what: "author", command: null, option: null, permission: null }, t("srv.bots.change.author")],
    [
      "an added command",
      { what: "command.added", command: "coin", option: null, permission: null },
      t("srv.bots.change.commandAdded", { command: isolate("/coin") }),
    ],
    [
      "a removed command",
      { what: "command.removed", command: "roll", option: null, permission: null },
      t("srv.bots.change.commandRemoved", { command: isolate("/roll") }),
    ],
    [
      "an added option",
      { what: "option.added", command: "roll", option: "sides", permission: null },
      t("srv.bots.change.optionAdded", { command: isolate("/roll"), option: isolate("sides") }),
    ],
    [
      "a removed option",
      { what: "option.removed", command: "roll", option: "dice", permission: null },
      t("srv.bots.change.optionRemoved", { command: isolate("/roll"), option: isolate("dice") }),
    ],
    [
      "a changed type",
      { what: "option.type", command: "roll", option: "dice", permission: null },
      t("srv.bots.change.optionType", { command: isolate("/roll"), option: isolate("dice") }),
    ],
    [
      "a changed requirement",
      { what: "option.required", command: "roll", option: "dice", permission: null },
      t("srv.bots.change.optionRequired", { command: isolate("/roll"), option: isolate("dice") }),
    ],
    ["an added permission", { what: "permission.added", command: null, option: null, permission: null }, t("srv.bots.change.permissionAdded")],
    [
      "a removed permission",
      { what: "permission.removed", command: null, option: null, permission: null },
      t("srv.bots.change.permissionRemoved"),
    ],
    [
      "the permission to answer commands",
      { what: "permission.added", command: null, option: null, permission: ANSWERS },
      t("srv.bots.change.mayAnswer"),
    ],
    [
      "the permission to answer commands, given up",
      { what: "permission.removed", command: null, option: null, permission: ANSWERS },
      t("srv.bots.change.mayNotAnswer"),
    ],
    [
      "the permission to post",
      { what: "permission.added", command: null, option: null, permission: POSTS },
      t("srv.bots.change.mayPost"),
    ],
    [
      "the permission to post, given up",
      { what: "permission.removed", command: null, option: null, permission: POSTS },
      t("srv.bots.change.mayNotPost"),
    ],
    [
      "the permission to answer to its name",
      { what: "permission.added", command: null, option: null, permission: MENTIONS },
      t("srv.bots.change.permissionGained", { permission: "Odpowiadać, gdy ktoś napisze @dice albo odpowie na jego wiadomość" }),
    ],
    [
      "the permission to read the channel, given up",
      { what: "permission.removed", command: null, option: null, permission: READS },
      t("srv.bots.change.permissionLost", { permission: "Czytać ostatnie wiadomości z kanału, gdy ktoś go tam zawoła, razem z imionami, godzinami i załącznikami" }),
    ],
    ["a change it has no word for", { what: "other", command: null, option: null, permission: null }, t("srv.bots.change.other")],
  ];

  it.each(CHANGES)("words %s for a person", async (_name, change, sentence) => {
    await openManage(
      installedBot({ pending: pending({ difference: { kind: "consent", changes: [change] } }) }),
    );

    const list = screen.getByRole("list", { name: t("srv.bots.revision.differencesLabel") });
    expect(within(list).getByText(sentence)).toBeVisible();
  });

  it("lists every difference of a revision, in the order the server gave them", async () => {
    await openManage(
      installedBot({
        pending: pending({
          difference: { kind: "consent", changes: CHANGES.slice(5, 8).map(([, change]) => change) },
        }),
      }),
    );

    const items = within(screen.getByRole("list", { name: t("srv.bots.revision.differencesLabel") })).getAllByRole("listitem");
    expect(items.map((item) => item.textContent)).toEqual(CHANGES.slice(5, 8).map(([, , sentence]) => sentence));
  });

  it("asks before it uninstalls, uninstalls once confirmed and says so", async () => {
    const { user, p } = await openManage();

    await user.click(screen.getByRole("button", { name: t("srv.bots.uninstallLabel", { name: NAME }) }));
    expect(p.onUninstall).not.toHaveBeenCalled();
    await answerConfirm(user, t("srv.bots.uninstall"));

    expect(p.onUninstall).toHaveBeenCalledExactlyOnceWith("a-dice");
    expect(await screen.findByText(t("srv.bots.done.uninstalled", { name: NAME }))).toBeVisible();
    expect(screen.getByRole("region", { name: t("srv.bots.title") })).toBeVisible();
  });

  it("does not uninstall when the question is cancelled", async () => {
    const { user, p } = await openManage();

    await user.click(screen.getByRole("button", { name: t("srv.bots.uninstallLabel", { name: NAME }) }));
    await answerConfirm(user, t("common.cancel"));

    expect(p.onUninstall).not.toHaveBeenCalled();
    expect(screen.getByText(t("srv.bots.explain.active"))).toBeVisible();
  });

  it("returns to the list with the back button", async () => {
    const { user } = await openManage();

    await user.click(screen.getByRole("button", { name: t("srv.bots.back") }));

    expect(screen.getByRole("region", { name: t("srv.bots.title") })).toBeVisible();
  });

  it("keeps the notes of every card out of its box of rows, so none is drawn on the card's edge", async () => {
    await openManage(
      installedBot(
        { state: "awaiting-revision", pending: pending() },
        { enabled: false, online: false, operator: WAITING_OPERATOR },
      ),
    );

    expect(document.querySelector(".sec-list > .set-note")).toBeNull();
    const first = screen.getByRole("region", { name: NAME });
    const statuses = within(first).getAllByRole("status");
    expect(statuses).toHaveLength(2);
    for (const note of statuses) {
      expect(note.parentElement?.classList.contains("sec-list")).toBe(true);
      expect(note.classList.contains("acc-security-item")).toBe(true);
    }
    // The newer revision has only notes and a footer, so its body is plain.
    const revision = screen.getByRole("region", { name: t("srv.bots.revision.title", { version: "1.1.0" }) });
    expect(revision.querySelector(".sec-list")).toBeNull();
    const list = within(revision).getByRole("list", { name: t("srv.bots.revision.differencesLabel") });
    expect(within(list).getAllByRole("listitem").length).toBeGreaterThan(0);
    // The channels card has a plain body, where a note keeps its own spacing.
    const channels = screen.getByRole("region", { name: t("srv.bots.channels") });
    expect(within(channels).getByText(t("srv.bots.manage.channelsHelp")).className).toBe("set-note");
  });
});

describe("the bots pane: refusals", () => {
  const refusal = (reason: BotRefusalReason) => new BotRefusedError(reason);

  it.each([
    ["unavailable", "srv.bots.err.unavailable"],
    ["installed", "srv.bots.err.installed"],
    ["channels", "srv.bots.err.channels"],
    ["gone", "srv.bots.err.gone"],
  ] as const)("says what an install refused as %s means", async (reason, key) => {
    const user = userEvent.setup();
    renderWithConfirm(<BotsPane {...props({ onInstall: vi.fn().mockRejectedValue(refusal(reason)) })} />);

    await user.click(screen.getByRole("button", { name: t("srv.bots.installLabel", { name: NAME }) }));
    await user.click(screen.getByRole("checkbox", { name: "#games" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.install") }));

    expect(await screen.findByRole("alert")).toHaveTextContent(t(key));
  });

  it("says the bot changed in the meantime when an accept of a revision is stale", async () => {
    const user = userEvent.setup();
    const onAccept = vi.fn().mockRejectedValue(refusal("version-changed"));
    renderWithConfirm(<BotsPane {...props({ entries: [installedBot({ pending: pending() })], onAccept })} />);

    await user.click(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.revision.accept", { version: "1.1.0" }) }));

    expect(await screen.findByRole("alert")).toHaveTextContent(t("srv.bots.err.versionChanged"));
  });

  it("says the operator changed in the meantime when an accept of an operator is stale", async () => {
    const user = userEvent.setup();
    const onAccept = vi.fn().mockRejectedValue(refusal("operator-changed"));
    renderWithConfirm(
      <BotsPane
        {...props({ entries: [installedBot({ state: "awaiting-operator" }, { operator: WAITING_OPERATOR })], onAccept })}
      />,
    );

    await user.click(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.operator.accept") }));

    expect(await screen.findByRole("alert")).toHaveTextContent(t("srv.bots.err.operatorChanged"));
  });

  it("says a channel edit that the server refused, and any other failure plainly", async () => {
    const user = userEvent.setup();
    const onChannels = vi
      .fn()
      .mockRejectedValueOnce(refusal("channels"))
      .mockRejectedValueOnce(new Error("offline"));
    renderWithConfirm(<BotsPane {...props({ entries: [installedBot()], onChannels })} />);

    await user.click(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) }));
    await user.click(screen.getByRole("checkbox", { name: "#general" }));
    await user.click(screen.getByRole("button", { name: t("srv.bots.manage.saveChannels") }));
    expect(await screen.findByRole("alert")).toHaveTextContent(t("srv.bots.err.channels"));

    await user.click(screen.getByRole("button", { name: t("srv.bots.manage.saveChannels") }));
    expect(await screen.findByText(t("srv.bots.err.failed"))).toBeVisible();
  });

  it("falls back to the list when the bot the owner was looking at is gone from the list that was read again", async () => {
    const user = userEvent.setup();
    const p = props({ entries: [installedBot({ pending: pending() })] });
    const { rerender } = renderInConfirm(<BotsPane {...p} />);
    await user.click(screen.getByRole("button", { name: t("srv.bots.manageLabel", { name: NAME }) }));

    rerender(<BotsPane {...p} entries={[]} />);

    expect(screen.getByText(t("srv.bots.empty"))).toBeVisible();
  });

  it("keeps the bot's own text out of the way of the text around it, by isolating it for direction", () => {
    renderWithConfirm(<BotsPane {...props({ entries: [availableBot({ name: "‮evil", description: "‮x" })] })} />);

    expect(document.querySelectorAll("bdi").length).toBeGreaterThanOrEqual(2);
  });
});
