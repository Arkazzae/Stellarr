import { afterEach, expect, it, vi } from "vitest";

import { translateMessage, type MessageKey, type MessageValues } from "@/i18n";
import { request } from "@/lib/api/transport";
import type * as Transport from "@/lib/api/transport";

import { activitiesApi, ActivityRequestError } from "./api";
import { refusalText } from "./reasons";

vi.mock("@/lib/api/transport", async (importOriginal) => ({
  ...(await importOriginal<typeof Transport>()),
  request: vi.fn(),
}));

const t = (key: MessageKey, values?: MessageValues) => translateMessage("pl", key, values);

afterEach(() => vi.clearAllMocks());

it("reads what a place may run, skipping entries it cannot use", async () => {
  vi.mocked(request).mockResolvedValueOnce(
    Response.json({
      activities: [
        {
          install: "charades",
          name: "Charades",
          version: "1.2.0",
          description: "Act it out.",
          artwork: { icon: "/icon.png", cover: null },
          running: false,
          supported: false,
          devices: ["desktop"],
          seats: 2,
          permissions: ["media.cameraTile"],
        },
        {
          install: "board",
          name: "Whiteboard",
          version: "0.3.0",
          description: "Draw together.",
          artwork: { icon: null, cover: "/cover.png" },
          running: true,
          supported: true,
          devices: null,
          seats: 8,
          minPlayers: 1,
          categories: ["drawing", "arcade", "tools"],
          author: { name: "Orbit Games", url: "https://orbit.example/" },
          solo: true,
          permissions: [],
        },
        {
          install: "plain",
          name: "Plain",
          version: "1.0.0",
          description: "From before the card's details.",
          minPlayers: 1.5,
          author: { name: " ", url: "https://orbit.example/" },
        },
        { name: "No install" },
      ],
      live: null,
      owner: { id: "u-owner", name: "Owner", avatar: null },
      viewerIsOwner: true,
    }),
  );

  const library = await activitiesApi.list("voice-1", { device: "phone" });

  expect(vi.mocked(request).mock.calls[0]?.[0]).toBe("/api/activities/voice-1/list");
  expect(library).toEqual({
    activities: [
      {
        install: "charades",
        name: "Charades",
        version: "1.2.0",
        description: "Act it out.",
        icon: "/icon.png",
        cover: null,
        running: false,
        supported: false,
        devices: ["desktop"],
        seats: 2,
        minPlayers: null,
        categories: [],
        author: null,
        solo: false,
        permissions: ["media.cameraTile"],
      },
      {
        install: "board",
        name: "Whiteboard",
        version: "0.3.0",
        description: "Draw together.",
        icon: null,
        cover: "/cover.png",
        running: true,
        supported: true,
        devices: null,
        seats: 8,
        minPlayers: 1,
        // A category this client does not know yet is left out.
        categories: ["drawing", "tools"],
        author: { name: "Orbit Games", url: "https://orbit.example/" },
        solo: true,
        permissions: [],
      },
      {
        install: "plain",
        name: "Plain",
        version: "1.0.0",
        description: "From before the card's details.",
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
      },
    ],
    live: null,
    owner: { id: "u-owner", name: "Owner", avatar: null },
    viewerIsOwner: true,
    voiceOnly: [],
    // A server that does not say which releases may stay says nothing about the rest either.
    installed: null,
  });
});

it("reads which releases the device may keep, the release a launch runs, and a launch's file index", async () => {
  vi.mocked(request).mockResolvedValueOnce(Response.json({
    activities: [],
    installed: [{ install: "board", digest: "b".repeat(64) }, { install: 7, digest: "x" }, { install: "quiz" }],
  }));
  expect((await activitiesApi.list("personal", { device: "desktop" })).installed)
    .toEqual([{ install: "board", digest: "b".repeat(64) }]);

  vi.mocked(request).mockResolvedValueOnce(Response.json({ install: "board", access: "lease", src: "/_activity/k/index.html",
    digest: "b".repeat(64) }));
  expect((await activitiesApi.launch("personal", { install: "board", device: "desktop" })).digest).toBe("b".repeat(64));
  vi.mocked(request).mockResolvedValueOnce(Response.json({ install: "board", access: "lease", src: "/_activity/k/index.html" }));
  expect((await activitiesApi.launch("personal", { install: "board", device: "desktop" })).digest).toBeNull();

  vi.mocked(request).mockResolvedValueOnce(Response.json({ digest: "b".repeat(64),
    files: [{ path: "packs/world.bin", bytes: 1024 }, { path: "bad", bytes: "1" }, { bytes: 3 }] }));
  const index = await activitiesApi.files("personal", { install: "board", access: "lease" });
  expect(index).toEqual({ digest: "b".repeat(64), files: [{ path: "packs/world.bin", bytes: 1024 }] });
  const [path, init] = vi.mocked(request).mock.lastCall ?? [];
  expect(path).toBe("/api/activities/personal/files/board");
  expect(init).toMatchObject({ method: "GET", headers: { "X-Stellarr-Access": "lease" } });
});

it("keeps the server's reason for a refusal, by the code in its problem body", async () => {
  const refuse = (status: number, body: object) =>
    vi.mocked(request).mockResolvedValueOnce(Response.json(body, { status }));

  refuse(409, { title: "Conflict", status: 409, code: "full" });
  const full = await activitiesApi.launch("voice-1", { device: "desktop" }).catch((cause: unknown) => cause);
  expect(full).toBeInstanceOf(ActivityRequestError);
  expect(full).toMatchObject({ status: 409, code: "full" });
  expect(refusalText(t, full, "desktop")).toBe("Komplet. Spróbuj, gdy ktoś wyjdzie.");

  refuse(422, { code: "unsupported-device" });
  const device = await activitiesApi.launch("voice-1", { install: "jump", device: "phone" }).catch((c: unknown) => c);
  expect(refusalText(t, device, "phone")).toBe("Nie działa na telefonie");

  refuse(500, { code: "something-new" });
  const unknown = await activitiesApi.launch("voice-1", { device: "desktop" }).catch((c: unknown) => c);
  expect(unknown).toMatchObject({ status: 500, code: null });
  expect(refusalText(t, unknown, "desktop")).toBe(t("activities.error.generic"));

  // A frame's own request hands its reason and the problem's title on to the activity.
  refuse(409, { title: "The record changed. Read it again.", status: 409, code: "conflict" });
  const lease = { install: "board", access: "lease" };
  const stale = await activitiesApi.act("voice-1", "room", { ...lease, action: { op: "storage" } }).catch((c: unknown) => c);
  expect(stale).toMatchObject({ status: 409, code: null, reason: "conflict", message: "The record changed. Read it again." });
});
