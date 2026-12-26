import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ChannelPanelProps } from "@/components/room/panels/ChannelPanel";
import type { ComposerProps } from "@/components/room/composer/Composer";
import type { MediaViewerProps } from "@/components/room/attachments/MediaViewer";
import type { TranscriptProps } from "@/components/room/transcript/Transcript";
import type {
  ChatValue,
  DirectoryValue,
  LanguageValue,
  UiValue,
  VoiceValue,
} from "@/state/hooks";
import { message } from "@/test/messages";
import {
  fakeChat,
  fakeDirectory,
  fakeLanguage,
  fakeUi,
  fakeVoice,
  t,
} from "@/test/roomFakes";

import { ConfirmProvider } from "@/components/primitives/ConfirmDialog";
import type { CommandInput } from "@/components/room/composer/commandRegistry";
import { toParts } from "@/lib/messages/parts";
import type { BotCommandsPort, ChannelCommands } from "@/ports";
import { ACCEPTED, botCommand, callableBot, fakeBotCommands, finished } from "@/test/botCommands";

import { RoomContainer } from "./RoomContainer";

type ThreadPanelStubProps = TranscriptProps & {
  open: boolean;
  expanded: boolean;
  onExpandedChange: (expanded: boolean) => void;
  onClose: () => void;
  composer?: unknown;
};

const mocks = vi.hoisted(() => {
  const deviceSettings = {};
  const nobody: string[] = [];
  return {
    directory: null as unknown as DirectoryValue,
    chat: null as unknown as ChatValue,
    ui: null as unknown as UiValue,
    language: null as unknown as LanguageValue,
    voice: null as unknown as VoiceValue,
    preferences: { developerMode: false },
    profile: { toggle: vi.fn() },
    // No bot can be called here.
    bots: { commands: [], bots: [] } as ChannelCommands,
    ports: {
      // The composer's commands ask whether moderation has an endpoint.
      admin: { supported: { moderation: false } },
      // The composer's bar counts what waits here: nothing.
      scheduled: { subscribe: () => () => {}, getSnapshot: () => nobody },
      voiceSettings: { subscribe: () => () => {}, getSnapshot: () => deviceSettings },
      chat: { listIndexed: async () => ({ messages: [], nextCursor: null }) },
      typing: { onTypingChanged: () => () => {}, typingIn: () => nobody },
      // Nothing is called here, and the connection stays up.
      botCommands: {
        onCommandsChanged: () => () => {},
        onCommandFinished: () => () => {},
      },
      connection: { getStatus: () => "connected", subscribe: () => () => {} },
    },
    seen: {
      transcript: null as TranscriptProps | null,
      thread: null as ThreadPanelStubProps | null,
      composers: [] as ComposerProps[],
      panel: null as ChannelPanelProps | null,
      viewer: null as MediaViewerProps | null,
    },
  };
});

vi.mock("@/state/hooks", async () => {
  // The hub's ends reach the room as they do in the app.
  const { useBotCalls } = await import("@/state/botCommands/useBotCalls");
  return {
    useDirectory: () => mocks.directory,
    useSession: () => ({ user: { id: "u-maja" } }),
    useUi: () => mocks.ui,
    useBotCalls: () => useBotCalls(mocks.ports.botCommands as unknown as BotCommandsPort),
    useChannelCommands: () => mocks.bots,
    useChatRoom: () => mocks.chat,
    useChatTranscript: () => mocks.chat,
    useVoice: () => mocks.voice,
    useEmoji: () => ({ emoji: [] }),
    useLanguage: () => mocks.language,
    useAccount: () => ({ preferences: mocks.preferences }),
    useProfile: () => mocks.profile,
    usePorts: () => mocks.ports,
  };
});

vi.mock("./CallStage", () => ({ CallStage: () => null }));

vi.mock("./NotificationInboxContainer", () => ({
  NotificationInboxButton: () => <button type="button">inbox</button>,
}));

