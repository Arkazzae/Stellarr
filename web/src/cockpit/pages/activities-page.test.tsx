import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type * as CockpitApiModule from "../lib/api";
import { CockpitApiError, cockpitRequest } from "../lib/api";
import { selectPolish } from "../test/locale";
import { ActivitiesPage } from "./activities-page";

selectPolish();
vi.mock("../lib/api", async (importOriginal) => ({
  ...(await importOriginal<typeof CockpitApiModule>()),
  cockpitRequest: vi.fn(),
}));

const api = vi.mocked(cockpitRequest);
const base = "/api/cockpit/activities";
const url = "https://github.com/example/games";

/** What the page sent to one endpoint, in order. */
const sent = (path: string) => api.mock.calls.filter(([called]) => called === base + path).map(([, options]) => options?.body);
const row = (name: string) => screen.getByRole("row", { name: new RegExp(name) });

interface Version {
  id: string;
  name: string;
  version: string;
  permissions?: string[];
  connects?: { host: string; why: string }[];
}

/** A published version of an activity in the example repository. */
function release({ id, name, version, permissions = [], connects = [] }: Version) {
  return {
    artwork: { icon: `data:image/png;base64,${id}`, cover: null as string | null },
    source: url,
    release: `${url}/releases/tag/${id}/v${version}`,
    digest: version.replace(/\D/g, "").padEnd(64, "d"),
    revision: "e".repeat(40),
    bytes: 8_300_000,
    manifest: { id, name, version, description: `Play ${name}`, permissions, connects },
  };
}

/** The same from a file: no repository, no release page and no commit. */
function packaged(version: Version) {
  return { ...release(version), source: "file", release: null, revision: null };
}

interface Kept {
  installedAt?: string | null;
  updatedAt?: string | null;
  check?: { checkedAt: string; version: string | null; release: string | null; error: string | null } | null;
  keepFiles?: boolean;
}

/** An installation as the library lists it. */
function installed(version: ReturnType<typeof release> | ReturnType<typeof packaged>, install: string, enabled = true, kept: Kept = {}) {
  return { ...version, install, enabled, installedAt: null, updatedAt: null, check: null, keepFiles: true, ...kept };
}

/** A look the server made at noon on 14 March 2025, a day that is never today. */
const looked = (found: Partial<NonNullable<Kept["check"]>> = {}) => ({
  checkedAt: "2025-03-14T12:00:00Z",
  version: null,
  release: null,
  error: null,
  ...found,
});

// A block body: Vitest would run a returned mock as the test's teardown.
beforeEach(() => {
  api.mockReset();
  sessionStorage.clear();
});

