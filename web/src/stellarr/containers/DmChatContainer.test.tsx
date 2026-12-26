import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { DmChatProps } from "@/components/friends/DmChat";
import type { BotCalls } from "@/state/botCommands/useBotCalls";
import type { FriendsValue, LanguageValue } from "@/state/hooks";
import { fakeLanguage } from "@/test/roomFakes";

import { DmChatContainer } from "./DmChatContainer";

const mocks = vi.hoisted(() => ({
  friends: null as unknown as FriendsValue,
  language: null as unknown as LanguageValue,
  profile: { toggle: vi.fn() },
  calls: { calls: [], dismiss: vi.fn() } as BotCalls,
  writing: [] as string[],
  encryptionOf: vi.fn(),
  seen: null as DmChatProps | null,
}));

const NOTHING_SCHEDULED: never[] = [];

vi.mock("@/state/hooks", () => ({
  usePorts: () => ({
    scheduled: { subscribe: () => () => {}, getSnapshot: () => NOTHING_SCHEDULED },
    typing: { onTypingChanged: () => () => {}, typingIn: (id: string) => (id === "dm-helium" ? mocks.writing : NOTHING_SCHEDULED) },
  }),
  useBotCalls: () => mocks.calls,
  useSession: () => ({ user: { id: "self" } }),
  useFriends: () => mocks.friends,
  useLanguage: () => mocks.language,
  useProfile: () => mocks.profile,
  useEmoji: () => ({ emoji: [] }),
}));

vi.mock("./useDmEncryption", () => ({
  useDmEncryptionView: (conversation: unknown) => {
    mocks.encryptionOf(conversation);
    return conversation === null ? {} : { introAction: "encrypt" };
  },
}));

vi.mock("@/components/friends/DmChat", () => ({
  DmChat: (props: DmChatProps) => {
    mocks.seen = props;
    return (
      <>
        <p>{props.introText}</p>
        {props.typing}
        <div data-testid="composer">{props.composerBlocked ?? "write here"}</div>
      </>
    );
  },
}));

const ADA = { id: "u-ada", username: "ada", displayName: "Ada Lovelace", presence: "online" } as const;

function fakeFriends(): FriendsValue {
  return {
    active: { id: "dm-ada", peer: ADA },
    sections: [],
    hasOlderMessages: false,
    loadingOlderMessages: false,
    chips: [],
    send: vi.fn(async () => {}),
    schedule: vi.fn(async () => {}),
    loadOlderMessages: vi.fn(),
    attach: vi.fn(),
    retryChip: vi.fn(),
    removeChip: vi.fn(),
    reorderChips: vi.fn(),
  } as unknown as FriendsValue;
}

const chat = () => mocks.seen!;

beforeEach(() => {
  mocks.friends = fakeFriends();
  mocks.language = fakeLanguage();
  mocks.profile = { toggle: vi.fn() };
  mocks.calls = { calls: [], dismiss: vi.fn() };
  mocks.writing = [];
  mocks.encryptionOf.mockClear();
  mocks.seen = null;
});

const HELIUM = { id: "a-helium", username: "bot:n7", displayName: "Helium", presence: "offline" } as const;

/** The open conversation is with a bot, and holds one message the reader wrote. */
function withBot(available = true): FriendsValue {
  return {
    ...fakeFriends(),
    active: {
      id: "dm-helium",
      peer: HELIUM,
      bot: { slug: "helium", operator: { name: "Example Labs", url: "https://labs.example" }, available },
    },
    sections: [
      {
        day: "Today",
        groups: [
          { id: "m1", authorId: "self", authorName: "Ada", timestamp: "2026-12-03T12:00:00Z", bodies: [{ id: "m1", parts: [] }] },
        ],
      },
    ],
  } as unknown as FriendsValue;
}

describe("DmChatContainer", () => {
  it("sends, pages and attaches through the friends state", () => {
    render(<DmChatContainer />);

    expect(chat()).toMatchObject({
      username: "ada",
      onSend: mocks.friends.send,
      onLoadOlderMessages: mocks.friends.loadOlderMessages,
      onAttach: mocks.friends.attach,
      onRemoveChip: mocks.friends.removeChip,
      onRetryChip: mocks.friends.retryChip,
      onReorderChips: mocks.friends.reorderChips,
      onOpenProfile: mocks.profile.toggle,
    });
  });

  it("opens the conversation's pictures and clips in the media viewer", () => {
    render(<DmChatContainer />);

    expect(typeof chat().attachments?.onOpenImage).toBe("function");
    expect(typeof chat().attachments?.onPlayVideo).toBe("function");
  });

  it("offers sending later in a conversation, but not once it is encrypted", () => {
    const view = render(<DmChatContainer />);
    expect(chat().scheduling).toMatchObject({ onSchedule: mocks.friends.schedule, place: "conversation" });
    view.unmount();

    mocks.friends = {
      ...fakeFriends(),
      active: { id: "dm-ada", peer: ADA, encryption: { state: "on" } },
    } as unknown as FriendsValue;
    render(<DmChatContainer />);
    expect(chat().scheduling).toBeUndefined();
  });

  it("says at the top of a bot's conversation where it goes, and offers no encryption and no sending later", () => {
    mocks.friends = withBot();
    render(<DmChatContainer />);

    expect(chat().username).toBe("helium");
    expect(screen.getByText(/^Bez szyfrowania/)).toHaveTextContent(
      "Bez szyfrowania od końca do końca. To, co tu piszesz, trafia do operatora bota: Example Labs.",
    );
    expect(chat().introAction).toBeUndefined();
    expect(mocks.encryptionOf).toHaveBeenLastCalledWith(null);
    expect(chat().scheduling).toBeUndefined();
    expect(screen.getByTestId("composer")).toHaveTextContent("write here");
  });

  it("shows the bot writing while it works on an answer", () => {
    mocks.friends = withBot();
    mocks.writing = ["Helium"];
    render(<DmChatContainer />);

    expect(screen.getByText("Helium pisze…")).toBeInTheDocument();
  });

  it("says at a message to a bot that it got no answer, until the notice is taken away", () => {
    mocks.friends = withBot();
    mocks.calls = {
      calls: [{ id: "q9", placeId: "dm-helium", messageId: "m1", bot: "Helium", outcome: "timeout", reason: null }],
      dismiss: vi.fn(),
    };
    render(<DmChatContainer />);

    const group = chat().sections[0]!.groups[0]!;
    const notices = group.bodies[0]!.notices ?? [];
    render(<>{notices.map((notice) => chat().renderNotice!({ kind: "command", ...notice }, group))}</>);
    expect(screen.getByRole("note")).toHaveTextContent("Helium nie odpowiedział na czas.");
    fireEvent.click(screen.getByRole("button", { name: "Zamknij" }));
    expect(mocks.calls.dismiss).toHaveBeenCalledExactlyOnceWith("q9");
  });

  it("keeps the history of a bot that is gone and says so where one would write", () => {
    mocks.friends = withBot(false);
    render(<DmChatContainer />);

    expect(chat().sections).toHaveLength(1);
    expect(screen.getByTestId("composer")).toHaveTextContent("Helium jest teraz niedostępny.");
  });

  it("passes the translation settings on", () => {
    mocks.language = fakeLanguage({
      chatTranslationEnabled: true,
      chatTranslationTargetLanguage: "pl",
    });

    render(<DmChatContainer />);

    expect(chat().translation).toMatchObject({ enabled: true, targetLanguage: "pl" });
  });
});