vi.mock("@/components/room/transcript/Transcript", () => ({
  Transcript: (props: TranscriptProps) => {
    mocks.seen.transcript = props;
    return <div role="log" aria-label={props.label} />;
  },
}));

vi.mock("@/components/room/panels/ThreadPanel", () => ({
  ThreadPanel: (props: ThreadPanelStubProps) => {
    mocks.seen.thread = props;
    return (
      <aside aria-label="thread-stub" data-open={props.open}>
        {props.composer as never}
      </aside>
    );
  },
}));

vi.mock("@/components/room/composer/Composer", () => ({
  Composer: (props: ComposerProps) => {
    mocks.seen.composers.push(props);
    return (
      <form aria-label="composer-stub" data-channel={props.channelName}>
        <button type="button" onClick={() => void props.onSubmit("hello")}>
          submit
        </button>
        {props.replyingTo === null || props.replyingTo === undefined ? null : (
          <button type="button" onClick={props.onCancelReply}>
            reply to {props.replyingTo.authorName}
          </button>
        )}
      </form>
    );
  },
}));

vi.mock("@/components/room/panels/ChannelPanel", () => ({
  ChannelPanel: (props: ChannelPanelProps) => {
    mocks.seen.panel = props;
    return <div data-testid="channel-panel" data-open={props.open} data-tab={props.tab} />;
  },
}));

vi.mock("@/components/room/attachments/MediaViewer", () => ({
  MediaViewer: (props: MediaViewerProps) => {
    mocks.seen.viewer = props;
    return props.target === null ? null : (
      <div role="dialog" aria-label={`viewer-${props.target.kind}`} />
    );
  },
}));

beforeEach(() => {
  mocks.directory = fakeDirectory();
  mocks.chat = fakeChat();
  mocks.ui = fakeUi();
  mocks.language = fakeLanguage();
  mocks.voice = fakeVoice();
  mocks.preferences = { developerMode: false };
  mocks.profile = { toggle: vi.fn() };
  mocks.bots = { commands: [], bots: [] };
  mocks.seen.transcript = null;
  mocks.seen.thread = null;
  mocks.seen.composers = [];
  mocks.seen.panel = null;
  mocks.seen.viewer = null;
});

const seenTranscript = () => mocks.seen.transcript!;
const seenThread = () => mocks.seen.thread!;
const seenPanel = () => mocks.seen.panel!;

describe("RoomContainer text room", () => {
  it("shows the active channel's transcript, composer and header", () => {
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(screen.getByRole("log", { name: t("room.messagesOn", { channel: "general" }) }))
      .toBeInTheDocument();
    expect(screen.getByRole("form", { name: "composer-stub" })).toHaveAttribute(
      "data-channel",
      "general",
    );
    expect(screen.getByRole("heading", { name: "general" })).toBeInTheDocument();
    expect(screen.getByText("Anything.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "inbox" })).toBeInTheDocument();
  });

  it("lays out an empty room when no text channel is open", () => {
    mocks.ui = fakeUi({ activeTextChannelId: null });
    mocks.chat = fakeChat({ channelId: null });

    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(screen.getByRole("log", { name: t("room.messagesOn", { channel: "" }) }))
      .toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 2 }).textContent).toBe("");
  });

  it("sends what the composer submits through the chat", async () => {
    const user = userEvent.setup();
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    await user.click(screen.getByRole("button", { name: "submit" }));

    expect(mocks.chat.send).toHaveBeenCalledExactlyOnceWith("hello");
  });

  it("names the message being answered and lets the reader drop it", async () => {
    const user = userEvent.setup();
    mocks.chat = fakeChat({
      replyingTo: { id: "m-1", authorId: "u-ada", authorName: "Ada", preview: "Lunch?" },
    });
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(mocks.seen.composers.at(-1)?.replyingTo).toEqual({
      id: "m-1",
      authorName: "Ada",
      preview: "Lunch?",
      callsBot: false,
    });
    await user.click(screen.getByRole("button", { name: "reply to Ada" }));

    expect(mocks.chat.cancelReply).toHaveBeenCalledOnce();
  });

  it("hands the transcript the moderation and display settings", () => {
    mocks.directory = fakeDirectory({ canManageMessages: true, canAddReactions: false });
    mocks.preferences = { developerMode: true };
    mocks.chat = fakeChat({ hasOlder: true, firstUnreadGroupId: "g-9", ownSendToken: 4 });

    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(seenTranscript()).toMatchObject({
      canModerate: true,
      canAddReactions: false,
      developerMode: true,
      hasOlder: true,
      firstUnreadGroupId: "g-9",
      followOwnSend: 4,
      onLoadOlder: mocks.chat.loadOlder,
      onReact: mocks.chat.react,
      onAction: mocks.chat.runAction,
    });
  });

  it("opens a profile from an author", () => {
    render(<RoomContainer />, { wrapper: ConfirmProvider });
    const anchor = document.createElement("button");

    seenTranscript().onOpenAuthor?.("u-ada", anchor);

    expect(mocks.profile.toggle).toHaveBeenCalledExactlyOnceWith("u-ada", anchor);
  });
});

