// The simulator's tools: a pill in a corner over the activity, which opens a
// menu of panels. The menu is drawn once at startup and stays hidden until the
// pill is pressed, so the media host finds its controls from the start.

/** Where the pill sits. The bottom centre stays free for the dock. */
export const corners = { tl: "Top left", tr: "Top right", bl: "Bottom left", br: "Bottom right" };

/** The corner nearest to `point` in a viewport of `size`. */
export function nearestCorner({ x, y }, { width, height }) {
  return (y < height / 2 ? "t" : "b") + (x < width / 2 ? "l" : "r");
}

const cornerKey = id => "stellarr.preview.corner." + id;

/** The corner the pill was left in for the activity `id`, bottom left at first. */
export function storedCorner(storage, id) {
  try {
    const corner = storage?.getItem(cornerKey(id));
    if (typeof corner === "string" && Object.hasOwn(corners, corner)) return corner;
  } catch { /* The default. */ }
  return "bl";
}

/** Keeps the pill's corner for the activity `id`. */
export function keepCorner(storage, id, corner) {
  try { storage?.setItem(cornerKey(id), corner); }
  catch { /* For this page only. */ }
}

// 16-pixel icons, drawn with a 1.5 stroke in the colour of their text.
const person = "M6.5 7.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z M2 13.5c.5-2.3 2.3-3.5 4.5-3.5s4 1.2 4.5 3.5";
const icons = {
  look: "M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12z M8 2v12 M8 5h4.6 M8 8h6 M8 11h4.6",
  devices: "M8 10a2.5 2.5 0 0 0 2.5-2.5v-3a2.5 2.5 0 0 0-5 0v3A2.5 2.5 0 0 0 8 10z M3.5 7.5a4.5 4.5 0 0 0 9 0 M8 12v2",
  data: "M2.5 4c0-1.1 2.5-2 5.5-2s5.5.9 5.5 2-2.5 2-5.5 2-5.5-.9-5.5-2z M2.5 4v8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2V4 M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2",
  prefs: "M2 4.5h7 M12 4.5h2 M10.5 3v3 M2 11.5h2 M7 11.5h7 M5.5 10v3",
  reload: "M13.5 8A5.5 5.5 0 1 1 11.9 4.1 M12.2 1.8v2.6H9.6",
  addPerson: person + " M12.5 4.5v4 M10.5 6.5h4",
  trash: "M2.5 4.5h11 M6.5 4.5V2.8h3v1.7 M4 4.5l.7 9h6.6l.7-9",
  eyeOff: "M2 2l12 12 M6.6 3.7A6.7 6.7 0 0 1 8 3.5c4 0 6.5 4.5 6.5 4.5a11 11 0 0 1-1.8 2.3 M10.6 11.9A6.2 6.2 0 0 1 8 12.5C4 12.5 1.5 8 1.5 8a11.6 11.6 0 0 1 2.7-3.1 M6.6 6.6a2 2 0 0 0 2.8 2.8",
  clear: "M4 4l8 8 M12 4l-8 8",
  forward: "M6 3.5 10.5 8 6 12.5",
  back: "M10 3.5 5.5 8 10 12.5",
};
const svgNs = "http://www.w3.org/2000/svg";

function svg(tag, attributes, ...children) {
  const node = document.createElementNS(svgNs, tag);
  for (const [name, value] of Object.entries(attributes)) node.setAttribute(name, String(value));
  node.append(...children);
  return node;
}

function icon(name, className = "st-i") {
  return svg("svg", { class: className, viewBox: "0 0 16 16", "aria-hidden": "true" }, svg("path", { d: icons[name] }));
}

/** Stellarr's mark: a speech bubble with three bars. */
function mark() {
  return svg("svg", { class: "st-mark", width: 20, height: 20, viewBox: "0 0 64 64", "aria-hidden": "true" },
    svg("path", { fill: "#f3f4f6", d: "M26 8H38C53 8 58 13 58 28C58 43 53 48 38 48H33C31.4 48 29.9 48.5 28.6 49.4L18.64 56.27C17.46 57.08 16.5 56.58 16.5 55.15V49.6C16.5 47.8 15.5 46.8 13.71 45.95C8.11 43.28 6 37.75 6 28C6 13 11 8 26 8Z" }),
    svg("g", { fill: "#6f65d1" }, ...[[18.5, 21.5, 13], [29, 17, 22], [39.5, 20, 16]].map(([x, y, height]) =>
      svg("rect", { x, y, width: 6, height, rx: 3 }))));
}

