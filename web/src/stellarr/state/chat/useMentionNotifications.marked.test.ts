import { renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { translateMessage, type MessageKey, type MessageValues } from "@/i18n";
import { showMessageNotification } from "@/lib/notifications/browser";
import type { ChatPort, Message, UserPreferences } from "@/ports";

import { useMentionNotifications } from "./useMentionNotifications";

vi.mock("@/lib/notifications/browser", () => ({ showMessageNotification: vi.fn() }));

const t = (key: MessageKey, values?: MessageValues) => translateMessage("pl", key, values);

const preferences = { mentionPopups: true, mutedChannelIds: [] as string[] } as UserPreferences;

function deliverTo(message: Message) {
  let deliver: (message: Message) => void = () => undefined;
  const chat = {
    onMessage: vi.fn((handler: (message: Message) => void) => {
      deliver = handler;
      return () => undefined;
    }),
  } as unknown as ChatPort;
  renderHook(() =>
    useMentionNotifications({
      chat,
      selfId: "u-ada",
      selfUsername: "ada",
      preferences,
      channelName: () => "projekt",
      openChannel: vi.fn(),
      t,
    }),
  );
  deliver(message);
}

const post = (extra: Partial<Message>): Message => ({
  id: "m-1",
  channelId: "c-design",
  author: { id: "a-1", displayName: "Deploys" },
  content: "@ada @everyone",
  attachments: [],
  embeds: [],
  createdAt: "2026-11-14T12:00:00Z",
  ...extra,
});

beforeEach(() => {
  vi.mocked(showMessageNotification).mockClear();
  vi.spyOn(document, "hasFocus").mockReturnValue(false);
});
afterEach(() => vi.restoreAllMocks());

describe("mention popups and a message that no member wrote", () => {
  it("pops up for a member's mention", () => {
    deliverTo(post({}));
    expect(showMessageNotification).toHaveBeenCalledOnce();
  });

  it("never pops up for a webhook's post or a bot's reply", () => {
    deliverTo(post({ integration: { kind: "webhook", invoker: null, command: null }, mentionsEveryone: true }));
    deliverTo(post({ integration: { kind: "bot", invoker: null, command: "rzut" } }));
    expect(showMessageNotification).not.toHaveBeenCalled();
  });
});
