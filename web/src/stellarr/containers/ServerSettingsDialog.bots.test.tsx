import { act, render } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/lib/api/errors";
import { BotRefusedError, type BotChannels, type BotsPort } from "@/ports";
import type * as Hooks from "@/state/hooks";
import { LanguageProvider } from "@/state/LanguageProvider";
import { availableBot, fakeBotsPort, installedBot } from "@/test/bots";

import { ServerSettingsDialog } from "./ServerSettingsDialog";
import type { ServerAdmin } from "./useServerAdmin";

const harness = vi.hoisted(() => ({
  viewer: "u-owner",
  permissions: [] as string[],
  supported: { server: true, bots: true } as Record<string, boolean>,
  port: null as unknown as BotsPort,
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
    webhooks: {},
    bots: harness.port,
    voiceSettings: { subscribe: () => () => {}, getSnapshot: () => harness.playback },
  }),
  useDirectory: () => ({
    permissions: harness.permissions,
    channels: [
      { id: "c-games", name: "games", kind: "text" },
      { id: "c-lobby", name: "lobby", kind: "voice" },
      { id: "c-general", name: "general", kind: "text", sectionId: "s1" },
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

interface BotsProps {
  entries: unknown;
  failed: boolean;
  channels: { id: string; name: string }[];
  onShow: () => void;
  onInstall: (appId: string, channels: BotChannels) => Promise<unknown>;
  onChannels: (appId: string, channels: BotChannels) => Promise<unknown>;
  onAccept: (appId: string, acceptance: { version?: string }) => Promise<unknown>;
  onUninstall: (appId: string) => Promise<void>;
}

function open(): BotsProps | undefined {
  render(
    <LanguageProvider initialLocale="pl">
      <ServerSettingsDialog open {...ADMIN} />
    </LanguageProvider>,
  );
  return harness.props["bots"] as BotsProps | undefined;
}

const needsStep = () => new ApiError("forbidden", "fresh", 403, { code: "fresh-mfa-required" });

beforeEach(() => {
  harness.viewer = "u-owner";
  harness.permissions = [];
  harness.supported = { server: true, bots: true };
  harness.port = fakeBotsPort();
  vi.restoreAllMocks();
});

describe("the bots pane in the server settings dialog", () => {
  it("is given to the server's owner", () => {
    expect(open()).toBeDefined();
  });

  it("is given to an administrator", () => {
    harness.viewer = "u-member";
    harness.permissions = ["administrator"];
    expect(open()).toBeDefined();
  });

  it("requires more than manageServer", () => {
    harness.permissions = ["manageServer"];
    harness.viewer = "u-member";

    expect(open()).toBeUndefined();
  });

  it("is not given where the server does not support managing bots", () => {
    harness.permissions = [];
  harness.supported = { server: true, bots: false };

    expect(open()).toBeUndefined();
  });

  it("offers the text channels only, since a bot answers in a transcript", () => {
    expect(open()?.channels).toEqual([
      { id: "c-games", name: "games" },
      { id: "c-general", name: "general" },
    ]);
  });

  it("reads the list when the pane asks, and not before, and shows what the port answered", async () => {
    harness.port = fakeBotsPort({ list: vi.fn(async () => [installedBot()]) });
    const pane = open();
    expect(harness.port.list).not.toHaveBeenCalled();

    await act(async () => pane?.onShow());

    expect(harness.port.list).toHaveBeenCalledTimes(1);
    expect(harness.props["bots"]).toMatchObject({ entries: [installedBot()] });
  });
});

describe("the second step around install and accept", () => {
  it("installs straight through when no second step is wanted, and hands the entry on", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    let made: unknown;
    await act(async () => {
      made = await pane?.onInstall("a-dice", { channelIds: ["c-games"] });
    });

    expect(harness.port.install).toHaveBeenCalledExactlyOnceWith("a-dice", { channelIds: ["c-games"] });
    expect(made).toEqual(installedBot());
    expect(confirm).not.toHaveBeenCalled();
  });

  it("offers to confirm the second step when install is refused for it, and answers nothing when declined", async () => {
    harness.port = fakeBotsPort({ install: vi.fn().mockRejectedValue(needsStep()) });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
    const pane = open();

    let made: unknown = "unset";
    await act(async () => {
      made = await pane?.onInstall("a-dice", { channelIds: ["c-games"] });
    });

    expect(confirm).toHaveBeenCalledTimes(1);
    expect(made).toBeUndefined();
  });

  it("sends the person to confirm the second step on the sign-in page when an accept is refused for it", async () => {
    const { leaveFor } = await import("@/lib/auth/leaveFor");
    harness.port = fakeBotsPort({ accept: vi.fn().mockRejectedValue(needsStep()) });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    const pane = open();

    let made: unknown = "unset";
    await act(async () => {
      made = await pane?.onAccept("a-dice", { version: "1.1.0" });
    });

    expect(harness.port.accept).toHaveBeenCalledExactlyOnceWith("a-dice", { version: "1.1.0" });
    expect(leaveFor).toHaveBeenCalledTimes(1);
    expect(vi.mocked(leaveFor).mock.calls[0]?.[0]).toMatch(/^\/login\?confirm=1&fresh=1&returnUrl=/);
    expect(made).toBeUndefined();
  });

  it("accepts straight through when no second step is wanted", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await pane?.onAccept("a-dice", { version: "1.1.0" });
    });

    expect(harness.port.accept).toHaveBeenCalledExactlyOnceWith("a-dice", { version: "1.1.0" });
    expect(confirm).not.toHaveBeenCalled();
  });

  it("does not turn another refusal into a question about the second step", async () => {
    harness.port = fakeBotsPort({ install: vi.fn().mockRejectedValue(new BotRefusedError("unavailable")) });
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await expect(pane?.onInstall("a-dice", { channelIds: ["c-games"] })).rejects.toMatchObject({ reason: "unavailable" });
    });

    expect(confirm).not.toHaveBeenCalled();
  });

  it("asks for no second step to edit the channels or to uninstall", async () => {
    const confirm = vi.spyOn(window, "confirm");
    const pane = open();

    await act(async () => {
      await pane?.onChannels("a-dice", { channelIds: [] });
      await pane?.onUninstall("a-dice");
    });

    expect(harness.port.setChannels).toHaveBeenCalledWith("a-dice", { channelIds: [] });
    expect(harness.port.uninstall).toHaveBeenCalledWith("a-dice");
    expect(confirm).not.toHaveBeenCalled();
  });

  it("reads the list again after a stale accept, so the pane shows what is current", async () => {
    const list = vi.fn().mockResolvedValueOnce([availableBot()]).mockResolvedValue([installedBot()]);
    harness.port = fakeBotsPort({ list, accept: vi.fn().mockRejectedValue(new BotRefusedError("version-changed")) });
    const pane = open();
    await act(async () => pane?.onShow());

    await act(async () => {
      await expect(pane?.onAccept("a-dice", { version: "1.1.0" })).rejects.toMatchObject({ reason: "version-changed" });
    });

    expect(list).toHaveBeenCalledTimes(2);
    expect(harness.props["bots"]).toMatchObject({ entries: [installedBot()] });
  });
});