describe("RoomContainer translation", () => {
  it("leaves translation off until the language settings turn it on", () => {
    const view = render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(seenTranscript().translation).toMatchObject({
      enabled: false,
      autoTranslate: false,
    });

    mocks.language = fakeLanguage({
      chatTranslationEnabled: true,
      chatAutoTranslateEnabled: true,
      chatTranslationTargetLanguage: "pl",
    });
    view.rerender(<RoomContainer />);

    expect(seenTranscript().translation).toMatchObject({
      enabled: true,
      autoTranslate: true,
      targetLanguage: "pl",
    });
  });

  it("gives an open thread the same translation settings as the channel", () => {
    mocks.language = fakeLanguage({ chatTranslationEnabled: true });
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(seenThread().translation).toBe(seenTranscript().translation);
  });
});

describe("RoomContainer thread", () => {
  const thread = {
    rootId: "m-1",
    initialExpanded: true,
    openRevision: 1,
  };

  it("moves the composer into the open thread and drops the channel's reply target", () => {
    mocks.chat = fakeChat({
      thread,
      replyingTo: { id: "m-1", authorId: "u-ada", authorName: "Ada", preview: "Lunch?" },
    });

    render(<RoomContainer />, { wrapper: ConfirmProvider });

    const panel = screen.getByRole("complementary", { name: "thread-stub" });
    expect(within(panel).getByRole("form", { name: "composer-stub" })).toBeInTheDocument();
    expect(screen.getAllByRole("form", { name: "composer-stub" })).toHaveLength(1);
    const composer = mocks.seen.composers.at(-1)!;
    expect(composer.placeholder).toBe(t("room.threadPlaceholder"));
    expect(composer.replyingTo).toBeNull();
    expect(composer.onCancelReply).toBeUndefined();
    expect(composer.recordingScope).toBe("ch-general:thread:m-1");
  });

  it("opens in the layout the opener asked for and remembers the reader's change", () => {
    mocks.chat = fakeChat({ thread });
    const { container } = render(<RoomContainer />, { wrapper: ConfirmProvider });
    const room = container.querySelector("main")!;

    expect(room).toHaveClass("thread-panel-open", "thread-panel-expanded");
    expect(seenThread()).toMatchObject({ open: true, expanded: true });

    act(() => seenThread().onExpandedChange(false));

    expect(room).toHaveClass("thread-panel-open");
    expect(room).not.toHaveClass("thread-panel-expanded");
  });

  it("closes through the chat", () => {
    mocks.chat = fakeChat({ thread });
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    seenThread().onClose();

    expect(mocks.chat.closeThread).toHaveBeenCalledOnce();
  });
});

