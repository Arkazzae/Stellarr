import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import type * as ConfigModule from "@/lib/gifs/config";
import type { GifPart } from "@/lib/messages/parts";
import { setGifConfig } from "@/test/gifConfig";

import { Attachment } from "./Attachment";

vi.mock("@/lib/gifs/config", async (importOriginal) => ({
  ...(await importOriginal<typeof ConfigModule>()),
  ...(await import("@/test/gifConfig")).gifConfigModule,
}));

const part: GifPart = {
  kind: "gif",
  provider: "custom",
  id: "a1B2c3",
  pageUrl: "https://gifs.example.com/g/a1B2c3",
};

const fetchMock = vi.fn();

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

function reduceMotion(reduce: boolean) {
  vi.stubGlobal("matchMedia", (query: string) => ({
    matches: reduce && query.includes("prefers-reduced-motion"),
    addEventListener() {},
    removeEventListener() {},
  }));
}

beforeEach(() => {
  setGifConfig({ provider: "custom", custom: { name: "My GIFs", link: "https://gifs.example.com/g/{id}" } });
  fetchMock.mockReset().mockResolvedValue(json({ id: "a1B2c3", alt: "A cat falls", width: 480, height: 270 }));
  vi.stubGlobal("fetch", fetchMock);
  reduceMotion(false);
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe("a custom provider's GIF in a message", () => {
  it("asks only its own instance: the size first, then the picture", async () => {
    render(<Attachment part={part} />);

    expect(screen.getByRole("status")).toBeInTheDocument();
    const image = await screen.findByRole("img", { name: "A cat falls" });
    expect(image).toHaveAttribute("src", "/api/gifs/a1B2c3/full");
    expect(image).toHaveAttribute("width", "480");
    expect(image).toHaveAttribute("height", "270");
    expect(fetchMock).toHaveBeenCalledExactlyOnceWith("/api/gifs/a1B2c3", expect.objectContaining({ credentials: "same-origin" }));
    // Credited to the provider by name, linking to the GIF's page; no GIPHY in sight.
    expect(screen.getByRole("link", { name: "My GIFs" })).toHaveAttribute("href", part.pageUrl);
    expect(document.body.textContent).not.toContain("GIPHY");
  });

  it("names a GIF without a description after its provider", async () => {
    fetchMock.mockResolvedValue(json({ id: "a1B2c3", width: 480, height: 270 }));
    render(<Attachment part={part} />);

    expect(await screen.findByRole("img", { name: "GIF z serwisu My GIFs" })).toBeInTheDocument();
  });

  it("shows the still frame to a reader who asked for reduced motion, when the instance says there is one", async () => {
    reduceMotion(true);
    fetchMock.mockResolvedValue(json({ id: "a1B2c3", alt: "A cat falls", width: 480, height: 270, hasStill: true }));
    render(<Attachment part={part} />);

    const still = await screen.findByRole("img", { name: "A cat falls" });
    expect(still).toHaveAttribute("src", "/api/gifs/a1B2c3/still");

    // A still that fails to load all the same: not a broken image, and not a lost GIF.
    fireEvent.error(still);
    expect(await screen.findByRole("img", { name: "A cat falls" })).toHaveAttribute("src", "/api/gifs/a1B2c3/full");
    expect(screen.queryByRole("link", { name: "Otwórz w serwisie My GIFs" })).toBeNull();
  });

  it.each([false, undefined, "yes"])("shows the GIF itself to that reader when hasStill is %s", async (hasStill) => {
    reduceMotion(true);
    fetchMock.mockResolvedValue(json({ id: "a1B2c3", alt: "A cat falls", width: 480, height: 270, hasStill }));
    render(<Attachment part={part} />);

    expect(await screen.findByRole("img", { name: "A cat falls" })).toHaveAttribute("src", "/api/gifs/a1B2c3/full");
  });

  it.each([404, 409, 502])("is a link to the GIF's page when the instance answers %s", async (status) => {
    fetchMock.mockResolvedValue(new Response(null, { status }));
    render(<Attachment part={part} />);

    const link = await screen.findByRole("link", { name: "Otwórz w serwisie My GIFs" });
    expect(link).toHaveAttribute("href", part.pageUrl);
    expect(screen.queryByRole("img")).toBeNull();
  });

  it("is a link to the GIF's page when the picture itself cannot be had", async () => {
    render(<Attachment part={part} />);
    fireEvent.error(await screen.findByRole("img", { name: "A cat falls" }));

    expect(await screen.findByRole("link", { name: "Otwórz w serwisie My GIFs" })).toBeInTheDocument();
  });

  it("opens the animated GIF in the lightbox", async () => {
    const onOpenImage = vi.fn();
    reduceMotion(true);
    render(<Attachment part={part} callbacks={{ onOpenImage }} />);

    await userEvent.click(await screen.findByRole("button", { name: /A cat falls/ }));

    expect(onOpenImage).toHaveBeenCalledExactlyOnceWith([{ src: "/api/gifs/a1B2c3/full", alt: "A cat falls" }], 0);
  });
});
