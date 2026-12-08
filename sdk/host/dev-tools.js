// The simulator's tools: a pill in a corner over the activity, which opens a
// menu of panels. The menu is drawn once at startup and stays hidden until the
// pill is pressed.
import { accents, hostVersions, jsonBytes, keepSetting, readSetting, themeFor } from "./simulator.js";

/** Where the pill sits. The bottom centre stays free for the dock. */
export const corners = { tl: "Top left", tr: "Top right", bl: "Bottom left", br: "Bottom right" };

/** The corner nearest to `point` in a viewport of `size`. */
export function nearestCorner({ x, y }, { width, height }) {
  return (y < height / 2 ? "t" : "b") + (x < width / 2 ? "l" : "r");
}

// 16-pixel icons, drawn with a 1.5 stroke in the colour of their text.
const person = "M6.5 7.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z M2 13.5c.5-2.3 2.3-3.5 4.5-3.5s4 1.2 4.5 3.5";
const icons = {
  alert: "M8 2.2 14.2 13H1.8z M8 6.5v3 M8 11.4v.1",
  players: "M6 7.5a2.5 2.5 0 1 0 0-5 2.5 2.5 0 0 0 0 5z M1.5 13.5c.5-2.3 2.3-3.5 4.5-3.5s4 1.2 4.5 3.5 M11 3a2.3 2.3 0 0 1 0 4.4 M12.5 10.2c1 .5 1.7 1.6 2 3.3",
  room: "M5.5 2.5c-1.5 0-2 .6-2 2v1.5c0 1-.5 2-1.5 2 1 0 1.5 1 1.5 2v1.5c0 1.4.5 2 2 2 M10.5 2.5c1.5 0 2 .6 2 2v1.5c0 1 .5 2 1.5 2-1 0-1.5 1-1.5 2v1.5c0 1.4-.5 2-2 2",
  network: "M2 6.5a9 9 0 0 1 12 0 M4.2 9a5.8 5.8 0 0 1 7.6 0 M6.4 11.4a2.6 2.6 0 0 1 3.2 0 M8 13.6v.1",
  look: "M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12z M8 2v12 M8 5h4.6 M8 8h6 M8 11h4.6",
  devices: "M8 10a2.5 2.5 0 0 0 2.5-2.5v-3a2.5 2.5 0 0 0-5 0v3A2.5 2.5 0 0 0 8 10z M3.5 7.5a4.5 4.5 0 0 0 9 0 M8 12v2",
  data: "M2.5 4c0-1.1 2.5-2 5.5-2s5.5.9 5.5 2-2.5 2-5.5 2-5.5-.9-5.5-2z M2.5 4v8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2V4 M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2",
  prefs: "M2 4.5h7 M12 4.5h2 M10.5 3v3 M2 11.5h2 M7 11.5h7 M5.5 10v3",
  reload: "M13.5 8A5.5 5.5 0 1 1 11.9 4.1 M12.2 1.8v2.6H9.6",
  addPerson: person + " M12.5 4.5v4 M10.5 6.5h4",
  crown: "M2.5 13h11 M3 10.5 2 4.5l3.3 2.8L8 3l2.7 4.3L14 4.5l-1 6z",
  tab: "M9.5 2.5h4v4 M13.5 2.5 8.5 7.5 M12 9.5V13c0 .3-.2.5-.5.5h-9c-.3 0-.5-.2-.5-.5V4c0-.3.2-.5.5-.5H6",
  copy: "M6 5.5h6.5c.3 0 .5.2.5.5v7c0 .3-.2.5-.5.5H6c-.3 0-.5-.2-.5-.5V6c0-.3.2-.5.5-.5z M3.5 10.5V3c0-.3.2-.5.5-.5h6.5",
  trash: "M2.5 4.5h11 M6.5 4.5V2.8h3v1.7 M4 4.5l.7 9h6.6l.7-9",
  eyeOff: "M2 2l12 12 M6.6 3.7A6.7 6.7 0 0 1 8 3.5c4 0 6.5 4.5 6.5 4.5a11 11 0 0 1-1.8 2.3 M10.6 11.9A6.2 6.2 0 0 1 8 12.5C4 12.5 1.5 8 1.5 8a11.6 11.6 0 0 1 2.7-3.1 M6.6 6.6a2 2 0 0 0 2.8 2.8",
  clear: "M4 4l8 8 M12 4l-8 8",
  forward: "M6 3.5 10.5 8 6 12.5",
  back: "M10 3.5 5.5 8 10 12.5",
  activity: "M2.5 5 8 2l5.5 3v6L8 14l-5.5-3z M2.5 5 8 8l5.5-3 M8 8v6",
  removePerson: person + " M10.5 6.5h4",
  link: "M6.8 9.2a2.8 2.8 0 0 0 4 0l2-2a2.8 2.8 0 0 0-4-4l-.8.8 M9.2 6.8a2.8 2.8 0 0 0-4 0l-2 2a2.8 2.8 0 0 0 4 4l.8-.8",
  power: "M8 2v5.5 M4.6 4.2a5 5 0 1 0 6.8 0",
  eye: "M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z M8 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4z",
  folder: "M1.8 4.2c0-.4.3-.7.7-.7h3.3l1.5 1.5h6.2c.4 0 .7.3.7.7v6.6c0 .4-.3.7-.7.7H2.5c-.4 0-.7-.3-.7-.7z",
  split: "M2.5 3.5h11c.3 0 .5.2.5.5v8c0 .3-.2.5-.5.5h-11c-.3 0-.5-.2-.5-.5V4c0-.3.2-.5.5-.5z M8 3.5v9",
  file: "M4 1.8h5l3 3V14H4z M9 1.8v3h3",
  micOff: "M10.5 7.5v-3a2.5 2.5 0 0 0-4.6-1.4 M5.5 6v1.5a2.5 2.5 0 0 0 3.8 2.1 M3.5 7.5a4.5 4.5 0 0 0 7.4 3.4 M8 12v2 M2.5 2.5l11 11",
  expand: "M2.5 6V2.5H6 M10 2.5h3.5V6 M13.5 10v3.5H10 M6 13.5H2.5V10",
  collapse: "M6 2.5V6H2.5 M13.5 6H10V2.5 M10 13.5V10h3.5 M2.5 10H6v3.5",
  caretUp: "M4 10l4-4 4 4",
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
  const button = el("button", { type: "button", class: "st-act", "data-label": text, ...attributes }, icon(iconName), label);
  button.say = words => { label.textContent = words; };
  return button;
}

