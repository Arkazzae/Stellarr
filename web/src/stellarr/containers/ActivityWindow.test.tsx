import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import type { ActivitySession } from "@/state/hooks";
import { resetStubs, setStubs, stubs } from "@/test/hookStubs";

import { SLOT_MOVED } from "./ActivityHost";
import { ActivityWindow, fitBox } from "./ActivityWindow";

vi.mock("@/state/hooks", async () => (await import("@/test/hookStubs")).hooksModule);

const session: ActivitySession = {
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
const KEPT = "stellarr.activityWindow";

const win = () => screen.getByRole("region", { name: "Whiteboard" });
const bar = () => win().querySelector<HTMLElement>(".act-window-bar")!;
const corner = () => win().querySelector<HTMLElement>(".act-window-size")!;
const kept = () => JSON.parse(localStorage.getItem(KEPT) ?? "null") as unknown;

beforeEach(() => {
  resetStubs();
  localStorage.clear();
  setStubs({ activities: { personal: session } });
});

describe("fitBox", () => {
  const area = { left: 72, top: 0, width: 1000, height: 700 };

  it("leaves a box that fits where it is", () => {
    const box = { x: 200, y: 100, width: 500, height: 400 };
    expect(fitBox(box, area)).toEqual(box);
  });

  it("pulls a box back inside the area, its margin kept", () => {
    expect(fitBox({ x: -50, y: 650, width: 500, height: 400 }, area)).toEqual({ x: 80, y: 292, width: 500, height: 400 });
    expect(fitBox({ x: 2000, y: -10, width: 500, height: 400 }, area)).toEqual({ x: 564, y: 8, width: 500, height: 400 });
  });

  it("shrinks to the area, and grows to the smallest size the area allows", () => {
    expect(fitBox({ x: 0, y: 0, width: 4000, height: 4000 }, area)).toEqual({ x: 80, y: 8, width: 984, height: 684 });
    expect(fitBox({ x: 100, y: 100, width: 40, height: 40 }, area)).toMatchObject({ width: 360, height: 260 });
    expect(fitBox({ x: 0, y: 0, width: 40, height: 40 }, { left: 0, top: 0, width: 300, height: 200 })).toEqual({
      x: 8,
      y: 8,
      width: 284,
      height: 184,
    });
  });
});

describe("ActivityWindow", () => {
  it("opens in the middle of the page the first time, and hands its body to the activity's frame", () => {
    render(<ActivityWindow />);

    // jsdom's page is 1024 by 768, and there is no room column to keep to.
    expect(win()).toHaveStyle({ left: "102px", top: "104px", width: "820px", height: "560px" });
    expect(stubs.activities.publishSlot.personal).toHaveBeenLastCalledWith(win().querySelector(".act-window-body"));
    expect(stubs.activities.publishWindowBar).toHaveBeenLastCalledWith(win().querySelector(".act-window-tools"));
  });

  it("shows nothing once the activity has ended", () => {
    setStubs({ activities: { personal: null } });
    render(<ActivityWindow />);

    expect(screen.queryByRole("region")).toBeNull();
  });

  it("minimises, enlarges and closes from its bar", () => {
    render(<ActivityWindow />);

    fireEvent.click(screen.getByRole("button", { name: "Zminimalizuj" }));
    expect(stubs.ui.hideActivityWindow).toHaveBeenCalledOnce();
    fireEvent.click(screen.getByRole("button", { name: "Powiększ" }));
    expect(stubs.ui.openActivity).toHaveBeenCalledOnce();
    fireEvent.doubleClick(screen.getByText("Whiteboard"));
    expect(stubs.ui.openActivity).toHaveBeenCalledTimes(2);
    fireEvent.click(screen.getByRole("button", { name: "Zamknij Whiteboard" }));
    expect(stubs.activities.leave).toHaveBeenCalledWith("personal");
  });

  it("moves with the arrow keys, resizes with Shift, and opens where it was left", () => {
    const { unmount } = render(<ActivityWindow />);
    const body = win().querySelector(".act-window-body")!;
    const moved = vi.fn();
    body.addEventListener(SLOT_MOVED, moved);
    const grab = screen.getByRole("group", { name: /^Przesuń Whiteboard/ });

    fireEvent.keyDown(grab, { key: "ArrowRight" });
    expect(win()).toHaveStyle({ left: "126px", top: "104px" });
    expect(moved).toHaveBeenCalledOnce();
    fireEvent.keyDown(grab, { key: "ArrowDown", shiftKey: true });
    expect(win()).toHaveStyle({ top: "104px", width: "820px", height: "584px" });
    fireEvent.keyDown(grab, { key: "a" });
    expect(kept()).toEqual({ x: 126, y: 104, width: 820, height: 584 });

    unmount();
    render(<ActivityWindow />);
    expect(win()).toHaveStyle({ left: "126px", top: "104px", width: "820px", height: "584px" });
  });

  it("follows the pointer by its bar and its corner, and stays on the page", () => {
    render(<ActivityWindow />);
    bar().setPointerCapture = vi.fn();
    corner().setPointerCapture = vi.fn();

    fireEvent.pointerDown(bar(), { pointerId: 1, clientX: 500, clientY: 120 });
    // The frame lets the pointer through while it is carried.
    expect(document.documentElement.dataset.windowDrag).toBe("");
    fireEvent.pointerMove(bar(), { pointerId: 1, clientX: 450, clientY: 100 });
    expect(win()).toHaveStyle({ left: "52px", top: "84px" });
    fireEvent.pointerMove(bar(), { pointerId: 1, clientX: -2000, clientY: -2000 });
    expect(win()).toHaveStyle({ left: "8px", top: "8px" });
    fireEvent.pointerUp(bar(), { pointerId: 1 });
    expect(document.documentElement.dataset.windowDrag).toBeUndefined();
    expect(kept()).toEqual({ x: 8, y: 8, width: 820, height: 560 });

    fireEvent.pointerDown(corner(), { pointerId: 2, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(corner(), { pointerId: 2, clientX: 100, clientY: 50 });
    fireEvent.pointerUp(corner(), { pointerId: 2 });
    expect(win()).toHaveStyle({ left: "8px", top: "8px", width: "920px", height: "610px" });
  });

  it("leaves a press on a bar button to the button", () => {
    render(<ActivityWindow />);

    fireEvent.pointerDown(screen.getByRole("button", { name: "Zminimalizuj" }), { pointerId: 1 });
    expect(document.documentElement.dataset.windowDrag).toBeUndefined();
  });
});