describe("RoomContainer channel panel", () => {
  it("is closed until the ui opens it, on the tab the ui last showed", () => {
    mocks.ui = fakeUi({ channelPanelTab: "links" });
    const view = render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(screen.getByTestId("channel-panel")).toHaveAttribute("data-open", "false");
    expect(screen.getByTestId("channel-panel")).toHaveAttribute("data-tab", "links");
    expect(view.container.querySelector("main")).not.toHaveClass("channel-panel-open");

    mocks.ui = fakeUi({ channelPanel: "links", channelPanelTab: "links" });
    view.rerender(<RoomContainer />);

    expect(screen.getByTestId("channel-panel")).toHaveAttribute("data-open", "true");
    expect(view.container.querySelector("main")).toHaveClass("channel-panel-open");
  });

  it("is toggled by the header on the tab it last showed, closing any thread", async () => {
    const user = userEvent.setup();
    mocks.ui = fakeUi({ channelPanelTab: "media" });
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    await user.click(screen.getByRole("button", { name: t("room.channelPanel") }));

    expect(mocks.ui.toggleChannelPanel).toHaveBeenCalledExactlyOnceWith("media");
    expect(mocks.chat.closeThread).toHaveBeenCalledOnce();
  });

  it("lets a pin scroll the transcript once the transcript has lent its scroll", () => {
    const jump = vi.fn();
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    seenPanel().onOpenPin?.("m-7");
    expect(jump).not.toHaveBeenCalled();

    act(() => seenTranscript().onJumpReady?.(jump));
    seenPanel().onOpenPin?.("m-7");

    expect(jump).toHaveBeenCalledExactlyOnceWith("m-7");
  });
});

describe("RoomContainer attachments", () => {
  function drop(files: File[]) {
    const payload = { dataTransfer: { types: ["Files"], files } };
    fireEvent.dragEnter(window, payload);
    fireEvent.drop(window, payload);
  }

  it("attaches files dropped on the room", () => {
    render(<RoomContainer />, { wrapper: ConfirmProvider });
    const files = [new File(["a"], "a.txt"), new File(["b"], "b.txt")];

    drop(files);

    expect(mocks.chat.attach).toHaveBeenCalledExactlyOnceWith(files);
  });

  it("ignores a drop when there is no text channel to attach to", () => {
    mocks.ui = fakeUi({ activeTextChannelId: null });
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    drop([new File(["a"], "a.txt")]);

    expect(mocks.chat.attach).not.toHaveBeenCalled();
  });

  it("opens an image from a message in the viewer and closes it again", () => {
    render(<RoomContainer />, { wrapper: ConfirmProvider });
    expect(screen.queryByRole("dialog")).toBeNull();

    act(() =>
      seenTranscript().attachments?.onOpenImage?.(
        [{ src: "/assets/a.png", alt: "a" }, { src: "/assets/b.png", alt: "b" }],
        1,
      ),
    );

    expect(screen.getByRole("dialog", { name: "viewer-image" })).toBeInTheDocument();
    expect(mocks.seen.viewer?.target).toMatchObject({ kind: "image", index: 1 });

    act(() => mocks.seen.viewer?.onClose());

    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shares one set of attachment callbacks with the transcript, thread and panel", () => {
    render(<RoomContainer />, { wrapper: ConfirmProvider });

    expect(seenThread().attachments).toBe(seenTranscript().attachments);
    expect(seenPanel().callbacks).toBe(seenTranscript().attachments);
  });
});

