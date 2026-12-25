import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import type { ClientRelease } from "@/lib/platform/desktopRelease";
import { visitFrom } from "@/test/device";

import { ClientDownloadModal } from "./ClientDownloadModal";

const PUBLISHED: ClientRelease[] = [
  {
    version: "0.1.0",
    publishedAt: "2026-09-02T12:00:00Z",
    notes: "Android",
    platform: "android",
    architecture: "arm64-v8a",
    fileName: "stellarr-android-0.1.0-arm64-v8a.apk",
    sizeBytes: 82_000_000,
    sha256: "a".repeat(64),
    downloadUrl: "/api/android/release/apk",
  },
  {
    version: "0.1.3",
    publishedAt: "2026-09-02T12:00:00Z",
    notes: "Arch",
    platform: "arch",
    architecture: "x86_64",
    fileName: "stellarr-desktop-0.1.3-1-x86_64.pkg.tar.zst",
    sizeBytes: 120_000_000,
    sha256: "b".repeat(64),
    downloadUrl: "/api/desktop/release/arch",
  },
];

const show = (releases: ClientRelease[] = []) =>
  render(<ClientDownloadModal open onClose={vi.fn()} loadReleases={vi.fn(async () => releases)} />);

const PACKAGES = "https://stellarr.online/desktop-downloads/";

/** The packages on offer in their order, the main button's first. */
const packages = () =>
  screen.getAllByRole("link").map((link) => link.getAttribute("href")).filter((href) => href?.startsWith(PACKAGES))
    .map((href) => href?.slice(PACKAGES.length));

afterEach(() => vi.unstubAllGlobals());

describe("ClientDownloadModal on a phone or tablet", () => {
  it("offers the published Android and Arch clients next to the active browser", async () => {
    visitFrom("Android phone");
    show(PUBLISHED);

    expect(await screen.findByText("Android")).toBeVisible();
    expect(screen.getByText("Stellarr", { exact: true })).toBeVisible();
    expect(screen.getByText("Arch Linux")).toBeVisible();
    expect(screen.getByText("Przeglądarka")).toBeVisible();
    expect(screen.getAllByRole("link", { name: "Pobierz" })).toEqual([
      expect.objectContaining({ href: expect.stringContaining("/api/android/release/apk") }),
      expect.objectContaining({ href: expect.stringContaining("/api/desktop/release/arch") }),
    ]);
    expect(screen.getByText("a".repeat(64))).toHaveAttribute("title", "a".repeat(64));
  });

  it("shows an empty state while keeping the browser client visible", async () => {
    visitFrom("iPhone");
    vi.stubGlobal("isSecureContext", true);
    show();

    expect(await screen.findByText(/nie opublikował jeszcze aplikacji/i)).toBeVisible();
    expect(screen.getByText(/Do ekranu początkowego/)).toBeVisible();
    expect(screen.getByText("Przeglądarka")).toBeVisible();
    expect(screen.queryByText("Windows")).toBeNull();
  });
});

describe("ClientDownloadModal on a computer", () => {
  it.each([
    ["Windows laptop with a touch screen", "windows", "Stellarr dla systemu Windows"],
    ["Mac", "macos", "Stellarr dla systemu macOS"],
    ["Ubuntu", "deb", "Stellarr dla systemu Linux"],
    ["Linux laptop with a touch screen", "appimage", "Stellarr dla systemu Linux"],
  ] as const)("puts the package for the %s first, as the one button", async (device, own, title) => {
    visitFrom(device);
    show();

    expect(await screen.findByText(title)).toBeVisible();
    expect(screen.getByRole("link", { name: "Pobierz" })).toHaveAttribute("href", PACKAGES + own);
    expect(packages()[0]).toBe(own);
    expect(packages().sort()).toEqual(["appimage", "arch", "deb", "macos", "rpm", "windows", "windows-portable"]);
  });

  it("lists every package without a button for a system that has none", async () => {
    visitFrom("Chromebook");
    show();

    expect(await screen.findByText("Windows")).toBeVisible();
    expect(screen.queryByRole("link", { name: "Pobierz" })).toBeNull();
    expect(packages()).toHaveLength(7);
  });

  it("adds what the administrator published, and says nothing when that is nothing", async () => {
    visitFrom("Mac");
    const { unmount } = show(PUBLISHED);
    expect(await screen.findByText("Arch Linux")).toBeVisible();
    expect(screen.getByText("Przeglądarka")).toBeVisible();
    unmount();

    show();
    expect(await screen.findByText("Przeglądarka")).toBeVisible();
    expect(screen.queryByText(/nie opublikował jeszcze aplikacji/i)).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
  });
});