/** An element with attributes, `on…` listeners and children. */
function el(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes)) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else node.setAttribute(name, value === true ? "" : String(value));
  }
  node.append(...children.filter(child => child !== undefined && child !== null && child !== false));
  return node;
}

/** A button with an icon and a label that can change. */
function action(iconName, text, attributes = {}) {
  const label = el("span", {}, text);
  const button = el("button", { type: "button", class: "st-act", ...attributes }, icon(iconName), label);
  button.say = words => { label.textContent = words; };
  return button;
}

/** Buttons of which one is pressed, named by the element `labelId`. */
function segmented(labelId, options, current, pick) {
  const buttons = options.map(([value, text, title]) => {
    const button = el("button", { type: "button", title, "aria-pressed": String(value === current) }, text);
    button.addEventListener("click", () => {
      for (const other of buttons) other.setAttribute("aria-pressed", String(other === button));
      pick(value);
    });
    return button;
  });
  return el("div", { class: "st-seg", role: "group", "aria-labelledby": labelId }, ...buttons);
}

const clamp = (value, low, high) => Math.min(Math.max(value, low), Math.max(low, high));
const viewport = () => ({ width: innerWidth, height: innerHeight });

/**
 * Draws the tools for the activity `config` describes (`/_stellarr/config`).
 * `storage` keeps the pill's corner. The page answers `onReload` (load the
 * activity again), `onAssetMode`, `onForget` and `onClear`, which resolves
 * whether shared data was cleared, or null when nothing was asked.
 *
 * Returns the Game audio slider and the element for the media host's device
 * controls, `gifMode()` for the offline GIFs, and `devices()` and `player()`,
 * which tell the tools what runs and who this page is.
 */