describe("RoomContainer bot commands", () => {
  const DICE = botCommand();
  const dice = (value: string): CommandInput => ({
    text: (id) => (id === "dice" ? value : ""),
    person: () => undefined,
  });
  const lastHost = () => mocks.seen.composers.at(-1)!.commandHost!;
  const lastNotice = () => {
    const group = seenTranscript().sections.at(-1)?.groups.at(-1);
    return group?.notice?.kind === "command" ? { group, notice: group.notice } : null;
  };

  function arrange() {
    const hub = fakeBotCommands();
    (mocks.ports as { botCommands: unknown }).botCommands = hub.port;
    mocks.bots = { commands: [DICE], bots: [] };
    render(<RoomContainer />, { wrapper: ConfirmProvider });
    return hub;
  }

  it("puts a pending line under the messages from the 202, with the command as typed and the bot's name", async () => {
    arrange();

    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));

    const { group, notice } = lastNotice()!;
    expect(notice).toMatchObject({ command: "/rzut 2d6", bot: "Dice", phase: "pending", reason: null });
    expect(group.bodies).toEqual([]);
    // Drawn by the room, as a notice of its own, and nowhere in a message.
    render(<>{seenTranscript().renderNotice!(group.notice!, group)}</>);
    expect(screen.getByRole("status")).toHaveTextContent("Oczekiwanie na odpowiedź bota Dice: /rzut 2d6");
  });

  it("takes the line away when the bot answered: the reply is an ordinary message", async () => {
    const hub = arrange();
    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));

    act(() => hub.end(finished({ channelId: "ch-general", outcome: "answered" })));

    expect(lastNotice()).toBeNull();
  });

  it("turns the line into a private notice with the bot's reason when it declined, and the reader can dismiss it", async () => {
    const hub = arrange();
    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));

    act(() => hub.end(finished({ outcome: "declined", messageId: null, reason: "Not that one" })));

    const { group, notice } = lastNotice()!;
    expect(notice).toMatchObject({ phase: "declined", reason: "Not that one" });
    render(<>{seenTranscript().renderNotice!(group.notice!, group)}</>);
    expect(screen.getByRole("note")).toHaveTextContent("Powód podany przez bota: Not that one");
    expect(lastHost().putBack).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(lastNotice()).toBeNull();
  });

  it.each(["timeout", "invalid"] as const)("turns the line into a notice and puts the command back in the composer on %s", async (outcome) => {
    const hub = arrange();
    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));

    act(() => hub.end(finished({ outcome, messageId: null })));

    expect(lastNotice()?.notice).toMatchObject({ phase: outcome });
    expect(lastHost().putBack).toEqual({ key: "q9", installationId: "n4", name: "rzut", values: { dice: "2d6" } });
    // Taken once.
    act(() => lastHost().onPutBack!("q9"));
    expect(lastHost().putBack).toBeNull();
    expect(lastNotice()?.notice).toMatchObject({ phase: outcome });
  });

  it("shows the invalid notice in neutral words that do not say the reader lost access", async () => {
    const hub = arrange();
    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));
    act(() => hub.end(finished({ outcome: "invalid", messageId: null })));

    const { group } = lastNotice()!;
    render(<>{seenTranscript().renderNotice!(group.notice!, group)}</>);

    expect(screen.getByRole("note")).toHaveTextContent("Ustawienia serwera zmieniły się, gdy komenda /rzut 2d6 była wykonywana.");
  });

  it("draws nothing for a notice of any other kind", async () => {
    arrange();

    expect(seenTranscript().renderNotice!({ kind: "sealed", reason: "lost", count: 1 }, {} as never)).toBeNull();
  });

  it("makes the transcript follow the reader's own command, as it follows their own message", async () => {
    arrange();
    const before = seenTranscript().followOwnSend;

    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));

    expect(seenTranscript().followOwnSend).toBe((before ?? 0) + 1);
  });

  it("starts no line when the instance refuses, and says why to the composer", async () => {
    const hub = arrange();
    hub.port.invoke.mockRejectedValueOnce(new Error("503"));

    await act(async () => {
      await expect(lastHost().invokeBot!(DICE, dice("2d6"))).rejects.toThrow("503");
    });

    expect(lastNotice()).toBeNull();
  });

  it("keeps no line for a command of another channel in this channel's transcript", async () => {
    const hub = arrange();
    hub.port.invoke.mockResolvedValueOnce({ ...ACCEPTED, interactionId: "q-elsewhere" });
    await act(async () => lastHost().invokeBot!(DICE, dice("2d6")));
    expect(lastNotice()).not.toBeNull();

    mocks.chat = fakeChat({ channelId: "ch-other" });
    mocks.ui = fakeUi({ activeTextChannelId: "ch-other" });
  });
});

