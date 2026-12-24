import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";

import { ConfirmProvider } from "@/components/primitives/ConfirmDialog";
import {
  activitiesApi,
  ActivityRequestError,
  type ActivityEntry,
  type ActivityLibrary,
} from "@/lib/activities/api";
import type { PickerRequest } from "@/state/hooks";
import type * as Api from "@/lib/activities/api";
import type { VoiceActivitySummary } from "@/lib/realtime/types";
import { resetStubs, setStubs, stubs } from "@/test/hookStubs";

import { ActivityPicker } from "./ActivityPicker";

vi.mock("@/state/hooks", async () => (await import("@/test/hookStubs")).hooksModule);
vi.mock("@/lib/activities/api", async (importOriginal) => ({
  ...(await importOriginal<typeof Api>()),
  activitiesApi: { list: vi.fn() },
}));

const list = vi.mocked(activitiesApi.list);

const entry = (install: string, name: string, extra: Partial<ActivityEntry> = {}): ActivityEntry => ({
  install,
  name,
  version: "1.0.0",
  description: `${name} for the channel.`,
  icon: null,
  cover: null,
  running: false,
  supported: true,
  devices: null,
  seats: null,
  minPlayers: null,
  categories: [],
  author: null,
  solo: false,
  permissions: [],
  ...extra,
});
const library = (patch: Partial<ActivityLibrary> = {}): ActivityLibrary => ({
  activities: [
    entry("synctube", "SyncTube"),
    entry("buzzer", "Buzzer", { seats: 8 }),
    entry("jump", "Voice Jump", { supported: false, devices: ["phone"], permissions: ["media.microphoneLevel"] }),
  ],
  live: null,
  owner: null,
  viewerIsOwner: false,
  voiceOnly: [],
  installed: null,
  ...patch,
});
const running: VoiceActivitySummary = {
  install: "synctube",
  name: "SyncTube",
  icon: null,
  host: "u-maja",
  participants: ["u-maja", "u-ada"],
  seats: null,
};

function open(picker: PickerRequest = { scope: "voice", channelId: "voice-1", change: false }) {
  setStubs({ activities: { picker } });
  return render(
    <ConfirmProvider>
      <ActivityPicker />
    </ConfirmProvider>,
  );
}
const settle = () => act(async () => {});
const dialog = () => within(screen.getByRole("dialog", { name: "Aktywności" }));
/** The card that holds the activity's button, for what it says around it. */
const cardOf = (button: HTMLElement) => within(button.closest("li") as HTMLElement);

beforeEach(() => {
  resetStubs();
  setStubs({
    session: { connection: "connected" },
    directory: {
      channelName: () => "voice",
      members: [{ id: "u-ada", username: "ada", displayName: "Ania Mazur", presence: "online" }],
    },
  });
});
afterEach(() => {
  vi.useRealTimers();
  vi.clearAllMocks();
});

it("starts the picked activity, and says on the card why the server refused another", async () => {
  list.mockResolvedValueOnce(library());
  vi.mocked(stubs.activities.launch)
    .mockResolvedValueOnce(undefined)
    .mockRejectedValueOnce(new ActivityRequestError(409, "full", "Full"));
  open();
  await settle();

  expect(list).toHaveBeenCalledWith("voice-1", { device: "desktop" }, expect.any(AbortSignal));
  expect(dialog().getByText("Na kanale voice")).toBeInTheDocument();
  const jump = dialog().getByRole("button", { name: "Voice Jump Nie działa na komputerze" });
  expect(jump).toHaveAttribute("aria-disabled", "true");
  fireEvent.click(jump);
  expect(stubs.activities.launch).not.toHaveBeenCalled();

  fireEvent.click(dialog().getByRole("button", { name: "SyncTube Uruchom na kanale voice" }));
  await settle();
  expect(stubs.activities.launch).toHaveBeenCalledWith(
    "voice-1",
    { install: "synctube", name: "SyncTube", icon: null, seats: null },
    {},
  );

  const buzzer = dialog().getByRole("button", { name: "Buzzer Uruchom na kanale voice" });
  expect(cardOf(buzzer).getByText("Do 8 graczy")).toBeInTheDocument();
  fireEvent.click(buzzer);
  await settle();
  expect(buzzer).toHaveAccessibleDescription(/Komplet\. Spróbuj, gdy ktoś wyjdzie\./);
});

