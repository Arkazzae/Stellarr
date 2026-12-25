import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ConfirmProvider } from "@/components/primitives/ConfirmDialog";
import type { ComposerProps, MentionCandidate } from "@/components/room/composer/Composer";
import type { PollSheetProps } from "@/components/room/poll/PollSheet";
import type * as ConfigModule from "@/lib/gifs/config";
import { eventWindow } from "@/lib/events/eventSheetRequest";
import { giphyChoice } from "@/lib/gifs/giphy/giphyChoice";
import { botCommand, callableBot } from "@/test/botCommands";
import { GIPHY_CONFIG, setGifConfig } from "@/test/gifConfig";

import { RoomComposer } from "./RoomComposer";
import type { RoomCommands } from "./useRoomCommands";

const seen = vi.hoisted(() => ({ props: null as ComposerProps | null, sheet: null as PollSheetProps | null }));

vi.mock("@/components/room/composer/Composer", () => ({
  Composer: (props: ComposerProps) => {
    seen.props = props;
    return null;
  },
}));

vi.mock("@/components/room/poll/PollSheet", () => ({
  PollSheet: (props: PollSheetProps) => {
    seen.sheet = props;
    return null;
  },
}));

vi.mock("@/lib/gifs/config", async (importOriginal) => ({
  ...(await importOriginal<typeof ConfigModule>()),
  ...(await import("@/test/gifConfig")).gifConfigModule,
}));

const sendGif = vi.fn();
const schedule = vi.fn();
const sendPoll = vi.fn(async () => {});
const voiceSettings = {};
const room = vi.hoisted(() => ({
  ui: {
    channelPanel: null as string | null,
    toggleChannelPanel: vi.fn(),
    revealAccountPanel: vi.fn(),
  },
  closeThread: vi.fn(),
  profile: { toggle: vi.fn() },
  directory: { canModerateMembers: false, canManageBans: false, canCreateEvents: false } as {
    canModerateMembers: boolean;
    canManageBans: boolean;
    canCreateEvents?: boolean;
    canMentionEveryone?: boolean;
  },
  admin: { supported: { moderation: true }, kick: vi.fn(), ban: vi.fn() },
  scheduled: { subscribe: () => () => {}, getSnapshot: () => NO_SCHEDULED },
}));
const NO_SCHEDULED: never[] = [];
/** Whom the reader is answering; nobody unless a test says so. */
const reply = vi.hoisted(() => ({ to: null as { id: string; authorId: string; authorName: string; preview: string } | null }));
const ADA = { id: "u-ada", username: "ada", displayName: "Ada Lovelace" };

vi.mock("@/state/hooks", () => ({
  useSession: () => ({ user: { id: "self" } }),
  useChatRoom: () => ({
    channelId: "c1",
    chips: [],
    replyingTo: reply.to,
    send: vi.fn(),
    sendVoice: vi.fn(),
    sendGif,
    attach: vi.fn(),
    removeChip: vi.fn(),
    retryChip: vi.fn(),
    reorderChips: vi.fn(),
    notifyTyping: vi.fn(),
    cancelReply: vi.fn(),
    closeThread: room.closeThread,
    schedule,
    sendPoll,
  }),
  useDirectory: () => ({
    members: [{ id: "self", username: "me", displayName: "Me" }, ADA],
    server: { id: "server" },
    ...room.directory,
  }),
  useUi: () => room.ui,
  useProfile: () => room.profile,
  useEmoji: () => ({ emoji: [] }),
  useLanguage: () => ({ locale: "pl", t: (key: string) => key }),
  usePorts: () => ({
    scheduled: room.scheduled,
    voiceSettings: { subscribe: () => () => undefined, getSnapshot: () => voiceSettings },
    admin: room.admin,
  }),
}));

async function renderComposer(threadRootId: string | null = null, commands?: RoomCommands) {
  render(<RoomComposer channelName="ogólny" threadRootId={threadRootId} {...(commands === undefined ? {} : { commands })} />, {
    wrapper: ConfirmProvider,
  });
  await act(async () => {
    await Promise.resolve();
  });
  return seen.props!;
}