/** A button that says what it did for two seconds. */
function confirmed(button, text) {
  button.say(text);
  clearTimeout(button.reset);
  button.reset = setTimeout(() => button.say(button.dataset.label), 2000);
}

let labels = 0;
/** Buttons of which one is pressed, under a caption. `current()` says which. */
function segmented(caption, options, current, pick, className = "") {
  const id = "st-label-" + ++labels;
  const buttons = new Map(options.map(([value, text, title]) => [value, el("button", { type: "button", title, onclick: () => pick(value) }, text)]));
  const group = el("div", { class: ("st-seg " + className).trim(), role: "group", "aria-labelledby": id }, ...buttons.values());
  const sync = () => { for (const [value, button] of buttons) button.setAttribute("aria-pressed", String(value === current())); };
  sync();
  return { node: el("div", {}, el("p", { class: "st-cap", id }, caption), group), sync };
}

/** A switch with a label and a line under it. */
function toggle(label, hint, current, flip) {
  const knob = el("button", { type: "button", class: "st-switch", "aria-label": label, onclick: () => flip(!current()) }, el("span"));
  const sync = () => knob.setAttribute("aria-pressed", String(Boolean(current())));
  sync();
  const line = el("p", { class: "st-note" }, hint);
  return { node: el("div", { class: "st-section st-toggle" }, el("div", { class: "st-grow" }, el("div", {}, label), line), knob), sync, hint: line };
}

/** A bar for a count against its limit. */
function meter(label) {
  const value = el("span", { class: "st-quiet" });
  const fill = el("div", { class: "st-fill" });
  return {
    node: el("div", { class: "st-meter" }, el("div", { class: "st-meter-head" }, el("span", {}, label), value), el("div", { class: "st-track" }, fill)),
    set(text, fraction) {
      value.textContent = text;
      const share = Math.max(0, Math.min(1, Number.isFinite(fraction) ? fraction : 0));
      fill.style.width = (share * 100).toFixed(1) + "%";
      fill.dataset.level = share >= 0.9 ? "high" : share >= 0.5 ? "mid" : "low";
    },
  };
}

const clamp = (value, low, high) => Math.min(Math.max(value, low), Math.max(low, high));
const viewport = () => ({ width: innerWidth, height: innerHeight });
const kib = bytes => bytes < 1024 ? bytes + " B" : bytes < 1024 * 1024 ? (bytes / 1024).toFixed(bytes < 10240 ? 1 : 0) + " KiB"
  : (bytes / 1024 / 1024).toFixed(1) + " MiB";
const clock = time => new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
const countOf = (n, one, many) => n + " " + (n === 1 ? one : many);
const shortName = name => (name ?? "").replace(/^Player /, "");
/** What a scope of shared storage keeps, in a few words. */
const keeps = ({ records, boards, files }) => [records.count && countOf(records.count, "record", "records"),
  boards.count && countOf(boards.count, "board", "boards"), files.count && countOf(files.count, "file", "files")].filter(Boolean).join(", ") || "Nothing";
/** Copies `text` and says so on `button`. */
async function copy(button, text) {
  try { await navigator.clipboard.writeText(text); confirmed(button, "Copied"); }
  catch { confirmed(button, "Could not copy"); }
}
/** What the pill says of the network, or nothing when it is as usual. */
export const networkLabel = ({ delay, offline }) => offline ? "Offline" : delay >= 1000 ? delay / 1000 + " s" : delay ? delay + " ms" : "";

/**
 * Draws the tools for the activity `config` describes (`/_stellarr/config`).
 * `storage` keeps the pill's corner. `page` is the simulator page: its
 * settings, network, issues and players, and what it does when asked.
 *
 * Returns the Game audio slider, `gifMode()` for the offline GIFs,
 * `devices()`, which tells the tools what runs, `drawDock()` and
 * `dockInUse()` for the dock in full screen, and `refresh()`, which draws
 * what changed.
 */
