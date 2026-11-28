import { useCallback, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";

import { Icon } from "@stellarr/icons";
import { ActivityIcon } from "@/components/activities/ActivityIcon";
import { useActivities, useActivitySlot, useLanguage, useUi } from "@/state/hooks";

import { SLOT_MOVED } from "./ActivityHost";

/** Where this browser keeps the window's place and size. */
const STORAGE_KEY = "stellarr.activityWindow";
const MIN_WIDTH = 360;
const MIN_HEIGHT = 260;
/** The window keeps this far from the edges of the page. */
const MARGIN = 8;
/** How far an arrow key moves or resizes it. */
const STEP = 24;

export interface WindowBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Where the window may be: the room's column, in page coordinates. */
export interface WindowArea {
  left: number;
  top: number;
  width: number;
  height: number;
}

/** The box moved and sized to lie whole inside the area, its margin kept. */
export function fitBox(box: WindowBox, area: WindowArea): WindowBox {
  const room = { width: area.width - 2 * MARGIN, height: area.height - 2 * MARGIN };
  const width = Math.max(Math.min(box.width, room.width), Math.min(MIN_WIDTH, room.width));
  const height = Math.max(Math.min(box.height, room.height), Math.min(MIN_HEIGHT, room.height));
  return {
    width,
    height,
    x: Math.min(Math.max(box.x, area.left + MARGIN), area.left + area.width - width - MARGIN),
    y: Math.min(Math.max(box.y, area.top + MARGIN), area.top + area.height - height - MARGIN),
  };
}

/** The room's column of the shell: the rails and the people list stand above it, as they do above any activity. */
const roomOf = () => document.querySelector<HTMLElement>(".app > .room");

function area(): WindowArea {
  const box = roomOf()?.getBoundingClientRect();
  return box !== undefined && box.width > 0 && box.height > 0
    ? { left: box.left, top: box.top, width: box.width, height: box.height }
    : { left: 0, top: 0, width: window.innerWidth, height: window.innerHeight };
}

/** Over the conversation, in the middle of the room, the first time; where it was left after that. */
function firstBox(): WindowBox {
  try {
    const kept: unknown = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "null");
    if (typeof kept === "object" && kept !== null) {
      const { x, y, width, height } = kept as Record<string, unknown>;
      if ([x, y, width, height].every((value) => typeof value === "number" && Number.isFinite(value))) {
        return fitBox({ x, y, width, height } as WindowBox, area());
      }
    }
  } catch {
    // Without storage the window starts where it starts the first time.
  }
  const room = area();
  const size = { width: Math.min(820, room.width - 2 * MARGIN), height: Math.min(560, room.height - 2 * MARGIN) };
  return fitBox(
    {
      ...size,
      x: Math.round(room.left + (room.width - size.width) / 2),
      y: Math.round(room.top + (room.height - size.height) / 2),
    },
    room,
  );
}

function keep(box: WindowBox) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(box));
  } catch {
    // The place holds until the page is closed.
  }
}

/**
 * Your own activity as a window over the app, so the conversation stays in
 * view beside it. The title bar moves it, and the arrow keys do too while it
 * has the focus (with Shift they resize it); the corner resizes it. It can be
 * minimised, enlarged to fill the room, or closed. The frame itself is the
 * activity's panel, laid over the window's body as over any other slot.
 */