it("asks the host before swapping the running activity, and swaps only on yes", async () => {
  list.mockResolvedValue(library({ live: running }));
  setStubs({ activities: { live: new Map([["voice-1", running]]) } });
  open({ scope: "voice", channelId: "voice-1", change: true });
  await settle();

  expect(dialog().getByText("Prowadzisz. W środku też Ania Mazur.")).toBeInTheDocument();
  const swap = () => fireEvent.click(dialog().getByRole("button", { name: "Buzzer Zamień" }));

  swap();
  await settle();
  const question = screen.getByRole("dialog", { name: "Zamienić SyncTube na Buzzer?" });
  expect(question).toHaveTextContent("SyncTube zakończy się u wszystkich na kanale voice, a w jej miejsce uruchomi się Buzzer.");
  expect(question).toHaveTextContent("W środku Ania Mazur");
  fireEvent.click(within(question).getByRole("button", { name: "Anuluj" }));
  await settle();
  expect(stubs.activities.launch).not.toHaveBeenCalled();

  swap();
  await settle();
  fireEvent.click(screen.getByRole("button", { name: "Zamień" }));
  await settle();
  expect(stubs.activities.launch).toHaveBeenCalledWith(
    "voice-1",
    { install: "buzzer", name: "Buzzer", icon: null, seats: 8 },
    { replace: true },
  );
});

it("tries again on its own, further apart each time, while the server does not answer", async () => {
  vi.useFakeTimers();
  list
    .mockRejectedValueOnce(new ActivityRequestError(503, null, "Unavailable"))
    .mockRejectedValueOnce(new ActivityRequestError(503, null, "Unavailable"))
    .mockResolvedValueOnce(library());
  open();
  await settle();

  expect(dialog().getByRole("status")).toHaveTextContent("Serwer nie odpowiada");
  expect(dialog().getByRole("status")).toHaveTextContent("Kolejna próba za 3 s. Błąd 503.");
  await act(async () => {
    await vi.advanceTimersByTimeAsync(3000);
  });
  expect(list).toHaveBeenCalledTimes(2);
  expect(dialog().getByRole("status")).toHaveTextContent("Kolejna próba za 6 s.");

  fireEvent.click(dialog().getByRole("button", { name: "Spróbuj teraz" }));
  await settle();
  expect(list).toHaveBeenCalledTimes(3);
  expect(dialog().queryByText("Serwer nie odpowiada")).toBeNull();
  expect(dialog().getByRole("button", { name: "SyncTube Uruchom na kanale voice" })).toBeInTheDocument();
});

it.each([
  [true, "Aktywności to gry i wspólne oglądanie, które osoby na kanale uruchamiają razem. Dodajesz je w Cockpicie.", "Otwórz Cockpit"],
  [false, "Dodaje je właściciel instancji.", "Napisz"],
] as const)("with nothing to pick (owner: %s) says who can add activities", async (viewerIsOwner, text, action) => {
  list.mockResolvedValueOnce(
    library({
      activities: [],
      viewerIsOwner,
      owner: { id: "u-owner", name: "Owner", avatar: null },
    }),
  );
  open();
  await settle();

  expect(dialog().getByText("Na tej instancji nie ma jeszcze aktywności")).toBeInTheDocument();
  expect(dialog().getByText(text)).toBeInTheDocument();
  if (action === "Napisz") {
    expect(dialog().getByText("Właściciel instancji")).toBeInTheDocument();
    fireEvent.click(dialog().getByRole("button", { name: "Napisz" }));
    expect(stubs.friends.messagePerson).toHaveBeenCalledWith("u-owner");
    expect(stubs.activities.closePicker).toHaveBeenCalled();
  } else {
    expect(dialog().getByRole("link", { name: action })).toHaveAttribute("href", "/cockpit/activities");
    expect(dialog().queryByText("Właściciel instancji")).toBeNull();
  }
});