beforeEach(() => {
  seen.props = null;
  seen.sheet = null;
  reply.to = null;
  room.ui.channelPanel = null;
  room.directory = { canModerateMembers: false, canManageBans: false, canCreateEvents: false };
  room.admin.supported.moderation = true;
  vi.clearAllMocks();
  window.localStorage.clear();
  setGifConfig(GIPHY_CONFIG);
  giphyChoice.set(true);
  giphyChoice.accountRead();
});

describe("RoomComposer's call on the whole channel", () => {
  it("is offered in the reader's language to whoever may make it", async () => {
    room.directory = { ...room.directory, canMentionEveryone: true };

    const props = await renderComposer();

    expect(props.groupMentions).toEqual([
      { id: "group:everyone", username: "wszyscy", displayName: "composer.groupMention.everyone", group: "everyone" },
      { id: "group:here", username: "obecni", displayName: "composer.groupMention.here", group: "here" },
    ]);
  });

  it("is not offered to anyone else", async () => {
    expect((await renderComposer()).groupMentions).toBeUndefined();
  });
});

describe("RoomComposer's GIF button", () => {
  it("is there when the instance offers GIFs and the person's switch is on", async () => {
    expect((await renderComposer()).onGif).toBe(sendGif);
  });

  it("is not there when the person turned GIPHY off", async () => {
    giphyChoice.set(false);

    expect((await renderComposer()).onGif).toBeUndefined();
  });

  it("is not there until the account's copy of the switch has come", async () => {
    giphyChoice.awaitAccount();

    expect((await renderComposer()).onGif).toBeUndefined();
    act(() => giphyChoice.accountRead());
    expect(seen.props?.onGif).toBe(sendGif);
  });

  it("is not there when the instance offers no GIFs", async () => {
    setGifConfig({ provider: null });

    expect((await renderComposer()).onGif).toBeUndefined();
  });

  it("is not there until the instance has said which provider it has", async () => {
    setGifConfig(undefined);

    expect((await renderComposer()).onGif).toBeUndefined();
    act(() => setGifConfig(GIPHY_CONFIG));
    expect(seen.props?.onGif).toBe(sendGif);
  });

  it("is there with a custom provider whatever the person's GIPHY switch says", async () => {
    setGifConfig({ provider: "custom", custom: { name: "My GIFs", link: "https://gifs.example.com/g/{id}" } });
    giphyChoice.set(false);

    expect((await renderComposer()).onGif).toBe(sendGif);
    // Not even waiting for the account's copy of a switch that does not apply.
    giphyChoice.awaitAccount();
    expect((await renderComposer()).onGif).toBe(sendGif);
  });
});