export function ActivityWindow() {
  const { t } = useLanguage();
  const ui = useUi();
  const { personal, leave, publishWindowBar } = useActivities();
  const publishSlot = useActivitySlot("personal");
  const body = useRef<HTMLDivElement | null>(null);
  const [box, setBox] = useState(firstBox);
  const latest = useRef(box);

  useLayoutEffect(() => {
    latest.current = box;
    // A move keeps the size, which is all the panel watches for itself.
    body.current?.dispatchEvent(new Event(SLOT_MOVED));
  }, [box]);

  // The room narrows when a drawer or the people list opens; the window keeps inside it.
  useEffect(() => {
    const refit = () => setBox((current) => fitBox(current, area()));
    const room = roomOf();
    const observer = room === null ? null : new ResizeObserver(refit);
    if (room !== null) observer?.observe(room);
    window.addEventListener("resize", refit);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", refit);
    };
  }, []);

  const bodyRef = useCallback(
    (element: HTMLDivElement | null) => {
      body.current = element;
      publishSlot(element);
    },
    [publishSlot],
  );

  const drag = (mode: "move" | "size", event: PointerEvent<HTMLElement>) => {
    if (event.button !== 0 || (mode === "move" && (event.target as Element).closest("button") !== null)) return;
    event.preventDefault();
    const handle = event.currentTarget;
    const start = { pointerX: event.clientX, pointerY: event.clientY, ...latest.current };
    handle.setPointerCapture(event.pointerId);
    // The frame would take the pointer whenever it passes over it.
    document.documentElement.dataset.windowDrag = "";
    const follow = (next: globalThis.PointerEvent) => {
      const dx = next.clientX - start.pointerX;
      const dy = next.clientY - start.pointerY;
      setBox(
        fitBox(
          mode === "move"
            ? { ...start, x: start.x + dx, y: start.y + dy }
            : { ...start, width: start.width + dx, height: start.height + dy },
          area(),
        ),
      );
    };
    const finish = () => {
      handle.removeEventListener("pointermove", follow);
      handle.removeEventListener("pointerup", finish);
      handle.removeEventListener("pointercancel", finish);
      delete document.documentElement.dataset.windowDrag;
      keep(latest.current);
    };
    handle.addEventListener("pointermove", follow);
    handle.addEventListener("pointerup", finish);
    handle.addEventListener("pointercancel", finish);
  };

  const nudge = (event: KeyboardEvent<HTMLElement>) => {
    const dx = event.key === "ArrowLeft" ? -STEP : event.key === "ArrowRight" ? STEP : 0;
    const dy = event.key === "ArrowUp" ? -STEP : event.key === "ArrowDown" ? STEP : 0;
    if (dx === 0 && dy === 0) return;
    event.preventDefault();
    const current = latest.current;
    const next = fitBox(
      event.shiftKey
        ? { ...current, width: current.width + dx, height: current.height + dy }
        : { ...current, x: current.x + dx, y: current.y + dy },
      area(),
    );
    setBox(next);
    keep(next);
  };

  if (personal === null) return null;
  const moveLabel = t("activities.window.move", { name: personal.title });

  return (
    <section
      className="act-window"
      aria-label={personal.title}
      style={{ left: box.x, top: box.y, width: box.width, height: box.height }}
    >
      <header className="act-window-bar" onPointerDown={(event) => drag("move", event)} onDoubleClick={ui.openActivity}>
        <span className="act-window-grab" tabIndex={0} role="group" aria-label={moveLabel} title={moveLabel} onKeyDown={nudge}>
          <ActivityIcon install={personal.install} name={personal.title} icon={personal.icon} size={22} />
          <b className="act-window-title">{personal.title}</b>
        </span>
        <span className="act-window-tools" ref={publishWindowBar} />
        <button
          type="button"
          className="act-window-btn"
          aria-label={t("activities.window.minimize")}
          title={t("activities.window.minimize")}
          onClick={ui.hideActivityWindow}
        >
          <Icon name="minimize" size={16} />
        </button>
        <button
          type="button"
          className="act-window-btn"
          aria-label={t("activities.window.maximize")}
          title={t("activities.window.maximize")}
          onClick={ui.openActivity}
        >
          <Icon name="maximize" size={15} />
        </button>
        <button
          type="button"
          className="act-window-btn"
          aria-label={t("activities.closeNamed", { name: personal.title })}
          title={t("activities.close")}
          onClick={() => leave("personal")}
        >
          <Icon name="x" size={16} />
        </button>
      </header>
      <div className="act-window-body" ref={bodyRef} />
      <span className="act-window-size" aria-hidden="true" onPointerDown={(event) => drag("size", event)} />
    </section>
  );
}