it("offers only personal launches when opened from the rail", async () => {
  list.mockResolvedValueOnce(library({ activities: [entry("board", "Whiteboard")], voiceOnly: ["SyncTube"] }));
  open({ scope: "personal" });
  await settle();

  const picker = dialog();
  expect(picker.getByText("Solo, w oknie")).toBeInTheDocument();
  expect(list).toHaveBeenCalledWith("personal", { device: "desktop" }, expect.any(AbortSignal));
  expect(picker.queryByRole("button", { name: /SyncTube/ })).toBeNull();
  fireEvent.click(picker.getByRole("button", { name: "Whiteboard Otwórz w oknie" }));
  expect(stubs.activities.launch).toHaveBeenCalledWith("personal", { install: "board", name: "Whiteboard", icon: null, seats: null }, {});
});

it("explains a voice-only library in the solo picker", async () => {
  list.mockResolvedValueOnce(library({ activities: [], voiceOnly: ["SyncTube"] }));
  open({ scope: "personal" });
  await settle();

  expect(screen.getByText("Brak włączonych aktywności solo")).toBeInTheDocument();
  expect(screen.getByText(/SyncTube/)).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: /SyncTube/ })).toBeNull();
});

it("sorts the cards by the categories the manifests name, and keeps the rest under Other", async () => {
  list.mockResolvedValueOnce(
    library({
      activities: [
        entry("synctube", "SyncTube", { categories: ["media"] }),
        entry("buzzer", "Buzzer", { categories: ["quiz", "party"] }),
        entry("draw", "Doodle", { categories: ["party", "drawing"] }),
        entry("notes", "Notes"),
      ],
    }),
  );
  open();
  await settle();

  const groups = within(dialog().getByRole("group", { name: "Kategorie" }));
  expect(groups.getAllByRole("button").map((button) => button.textContent)).toEqual([
    "Wszystkie4",
    "Imprezowe2",
    "Rysowanie1",
    "Filmy i muzyka1",
    "Quizy1",
    "Inne1",
  ]);
  expect(groups.getByRole("button", { name: /^Wszystkie/ })).toHaveAttribute("aria-pressed", "true");

  fireEvent.click(groups.getByRole("button", { name: /^Imprezowe/ }));
  expect(groups.getByRole("button", { name: /^Imprezowe/ })).toHaveAttribute("aria-pressed", "true");
  expect(dialog().getByRole("heading", { name: "Imprezowe" })).toBeInTheDocument();
  expect(dialog().getAllByRole("button", { name: /Uruchom na kanale voice$/ })).toHaveLength(2);
  expect(dialog().getByRole("button", { name: "Buzzer Uruchom na kanale voice" })).toBeInTheDocument();
  expect(dialog().getByRole("button", { name: "Doodle Uruchom na kanale voice" })).toBeInTheDocument();

  fireEvent.click(groups.getByRole("button", { name: /^Inne/ }));
  expect(dialog().getByRole("button", { name: "Notes Uruchom na kanale voice" })).toBeInTheDocument();
  expect(dialog().queryByRole("button", { name: /SyncTube/ })).toBeNull();

  fireEvent.change(dialog().getByRole("searchbox", { name: "Szukaj aktywności" }), { target: { value: "sync" } });
  fireEvent.click(groups.getByRole("button", { name: /^Wszystkie/ }));
  expect(dialog().getByRole("button", { name: "SyncTube Uruchom na kanale voice" })).toBeInTheDocument();
  expect(dialog().queryByRole("button", { name: /Buzzer/ })).toBeNull();
});