describe("RoomComposer's commands", () => {
  const host = async () => (await renderComposer()).commandHost!;

  it("offers kicking and banning only to someone who may, and never on oneself", async () => {
    expect((await host()).kick).toBeUndefined();
    expect((await host()).ban).toBeUndefined();

    room.directory = { canModerateMembers: true, canManageBans: false };
    const kicker = await host();
    expect(kicker.kick).toBeDefined();
    expect(kicker.ban).toBeUndefined();
    expect(kicker.people?.map((person) => person.id)).toEqual(["u-ada"]);

    // The permission alone is not enough without an endpoint behind it.
    room.directory = { canModerateMembers: true, canManageBans: true };
    room.admin.supported.moderation = false;
    const unsupported = await host();
    expect(unsupported.kick).toBeUndefined();
    expect(unsupported.ban).toBeUndefined();
  });

  it("bans only from the question card, with the reason already in its field", async () => {
    room.directory = { canModerateMembers: true, canManageBans: true };
    room.admin.ban.mockResolvedValue(undefined);
    const user = userEvent.setup();
    const { ban } = await host();

    act(() => ban!(ADA as MentionCandidate, "spam"));

    const card = screen.getByRole("dialog");
    // The member menu's own ban card (this file's translator hands back keys).
    expect(within(card).getByText("confirm.banTitle")).toBeInTheDocument();
    expect(within(card).getByText("Ada Lovelace")).toBeInTheDocument();
    expect(within(card).getByRole("textbox")).toHaveValue("spam");
    expect(room.admin.ban).not.toHaveBeenCalled();

    await user.click(within(card).getByRole("button", { name: "common.ban" }));
    expect(room.admin.ban).toHaveBeenCalledExactlyOnceWith("u-ada", "spam");
  });

  it("kicks only from the question card", async () => {
    room.directory = { canModerateMembers: true, canManageBans: false };
    room.admin.kick.mockResolvedValue(undefined);
    const user = userEvent.setup();
    const { kick } = await host();

    act(() => kick!(ADA as MentionCandidate));

    const card = screen.getByRole("dialog");
    expect(within(card).getByText("confirm.kickTitle")).toBeInTheDocument();
    expect(room.admin.kick).not.toHaveBeenCalled();
    await user.click(within(card).getByRole("button", { name: "common.kick" }));
    expect(room.admin.kick).toHaveBeenCalledExactlyOnceWith("u-ada");
  });

  it("opens the pinned list as the header's button does, and the account panel through the shell", async () => {
    const { openPinned, openStatus } = await host();

    openPinned!();
    expect(room.closeThread).toHaveBeenCalledTimes(1);
    expect(room.ui.toggleChannelPanel).toHaveBeenCalledExactlyOnceWith("pinned");

    // Already showing: the command leaves it open rather than toggling it shut.
    room.ui.channelPanel = "pinned";
    const again = await host();
    again.openPinned!();
    expect(room.ui.toggleChannelPanel).toHaveBeenCalledTimes(1);

    expect(openStatus).toBe(room.ui.revealAccountPanel);
  });
});

describe("RoomComposer's sending later", () => {
  it("schedules through the chat, for the channel or for the thread written in", async () => {
    expect((await renderComposer()).scheduling).toMatchObject({ onSchedule: schedule, place: "channel" });
    expect((await renderComposer("root-1")).scheduling).toMatchObject({ onSchedule: schedule, place: "thread" });
  });
});

describe("RoomComposer's polls", () => {
  it("opens a new poll from the command, and sends it through the chat under one id however often it is tried", async () => {
    const composer = await renderComposer();
    act(() => composer.onPoll?.("Kiedy gramy?"));

    expect(seen.sheet).toMatchObject({ initialQuestion: "Kiedy gramy?", place: "composer.poll.inChannel" });
    const draft = { question: "Kiedy gramy?", answers: [{ text: "Piątek" }, { text: "Sobota" }], multiple: false, duration: "1d" as const };
    await seen.sheet?.onSend(draft);
    await seen.sheet?.onSend(draft);

    const [first, second] = sendPoll.mock.calls as unknown as [unknown, string][];
    expect(first).toEqual([draft, expect.any(String)]);
    expect(second?.[1]).toBe(first?.[1]);
  });

  it("names the thread as the place when it is written in one", async () => {
    const composer = await renderComposer("root-1");
    act(() => composer.onPoll?.(""));

    expect(seen.sheet?.place).toBe("composer.poll.inThread");
  });
});

describe("RoomComposer's events", () => {
  it("offers a new event only to whoever may create one, announced where it was asked for", async () => {
    expect((await renderComposer()).onEvent).toBeUndefined();

    room.directory = { ...room.directory, canCreateEvents: true };
    const composer = await renderComposer();
    act(() => composer.onEvent?.());

    expect(eventWindow.get()).toEqual({ kind: "create", announceOn: "c1" });
    eventWindow.close();
  });
});

