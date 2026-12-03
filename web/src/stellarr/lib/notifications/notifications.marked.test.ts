import { describe, expect, it } from "vitest";

import { shouldPlayMessageNotificationSound, shouldShowMentionNotification } from "./notifications";

const sound = {
  authorId: "a1",
  channelId: "channel-general",
  selfId: "user-self",
  selfUsername: "ada",
  openChannelId: "channel-general",
  soundEnabled: true,
  mentionsOnly: true,
  mutedChannelIds: [] as string[],
};

const popup = {
  authorId: "a1",
  channelId: "channel-general",
  selfId: "user-self",
  selfUsername: "ada",
  enabled: true,
  mutedChannelIds: [] as string[],
  away: true,
};

describe("a message that no member wrote", () => {
  it("raises no mention popup and no mention sound, whatever it says", () => {
    const content = "@ada @everyone";
    expect(shouldShowMentionNotification({ ...popup, content })).toBe(true);
    expect(shouldPlayMessageNotificationSound({ ...sound, content })).toBe(true);

    const called = { content, marked: true, mentionsEveryone: true, mentionsHere: true };
    expect(shouldShowMentionNotification({ ...popup, ...called })).toBe(false);
    expect(shouldPlayMessageNotificationSound({ ...sound, ...called })).toBe(false);
  });

  it("still plays the ordinary sound of a new message in another channel", () => {
    expect(
      shouldPlayMessageNotificationSound({
        ...sound,
        content: "deployed",
        marked: true,
        mentionsOnly: false,
        openChannelId: "channel-other",
      }),
    ).toBe(true);
  });
});
