import { act, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/lib/api/errors";
import { WebhookRefusedError, type WebhooksPort } from "@/ports";
import type * as Hooks from "@/state/hooks";
import { LanguageProvider } from "@/state/LanguageProvider";
import { fakeWebhooksPort, issued, webhookList } from "@/test/webhooks";

import { ServerSettingsDialog } from "./ServerSettingsDialog";
import type { ServerAdmin } from "./useServerAdmin";

const harness = vi.hoisted(() => ({
  viewer: "u-owner",
  supported: { server: true, webhooks: true } as Record<string, boolean>,
  port: null as unknown as WebhooksPort,
  props: null as unknown as Record<string, unknown>,
  playback: {},
}));

vi.mock("@/lib/auth/leaveFor", () => ({ leaveFor: vi.fn() }));

vi.mock("@/components/settings/server/ServerSettings", () => ({
  ServerSettings: (props: Record<string, unknown>) => {
    harness.props = props;
    return null;
  },
}));

vi.mock("@/state/hooks", async (importOriginal) => ({
  ...(await importOriginal<typeof Hooks>()),
  usePorts: () => ({
    admin: { supported: harness.supported },
    directory: {},
    soundboard: {},
    webhooks: harness.port,
    voiceSettings: { subscribe: () => () => {}, getSnapshot: () => harness.playback },
  }),
  useDirectory: () => ({
    channels: [
      { id: "c-releases", name: "wydania", kind: "text" },
      { id: "c-lobby", name: "Poczekalnia", kind: "voice" },
      { id: "c-general", name: "ogólny", kind: "text", sectionId: "s1" },
    ],
    sections: [],
    members: [],
    server: { name: "Home", createdAt: "2026-01-01T00:00:00Z" },
    serverMark: "H",
  }),
  useEmoji: () => ({ emoji: [], refresh: async () => {} }),
  useSession: () => ({ user: { id: harness.viewer } }),
  useUi: () => ({ closeModal: () => {} }),
  useVoice: () => ({
    sounds: [],
    soundboard: { supported: false, canManage: false, loading: false, settings: {}, error: null },
  }),
}));

const ADMIN = {
  data: {
    roles: [
      { id: "r-owner", name: "Owner", isOwner: true },
      { id: "r-member", name: "Member", isOwner: false },
    ],
    members: [
      { user: { id: "u-owner", displayName: "Ola" }, roleId: "r-owner" },
      { user: { id: "u-member", displayName: "Marek" }, roleId: "r-member" },
    ],
    invites: [],
    bans: [],
    audit: [],
  },
  reload: () => {},
} as unknown as ServerAdmin;

interface WebhooksProps {
  list: unknown;
  failed: boolean;
  channels: { id: string; name: string }[];
  onShow: () => void;
  onCreate: (input: { name: string; channelId: string }) => Promise<unknown>;
  onRename: (id: string, name: string) => Promise<void>;
  onRotate: (id: string) => Promise<unknown>;
  onDelete: (id: string) => Promise<void>;
}

function open(): WebhooksProps | undefined {
  render(
    <LanguageProvider initialLocale="pl">
      <ServerSettingsDialog open {...ADMIN} />
    </LanguageProvider>,
  );
  return harness.props["webhooks"] as WebhooksProps | undefined;
}

const needsStep = () => new ApiError("forbidden", "fresh", 403, { code: "fresh-mfa-required" });

beforeEach(() => {
  harness.viewer = "u-owner";
  harness.supported = { server: true, webhooks: true };
  harness.port = fakeWebhooksPort();
  vi.restoreAllMocks();
});

describe("the webhooks pane in the server settings dialog", () => {
  it("is given to the server's owner", () => {
    expect(open()).toBeDefined();
  });

  it("is not given to a member who is not the owner, whatever they may manage", () => {
    harness.viewer = "u-member";

    expect(open()).toBeUndefined();
  });

  it("is not given where the server does not support managing webhooks", () => {
    harness.supported = { server: true, webhooks: false };

    expect(open()).toBeUndefined();
  });

  it("offers the text channels only, since a voice room has no transcript to post to", () => {
    expect(open()?.channels).toEqual([
      { id: "c-releases", name: "wydania" },
      { id: "c-general", name: "ogólny" },
    ]);
  });

  it("reads the list when the pane asks, and not before", async () => {
    const pane = open();
    expect(harness.port.list).not.toHaveBeenCalled();

    await act(async () => pane?.onShow());

    expect(harness.port.list).toHaveBeenCalledTimes(1);
  });
});

describe("the second step around create and rotate", () => {
  it("creates straight through when no second step is wanted, and hands the address on", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    let made: unknown;
    await act(async () => {
      made = await pane?.onCreate({ name: "Wydania", channelId: "c-releases" });
    });

    expect(harness.port.create).toHaveBeenCalledExactlyOnceWith({ name: "Wydania", channelId: "c-releases" });
    expect(made).toEqual(issued());
    expect(confirm).not.toHaveBeenCalled();
  });

  it("offers to confirm the second step when create is refused for it, and answers nothing when declined", async () => {
    harness.port = fakeWebhooksPort({ create: vi.fn().mockRejectedValue(needsStep()) });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
    const pane = open();

    let made: unknown = "unset";
    await act(async () => {
      made = await pane?.onCreate({ name: "Wydania", channelId: "c-releases" });
    });

    expect(confirm).toHaveBeenCalledTimes(1);
    expect(confirm.mock.calls[0]?.[0]).toContain("drugiego kroku");
    expect(made).toBeUndefined();
  });

  it("sends the person to confirm the second step on the sign-in page, and answers nothing", async () => {
    const { leaveFor } = await import("@/lib/auth/leaveFor");
    harness.port = fakeWebhooksPort({ rotate: vi.fn().mockRejectedValue(needsStep()) });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    const pane = open();

    let made: unknown = "unset";
    await act(async () => {
      made = await pane?.onRotate("w-1");
    });

    expect(harness.port.rotate).toHaveBeenCalledExactlyOnceWith("w-1");
    expect(leaveFor).toHaveBeenCalledTimes(1);
    expect(vi.mocked(leaveFor).mock.calls[0]?.[0]).toMatch(/^\/login\?confirm=1&fresh=1&returnUrl=/);
    expect(made).toBeUndefined();
  });

  it("wraps rotate as it does create: straight through when no second step is wanted", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await pane?.onRotate("w-1");
    });

    expect(harness.port.rotate).toHaveBeenCalledExactlyOnceWith("w-1");
    expect(confirm).not.toHaveBeenCalled();
  });

  it("does not turn another refusal into a question about the second step", async () => {
    harness.port = fakeWebhooksPort({ create: vi.fn().mockRejectedValue(new WebhookRefusedError("limit")) });
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await expect(pane?.onCreate({ name: "x", channelId: "c-releases" })).rejects.toMatchObject({ reason: "limit" });
    });

    expect(confirm).not.toHaveBeenCalled();
  });

  it("asks for no second step to rename or delete", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await pane?.onRename("w-1", "Releases");
      await pane?.onDelete("w-1");
    });

    expect(harness.port.rename).toHaveBeenCalledWith("w-1", "Releases");
    expect(harness.port.remove).toHaveBeenCalledWith("w-1");
    expect(confirm).not.toHaveBeenCalled();
  });

  it("shows the list the port answered", async () => {
    harness.port = fakeWebhooksPort({ list: vi.fn(async () => webhookList({ enabled: false })) });
    const pane = open();

    await act(async () => pane?.onShow());

    expect(harness.props["webhooks"]).toMatchObject({ list: { enabled: false } });
  });
});