describe("RoomComposer's bot commands", () => {
  const DICE = botCommand();
  const commands = (overrides: Partial<RoomCommands> = {}): RoomCommands => ({
    bots: [DICE],
    callable: [],
    invoke: vi.fn(async () => {}),
    invocations: [],
    accepted: 0,
    calls: [],
    dismiss: vi.fn(),
    putBack: vi.fn(),
    ...overrides,
  });
  const waiting = {
    id: "q9",
    channelId: "c1",
    installationId: "n4",
    name: "rzut",
    typed: "/rzut 2d6",
    bot: DICE.bot,
    values: { dice: "2d6" },
    startedAt: "2026-12-03T12:00:00Z",
    expiresAt: "2026-12-03T12:00:15Z",
    phase: { kind: "timeout" as const },
    putBack: true,
  };

  it("offers the channel's list and the way to give a command in a channel's composer", async () => {
    const room = commands();

    const { commandHost } = await renderComposer(null, room);

    expect(commandHost?.bots).toEqual([DICE]);
    expect(commandHost?.invokeBot).toBe(room.invoke);
  });

  it("offers the bots that answer to their name after @, and never one under a member's name", async () => {
    const callable = [
      callableBot(),
      callableBot({ installationId: "n8", slug: "ada", name: "Ada's helper" }),
      callableBot({ installationId: "n9", slug: "dice", mentions: false }),
    ];

    const { botMentions } = await renderComposer(null, commands({ callable }));

    expect(botMentions).toEqual([
      { id: "bot:n7", username: "helium", displayName: "Helium", bot: { readsHistory: true, online: true } },
    ]);
  });

  it.each([
    ["a bot that listens for it", callableBot(), true],
    ["a bot that is away", callableBot({ online: false }), false],
    ["a bot that only takes commands", callableBot({ mentions: false }), false],
    ["somebody else", callableBot({ authorId: "a-other" }), false],
  ])("says that a reply calls the bot only when it does: to %s", async (_whom, bot, callsBot) => {
    reply.to = { id: "m1", authorId: "a-helium", authorName: "Helium", preview: "Rolled 7" };

    const { replyingTo } = await renderComposer(null, commands({ callable: [bot] }));

    expect(replyingTo).toMatchObject({ authorName: "Helium", callsBot });
  });

  it("offers none in a thread's composer: a reply always lands in the channel", async () => {
    const { commandHost, botMentions } = await renderComposer("root-1", commands({ callable: [callableBot()] }));

    expect(botMentions).toBeUndefined();
    expect(commandHost?.bots).toBeUndefined();
    expect(commandHost?.invokeBot).toBeUndefined();
    expect(commandHost?.putBack).toBeUndefined();
  });

  it("offers none where nothing gives it the commands", async () => {
    expect((await renderComposer()).commandHost?.bots).toBeUndefined();
  });

  it("opens the card of the bot, as a name in the transcript does, beside the control that was pressed", async () => {
    const { commandHost } = await renderComposer(null, commands());
    const anchor = document.createElement("button");

    commandHost?.openBot?.(DICE.bot, anchor);

    expect(room.profile.toggle).toHaveBeenCalledExactlyOnceWith("a-dice", anchor, { kind: "bot", name: "Dice" });
  });

  it("puts back a command that ended without an answer in this channel, once the composer says it took it", async () => {
    const room = commands({ invocations: [waiting] });

    const { commandHost } = await renderComposer(null, room);

    expect(commandHost?.putBack).toEqual({ key: "q9", installationId: "n4", name: "rzut", values: { dice: "2d6" } });
    commandHost?.onPutBack?.("q9");
    expect(room.putBack).toHaveBeenCalledWith("q9");
  });

  it("puts nothing back that belongs to another channel, that was declined, or that was taken already", async () => {
    for (const invocation of [
      { ...waiting, channelId: "c2" },
      { ...waiting, phase: { kind: "declined" as const, reason: null }, putBack: false },
      { ...waiting, putBack: false },
    ]) {
      seen.props = null;
      expect((await renderComposer(null, commands({ invocations: [invocation] }))).commandHost?.putBack).toBeNull();
    }
  });

  it("puts back the newest, so one that can no longer be put back does not hold the others up", async () => {
    const { commandHost } = await renderComposer(
      null,
      commands({ invocations: [waiting, { ...waiting, id: "q10", name: "status", installationId: "n5", values: {} }] }),
    );

    expect(commandHost?.putBack).toMatchObject({ key: "q10", name: "status" });
  });

  it("puts nothing back in a thread's composer, which has no such command", async () => {
    expect((await renderComposer("root-1", commands({ invocations: [waiting] }))).commandHost?.putBack).toBeUndefined();
  });
});
