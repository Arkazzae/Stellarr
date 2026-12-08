// The simulator's tools: a pill in a corner over the activity, which opens a
// menu of panels. The menu is drawn once at startup and stays hidden until the
// pill is pressed, so the media host finds its controls from the start.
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
const kib = bytes => bytes < 1024 ? bytes + " B" : (bytes / 1024).toFixed(bytes < 10240 ? 1 : 0) + " KiB";
const clock = time => new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false });
const countOf = (n, one, many) => n + " " + (n === 1 ? one : many);
/** What the pill says of the network, or nothing when it is as usual. */
export const networkLabel = ({ delay, offline }) => offline ? "Offline" : delay >= 1000 ? delay / 1000 + " s" : delay ? delay + " ms" : "";

/**
 * Draws the tools for the activity `config` describes (`/_stellarr/config`).
 * `storage` keeps the pill's corner. `page` is the simulator page: its
 * settings, network, issues and players, and what it does when asked.
 *
 * Returns the Game audio slider and the element for the media host's device
 * controls, `gifMode()` for the offline GIFs, `devices()`, which tells the
 * tools what runs, and `refresh()`, which draws what changed.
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
  const rows = el("div", { class: "st-rows" });
  const root = el("section", { class: "st-panel" },
    el("div", { class: "st-head" }, el("div", { class: "st-name" }, mark(), el("strong", {}, config.name), mode), who),
    rows,
    el("div", { class: "st-foot" },
      action("reload", "Reload activity", { class: "st-act st-big", onclick: () => page.reload() }),
      el("a", { class: "st-act st-big", href: "/", target: "_blank", rel: "noopener" }, icon("addPerson"), el("span", {}, "New player"))));
  menu.append(root);

  const panels = new Map();
  let shown = "root";
  /**
   * Adds a panel and its row in the root list; `draw` brings the panel up to
   * date while it is open, and `extra` stands at the end of its header.
   * Returns the row's value.
   */
  function panel(name, title, iconName, { draw, extra } = {}, ...body) {
    const back = el("button", { type: "button", class: "st-back", "aria-label": "Back", onclick: () => show("root") }, icon("back"));
    const section = el("section", { class: "st-panel", "aria-label": title, hidden: true },
      el("div", { class: "st-subhead" }, back, el("strong", {}, title), extra), ...body);
    const value = el("span", { class: "st-value" });
    const row = el("button", { type: "button", class: "st-row", onclick: () => show(name) },
      icon(iconName), el("span", {}, title), value, icon("forward", "st-i st-chevron"));
    menu.append(section);
    panels.set(name, { section, row, back, draw });
    return value;
  }
  function show(name, focus = true) {
    const from = shown;
    shown = name;
    root.hidden = name !== "root";
    for (const [key, { section }] of panels) section.hidden = key !== name;
    panels.get(name)?.draw?.();
    if (!focus) return;
    if (name !== "root") panels.get(name).back.focus();
    else (panels.get(from)?.row ?? rows.querySelector("button"))?.focus();
  }
  const player = () => page.player();
  const room = () => player()?.room;

  // Issues: what the room refused.
  const issueList = el("div");
  const issuesValue = panel("issues", "Issues", "alert", {
    draw: () => {
      issueList.replaceChildren(...(page.issues.length ? page.issues.map(item => el("div", { class: "st-issue" }, icon("alert", "st-i st-red-text"),
        el("div", { class: "st-grow" },
          el("div", { class: "st-issue-head" }, el("span", { class: "st-issue-title" }, item.message || "Refused"),
            item.count > 1 && el("span", { class: "st-count" }, "×" + item.count), el("span", { class: "st-quiet st-small" }, clock(item.time))),
          el("p", { class: "st-note" }, item.where))))
        : [el("p", { class: "st-empty" }, "Nothing so far.")]));
    },
    extra: action("clear", "Clear", { class: "st-act st-small-act st-end", onclick: () => page.clearIssues() }),
  }, issueList);

  // Players: who is in the room, as the frame last read it.
  const playerList = el("div");
  let playersDrawn = "";
  const playersValue = panel("players", "Players", "players", {
    draw: () => {
      const view = room();
      if (!view) return;
      const now = Date.now();
      const away = id => view.away.has(id) ? Math.round((now - view.away.get(id)) / 1000) : null;
      const signature = JSON.stringify([view.participants, view.host, view.seats, view.me?.id, view.authority, view.epoch,
        view.participants.map(person => away(person.id))]);
      if (signature === playersDrawn) return;
      playersDrawn = signature;
      playerList.replaceChildren(...view.participants.map(person => {
        const you = person.id === view.me?.id;
        const seat = view.seats.indexOf(person.id);
        const gone = away(person.id);
        const role = [person.id === view.host && "host", seat >= 0 ? "seat " + (seat + 1) : "watching", you && "this tab",
          !person.connected && "away" + (gone === null ? "" : " for " + gone + " s")].filter(Boolean).join(", ");
        const name = person.name ?? person.id.slice(0, 4);
        return el("div", { class: "st-person" },
          el("span", { class: "st-avatar", "aria-hidden": "true" }, name.replace(/^Player /, "").slice(0, 2).toUpperCase()),
          el("div", { class: "st-grow" }, el("div", {}, name + (you ? " (you)" : "")), el("p", { class: "st-note" }, role[0].toUpperCase() + role.slice(1))),
          player()?.canHandOver(person.id) && action("crown", "Make host", { class: "st-act st-small-act", onclick: () => page.transfer(person.id) }));
      }));
    },
  }, playerList, el("div", { class: "st-actions st-pad" },
    el("a", { class: "st-act st-grow", href: "/", target: "_blank", rel: "noopener" }, icon("tab"), el("span", {}, "New tab"))));

  // Room: what the room holds, from the answers the page relays.
  const revision = el("div", { class: "st-stat" }), hostName = el("div", { class: "st-stat" }), seated = el("div", { class: "st-stat" });
  const meters = { state: meter("State"), writes: meter("Your writes"), sends: meter("Your messages"), assignment: meter("Your assignment") };
  const stateText = el("pre", { class: "st-pre", tabindex: 0, "aria-label": "Room state" });
  let stateShown = -2;
  const copyState = action("copy", "Copy state", { class: "st-act st-grow",
    onclick: async () => {
      try { await navigator.clipboard.writeText(JSON.stringify(room()?.state ?? null, null, 2)); confirmed(copyState, "Copied"); }
      catch { confirmed(copyState, "Could not copy"); }
    } });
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
  el("div", { class: "st-actions st-pad" }, copyState));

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

  // Devices: what stellarr.json asks for, and nothing else.
  const controls = el("div", { class: "st-controls" });
  let gifMode = "on";
  const mic = declared("media.microphoneLevel"), camera = declared("media.cameraTile"), gifs = declared("media.gifs");
  if (mic || camera || gifs) {
    const gifModes = gifs && segmented("GIFs", [["on", "On"], ["declined", "Off for you", "Off for this player"],
      ["unavailable", "Off on instance", "Off on the instance"]], () => gifMode, next => { gifMode = next; gifModes.sync(); }, "st-small-seg");
    const value = panel("devices", "Devices", "devices", {},
      (mic || camera) && el("div", { class: "st-section" }, controls),
      gifs && el("div", { class: "st-section" }, gifModes.node),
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
        const cleared = await page.clearShared();
        if (cleared !== null) confirmed(clear, cleared ? "Shared data cleared" : "Could not clear");
      });
    }
    const assetModes = config.opaque && segmented("Assets", [["cached", "Cached"], ["cold", "Cold", "Cold every launch"],
      ["slow", "4 MiB/s", "Slow network (4 MiB/s)"]], () => page.assetMode, value => page.setAssetMode(value));
    const value = panel("data", "Data", "data", {},
      clear && el("div", { class: "st-section" }, el("strong", {}, "Shared storage"),
        el("p", { class: "st-note" }, "Records, boards and files that session.storage keeps for this preview, in every scope."),
        el("div", { class: "st-actions" }, clear)),
      assetModes && el("div", { class: "st-section" }, assetModes.node,
        el("div", { class: "st-actions" }, action("trash", "Forget files", { class: "st-act st-warn",
          title: "Delete the copies this preview keeps, as signing out of Stellarr does", onclick: () => page.forget() }))));
    value.textContent = [clear && "Storage", config.opaque && "assets"].filter(Boolean).join(", ").replace(/^a/, "A");
  }

  // Preferences: where the pill sits, which host the frame meets, and hiding the tools.
  const places = new Map(Object.entries(corners).map(([corner, name]) =>
    [corner, el("button", { type: "button", "aria-pressed": "false", onclick: () => place(corner) }, name)]));
  const versions = segmented("Host features as of SDK", hostVersions.map(version => [version, version]),
    () => settings.features, value => page.set("features", value));
  const where = panel("prefs", "Preferences", "prefs", { draw: () => versions.sync() },
    el("div", { class: "st-section" }, el("p", { class: "st-cap", id: "st-place" }, "Place"),
      el("div", { class: "st-corners", role: "group", "aria-labelledby": "st-place" }, ...places.values()),
      el("p", { class: "st-note" }, "Or drag the pill. It settles in the nearest corner.")),
    el("div", { class: "st-section" }, versions.node,
      el("p", { class: "st-note" }, "An older Stellarr lacks storage.mine, records.watch and more. " +
        "The frame sees what that version offered, and loads again when you change it.")),
    el("div", { class: "st-section" }, action("eyeOff", "Hide until reload", { class: "st-act st-wide", onclick: hide })));
  // The root lists the panels in a fixed order; a panel left unbuilt is skipped.
  for (const name of ["issues", "players", "room", "network", "look", "devices", "data", "prefs"]) {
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

  document.body.append(shield, tools);
  draw();

  return {
    volume,
    controls,
    gifMode: () => gifMode,
    refresh,
    /** The devices the activity runs, each with its stop. */
    devices(running) {
      live.replaceChildren(...running.map(({ kind, stop }) => {
        const [text, label] = kind === "cameraTile" ? ["Camera on", "Stop camera"] : ["Mic on", "Stop microphone"];
        return el("span", { class: "st-device" }, el("span", {}, text),
          el("button", { type: "button", "aria-label": label, title: label, onclick: stop }, icon("clear")));
      }));
    },
  };
}
