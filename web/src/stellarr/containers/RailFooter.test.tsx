import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { resetStubs, setStubs, stubs } from "@/test/hookStubs";

import { RailAccount, RailVoiceDock } from "./RailFooter";

vi.mock("@/state/hooks", async () => (await import("@/test/hookStubs")).hooksModule);

beforeEach(resetStubs);

describe("RailVoiceDock", () => {
  beforeEach(() => {
    setStubs({
      voice: {
        call: {
          channelId: "c-salon",
          channelName: "Salon",
          startedAt: Date.now(),
          muted: false,
          deafened: false,
          cameraOn: false,
          cameraPending: false,
          sharing: false,
          latencyMs: 40,
          connectionQuality: "good",
          headline: "connected",
        },
      },
    });
  });

  it("leaves the call through the ui", async () => {
    const user = userEvent.setup();
    render(<RailVoiceDock />);

    await user.click(screen.getByRole("button", { name: "Rozłącz" }));

    expect(stubs.ui.leaveCall).toHaveBeenCalledTimes(1);
  });

  it("stores a choice from the microphone menu in the voice settings", async () => {
    const user = userEvent.setup();
    render(<RailVoiceDock />);

    await user.click(screen.getByRole("button", { name: "Jakość i ustawienia mikrofonu" }));
    await user.click(screen.getByRole("radio", { name: "Speex" }));

    expect(stubs.ports.voiceSettings.update).toHaveBeenCalledWith({
      noiseSuppression: "speex",
    });
  });

  it("folds down to its status line while the call's view is on screen", () => {
    const controls = () => screen.queryByRole("button", { name: "Mikrofon" });
    const views: [Parameters<typeof setStubs>[0]["ui"], boolean][] = [
      [{ space: "server", roomView: "text", inConversationCall: false }, false],
      [{ space: "server", roomView: "voice", inConversationCall: false }, true],
      // In a conversation the channel's stage is not on screen, whatever the
      // server side last showed.
      [{ space: "dm", roomView: "voice", inConversationCall: false }, false],
      [{ space: "dm", roomView: "text", inConversationCall: true }, true],
    ];
    for (const [ui, folded] of views) {
      setStubs({ ui });
      const { unmount } = render(<RailVoiceDock />);
      expect(controls() === null).toBe(folded);
      expect(screen.getByRole("button", { name: "Rozłącz" })).toBeInTheDocument();
      unmount();
    }
  });
});

describe("RailVoiceDock with your own activity", () => {
  const board = {
    place: "personal",
    install: "board",
    access: "lease",
    src: "https://board.example/",
    title: "Whiteboard",
    icon: null,
    permissions: [],
    embedHosts: [],
    digest: null,
    keepFiles: true,
  };
  const entry = () => screen.getByRole("button", { name: /^Whiteboard/ });

  it("shows nothing while none runs", () => {
    render(<RailVoiceDock />);

    expect(screen.queryByRole("button", { name: /Whiteboard/ })).toBeNull();
  });

  it.each([
    [{ activityWindowOpen: true, activityOpen: false }, "W oknie", "Zminimalizuj Whiteboard", "hideActivityWindow"],
    [{ activityWindowOpen: false, activityOpen: false }, "W tle", "Wróć do Whiteboard", "showActivityWindow"],
    [{ activityWindowOpen: false, activityOpen: true }, "Powiększona", "Wróć do Whiteboard", "showActivityWindow"],
  ] as const)("says where it is and is the way to it, whole (%j)", async (ui, where, action, call) => {
    const user = userEvent.setup();
    setStubs({ activities: { personal: board }, ui });
    render(<RailVoiceDock />);

    expect(entry()).toHaveAccessibleName(`Whiteboard${where}`);
    expect(entry()).toHaveAccessibleDescription(action);
    await user.click(entry());
    expect(stubs.ui[call]).toHaveBeenCalledOnce();
  });

  it("closes it from the cross beside", async () => {
    const user = userEvent.setup();
    setStubs({ activities: { personal: board } });
    render(<RailVoiceDock />);

    await user.click(screen.getByRole("button", { name: "Zamknij Whiteboard" }));
    expect(stubs.activities.leave).toHaveBeenCalledWith("personal");
  });

  it("says on the call what of it goes on out of view, and leads back to it", async () => {
    const user = userEvent.setup();
    const call = {
      channelId: "c-salon",
      channelName: "Salon",
      startedAt: Date.now(),
      muted: false,
      deafened: false,
      cameraOn: false,
      cameraPending: false,
      sharing: false,
      latencyMs: 40,
      connectionQuality: "good",
      headline: "connected",
    } as const;
    const synctube = { ...board, place: "c-salon", install: "synctube", title: "SyncTube" };
    setStubs({ voice: { call }, activities: { voice: synctube }, ui: { space: "server", roomView: "text" } });
    const { unmount } = render(<RailVoiceDock />);

    expect(screen.getByText("SyncTube w tle")).toBeInTheDocument();
    await user.click(screen.getByTitle("Wróć do SyncTube"));
    expect(stubs.ui.returnToChannel).toHaveBeenCalledOnce();
    unmount();

    // On another channel's activity, the call says nothing of it.
    setStubs({ activities: { voice: { ...synctube, place: "c-other" } } });
    render(<RailVoiceDock />);
    expect(screen.queryByText("SyncTube w tle")).toBeNull();
  });
});

describe("RailAccount", () => {
  it("shows the status you chose rather than the one the socket implies", () => {
    setStubs({ session: { presence: "dnd" } });
    render(<RailAccount />);

    expect(screen.getByRole("button", { name: "MajaNie przeszkadzać" })).toBeInTheDocument();
  });

  it("holds a placeholder until the signed-in user is known", () => {
    setStubs({ session: { user: null } });
    render(<RailAccount />);

    expect(screen.getByRole("button", { name: /^…/ })).toBeInTheDocument();
  });

  it("opens the account panel when the shell is asked to, with the focus on the availability that is set", async () => {
    setStubs({ session: { presence: "dnd" }, ui: { accountPanelOpen: true } });
    render(<RailAccount />);

    const availability = screen.getByRole("group", { name: "Twoja dostępność" });
    expect(availability).toBeVisible();
    const chosen = within(availability).getByRole("button", { pressed: true });
    expect(chosen).toHaveTextContent("Nie przeszkadzać");
    await waitFor(() => expect(chosen).toHaveFocus());
  });

  it("opens the account settings from the only shortcut beside the user", async () => {
    const user = userEvent.setup();
    render(<RailAccount />);

    await user.click(screen.getByRole("button", { name: "Ustawienia użytkownika" }));

    expect(stubs.ui.openModal).toHaveBeenCalledWith("account");
    expect(screen.queryByRole("button", { name: "Wiadomości prywatne" })).not.toBeInTheDocument();
  });
});