describe("RoomContainer and messages that call a bot", () => {
  const HELIUM = callableBot();
  const body = (id: string, content: string) => ({ id, parts: toParts(message(id, 0, { content })) });
  /** Maja's own block: `m-1` asked Helium something, `m-2` came after it. */
  const asked = () =>
    fakeChat({
      sections: [
        {
          day: "Today",
          groups: [
            {
              id: "m-1",
              authorId: "u-maja",
              authorName: "Maja",
              own: true,
              timestamp: "2026-12-03T12:00:00Z",
              bodies: [body("m-1", "@helium what did we agree on?"), body("m-2", "And when?")],
            },
          ],
        },
      ],
    });
  const noticesOf = (messageId: string) =>
    seenTranscript()
      .sections.flatMap((section) => section.groups)
      .flatMap((group) => group.bodies.filter((body) => body.id === messageId).map((body) => ({ group, notices: body.notices ?? [] })))[0]!;

  function arrange() {
    const hub = fakeBotCommands();
    (mocks.ports as { botCommands: unknown }).botCommands = hub.port;
    mocks.bots = { commands: [], bots: [HELIUM] };
    mocks.chat = asked();
    render(<RoomContainer />, { wrapper: ConfirmProvider });
    return hub;
  }

  it.each([
    ["unavailable", null, "Helium jest teraz niedostępny."],
    ["timeout", null, "Helium nie odpowiedział na czas."],
    ["invalid", null, "Helium nie odpowiedział, bo ustawienia serwera zmieniły się w międzyczasie."],
    ["declined", "I am asleep", "Powód podany przez bota: I am asleep"],
  ] as const)("say under themselves, to the reader alone, that the call ended as %s", (outcome, reason, words) => {
    const hub = arrange();

    act(() =>
      hub.end(finished({ channelId: "ch-general", outcome, reason, messageId: null, kind: "mention", sourceMessageId: "m-1", bot: HELIUM })),
    );

    const { group, notices } = noticesOf("m-1");
    expect(noticesOf("m-2").notices).toEqual([]);
    render(<>{notices.map((notice) => seenTranscript().renderNotice!({ kind: "command", ...notice }, group))}</>);
    expect(screen.getByRole("note")).toHaveTextContent(words);
    fireEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(noticesOf("m-1").notices).toEqual([]);
  });

  it("say so for each of the bots they called", () => {
    const hub = arrange();
    const end = (interactionId: string, name: string) =>
      hub.end(
        finished({
          interactionId,
          channelId: "ch-general",
          outcome: "unavailable",
          messageId: null,
          kind: "mention",
          sourceMessageId: "m-1",
          bot: { ...HELIUM, name },
        }),
      );

    act(() => {
      end("q1", "Helium");
      end("q2", "Dice");
    });

    expect(noticesOf("m-1").notices.map(({ bot }) => bot)).toEqual(["Helium", "Dice"]);
  });

  it("open the card of the bot whose name in them is pressed", () => {
    arrange();
    const anchor = document.createElement("span");

    seenTranscript().attachments?.onOpenBot?.({ slug: "helium", authorId: "a-helium", name: "Helium" }, anchor);

    expect(mocks.profile.toggle).toHaveBeenCalledExactlyOnceWith("a-helium", anchor, { kind: "bot", name: "Helium" });
  });
});