it("offers no categories while no manifest names one", async () => {
  list.mockResolvedValueOnce(library());
  open();
  await settle();

  expect(dialog().queryByRole("group", { name: "Kategorie" })).toBeNull();
  expect(dialog().getByRole("heading", { name: "Wszystkie" })).toBeInTheDocument();
});

it("says on each card who made it, how many it takes, and what it is", async () => {
  list.mockResolvedValueOnce(
    library({
      activities: [
        entry("buzzer", "Buzzer", { minPlayers: 2, seats: 8, categories: ["quiz"], author: { name: "Orbit Games", url: null } }),
        entry("duel", "Duel", { minPlayers: 2, seats: 2 }),
        entry("lobby", "Lobby", { minPlayers: 3 }),
        entry("board", "Whiteboard"),
      ],
    }),
  );
  open();
  await settle();

  const buzzer = cardOf(dialog().getByRole("button", { name: "Buzzer Uruchom na kanale voice" }));
  expect(buzzer.getByText("Orbit Games")).toBeInTheDocument();
  expect(buzzer.getByText("2–8 graczy")).toBeInTheDocument();
  expect(buzzer.getByText("Quizy")).toBeInTheDocument();
  expect(cardOf(dialog().getByRole("button", { name: "Duel Uruchom na kanale voice" })).getByText("2 gracze")).toBeInTheDocument();
  expect(cardOf(dialog().getByRole("button", { name: "Lobby Uruchom na kanale voice" })).getByText("Od 3 graczy")).toBeInTheDocument();
  expect(cardOf(dialog().getByRole("button", { name: "Whiteboard Uruchom na kanale voice" })).getByText("Bez limitu")).toBeInTheDocument();
  expect(dialog().getByRole("button", { name: "Buzzer Uruchom na kanale voice" })).toHaveAccessibleDescription(
    "Buzzer for the channel.",
  );
});

it("opens what runs on your own in its window from the Solo pill, and offers no pill for the rest", async () => {
  list.mockResolvedValueOnce(library({ activities: [entry("board", "Whiteboard", { solo: true }), entry("buzzer", "Buzzer")] }));
  open();
  await settle();

  expect(dialog().getAllByRole("button", { name: /solo, w oknie/ })).toHaveLength(1);
  fireEvent.click(dialog().getByRole("button", { name: "Uruchom Whiteboard solo, w oknie" }));
  await settle();
  expect(stubs.activities.launch).toHaveBeenCalledWith("personal", { install: "board", name: "Whiteboard", icon: null, seats: null }, {});
});

it("offers no Solo pill while the host picks what replaces the running activity", async () => {
  list.mockResolvedValue(library({ live: running, activities: [entry("board", "Whiteboard", { solo: true })] }));
  setStubs({ activities: { live: new Map([["voice-1", running]]) } });
  open({ scope: "voice", channelId: "voice-1", change: true });
  await settle();

  expect(dialog().getByRole("button", { name: "Whiteboard Zamień" })).toBeInTheDocument();
  expect(dialog().queryByRole("button", { name: /solo, w oknie/ })).toBeNull();
});

it("brings back the window of what you already run on your own, instead of starting it again", async () => {
  list.mockResolvedValueOnce(library({ activities: [entry("board", "Whiteboard", { solo: true })] }));
  setStubs({
    activities: {
      personal: {
        place: "personal",
        install: "board",
        access: "token",
        src: "https://board.example/",
        title: "Whiteboard",
        icon: null,
        permissions: [],
        embedHosts: [],
        digest: null,
        keepFiles: true,
      },
    },
  });
  open({ scope: "personal" });
  await settle();

  expect(dialog().getByText("Działa w tle.")).toBeInTheDocument();
  fireEvent.click(dialog().getByRole("button", { name: "Whiteboard Wróć" }));
  expect(stubs.activities.launch).not.toHaveBeenCalled();
  expect(stubs.ui.showActivityWindow).toHaveBeenCalled();
  expect(stubs.activities.closePicker).toHaveBeenCalled();
});