describe("ActivitiesPage", () => {
  it("lists what is installed with its version and its date, the last update check, source, access and state", async () => {
    const music = release({
      id: "music",
      name: "Music",
      version: "1.0.0",
      permissions: ["media.microphoneLevel"],
      connects: [{ host: "tracks.example.org", why: "Previews" }],
    });
    const chess = release({ id: "chess", name: "Chess", version: "0.3.0" });
    api.mockImplementation(async (path) => {
      if (path === base) {
        return {
          activities: [
            installed(music, "music-install", true, {
              installedAt: "2026-11-01T12:00:00Z",
              updatedAt: "2026-11-20T12:00:00Z",
              check: looked(),
            }),
            installed(chess, "chess-install", false, {
              check: looked({ version: "0.4.0", release: `${url}/releases/tag/chess/v0.4.0` }),
            }),
          ],
          hosting: true,
          checkHours: 12,
        };
      }
      throw new Error("Unexpected activity request " + path);
    });
    render(<ActivitiesPage />);

    const musicRow = await screen.findByRole("row", { name: /Music/ });
    expect(within(musicRow).getByText("1.0.0")).toBeTruthy();
    // The day the current version came, an update here, in full on hover.
    const since = within(musicRow).getByText("20 lis 2026");
    expect(since.getAttribute("title")).toMatch(/^Zaktualizowano 20 lis 2026/);
    expect(within(musicRow).getByRole("link", { name: "example/games" }).getAttribute("href")).toBe(url);
    expect(within(musicRow).getByText("Głośność mikrofonu")).toBeTruthy();
    expect(within(musicRow).getByText("tracks.example.org")).toBeTruthy();
    // The server's own look, before anybody asked.
    expect(within(musicRow).getByText("Aktualna")).toBeTruthy();
    expect(within(musicRow).getByText(/^Sprawdzono 14 mar/)).toBeTruthy();
    expect(screen.getByText("Aktualizacje sprawdzane automatycznie co 12 godz.")).toBeTruthy();
    expect(within(musicRow).getByRole("switch").getAttribute("aria-checked")).toBe("true");
    expect(within(musicRow).getByText("Włączona")).toBeTruthy();

    const chessRow = row("Chess");
    expect(within(chessRow).getByText("0.3.0").nextElementSibling).toBeNull();
    expect(within(chessRow).getByText("Dostępna 0.4.0")).toBeTruthy();
    expect(within(chessRow).getByRole("button", { name: "Aktualizuj" })).toBeTruthy();
    expect(within(chessRow).getByText("Brak")).toBeTruthy();
    expect(within(chessRow).getByRole("switch").getAttribute("aria-checked")).toBe("false");
    expect(within(chessRow).getByText("Wyłączona")).toBeTruthy();
  });

  it("says so when nothing is installed, and when the instance cannot serve activities", async () => {
    api.mockResolvedValue({ activities: [], hosting: false, checkHours: 12 });
    render(<ActivitiesPage />);

    expect(await screen.findByText(/Nie zainstalowano jeszcze żadnej aktywności/)).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("domenę aktywności");
    expect((screen.getByRole("button", { name: "Sprawdź aktualizacje" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("reviews and installs just the selected activity from a multi-activity release", async () => {
    const music = release({ id: "music", name: "Music", version: "1.0.0" });
    const cards = {
      ...release({
        id: "cards",
        name: "Cards",
        version: "2.0.0",
        permissions: ["media.cameraTile"],
        connects: [{ host: "art.example.org", why: "Card illustrations" }],
      }),
      artwork: { icon: "data:image/png;base64,AQ==", cover: "data:image/webp;base64,Ag==" },
    };
    const choice = ({ release: page, manifest, bytes }: typeof music) => ({
      release: page,
      id: manifest.id,
      name: manifest.name,
      version: manifest.version,
      bytes,
    });
    // A separate installation from this source already exists and stays enabled.
    const library = [installed(music, "music-install")];
    api.mockImplementation(async (path, options = {}) => {
      if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
      if (path === base + "/discover") return { source: url, entries: [choice(music), choice(cards)] };
      if (path === base + "/review") return cards;
      if (path === base + "/install") {
        library.push(installed(cards, "cards-install"));
        return cards;
      }
      if (path === base + "/cards-install/manage") {
        expect(options.body).toEqual({ action: "disable" });
        library[1]!.enabled = false;
        return { ok: true };
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Music/ });

    await user.click(screen.getByRole("button", { name: "Dodaj aktywność" }));
    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByRole("textbox"), url);
    await user.click(within(dialog).getByRole("button", { name: "Znajdź aktywności" }));

    // A repository with several activities is not read until one is chosen.
    const pick = await within(dialog).findByRole("button", { name: /Cards.*2\.0\.0/ });
    expect(within(dialog).getByRole("button", { name: /Music.*1\.0\.0/ })).toBeTruthy();
    expect(sent("/review")).toHaveLength(0);
    expect(within(dialog).queryByRole("button", { name: "Zainstaluj i włącz" })).toBeNull();

    await user.click(pick);
    expect(await within(dialog).findByText("art.example.org")).toBeTruthy();
    expect(dialog.querySelector('img[src="data:image/png;base64,AQ=="]')).not.toBeNull();
    expect(dialog.querySelector('img[src="data:image/webp;base64,Ag=="]')).not.toBeNull();
    expect(within(dialog).getByText(/Pokazywanie kamery/)).toBeTruthy();
    expect(within(dialog).getByText("Card illustrations")).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Zainstaluj i włącz" }));
    const added = await screen.findByRole("row", { name: /Cards/ });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(screen.getByRole("alert").textContent).toBe("Zainstalowano i włączono aktywność Cards 2.0.0.");
    expect(sent("/review")).toEqual([{ url: cards.release, id: "cards", update: undefined }]);
    expect(sent("/install")).toEqual([
      { url: cards.release, id: "cards", digest: cards.digest, revision: cards.revision, update: undefined },
    ]);

    await user.click(within(added).getByRole("switch", { name: "Włącz aktywność Cards" }));
    await waitFor(() => expect(within(row("Cards")).getByRole("switch").getAttribute("aria-checked")).toBe("false"));
    expect(library.map((entry) => [entry.install, entry.enabled])).toEqual([
      ["music-install", true],
      ["cards-install", false],
    ]);
  });

  it("keeps the reason in the dialog when a repository offers nothing", async () => {
    api.mockImplementation(async (path) => {
      if (path === base) return { activities: [], hosting: true, checkHours: 12 };
      if (path === base + "/discover") {
        throw new CockpitApiError(400, "Bad request", { activity: ["No matching stable activity release."] });
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByText(/Nie zainstalowano jeszcze/);

    await user.click(screen.getByRole("button", { name: "Dodaj aktywność" }));
    const dialog = screen.getByRole("dialog");
    await user.type(within(dialog).getByRole("textbox"), url);
    await user.click(within(dialog).getByRole("button", { name: "Znajdź aktywności" }));

    expect((await within(dialog).findByRole("alert")).textContent).toBe("No matching stable activity release.");
    expect(sent("/review")).toHaveLength(0);
  });

  it("has the server look at every installation in turn, then reviews and installs the update it found", async () => {
    const cards = release({
      id: "cards",
      name: "Cards",
      version: "2.0.0",
      permissions: ["media.cameraTile", "media.gifs"],
      connects: [{ host: "art.example.org", why: "Card illustrations" }],
    });
    const next = release({
      id: "cards",
      name: "Cards",
      version: "2.1.0",
      permissions: ["media.cameraTile", "media.microphoneLevel", "input.pointerLock"],
      connects: [
        { host: "art.example.org", why: "Card illustrations" },
        { host: "stats.example.org", why: "Rankings" },
      ],
    });
    const music = release({ id: "music", name: "Music", version: "1.0.0" });
    const library = [installed(cards, "cards-install"), installed(music, "music-install")];
    let looking = 0;
    api.mockImplementation(async (path, options = {}) => {
      if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
      const asked = path.match(/^\/api\/cockpit\/activities\/(.+)\/check$/);
      if (asked) {
        // The server reads two releases at once at most, so the page asks for one at a time.
        expect(++looking).toBe(1);
        await Promise.resolve();
        looking--;
        const entry = library.find((candidate) => candidate.install === asked[1])!;
        entry.check = entry === library[0] ? looked({ version: "2.1.0", release: next.release }) : looked();
        return entry.check;
      }
      if (path === base + "/review") return next;
      if (path === base + "/install") {
        // The server carries the look that found this version over to it.
        library[0] = installed(next, "cards-install", true, { check: looked() });
        return next;
      }
      throw new Error("Unexpected activity request " + path + " " + JSON.stringify(options.body));
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Cards/ });
    expect(within(row("Cards")).getByText("Nie sprawdzono")).toBeTruthy();

    await user.click(screen.getByRole("button", { name: "Sprawdź aktualizacje" }));
    expect(await within(row("Cards")).findByText("Dostępna 2.1.0")).toBeTruthy();
    expect(await within(row("Music")).findByText("Aktualna")).toBeTruthy();
    expect(api.mock.calls.map(([called]) => called).filter((called) => called.endsWith("/check"))).toEqual([
      base + "/cards-install/check",
      base + "/music-install/check",
    ]);
    expect(sent("/review")).toHaveLength(0);

    // The release is read, for the review, only when the owner opens it.
    await user.click(within(row("Cards")).getByRole("button", { name: "Aktualizuj" }));
    const dialog = await screen.findByRole("dialog");
    expect(sent("/review")).toEqual([{ url, id: "cards", update: "cards-install" }]);
    expect(within(dialog).getByText("2.0.0 → 2.1.0")).toBeTruthy();
    const line = (text: RegExp | string) => within(dialog).getByText(text).closest("li")!;
    expect(within(line(/Odczyt głośności mikrofonu/)).getByText("Dodano")).toBeTruthy();
    expect(within(line(/GIF-ów od dostawcy GIF-ów instancji/)).getByText("Usunięto")).toBeTruthy();
    expect(within(line(/Pokazywanie kamery/)).queryByText("Dodano")).toBeNull();
    expect(within(line(/Przechwytywanie wskaźnika myszy/)).getByText("Dodano")).toBeTruthy();
    expect(within(line("stats.example.org")).getByText("Nowy lub zmieniony")).toBeTruthy();
    expect(within(line("art.example.org")).queryByText("Nowy lub zmieniony")).toBeNull();

    await user.click(within(dialog).getByRole("button", { name: "Aktualizuj" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(sent("/install")).toEqual([
      { url: next.release, id: "cards", digest: next.digest, revision: next.revision, update: "cards-install" },
    ]);
    expect(screen.getByRole("alert").textContent).toBe("Zaktualizowano aktywność Cards do wersji 2.1.0.");
    const updated = row("Cards");
    expect(within(updated).getByText("2.1.0")).toBeTruthy();
    expect(within(updated).getByText("Aktualna")).toBeTruthy();
    expect(within(updated).queryByRole("button", { name: "Aktualizuj" })).toBeNull();
  });

  it("looks again when the release a check found is gone by the time it is opened", async () => {
    const cards = release({ id: "cards", name: "Cards", version: "2.0.0" });
    const library = [
      installed(cards, "cards-install", true, {
        check: looked({ version: "2.1.0", release: `${url}/releases/tag/cards/v2.1.0` }),
      }),
    ];
    api.mockImplementation(async (path) => {
      if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
      if (path === base + "/review") return { current: true };
      if (path === base + "/cards-install/check") {
        library[0]!.check = looked();
        return library[0]!.check;
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);

    await user.click(await within(await screen.findByRole("row", { name: /Cards/ })).findByRole("button", { name: "Aktualizuj" }));

    expect(await within(row("Cards")).findByText("Aktualna")).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByRole("alert").textContent).toBe("Aktywność Cards jest aktualna.");
  });

  it("stops checking at GitHub's rate limit, and the row keeps the reason the server stored", async () => {
    const library = ["cards", "music"].map((id) =>
      installed(release({ id, name: id === "cards" ? "Cards" : "Music", version: "1.0.0" }), `${id}-install`),
    );
    api.mockImplementation(async (path) => {
      if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
      if (path === base + "/cards-install/check") {
        library[0]!.check = looked({ error: "GitHub rate limit reached." });
        throw new CockpitApiError(429, "GitHub rate limit reached.");
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Cards/ });

    await user.click(screen.getByRole("button", { name: "Sprawdź aktualizacje" }));

    const failed = row("Cards");
    expect(await within(failed).findByText("Nie udało się sprawdzić")).toBeTruthy();
    expect(within(failed).getByText("GitHub rate limit reached.")).toBeTruthy();
    expect(within(row("Music")).getByText("Nie sprawdzono")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toBe("GitHub rate limit reached.");
    expect(api.mock.calls.filter(([called]) => called.endsWith("/check"))).toHaveLength(1);
  });

  it("shows what an activity keeps for everyone and of people's own, and deletes all of it only once confirmed", async () => {
    const shared = release({ id: "board", name: "Board", version: "1.0.0", permissions: ["storage.shared"] });
    const scope = (records: number, recordBytes: number, boards: number, entries: number) =>
      ({ records, recordBytes, boards, entries, files: 0, fileBytes: 0 });
    let usage = {
      instance: scope(12, 3 * 1024, 1, 40), channel: { ...scope(5, 512, 0, 0), channels: 3 }, mine: { ...scope(7, 900, 0, 0), accounts: 2 },
    };
    api.mockImplementation(async (path) => {
      if (path === base) return { activities: [installed(shared, "board-install")], hosting: true, checkHours: 12 };
      if (path === base + "/board-install/storage") return structuredClone(usage);
      if (path === base + "/board-install/storage/wipe") {
        usage = { instance: scope(0, 0, 0, 0), channel: { ...scope(0, 0, 0, 0), channels: 0 }, mine: { ...scope(0, 0, 0, 0), accounts: 0 } };
        return structuredClone(usage);
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Board/ });

    await user.click(screen.getByRole("button", { name: "Akcje dla aktywności Board" }));
    await user.click(screen.getByRole("menuitem", { name: "Szczegóły" }));
    const dialog = screen.getByRole("dialog", { name: "Board" });
    const instance = await within(dialog).findByRole("row", { name: /Cała instancja/ });
    expect(within(instance).getByText("12")).toBeTruthy();
    expect(within(instance).getByText("40")).toBeTruthy();
    expect(within(dialog).getByRole("row", { name: /Kanały: 3/ })).toBeTruthy();
    // What people keep of their own is counted, and nobody lists it here.
    const own = within(dialog).getByRole("row", { name: /Własne dane osób: 2/ });
    expect(within(own).getByText("7")).toBeTruthy();
    expect(within(dialog).getByText(/Własne dane widzi tylko osoba/)).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Usuń dane" }));
    expect(sent("/board-install/storage/wipe")).toHaveLength(0);
    await user.click(within(within(dialog).getByRole("alert")).getByRole("button", { name: "Usuń dane" }));
    expect(await within(dialog).findByText("Aktywność nie zapisała jeszcze wspólnych danych.")).toBeTruthy();
    expect(sent("/board-install/storage/wipe")).toHaveLength(1);
  });

  it("lists the files an activity keeps with who sent them and where, a page at a time, and deletes one once confirmed", async () => {
    const shared = release({ id: "board", name: "Board", version: "1.0.0", permissions: ["storage.shared"] });
    const empty = { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0 };
    const usage = {
      instance: { ...empty, files: 2, fileBytes: 3 * 1024 }, channel: { ...empty, files: 1, fileBytes: 2048, channels: 1 }, mine: { ...empty, accounts: 0 },
    };
    const file = (id: string, name: string, place: Partial<{ scope: string; channel: unknown }> = {}) => ({
      id, name, type: "image/png", size: 1024, createdAt: Date.UTC(2026, 10, 20, 12), author: { id: "u1", name: "Ala" },
      scope: "instance", channel: null, ...place,
    });
    const salon = { scope: "channel", channel: { id: "c1", name: "salon", server: "Dom", direct: false } };
    api.mockImplementation(async (path) => {
      if (path === base) return { activities: [installed(shared, "board-install")], hosting: true, checkHours: 12 };
      if (path === base + "/board-install/storage") return structuredClone(usage);
      if (path === base + "/board-install/storage/files?limit=50") {
        return { items: [file("f1", "mapa.png"), file("f2", "kanal.png", salon)], next: "f2" };
      }
      if (path === base + "/board-install/storage/files?limit=50&after=f2") {
        return { items: [file("f3", "rozmowa.png", { scope: "channel", channel: { id: "d1", name: null, server: null, direct: true } })], next: null };
      }
      if (path === base + "/board-install/storage/files/f1/delete") {
        return { ...structuredClone(usage), instance: { ...empty, files: 1, fileBytes: 2048 } };
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Board/ });

    await user.click(screen.getByRole("button", { name: "Akcje dla aktywności Board" }));
    await user.click(screen.getByRole("menuitem", { name: "Szczegóły" }));
    const dialog = screen.getByRole("dialog", { name: "Board" });
    const map = await within(dialog).findByRole("row", { name: /mapa\.png/ });
    expect(within(map).getByText("Ala")).toBeTruthy();
    expect(within(map).getByText("Cała instancja")).toBeTruthy();
    expect(within(within(dialog).getByRole("row", { name: /kanal\.png/ })).getByText("#salon · Dom")).toBeTruthy();
    await user.click(within(dialog).getByRole("button", { name: "Pokaż więcej" }));
    const call = await within(dialog).findByRole("row", { name: /rozmowa\.png/ });
    expect(within(call).getByText("Rozmowa prywatna")).toBeTruthy();
    expect(within(dialog).queryByRole("button", { name: "Pokaż więcej" })).toBeNull();

    await user.click(within(map).getByRole("button", { name: "Usuń plik mapa.png" }));
    expect(sent("/board-install/storage/files/f1/delete")).toHaveLength(0);
    await user.click(within(within(dialog).getByRole("row", { name: /mapa\.png/ })).getByRole("button", { name: "Usuń plik mapa.png" }));
    await waitFor(() => expect(within(dialog).queryByRole("row", { name: /mapa\.png/ })).toBeNull());
    expect(sent("/board-install/storage/files/f1/delete")).toHaveLength(1);
    expect(within(dialog).getByRole("row", { name: /kanal\.png/ })).toBeTruthy();
  });

  describe("a package from a file", () => {
    const uploads = `${base}/uploads`;
    const zip = (size: number, name = "board.zip") => new File([new Uint8Array(size)], name, { type: "application/zip" });
    const board = (version: string, permissions: string[] = []) => packaged({ id: "board", name: "Board", version, permissions });

    /** An instance that takes packages: `offered` is what each one turns out to be, in turn. */
    function instance(library: ReturnType<typeof installed>[], offered: ReturnType<typeof board>[]) {
      const waiting = new Map<string, { offer: ReturnType<typeof board>; bytes: number; received: number }>();
      let count = 0;
      api.mockImplementation(async (path, { method, body } = {}) => {
        if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
        if (path === uploads) {
          const upload = `up-${++count}`;
          waiting.set(upload, { offer: offered[count - 1]!, bytes: (body as { bytes: number }).bytes, received: 0 });
          return { upload, partBytes: 8 * 1024 * 1024 };
        }
        const [, upload = "", rest] = /^\/api\/cockpit\/activities\/uploads\/([^/]+)(?:\/(.+))?$/.exec(path) ?? [];
        const held = waiting.get(upload);
        if (!held) throw new CockpitApiError(404, "The backend responded with status 404.");
        if (method === "DELETE") {
          waiting.delete(upload);
          return undefined;
        }
        if (method === "PUT") {
          expect(Number(rest)).toBe(held.received);
          held.received += (body as Blob).size;
          return { received: held.received };
        }
        expect(held.received).toBe(held.bytes);
        const current = library.find((entry) => entry.source === "file" && entry.manifest.id === held.offer.manifest.id);
        if (rest === "review") return { ...held.offer, update: current?.install ?? null };
        expect([rest, body]).toEqual(["install", { digest: held.offer.digest, update: current?.install ?? null }]);
        waiting.delete(upload);
        if (current) library[library.indexOf(current)] = installed(held.offer, current.install, true, { keepFiles: false });
        else library.push(installed(held.offer, "board-install", true, { keepFiles: false }));
        return held.offer;
      });
      return waiting;
    }

    it("uses the instance limit before sending a ZIP", async () => {
      api.mockResolvedValue({ activities: [], hosting: true, checkHours: 12, packageLimitBytes: 1024 * 1024 });
      const user = userEvent.setup();
      render(<ActivitiesPage />);
      await user.click(await screen.findByRole("button", { name: "Dodaj aktywność" }));
      await user.click(screen.getByRole("tab", { name: "Plik" }));
      expect(screen.getByText(/wynosi 1\sMiB/)).toBeTruthy();
      await user.upload(screen.getByLabelText("Paczka aktywności (.zip)"), zip(1024 * 1024 + 1));
      await user.click(screen.getByRole("button", { name: "Wyślij i przejrzyj" }));
      expect(await screen.findByText(/Paczka przekracza limit/)).toBeTruthy();
      expect(sent("/uploads")).toHaveLength(0);
    });

    it("is sent in parts, reviewed and installed, then updated by a newer one", async () => {
      const library: ReturnType<typeof installed>[] = [];
      const waiting = instance(library, [board("1.0.0"), board("1.1.0", ["media.gifs"])]);
      const user = userEvent.setup();
      render(<ActivitiesPage />);
      await screen.findByText(/Nie zainstalowano jeszcze/);

      await user.click(screen.getByRole("button", { name: "Dodaj aktywność" }));
      const dialog = screen.getByRole("dialog");
      await user.click(within(dialog).getByRole("tab", { name: "Plik" }));
      expect(within(dialog).getByText(/wynosi 256\sMiB/)).toBeTruthy();
      const send = () => within(screen.getByRole("dialog")).getByRole("button", { name: "Wyślij i przejrzyj" }) as HTMLButtonElement;
      expect(send().disabled).toBe(true);
      await user.upload(within(dialog).getByLabelText("Paczka aktywności (.zip)"), zip(2.5 * 1024 * 1024));
      await user.click(send());

      // No link to a repository or a release: there is none. The digest says which file it is.
      const install = await within(dialog).findByRole("button", { name: "Zainstaluj i włącz" });
      expect(within(dialog).queryByRole("link")).toBeNull();
      expect(within(dialog).getByText("SHA-256").nextElementSibling?.textContent).toBe(board("1.0.0").digest.slice(0, 16));
      expect(api.mock.calls.filter(([, options]) => options?.method === "PUT").map(([path]) => path)).toEqual([
        `${uploads}/up-1/0`, `${uploads}/up-1/1048576`, `${uploads}/up-1/2097152`,
      ]);
      await user.click(install);
      const added = await screen.findByRole("row", { name: /Board/ });
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      expect(within(added).getByText("Plik")).toBeTruthy();
      expect(within(added).getByText("Tylko z pliku")).toBeTruthy();
      expect(waiting.size).toBe(0);
      // Nothing here has a repository to look at.
      expect((screen.getByRole("button", { name: "Sprawdź aktualizacje" }) as HTMLButtonElement).disabled).toBe(true);

      await user.click(within(added).getByRole("button", { name: "Akcje dla aktywności Board" }));
      expect(screen.queryByRole("menuitem", { name: "Sprawdź aktualizację" })).toBeNull();
      await user.click(screen.getByRole("menuitem", { name: "Aktualizuj z pliku" }));
      const update = screen.getByRole("dialog", { name: "Aktualizacja aktywności Board z pliku" });
      await user.upload(within(update).getByLabelText("Paczka aktywności (.zip)"), zip(10));
      await user.click(send());
      expect(await within(update).findByText("1.0.0 → 1.1.0")).toBeTruthy();
      expect(within(update).getByText("Dodano")).toBeTruthy();
      expect(sent("/uploads/up-2/review")).toEqual([{ update: "board-install" }]);
      await user.click(within(update).getByRole("button", { name: "Aktualizuj" }));
      await waitFor(() => expect(within(row("Board")).getByText("1.1.0")).toBeTruthy());
      expect(screen.getByRole("alert").textContent).toBe("Zaktualizowano aktywność Board do wersji 1.1.0.");
      expect(sessionStorage).toHaveLength(0);
    });

    it("is given up with the dialog that asked about it", async () => {
      const waiting = instance([], [board("1.0.0")]);
      const user = userEvent.setup();
      render(<ActivitiesPage />);
      await user.click(await screen.findByRole("button", { name: "Dodaj aktywność" }));
      await user.click(screen.getByRole("tab", { name: "Plik" }));
      await user.upload(screen.getByLabelText("Paczka aktywności (.zip)"), zip(10));
      await user.click(screen.getByRole("button", { name: "Wyślij i przejrzyj" }));
      await screen.findByRole("button", { name: "Zainstaluj i włącz" });
      expect(waiting.size).toBe(1);

      await user.click(screen.getByRole("button", { name: "Anuluj" }));
      await waitFor(() => expect(waiting.size).toBe(0));
      expect(sessionStorage).toHaveLength(0);
    });

    it("still waits when the owner comes back from confirming a second step", async () => {
      const waiting = instance([installed(board("1.0.0"), "board-install")], [board("2.0.0")]);
      const user = userEvent.setup();
      const first = render(<ActivitiesPage />);
      await user.click(await screen.findByRole("button", { name: "Dodaj aktywność" }));
      await user.click(screen.getByRole("tab", { name: "Plik" }));
      await user.upload(screen.getByLabelText("Paczka aktywności (.zip)"), zip(10));
      await user.click(screen.getByRole("button", { name: "Wyślij i przejrzyj" }));
      await screen.findByText("1.0.0 → 2.0.0");
      // The page goes away for the sign-in page, and comes back loaded anew.
      first.unmount();
      expect(waiting.size).toBe(1);

      render(<ActivitiesPage />);
      const dialog = await screen.findByRole("dialog", { name: "Board" });
      expect(within(dialog).getByText("1.0.0 → 2.0.0")).toBeTruthy();
      await user.click(within(dialog).getByRole("button", { name: "Aktualizuj" }));
      expect(await within(await screen.findByRole("row", { name: /Board/ })).findByText("2.0.0")).toBeTruthy();
    });

    it("leaves no copies on players' devices until the owner says so", async () => {
      const library = [installed(board("1.0.0"), "board-install", true, { keepFiles: false })];
      api.mockImplementation(async (path, options = {}) => {
        if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
        if (path === base + "/board-install/manage") {
          library[0]!.keepFiles = (options.body as { action: string }).action === "keepFiles";
          return { ok: true };
        }
        throw new CockpitApiError(500, "Unread");
      });
      const user = userEvent.setup();
      render(<ActivitiesPage />);
      await screen.findByRole("row", { name: /Board/ });
      await user.click(screen.getByRole("button", { name: "Akcje dla aktywności Board" }));
      await user.click(screen.getByRole("menuitem", { name: "Szczegóły" }));
      const keep = within(screen.getByRole("dialog")).getByRole("switch", { name: "Zostawiaj pliki na urządzeniach graczy" });
      expect(keep.getAttribute("aria-checked")).toBe("false");
      await user.click(keep);
      await waitFor(() => expect(keep.getAttribute("aria-checked")).toBe("true"));
      expect(sent("/board-install/manage")).toEqual([{ action: "keepFiles" }]);
    });
  });

  it("uninstalls from the row's menu only after the dialog confirms it", async () => {
    const library = [installed(release({ id: "cards", name: "Cards", version: "2.0.0" }), "cards-install")];
    const nothing = { records: 0, recordBytes: 0, boards: 0, entries: 0, files: 0, fileBytes: 0 };
    api.mockImplementation(async (path, options = {}) => {
      if (path === base) return { activities: structuredClone(library), hosting: true, checkHours: 12 };
      if (path === base + "/cards-install/storage") {
        return {
          instance: { ...nothing, records: 2, recordBytes: 2048 }, channel: { ...nothing, entries: 4, channels: 1 },
          mine: { ...nothing, records: 3, recordBytes: 1024, files: 1, fileBytes: 1024, accounts: 1 },
        };
      }
      if (path === base + "/cards-install/manage") {
        expect(options.body).toEqual({ action: "uninstall" });
        library.length = 0;
        return { ok: true };
      }
      throw new Error("Unexpected activity request " + path);
    });
    const user = userEvent.setup();
    render(<ActivitiesPage />);
    await screen.findByRole("row", { name: /Cards/ });

    await user.click(screen.getByRole("button", { name: "Akcje dla aktywności Cards" }));
    await user.click(screen.getByRole("menuitem", { name: "Odinstaluj" }));
    const dialog = screen.getByRole("dialog", { name: "Odinstalować aktywność Cards?" });
    expect(sent("/cards-install/manage")).toHaveLength(0);
    // The owner learns what else goes before confirming.
    expect(await within(dialog).findByText(/Rekordy: 5 \(3\skB\), wpisy w tablicach wyników: 4, pliki: 1 \(1\skB\)\./)).toBeTruthy();

    await user.click(within(dialog).getByRole("button", { name: "Odinstaluj" }));
    expect(await screen.findByText(/Nie zainstalowano jeszcze/)).toBeTruthy();
    expect(screen.queryByRole("row", { name: /Cards/ })).toBeNull();
    expect(screen.getByRole("alert").textContent).toBe("Odinstalowano aktywność Cards.");
  });
});