export function mountDevTools({ config, storage, page }) {
  const declared = permission => config.permissions.includes(permission);
  const pill = el("button", { type: "button", class: "st-pill", "aria-expanded": "false", "aria-controls": "st-menu",
    "aria-label": "Stellarr tools" }, mark());
  const issueChip = el("span", { class: "st-chip st-red", hidden: true });
  const netChip = el("span", { class: "st-chip st-amber", hidden: true });
  pill.append(issueChip, netChip);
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
  // With players beside the first, the one the tools act on, over every panel.
  const chooser = el("div", { class: "st-seg st-small-seg st-grow", role: "group", "aria-labelledby": "st-acting" });
  const chooserBar = el("div", { class: "st-chooser", hidden: true }, el("span", { class: "st-cap", id: "st-acting" }, "Acting as"), chooser);
  let chooserDrawn = "";
  const screen = el("button", { type: "button", class: "st-icon-btn st-end", onclick: () => page.toggleFullscreen() });
  const rows = el("div", { class: "st-rows" });
  const root = el("section", { class: "st-panel" },
    el("div", { class: "st-head" }, el("div", { class: "st-name" }, mark(), el("strong", {}, config.name), mode, screen), who),
    rows,
    el("div", { class: "st-foot" },
      action("reload", "Reload activity", { class: "st-act st-big", onclick: () => page.reload() }),
      el("a", { class: "st-act st-big", href: "/", target: "_blank", rel: "noopener" }, icon("addPerson"), el("span", {}, "New player"))));
  menu.append(chooserBar, root);

  const panels = new Map();
  let shown = "root";
  /**
   * Adds a panel and its row in the root list; `open` runs when it is shown,
   * `draw` brings it up to date while it is open, and `extra` stands at the
   * end of its header. A panel with a `parent` is reached from that panel.
   * Returns the row's value.
   */
  function panel(name, title, iconName, { draw, open, extra, parent } = {}, ...body) {
    const back = el("button", { type: "button", class: "st-back", "aria-label": "Back", onclick: () => show(parent ?? "root") }, icon("back"));
    const section = el("section", { class: "st-panel", "aria-label": title, hidden: true },
      el("div", { class: "st-subhead" }, back, el("strong", {}, title), extra), ...body);
    const value = el("span", { class: "st-value" });
    const row = el("button", { type: "button", class: "st-row", onclick: () => show(name) },
      icon(iconName), el("span", {}, title), value, icon("forward", "st-i st-chevron"));
    menu.append(section);
    panels.set(name, { section, row, back, draw, open });
    return value;
  }
  function show(name, focus = true) {
    const from = shown;
    shown = name;
    root.hidden = name !== "root";
    for (const [key, { section }] of panels) section.hidden = key !== name;
    panels.get(name)?.open?.();
    panels.get(name)?.draw?.();
    if (!focus) return;
    if (name !== "root") panels.get(name).back.focus();
    else (panels.get(from)?.row ?? rows.querySelector("button"))?.focus();
  }
  const player = () => page.player();
  const room = () => player()?.room;

  // Activity: the manifest as this preview loaded it, and the release.
  const about = el("div");
  let aboutShown;
  const copyManifest = action("copy", "Copy manifest", { class: "st-act st-grow" });
  const copyAddress = action("link", "Copy address", { class: "st-act st-grow" });
  const activityValue = panel("activity", "Activity", "activity", {
    draw: () => void page.activity().then(drawAbout),
  }, about, el("div", { class: "st-actions st-pad" }, copyManifest, copyAddress));
  activityValue.textContent = config.id + " " + config.version;
  copyManifest.addEventListener("click", async () => {
    const info = await page.activity();
    if (info.manifest) await copy(copyManifest, JSON.stringify(info.manifest, null, 2));
  });
  copyAddress.addEventListener("click", async () => {
    const info = await page.activity();
    if (info.frame) await copy(copyAddress, info.frame);
  });
  function drawAbout(info) {
    if (info === aboutShown || shown !== "activity") return;
    aboutShown = info;
    if (info.error) return void about.replaceChildren(el("p", { class: "st-empty" }, info.error));
    const { manifest } = info;
    const initials = manifest.name.split(/\s+/).map(word => word[0]).join("").slice(0, 2).toUpperCase();
    const modes = (manifest.launchModes ?? ["voice"]).map(item => item + (item === info.launchMode ? " (this preview)" : ""));
    const seats = manifest.seats ? (manifest.minPlayers ? manifest.minPlayers + " to " : "up to ") + countOf(manifest.seats, "seat", "seats")
      : "no seat limit";
    const list = items => items?.length ? items.join(", ") : "none";
    const meta = [["Id", manifest.id], ["Version", manifest.version + ", protocol " + manifest.protocol], ["Launch", modes.join(", ")],
      ["Authority", manifest.authority ?? "shared"], ["Players", seats], ["Devices", manifest.devices ? manifest.devices.join(", ") : "all"],
      ["Categories", list(manifest.categories)], ["Author", manifest.author?.name ?? "not set"], ["Permissions", list(manifest.permissions)],
      ["Connects", list(manifest.connects?.map(item => item.host))],
      ["Package", countOf(info.package.files, "file", "files") + ", " + kib(info.package.bytes) + ", release " + info.package.digest.slice(0, 8)],
      ["Frame", info.dedicated ? "own origin, " + new URL(info.frame).host : "opaque origin, " + new URL(info.frame).pathname.replace(/^(\/_activity\/.{4}).*\/index\.html$/, "$1…/")]];
    const notes = [...info.changed ? ["stellarr.json changed since this preview started. Restart stellarr dev to use it."] : [], ...info.warnings];
    about.replaceChildren(
      el("div", { class: "st-about" }, el("span", { class: "st-tile", "aria-hidden": "true" }, initials),
        el("div", { class: "st-grow" }, el("div", { class: "st-title" }, manifest.name), el("p", { class: "st-note" }, manifest.description))),
      el("dl", { class: "st-meta" }, ...meta.map(([key, value]) => el("div", {}, el("dt", {}, key), el("dd", {}, value)))),
      notes.length ? el("div", { class: "st-warnings" }, el("div", { class: "st-warnings-head" }, icon("alert"),
        countOf(notes.length, "warning", "warnings") + " from stellarr validate"), ...notes.map(line => el("p", { class: "st-note" }, line)))
        : el("p", { class: "st-note st-pad" }, "stellarr validate has no warnings."));
  }

  // Issues: what the room refused, what the activity threw, and what changed in the folder.
  const issueList = el("div");
  let issuesDrawn = "";
  const issuesValue = panel("issues", "Issues", "alert", {
    draw: () => {
      // Drawn again only when the list changed, so an open stack stays open.
      const signature = JSON.stringify(page.issues.map(item => [item.message, item.where, item.count, item.time]));
      if (signature === issuesDrawn) return;
      issuesDrawn = signature;
      issueList.replaceChildren(...(page.issues.length ? page.issues.map(item => el("div", { class: "st-issue" }, icon("alert", "st-i st-red-text"),
        el("div", { class: "st-grow" },
          el("div", { class: "st-issue-head" }, el("span", { class: "st-issue-title" }, item.message || "Refused"),
            item.count > 1 && el("span", { class: "st-count" }, "×" + item.count), el("span", { class: "st-quiet st-small" }, clock(item.time))),
          el("p", { class: "st-note" }, item.where),
          item.stack && el("details", { class: "st-trace" }, el("summary", {}, "Stack"), el("pre", { class: "st-pre" }, item.stack)))))
        : [el("p", { class: "st-empty" }, "Nothing so far.")]));
    },
    extra: action("clear", "Clear", { class: "st-act st-small-act st-end", onclick: () => page.clearIssues() }),
  }, issueList, el("p", { class: "st-note st-foot-note" }, "Errors thrown in the activity show here when its frame runs @stellarr/sdk 0.6.3 or newer."));

  // Players: who is in the room, as the frame last read it.
  const playerList = el("div");
  const besideThis = action("split", "Beside this one", { class: "st-act st-grow", onclick: () => void page.beside() });
  let playersDrawn = "";
  const playersValue = panel("players", "Players", "players", {
    draw: () => {
      const view = room();
      if (!view) return;
      const now = Date.now();
      const away = id => view.away.has(id) ? Math.round((now - view.away.get(id)) / 1000) : null;
      // This page's other players, by their id in the room.
      const beside = new Map(page.players().filter(item => item !== player() && item.me).map(item => [item.me.id, item]));
      const signature = JSON.stringify([view.participants, view.host, view.seats, view.me?.id, view.authority, view.epoch,
        view.participants.map(person => away(person.id)), [...beside.keys()]]);
      besideThis.disabled = !page.canAdd();
      besideThis.title = page.canAdd() ? "Another player in a frame beside this one, on this page" : "This page has as many players as it can show";
      if (signature === playersDrawn) return;
      playersDrawn = signature;
      playerList.replaceChildren(...view.participants.map(person => {
        const you = person.id === view.me?.id;
        const here = beside.get(person.id);
        const seat = view.seats.indexOf(person.id);
        const gone = away(person.id);
        const role = [person.id === view.host && "host", seat >= 0 ? "seat " + (seat + 1) : "watching", you && "this tab", here && "beside on this page",
          !person.connected && "away" + (gone === null ? "" : " for " + gone + " s")].filter(Boolean).join(", ");
        const name = person.name ?? person.id.slice(0, 4);
        const actions = [player()?.canHandOver(person.id) && action("crown", "Make host", { class: "st-act st-small-act", onclick: () => page.transfer(person.id) }),
          here && action("players", "Use", { class: "st-act st-small-act", title: "Use the tools as " + name, onclick: () => page.select(here) }),
          here && here !== page.players()[0] && action("clear", "Close", { class: "st-act st-small-act", title: "Close " + name + "'s frame, as closing a tab does",
            onclick: () => page.close(here) }),
          !you && action("removePerson", "Remove", { class: "st-act st-small-act", title: "Let " + name + " go from the room, as removing someone from the channel does",
            onclick: () => page.remove(person.id) })].filter(Boolean);
        return el("div", { class: "st-person" },
          el("span", { class: "st-avatar", "aria-hidden": "true" }, name.replace(/^Player /, "").slice(0, 2).toUpperCase()),
          el("div", { class: "st-grow" }, el("div", {}, name + (you ? " (you)" : "")), el("p", { class: "st-note" }, role[0].toUpperCase() + role.slice(1)),
            actions.length > 0 && el("div", { class: "st-person-acts" }, ...actions)));
      }));
    },
  }, playerList, el("div", { class: "st-actions st-pad" },
    el("a", { class: "st-act st-grow", href: "/", target: "_blank", rel: "noopener" }, icon("tab"), el("span", {}, "New tab")), besideThis));

  // Room: what the room holds, from the answers the page relays.
  const revision = el("div", { class: "st-stat" }), hostName = el("div", { class: "st-stat" }), seated = el("div", { class: "st-stat" });
  const meters = { state: meter("State"), writes: meter("Your writes"), sends: meter("Your messages"), assignment: meter("Your assignment") };
  const stateText = el("pre", { class: "st-pre", tabindex: 0, "aria-label": "Room state" });
  let stateShown = -2;
  const copyState = action("copy", "Copy state", { class: "st-act st-grow",
    onclick: () => copy(copyState, JSON.stringify(room()?.state ?? null, null, 2)) });
  const endSession = action("power", "End session", { class: "st-act st-warn st-grow",
    title: "End the session for everyone in it; every page loads its frames again in a new one", onclick: () => page.endSession() });
  const roomValue = panel("room", "Room", "room", {
    draw: () => {
      const view = room();
      if (!view?.open) return;
      const limits = view.limits ?? {};
      revision.textContent = String(Math.max(0, view.revision));
      const host = view.participants.find(person => person.id === view.host);
      hostName.textContent = view.authority === "host" ? (host?.name ?? "None").replace(/^Player /, "") : "Shared";
      seated.textContent = view.seats.length + (config.seats ? " of " + config.seats : "");
      const stateBytes = jsonBytes(view.state);
      meters.state.set(kib(stateBytes) + " of " + kib(limits.stateBytes ?? 0), stateBytes / limits.stateBytes);
      const rates = player().rates();
      meters.writes.set(rates.writes + " of " + limits.writesPerSecond + " a second", rates.writes / limits.writesPerSecond);
      meters.sends.set(rates.sends + " of " + limits.messagesPerSecond + " a second", rates.sends / limits.messagesPerSecond);
      const assigned = view.assignment === null ? 0 : jsonBytes(view.assignment);
      meters.assignment.set(kib(assigned) + " of " + kib(limits.stateBytes ?? 0), assigned / limits.stateBytes);
      if (stateShown !== view.revision) {
        stateShown = view.revision;
        stateText.textContent = JSON.stringify(view.state ?? null, null, 2);
      }
    },
  }, el("div", { class: "st-stats" },
    el("div", {}, el("p", { class: "st-cap" }, "Revision"), revision),
    el("div", {}, el("p", { class: "st-cap" }, "Host"), hostName),
    el("div", {}, el("p", { class: "st-cap" }, "Seats"), seated)),
  el("div", { class: "st-meters" }, ...Object.values(meters).map(item => item.node)),
  el("div", { class: "st-pre-box" }, stateText),
  el("div", { class: "st-actions st-pad" }, copyState, endSession));

  // Network: how the page's link to the room behaves.
  const delays = segmented("Delay on every call", [[0, "None"], [100, "100 ms"], [300, "300 ms"], [1000, "1 s"]],
    () => page.network.delay, value => page.setNetwork("delay", value));
  const offline = toggle("Offline", "", () => page.network.offline, value => page.setNetwork("offline", value));
  const loss = toggle("Lose some messages", "Drops 1 in 10 sent with session.send, and tells the activity they went.",
    () => page.network.loss, value => page.setNetwork("loss", value));
  const networkValue = panel("network", "Network", "network", {
    draw: () => {
      const grace = room()?.limits?.graceSeconds ?? 10;
      offline.hint.textContent = "Calls fail until you turn this off, and the activity sees reconnecting. " +
        "After " + (5 + grace) + " s the room lets the player go, as an instance does.";
    },
  }, el("div", { class: "st-section" }, delays.node), offline.node, loss.node,
  el("p", { class: "st-note st-foot-note" }, "These apply to the activity's calls to the room: state, messages, commands, " +
    "storage records and saves. Asset and file transfers go through unchanged."));

  // Look: what the frame hears of the page around it.
  const settings = page.settings;
  const themes = segmented("Theme", [["dark", "Dark"], ["light", "Light"], ["system", "System"]], () => settings.theme, value => page.set("theme", value));
  const ownAccent = () => themeFor(page.mode()).colors.accent;
  const swatches = new Map([[null, "Theme's own accent"], ...accents.map(color => [color, "Accent " + color])].map(([color, label]) =>
    [color, el("button", { type: "button", class: "st-swatch", "aria-label": label, title: label, style: "background:" + (color ?? ownAccent()),
      onclick: () => page.set("accent", color) })]));
  const accentId = "st-label-" + ++labels;
  const languages = segmented("Language", [[null, "Browser"], ["en", "English"], ["pl", "Polski"], ["de", "Deutsch"]],
    () => settings.locale, value => page.set("locale", value));
  const devices = segmented("Device", [["desktop", "Desktop"], ["tablet", "Tablet"], ["phone", "Phone"]],
    () => page.device(), value => page.set("device", value));
  const volume = el("input", { type: "range", min: 0, max: 100, value: 100, "aria-label": "Game audio" });
  const level = el("span");
  const lookValue = panel("look", "Look", "look", {
    draw: () => {
      themes.sync();
      languages.sync();
      devices.sync();
      for (const [color, button] of swatches) {
        button.setAttribute("aria-pressed", String(color === settings.accent));
        if (color === null) button.style.background = ownAccent();
      }
    },
  }, el("div", { class: "st-section st-stack" }, themes.node,
    el("div", {}, el("p", { class: "st-cap", id: accentId }, "Accent"),
      el("div", { class: "st-swatches", role: "group", "aria-labelledby": accentId }, ...swatches.values())),
    languages.node,
    el("div", {}, devices.node, el("p", { class: "st-note" }, "The frame takes that size and session.device reports it.")),
    el("label", { class: "st-field" }, el("span", { class: "st-cap" }, "Game audio ", level), volume)));
  const heard = () => { level.textContent = volume.value + "%"; };
  volume.addEventListener("input", heard);
  heard();

  // Devices: what stellarr.json asks for, and nothing else. A file stands in
  // for each device, for every player of the page, until it is forgotten.
  let gifMode = "on";
  const mic = declared("media.microphoneLevel"), camera = declared("media.cameraTile"), gifs = declared("media.gifs");
  const deviceRows = [];
  /** A device's row: what stands in for it, a file to choose, and `more` beside that. */
  function deviceRow(kind, title, line, real, accept, ...more) {
    const input = el("input", { type: "file", accept, hidden: true, "aria-label": title + " file" });
    const choose = action("file", "Choose a file", { class: "st-act", title: "Without a file the activity gets " + real + ".", onclick: () => input.click() });
    const chosen = el("span", { class: "st-chosen" });
    const forget = el("button", { type: "button", class: "st-icon-btn", "aria-label": "Forget the file", title: "Forget the file",
      onclick: () => page.setFixture(kind, undefined) }, icon("clear"));
    const using = el("p", { class: "st-note st-using" }, chosen, forget);
    input.addEventListener("change", () => {
      const file = input.files?.[0];
      if (file) page.setFixture(kind, file);
      input.value = "";
    });
    deviceRows.push(() => {
      const file = page.fixture(kind);
      chosen.textContent = file ? "Using " + file.name : "No file, so the activity gets " + real + ".";
      forget.hidden = !file;
      choose.say(file ? "Choose another" : "Choose a file");
    });
    return el("div", { class: "st-section" }, el("div", {}, title), el("p", { class: "st-note" }, line),
      el("div", { class: "st-actions" }, choose, ...more), using, input);
  }
  const mute = action("micOff", "Mute", { class: "st-act", "aria-pressed": "false", onclick: () => page.setMuted(!page.muted) });
  deviceRows.push(() => {
    mute.setAttribute("aria-pressed", String(page.muted));
    mute.title = page.muted ? "The activity hears silence. Press to unmute." : "The activity hears silence while this is on.";
  });
  if (mic || camera || gifs) {
    const gifModes = gifs && segmented("GIFs", [["on", "On"], ["declined", "Off for you", "Off for this player"],
      ["unavailable", "Off on instance", "Off on the instance"]], () => gifMode, next => { gifMode = next; gifModes.sync(); }, "st-small-seg");
    const value = panel("devices", "Devices", "devices", { draw: () => { for (const sync of deviceRows) sync(); } },
      mic && deviceRow("microphoneLevel", "Microphone level", "A sound file stands in for your voice.", "your microphone", "audio/*", mute),
      camera && deviceRow("cameraTile", "Camera tile", "A video file stands in for your camera.", "your camera", "video/*"),
      gifs && el("div", { class: "st-section" }, gifModes.node),
      el("p", { class: "st-note st-foot-note" }, "Each part is here because stellarr.json asks for it."));
    const parts = [mic && "mic", camera && "camera", gifs && "GIFs"].filter(Boolean).join(", ");
    value.textContent = parts[0].toUpperCase() + parts.slice(1);
  }

  // Data: this player's save, shared storage, and the release's files kept on this computer.
  const saveSize = el("span", { class: "st-quiet" });
  const saveNote = el("p", { class: "st-note" });
  const saveText = el("pre", { class: "st-pre", tabindex: 0, "aria-label": "Your save", hidden: true });
  let save = null;
  const viewSave = action("eye", "View", { class: "st-act", "aria-expanded": "false" });
  viewSave.addEventListener("click", () => {
    saveText.hidden = !saveText.hidden;
    viewSave.setAttribute("aria-expanded", String(!saveText.hidden));
    viewSave.say(saveText.hidden ? "View" : "Hide");
  });
  const deleteSave = action("trash", "Delete my save", { class: "st-act st-warn" });
  deleteSave.addEventListener("click", async () => {
    const deleted = await page.deleteSave();
    if (deleted !== null) confirmed(deleteSave, deleted ? "Save deleted" : "Could not delete");
    void loadSave();
  });
  let saveFor;
  async function loadSave() {
    saveFor = player();
    try { save = await page.save(); }
    catch (error) { save = { error: error.message }; }
    drawSave();
  }
  function drawSave() {
    // Another player chosen in the header has a save of its own.
    if (saveFor !== player()) {
      void loadSave();
      if (sharedStorage && browsedFor !== player()) void loadStorage();
      return;
    }
    const name = player()?.me?.name;
    saveNote.textContent = "session.progress of " + (name ?? "this player") + ", kept on this computer.";
    if (!save) return;
    if (save.error) {
      saveSize.textContent = "";
      saveText.textContent = save.error;
      return;
    }
    saveSize.textContent = kib(save.bytes) + " of " + kib(save.limit);
    saveText.textContent = save.data === null ? "No save yet." : JSON.stringify(save.data, null, 2);
    viewSave.disabled = deleteSave.disabled = save.data === null;
    if (save.data === null) {
      saveText.hidden = true;
      viewSave.setAttribute("aria-expanded", "false");
      viewSave.say("View");
    }
  }
  const sharedStorage = declared("storage.shared");
  const scopeLines = { instance: el("span"), channel: el("span"), mine: el("span") };
  const channelLine = el("div", { class: "st-line" }, el("span", { class: "st-quiet" }, "This channel"), scopeLines.channel);
  let browsed = null;
  let browsedFor;
  async function loadStorage() {
    browsedFor = player();
    try { browsed = await page.browse(); }
    catch (error) { browsed = { error: error.message }; }
    drawStorage();
    drawBrowse();
  }
  function drawStorage() {
    if (!browsed || browsed.error) {
      for (const line of Object.values(scopeLines)) line.textContent = browsed?.error ? "Not available" : "";
      return;
    }
    scopeLines.instance.textContent = keeps(browsed.instance);
    channelLine.hidden = !browsed.channel;
    if (browsed.channel) scopeLines.channel.textContent = keeps(browsed.channel);
    scopeLines.mine.textContent = keeps(browsed.mine);
  }
  let clear;
  if (sharedStorage) {
    clear = action("trash", "Clear shared data", { class: "st-act st-warn",
      title: "Delete the records, boards and files session.storage keeps for this preview" });
    clear.addEventListener("click", async () => {
      const cleared = await page.clearShared();
      if (cleared !== null) confirmed(clear, cleared ? "Shared data cleared" : "Could not clear");
      void loadStorage();
    });
  }
  const assetModes = config.opaque && segmented("Assets", [["cached", "Cached"], ["cold", "Cold", "Cold every launch"],
    ["slow", "4 MiB/s", "Slow network (4 MiB/s)"]], () => page.assetMode, value => page.setAssetMode(value));
  const dataValue = panel("data", "Data", "data", {
    open: () => {
      void loadSave();
      if (sharedStorage) void loadStorage();
    },
    draw: drawSave,
  },
  el("div", { class: "st-section" }, el("div", { class: "st-line" }, el("strong", {}, "Your save"), saveSize), saveNote,
    el("div", { class: "st-actions" }, viewSave, deleteSave), el("div", { class: "st-pre-gap" }, saveText)),
  sharedStorage && el("div", { class: "st-section" }, el("strong", {}, "Shared storage"),
    el("div", { class: "st-line" }, el("span", { class: "st-quiet" }, "Everyone"), scopeLines.instance), channelLine,
    el("div", { class: "st-line" }, el("span", { class: "st-quiet" }, "Yours"), scopeLines.mine),
    el("div", { class: "st-actions" }, action("folder", "Browse", { class: "st-act", onclick: () => show("browse") }), clear)),
  assetModes && el("div", { class: "st-section" }, assetModes.node,
    el("div", { class: "st-actions" }, action("trash", "Forget files", { class: "st-act st-warn",
      title: "Delete the copies this preview keeps, as signing out of Stellarr does", onclick: () => page.forget() }))));
  dataValue.textContent = ["Save", sharedStorage && "storage", config.opaque && "assets"].filter(Boolean).join(", ");

  // Browse: what each scope of shared storage keeps, read only.
  let scope = "instance";
  const scopes = segmented("Scope", [["instance", "Everyone"], ["channel", "This channel"], ["mine", "Yours"]], () => scope,
    next => { scope = next; scopes.sync(); drawBrowse(); });
  const browseList = el("div");
  if (sharedStorage) panel("browse", "Shared storage", "folder", { parent: "data", open: () => void loadStorage(),
    draw: () => { if (browsedFor !== player()) void loadStorage(); } },
    el("div", { class: "st-section" }, scopes.node), browseList);
  function drawBrowse() {
    if (shown !== "browse") return;
    const channelButton = scopes.node.querySelectorAll("button")[1];
    channelButton.hidden = !browsed?.channel;
    if (!browsed?.channel && scope === "channel") scope = "instance";
    scopes.sync();
    if (!browsed || browsed.error) return void browseList.replaceChildren(el("p", { class: "st-empty" }, browsed?.error ?? "Loading…"));
    const kept = browsed[scope];
    const more = (part, noun) => part.count > part.items.length ? el("p", { class: "st-note st-pad" }, "The first " + part.items.length + " of " + part.count + " " + noun + ".") : null;
    const preview = value => { const text = JSON.stringify(value); return text.length > 160 ? text.slice(0, 159) + "…" : text; };
    browseList.replaceChildren(...[
      el("div", { class: "st-subtitle" }, "Records", el("span", { class: "st-quiet" }, kept.records.count ? countOf(kept.records.count, "record", "records") + ", " + kib(kept.records.bytes) : "None")),
      ...kept.records.items.map(record => el("div", { class: "st-item" },
        el("div", { class: "st-line" }, el("code", { class: "st-key" }, record.key), el("span", { class: "st-quiet st-small" }, kib(record.bytes))),
        el("p", { class: "st-note" }, "Revision " + record.revision + ", by " + record.author.name),
        el("code", { class: "st-value-text" }, preview(record.value)))),
      more(kept.records, "records"),
      el("div", { class: "st-subtitle" }, "Boards", el("span", { class: "st-quiet" }, kept.boards.count ? countOf(kept.boards.count, "board", "boards") : "None")),
      ...kept.boards.items.map(board => el("div", { class: "st-item" },
        el("div", { class: "st-line" }, el("code", { class: "st-key" }, board.name), el("span", { class: "st-quiet st-small" }, countOf(board.entries, "entry", "entries"))),
        ...board.top.map((entry, index) => el("div", { class: "st-line st-small" }, el("span", {}, (index + 1) + ". " + entry.person.name), el("span", {}, String(entry.score)))))),
      kept.boards.count && el("p", { class: "st-note st-pad" }, "Highest scores first."),
      el("div", { class: "st-subtitle" }, "Files", el("span", { class: "st-quiet" }, kept.files.count ? countOf(kept.files.count, "file", "files") + ", " + kib(kept.files.bytes) : "None")),
      ...kept.files.items.map(file => el("div", { class: "st-item" },
        el("div", { class: "st-line" }, el("span", { class: "st-key" }, file.name), el("span", { class: "st-quiet st-small" }, kib(file.size))),
        el("p", { class: "st-note" }, file.type + ", by " + file.author.name))),
      more(kept.files, "files")].filter(Boolean));
  }

  // Preferences: where the pill sits, which host the frame meets, and hiding the tools.
  const places = new Map(Object.entries(corners).map(([corner, name]) =>
    [corner, el("button", { type: "button", "aria-pressed": "false", onclick: () => place(corner) }, name)]));
  const versions = segmented("Host features as of SDK", hostVersions.map(version => [version, version]),
    () => settings.features, value => page.set("features", value));
  const watching = toggle("Reload when files change", "stellarr dev watches the folder. The room keeps its state.",
    () => settings.watch, value => page.set("watch", value));
  const where = panel("prefs", "Preferences", "prefs", { draw: () => { versions.sync(); watching.sync(); } },
    el("div", { class: "st-section" }, el("p", { class: "st-cap", id: "st-place" }, "Place"),
      el("div", { class: "st-corners", role: "group", "aria-labelledby": "st-place" }, ...places.values()),
      el("p", { class: "st-note" }, "Or drag the pill. It settles in the nearest corner.")),
    watching.node,
    el("div", { class: "st-section" }, versions.node,
      el("p", { class: "st-note" }, "An older Stellarr lacks storage.mine, records.watch and more. " +
        "The frame sees what that version offered, and loads again when you change it.")),
    el("div", { class: "st-section" }, action("eyeOff", "Hide until reload", { class: "st-act st-wide", onclick: hide })));
  // The root lists the panels in a fixed order; a panel left unbuilt is skipped.
  for (const name of ["activity", "issues", "players", "room", "network", "look", "devices", "data", "prefs"]) {
    const row = panels.get(name)?.row;
    if (row) rows.append(row);
  }

  function place(corner, keep = true) {
    tools.dataset.corner = corner;
    for (const [key, button] of places) button.setAttribute("aria-pressed", String(key === corner));
    where.textContent = corners[corner];
    if (keep) keepSetting(storage, config.id, "corner", corner);
  }
  place(readSetting(storage, config.id, "corner", "bl", value => Object.hasOwn(corners, value)), false);

  function open() {
    show("root", false);
    menu.hidden = false;
    pill.setAttribute("aria-expanded", "true");
    draw();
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
    for (const [key, target] of targets) target.classList.toggle("st-near", key === near);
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

  /** One button for each player of the page, when it has more than one. */
  function drawChooser() {
    const players = page.players();
    const signature = JSON.stringify(players.map(item => [page.nameOf(item), item === player()]));
    if (signature === chooserDrawn) return;
    chooserDrawn = signature;
    chooserBar.hidden = players.length < 2;
    chooser.replaceChildren(...players.map(item => el("button", { type: "button", "aria-pressed": String(item === player()),
      title: "Use the tools as " + page.nameOf(item), onclick: () => page.select(item) }, shortName(page.nameOf(item)))));
  }

  /** Brings the pill, the root list and the open panel up to date. */
  function draw() {
    const count = page.issues.reduce((sum, item) => sum + item.count, 0);
    issueChip.hidden = !count;
    issueChip.textContent = countOf(count, "issue", "issues");
    const net = networkLabel(page.network);
    netChip.hidden = !net;
    netChip.textContent = net;
    pill.classList.toggle("st-chips", Boolean(count || net));
    pill.setAttribute("aria-label", ["Stellarr tools", count && countOf(count, "issue", "issues"), net].filter(Boolean).join(", "));
    const view = room();
    mode.textContent = player()?.launchMode === "voice" ? "Voice room" : player()?.launchMode === "personal" ? "Personal" : "";
    const me = view?.me;
    if (me?.name) {
      const seat = view.seats.indexOf(me.id);
      const role = [view.host === me.id && "host", seat >= 0 ? "seat " + (seat + 1) + (config.seats ? " of " + config.seats : "") : "watching"];
      who.textContent = "You are " + me.name + ": " + role.filter(Boolean).join(", ");
    }
    who.hidden = !me?.name;
    drawChooser();
    const full = page.fullscreen;
    screen.replaceChildren(icon(full ? "collapse" : "expand"));
    screen.setAttribute("aria-label", full ? "Exit full screen" : "Full screen");
    screen.title = full ? "Exit full screen" : "Full screen, with the dock the web client shows there";
    issuesValue.textContent = count ? String(count) : "None";
    issuesValue.classList.toggle("st-red-text", count > 0);
    if (view?.open) {
      const playing = view.seats.length, watching = view.participants.length - playing;
      playersValue.textContent = playing + " playing" + (watching ? ", " + watching + " watching" : "");
      roomValue.textContent = "Revision " + Math.max(0, view.revision);
    } else playersValue.textContent = roomValue.textContent = "";
    networkValue.textContent = net || "Normal";
    networkValue.classList.toggle("st-amber-text", Boolean(net));
    delays.sync();
    offline.sync();
    loss.sync();
    lookValue.textContent = [{ dark: "Dark", light: "Light", system: "System" }[settings.theme], page.locale(), page.device()].join(", ");
    if (!menu.hidden && shown !== "root") panels.get(shown)?.draw?.();
  }
  let queued = false;
  function refresh() {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => { queued = false; draw(); });
  }

  // The dock in full screen, as the web client draws it: it comes up when the
  // pointer reaches the bottom edge and for a moment on the way in, and drops
  // when the pointer leaves it. An activity that holds the edge leaves a handle.
  const dock = page.dock;
  let overDock = false;
  const wake = el("div", { class: "st-wake", "aria-hidden": "true", hidden: true,
    onpointerenter: () => dock.show(), onpointermove: () => dock.show(), onpointerleave: () => dock.dropSoon() });
  const grip = el("button", { type: "button", class: "st-grip", "aria-label": "Show the dock", title: "Show the dock", hidden: true,
    onclick: () => dock.show() }, icon("caretUp"));
  const dockBar = el("div", { class: "st-dock", role: "group", "aria-label": "Activity dock", hidden: true,
    onpointerenter: () => { overDock = true; dock.show(); },
    onpointerleave: () => { overDock = false; dock.dropSoon(); },
    onfocusin: () => dock.show(),
    onfocusout: event => { if (!dockBar.contains(event.relatedTarget)) dock.dropSoon(); } },
  el("button", { type: "button", class: "st-dock-btn", "aria-label": "Reload activity", title: "Reload activity", onclick: () => page.reload() }, icon("reload")),
  el("span", { class: "st-dock-sep", "aria-hidden": "true" }),
  el("button", { type: "button", class: "st-dock-btn", "aria-label": "Exit full screen", title: "Exit full screen", onclick: () => page.toggleFullscreen() },
    icon("collapse")));
  // The frame hears how much of the page's bottom the dock takes when it shows.
  new ResizeObserver(() => { if (dockBar.offsetHeight) dock.setHeight(dockBar.offsetHeight + 14); }).observe(dockBar);
  // A click in the frame takes the focus from the page, and lets the dock drop.
  window.addEventListener("blur", () => { if (page.fullscreen) dock.dropSoon(); });

  document.body.append(shield, wake, grip, dockBar, tools);
  draw();

  return {
    volume,
    gifMode: () => gifMode,
    refresh,
    /** The devices the activity runs, each with its stop, and whose they are when the page has more than one player. */
    devices(running) {
      live.replaceChildren(...running.map(({ kind, who, stop }) => {
        const [text, label] = kind === "cameraTile" ? ["Camera on", "Stop camera"] : ["Mic on", "Stop microphone"];
        const whose = who ? " for " + who : "";
        return el("span", { class: "st-device" }, el("span", {}, text + (who ? " · " + shortName(who) : "")),
          el("button", { type: "button", "aria-label": label + whose, title: label + whose, onclick: stop }, icon("clear")));
      }));
    },
    /** Draws the dock as `state` says. */
    drawDock(state) {
      wake.hidden = !state.fullscreen || state.held;
      grip.hidden = !(state.held && !state.visible);
      dockBar.hidden = !state.fullscreen;
      if (state.visible) document.documentElement.dataset.dock = "shown";
      else delete document.documentElement.dataset.dock;
      if (!state.fullscreen) overDock = false;
    },
    /** Whether the player is on the dock: the pointer over it, or the focus in it. */
    dockInUse: () => overDock || dockBar.contains(document.activeElement),
  };
}
