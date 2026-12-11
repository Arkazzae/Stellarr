import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type * as ConfigModule from "@/lib/gifs/config";
import type { CustomGifProvider } from "@/lib/gifs/config";
import type * as GiphyModule from "@/lib/gifs/giphy/giphy";
import { setGifConfig } from "@/test/gifConfig";

import { GifBrowser } from "./GifBrowser";

const giphy = vi.hoisted(() => ({ fetchPage: vi.fn(), resolveApiKey: vi.fn(), trackAction: vi.fn() }));

vi.mock("@/lib/gifs/giphy/giphy", async (importOriginal) => ({
  ...(await importOriginal<typeof GiphyModule>()),
  fetchGiphyPage: giphy.fetchPage,
  resolveGiphyApiKey: giphy.resolveApiKey,
  trackGiphyAction: giphy.trackAction,
}));

vi.mock("@/lib/gifs/config", async (importOriginal) => ({
  ...(await importOriginal<typeof ConfigModule>()),
  ...(await import("@/test/gifConfig")).gifConfigModule,
}));

const fetchMock = vi.fn();

function provider(overrides: Partial<CustomGifProvider> = {}): CustomGifProvider {
  return { name: "My GIFs", link: "https://gifs.example.com/g/{id}", ...overrides };
}

function json(body: unknown) {
  return new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });
}

beforeEach(() => {
  giphy.fetchPage.mockReset();
  giphy.resolveApiKey.mockReset();
  giphy.trackAction.mockReset();
  fetchMock.mockReset().mockImplementation(async () =>
    json({
      items: [
        { id: "a1B2_c-3", alt: "A cat falls", width: 480, height: 270, hasStill: false },
        { id: "St1ll", alt: "A dog waves", width: 480, height: 270, hasStill: true },
      ],
      offset: 0,
      total: 2,
    }),
  );
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("GifBrowser with the instance's custom provider", () => {
  it("searches through the instance, shows its tiles and sends the GIF's page", async () => {
    setGifConfig({ provider: "custom", custom: provider() });
    const user = userEvent.setup();
    const onSelect = vi.fn().mockResolvedValue(undefined);
    render(<GifBrowser onSelect={onSelect} />);

    await user.click(screen.getByRole("button", { name: "Przeglądaj GIF-y" }));
    const tile = await screen.findByRole("button", { name: "Wyślij GIF: A cat falls" });

    expect(tile.querySelector("img")).toHaveAttribute("src", "/api/gifs/a1B2_c-3/preview");
    // A still for reduced motion only where the instance says there is one.
    expect(tile.querySelector("source")).toBeNull();
    const withStill = screen.getByRole("button", { name: "Wyślij GIF: A dog waves" });
    expect(withStill.querySelector("source")).toHaveAttribute("srcset", "/api/gifs/St1ll/still");
    expect(withStill.querySelector("source")).toHaveAttribute("media", "(prefers-reduced-motion: reduce)");
    expect(new URL(String(fetchMock.mock.calls[0]?.[0]), "https://stellarr.test").pathname).toBe("/api/gifs/search");

    await user.click(tile);
    expect(onSelect).toHaveBeenCalledExactlyOnceWith("https://gifs.example.com/g/a1B2_c-3");
    // GIPHY is neither asked nor told.
    expect(giphy.resolveApiKey).not.toHaveBeenCalled();
    expect(giphy.fetchPage).not.toHaveBeenCalled();
    await waitFor(() => expect(onSelect).toHaveBeenCalled());
    expect(giphy.trackAction).not.toHaveBeenCalled();
  });

  it("names the provider in the search field and credits it in place of GIPHY's mark", async () => {
    setGifConfig({
      provider: "custom",
      custom: provider({ attribution: { text: "GIFs by Example", url: "https://gifs.example.com" } }),
    });
    const user = userEvent.setup();
    render(<GifBrowser onSelect={vi.fn()} />);
    await user.click(screen.getByRole("button", { name: "Przeglądaj GIF-y" }));

    const search = screen.getByRole("searchbox", { name: "Szukaj w serwisie My GIFs" });
    expect(search).toHaveAttribute("placeholder", "Szukaj w serwisie My GIFs");
    expect(screen.getByRole("link", { name: "GIFs by Example" })).toHaveAttribute("href", "https://gifs.example.com");
    expect(screen.queryByRole("img", { name: /GIPHY/ })).toBeNull();
  });

  it("credits the provider by its words alone when it gave no address, and by its name when it gave nothing", async () => {
    setGifConfig({ provider: "custom", custom: provider({ attribution: { text: "GIFs by Example" } }) });
    const { unmount } = render(<GifBrowser onSelect={vi.fn()} />);
    expect(screen.getByText("GIFs by Example").tagName).toBe("P");
    unmount();

    setGifConfig({ provider: "custom", custom: provider() });
    render(<GifBrowser onSelect={vi.fn()} />);
    expect(screen.getByText("My GIFs").tagName).toBe("P");
  });
});