export function mountDevTools({ config, storage, assetMode = "cached", onReload, onAssetMode, onForget, onClear }) {
  const declared = permission => config.permissions.includes(permission);
  const pill = el("button", { type: "button", class: "st-pill", "aria-expanded": "false", "aria-controls": "st-menu",
    "aria-label": "Stellarr tools" }, mark());
  // A device the activity runs, with its stop, stays here when the menu is closed.
  const live = el("div", { class: "st-live" });
  const menu = el("div", { id: "st-menu", class: "st-menu", role: "dialog", "aria-label": "Stellarr tools", hidden: true });
  const toast = el("div", { class: "st-toast", role: "status" });
  const tools = el("div", { class: "st-tools" }, el("div", { class: "st-bar" }, pill, live), menu, toast);
  // Over the frame while the pill is dragged, since the frame takes the
  // pointer's events, with the corners it can settle in.
  const targets = new Map(Object.keys(corners).map(corner => [corner, el("span", { class: "st-target", "data-corner": corner })]));
  const shield = el("div", { class: "st-shield", hidden: true }, ...targets.values());

  // The root list.
  const mode = el("span", { class: "st-mode" });
  const who = el("p", { class: "st-note", hidden: true });
  const rows = el("div", { class: "st-rows" });
  const root = el("section", { class: "st-panel" },
    el("div", { class: "st-head" }, el("div", { class: "st-name" }, mark(), el("strong", {}, config.name), mode), who),
    rows,
    el("div", { class: "st-foot" },
      action("reload", "Reload activity", { class: "st-act st-big", onclick: () => onReload() }),
      el("a", { class: "st-act st-big", href: "/", target: "_blank", rel: "noopener" }, icon("addPerson"), el("span", {}, "New player"))));
  menu.append(root);

  const panels = new Map();
  let shown = "root";
  /** Adds a panel and its row in the root list; returns the row's value. */
  function panel(name, title, iconName, ...body) {
    const back = el("button", { type: "button", class: "st-back", "aria-label": "Back", onclick: () => show("root") }, icon("back"));
    const section = el("section", { class: "st-panel", "aria-label": title, hidden: true },
      el("div", { class: "st-subhead" }, back, el("strong", {}, title)), ...body);
    const value = el("span", { class: "st-value" });
    const row = el("button", { type: "button", class: "st-row", onclick: () => show(name) },
      icon(iconName), el("span", {}, title), value, icon("forward", "st-i st-chevron"));
    rows.append(row);
    menu.append(section);
    panels.set(name, { section, row, back });
    return value;
  }
  function show(name, focus = true) {
    const from = shown;
    shown = name;
    root.hidden = name !== "root";
    for (const [key, { section }] of panels) section.hidden = key !== name;
    if (!focus) return;
    if (name !== "root") panels.get(name).back.focus();
    else (panels.get(from)?.row ?? rows.querySelector("button"))?.focus();
  }

  // Look: the game's audio, as the frame hears it in `volume`.
  const volume = el("input", { type: "range", min: 0, max: 100, value: 100, "aria-label": "Game audio" });
  const level = el("span");
  const look = panel("look", "Look", "look",
    el("div", { class: "st-section" }, el("label", { class: "st-field" }, el("span", { class: "st-cap" }, "Game audio ", level), volume)));
  const heard = () => {
    level.textContent = volume.value + "%";
    look.textContent = "Game audio " + volume.value + "%";
  };
  volume.addEventListener("input", heard);
  heard();

  // Devices: what stellarr.json asks for, and nothing else.
  const controls = el("div", { class: "st-controls" });
  let gifMode = "on";
  const mic = declared("media.microphoneLevel"), camera = declared("media.cameraTile"), gifs = declared("media.gifs");
  if (mic || camera || gifs) {
    const value = panel("devices", "Devices", "devices",
      (mic || camera) && el("div", { class: "st-section" }, controls),
      gifs && el("div", { class: "st-section" }, el("p", { class: "st-cap", id: "st-gifs" }, "GIFs"),
        segmented("st-gifs", [["on", "On"], ["declined", "Off for you", "Off for this player"], ["unavailable", "Off on instance", "Off on the instance"]],
          gifMode, next => { gifMode = next; })),
      el("p", { class: "st-note st-foot-note" }, "Each part is here because stellarr.json asks for it."));
    const parts = [mic && "mic", camera && "camera", gifs && "GIFs"].filter(Boolean).join(", ");
    value.textContent = parts[0].toUpperCase() + parts.slice(1);
  }

  // Data: shared storage and the release's files kept on this computer.
  if (declared("storage.shared") || config.opaque) {
    let clear;
    if (declared("storage.shared")) {
      clear = action("trash", "Clear shared data", { class: "st-act st-warn",
        title: "Delete the records, boards and files session.storage keeps for this preview" });
      clear.addEventListener("click", async () => {
        const cleared = await onClear();
        if (cleared === null) return;
        clear.say(cleared ? "Shared data cleared" : "Could not clear");
        setTimeout(() => clear.say("Clear shared data"), 2000);
      });
    }
    const value = panel("data", "Data", "data",
      clear && el("div", { class: "st-section" }, el("strong", {}, "Shared storage"),
        el("p", { class: "st-note" }, "Records, boards and files that session.storage keeps for this preview, in every scope."),
        el("div", { class: "st-actions" }, clear)),
      config.opaque && el("div", { class: "st-section" }, el("strong", { id: "st-assets", class: "st-heading" }, "Assets"),
        segmented("st-assets", [["cached", "Cached"], ["cold", "Cold", "Cold every launch"], ["slow", "4 MiB/s", "Slow network (4 MiB/s)"]],
          assetMode, onAssetMode),
        el("div", { class: "st-actions" }, action("trash", "Forget files", { class: "st-act st-warn",
          title: "Delete the copies this preview keeps, as signing out of Stellarr does", onclick: () => onForget() }))));
    value.textContent = [clear && "Storage", config.opaque && "assets"].filter(Boolean).join(", ").replace(/^a/, "A");
  }

  // Preferences: where the pill sits, and hiding it.
  const places = new Map(Object.entries(corners).map(([corner, name]) =>
    [corner, el("button", { type: "button", "aria-pressed": "false", onclick: () => place(corner) }, name)]));
  const where = panel("prefs", "Preferences", "prefs",
    el("div", { class: "st-section" }, el("p", { class: "st-cap", id: "st-place" }, "Place"),
      el("div", { class: "st-corners", role: "group", "aria-labelledby": "st-place" }, ...places.values()),
      el("p", { class: "st-note" }, "Or drag the pill. It settles in the nearest corner.")),
    el("div", { class: "st-section" }, action("eyeOff", "Hide until reload", { class: "st-act st-wide", onclick: hide })));

  function place(corner, keep = true) {
    tools.dataset.corner = corner;
    for (const [key, button] of places) button.setAttribute("aria-pressed", String(key === corner));
    where.textContent = corners[corner];
    if (keep) keepCorner(storage, config.id, corner);
  }
  place(storedCorner(storage, config.id), false);

  function open() {
    show("root", false);
    menu.hidden = false;
    pill.setAttribute("aria-expanded", "true");
    rows.querySelector("button")?.focus();
  }
  /** Closes the menu; focus goes back to the pill when it was in the menu. */
  function close(refocus = menu.contains(document.activeElement)) {
    if (menu.hidden) return;
    menu.hidden = true;
    pill.setAttribute("aria-expanded", "false");
    if (refocus && !pill.hidden) pill.focus();
  }

  let hiding;
  function hide() {
    close(false);
    pill.hidden = true;
    const undo = el("button", { type: "button", class: "st-undo", onclick: unhide }, "Undo");
    toast.replaceChildren(el("span", {}, "Tools hidden until the page reloads."), undo);
    undo.focus();
    clearTimeout(hiding);
    hiding = setTimeout(() => toast.replaceChildren(), 6000);
  }
  function unhide() {
    clearTimeout(hiding);
    toast.replaceChildren();
    pill.hidden = false;
    pill.focus();
  }

  // Dragging: the pill follows the pointer and settles in the nearest corner.
  let drag, dragged = false;
  pill.addEventListener("pointerdown", event => {
    if (event.button !== 0 || !event.isPrimary) return;
    const box = pill.getBoundingClientRect();
    drag = { id: event.pointerId, x: event.clientX, y: event.clientY, dx: event.clientX - box.left, dy: event.clientY - box.top,
      width: box.width, height: box.height, moving: false };
    pill.setPointerCapture(event.pointerId);
  });
  pill.addEventListener("pointermove", event => {
    if (event.pointerId !== drag?.id) return;
    if (!drag.moving) {
      if (Math.hypot(event.clientX - drag.x, event.clientY - drag.y) < 6) return;
      drag.moving = true;
      close(false);
      shield.hidden = false;
      tools.classList.add("st-dragging");
    }
    const { width, height } = viewport();
    const left = clamp(event.clientX - drag.dx, 8, width - drag.width - 8);
    const top = clamp(event.clientY - drag.dy, 8, height - drag.height - 8);
    tools.style.left = left + "px";
    tools.style.top = top + "px";
    const near = nearestCorner({ x: left + drag.width / 2, y: top + drag.height / 2 }, { width, height });
    for (const [corner, target] of targets) target.classList.toggle("st-near", corner === near);
  });
  function drop(event) {
    if (event.pointerId !== drag?.id) return;
    const { moving } = drag;
    drag = undefined;
    if (!moving) return;
    // The click that ends a drag does not open the menu.
    dragged = true;
    setTimeout(() => { dragged = false; });
    const box = pill.getBoundingClientRect();
    shield.hidden = true;
    tools.classList.remove("st-dragging");
    tools.style.left = tools.style.top = "";
    place(nearestCorner({ x: box.left + box.width / 2, y: box.top + box.height / 2 }, viewport()));
  }
  pill.addEventListener("pointerup", drop);
  pill.addEventListener("pointercancel", drop);
  pill.addEventListener("click", () => {
    if (dragged) return;
    if (menu.hidden) open();
    else close(true);
  });

  // Closing: Esc, a click beside the menu, or a click in the frame, which the
  // page sees only as its window losing focus to the frame.
  document.addEventListener("keydown", event => {
    if (event.key !== "Escape" || menu.hidden || document.querySelector("dialog[open]")) return;
    event.preventDefault();
    close(true);
  });
  document.addEventListener("pointerdown", event => {
    if (!menu.hidden && !tools.contains(event.target)) close(false);
  }, true);
  window.addEventListener("blur", () => setTimeout(() => {
    if (document.activeElement instanceof HTMLIFrameElement) close(false);
  }));

  document.body.append(shield, tools);

  return {
    volume,
    controls,
    gifMode: () => gifMode,
    /** The devices the activity runs, each with its stop. */
    devices(running) {
      live.replaceChildren(...running.map(({ kind, stop }) => {
        const [text, label] = kind === "cameraTile" ? ["Camera on", "Stop camera"] : ["Mic on", "Stop microphone"];
        return el("span", { class: "st-device" }, el("span", {}, text),
          el("button", { type: "button", "aria-label": label, title: label, onclick: stop }, icon("clear")));
      }));
    },
    /** What the room said of this page's player when it opened. */
    player({ me, launchMode }) {
      mode.textContent = launchMode === "voice" ? "Voice room" : launchMode === "personal" ? "Personal" : "";
      who.textContent = me?.name ? "You are " + me.name : "";
      who.hidden = !me?.name;
    },
  };
}
