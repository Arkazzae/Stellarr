import assert from "node:assert/strict";
import test from "node:test";
import { addIssue, asOfVersion, callName, createDock, createRoomWatch, devIssueOf, dockTimes, fitScale, hostFlags, hostVersions, issueLimit,
  jsonBytes, keepSetting, readSetting, themeFor, thrownWhere } from "../host/simulator.js";

test("settings are kept for each activity as JSON, and a value that is not valid is not used", () => {
  const map = new Map();
  const storage = { getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, String(value)) };
  assert.equal(readSetting(storage, "tile-race", "locale", null), null);
  keepSetting(storage, "tile-race", "locale", "pl");
  assert.equal(map.get("stellarr.preview.locale.tile-race"), '"pl"');
  assert.equal(readSetting(storage, "tile-race", "locale", null), "pl");
  assert.equal(readSetting(storage, "other", "locale", null), null);
  keepSetting(storage, "tile-race", "accent", null);
  assert.equal(readSetting(storage, "tile-race", "accent", "#000000"), null, "a kept null is a choice");
  assert.equal(readSetting(storage, "tile-race", "locale", "en", value => value === "en"), "en");
});

test("the theme the frame hears mirrors the one connect() falls back to, with the accent chosen", () => {
  assert.deepEqual(themeFor("dark"), { mode: "dark", colors: { background: "#17191d", surface: "#24272d", text: "#f2f3f5",
    muted: "#b1b7c2", accent: "#90b8ff", border: "#474c55" } });
  assert.deepEqual(themeFor("light"), { mode: "light", colors: { background: "#ffffff", surface: "#f4f5f7", text: "#20242a",
    muted: "#596371", accent: "#285baf", border: "#c8ced6" } });
  assert.equal(themeFor("light", "#2fae74").colors.accent, "#2fae74");
  assert.equal(themeFor("dark", null).colors.accent, "#90b8ff");
});

test("an older host leaves out the flags it did not send", () => {
  const answer = () => ({ me: {}, assets: true, storage: true, storageFiles: true, storageMine: true, storageWatch: true, devIssues: true,
    shell: { dock: "hidden", keyboard: "free" } });
  assert.deepEqual(asOfVersion(answer(), "0.6.4"), answer());
  assert.deepEqual(asOfVersion(answer(), "0.6.3"), { ...answer(), shell: { dock: "hidden" } });
  assert.deepEqual(asOfVersion({ me: {} }, "0.6.3"), { me: {} }, "an answer without a shell stays as it is");
  assert.deepEqual(Object.keys(asOfVersion(answer(), "0.6.2")), ["me", "assets", "storage", "storageFiles", "storageMine", "storageWatch", "shell"]);
  assert.deepEqual(Object.keys(asOfVersion(answer(), "0.6.1")), ["me", "assets", "storage", "storageFiles", "shell"]);
  assert.deepEqual(Object.keys(asOfVersion(answer(), "0.6.0")), ["me", "assets", "shell"]);
  assert.equal(hostVersions[0], "0.6.4");
  for (const since of Object.values(hostFlags)) assert.ok(hostVersions.includes(since));
});

test("a device's frame shrinks to fit the window and is never grown", () => {
  const phone = { width: 390, height: 844 };
  assert.equal(fitScale({ width: 1920, height: 1080 }, phone), 1);
  assert.equal(fitScale({ width: 1280, height: 600 }, phone), (600 - 32) / 844);
  assert.equal(fitScale({ width: 300, height: 2000 }, phone), (300 - 32) / 390);
  assert.equal(fitScale({ width: 0, height: 0 }, phone), 0.1);
});

test("a repeated issue folds into one, moves to the top and counts; the list keeps the newest", () => {
  const items = [];
  const refusal = (message, time) => ({ kind: "refused", op: "write", status: 403, code: "not-host", message, where: "session.state.set", time });
  addIssue(items, refusal("Only the host can write.", 1));
  addIssue(items, refusal("Something else.", 2));
  addIssue(items, refusal("Only the host can write.", 3));
  assert.equal(items.length, 2);
  assert.equal(items[0].message, "Only the host can write.");
  assert.equal(items[0].count, 2);
  assert.equal(items[0].time, 3);
  assert.equal(items[1].count, 1);
  for (let i = 0; i < issueLimit + 20; i++) addIssue(items, refusal("Issue " + i, 10 + i));
  assert.equal(items.length, issueLimit);
  assert.equal(items[0].message, "Issue " + (issueLimit + 19));
  assert.ok(!items.some(item => item.message === "Only the host can write."), "the oldest went");
});

test("a call is named as the activity's code calls it", () => {
  assert.equal(callName({ op: "write" }), "session.state.set");
  assert.equal(callName({ op: "send" }), "session.send");
  assert.equal(callName({ op: "transfer" }), "session.host.transfer");
  assert.equal(callName({ op: "storage", call: "recordSet" }), "session.storage.records.set");
  assert.equal(callName({ op: "storage", scope: "channel", call: "boardSave" }), "session.storage.channel.board().save");
  assert.equal(callName({ op: "storage", scope: "mine", call: "fileDelete" }), "session.storage.mine.files.delete");
  assert.equal(callName({ op: "something new" }), "something new");
  assert.equal(jsonBytes({ a: "ż" }), 10);
  assert.equal(jsonBytes(undefined), 0);
});

test("the room watch follows the answers it is shown, and counts your writes and messages for a second", () => {
  let time = 1000;
  const watch = createRoomWatch(() => time);
  const people = connected => [{ id: "a1", connected: true }, { id: "b2", connected }];
  watch.observe({ op: "open" }, { sessionId: "s", authority: "host", limits: { writesPerSecond: 32 }, me: { id: "a1" }, version: 2, epoch: 1,
    host: "a1", seats: ["a1", "b2"], participants: people(true), assignment: { hand: [1] }, changes: [{ revision: 4, state: { score: 1 } }] });
  assert.equal(watch.room.revision, 4);
  assert.deepEqual(watch.room.state, { score: 1 });
  assert.deepEqual(watch.room.assignment, { hand: [1] });
  assert.equal(watch.canHandOver("b2"), true);
  // An older view does not undo a newer one.
  watch.observe({ op: "read" }, { version: 1, epoch: 0, host: "b2", seats: [], participants: [] });
  assert.equal(watch.room.host, "a1");
  // Away since the first view that shows it.
  watch.observe({ op: "read" }, { version: 3, epoch: 1, host: "a1", seats: ["a1", "b2"], participants: people(false), changes: [] });
  assert.equal(watch.room.away.get("b2"), 1000);
  assert.equal(watch.canHandOver("b2"), false, "not to somebody away");
  time = 1500;
  watch.observe({ op: "read" }, { version: 4, epoch: 1, host: "a1", seats: ["a1", "b2"], participants: people(false) });
  assert.equal(watch.room.away.get("b2"), 1000);
  watch.observe({ op: "read" }, { version: 5, epoch: 1, host: "a1", seats: ["a1", "b2"], participants: people(true) });
  assert.equal(watch.room.away.has("b2"), false);

  watch.observe({ op: "write" }, { revision: 5, changes: [{ revision: 5, state: { score: 2 } }] });
  watch.observe({ op: "write" }, { conflict: true, changes: [] });
  watch.observe({ op: "send" }, { accepted: true });
  watch.observe({ op: "send" }, { accepted: true });
  assert.deepEqual(watch.rates(), { writes: 1, sends: 2 });
  assert.deepEqual(watch.room.state, { score: 2 });
  time = 2600;
  assert.deepEqual(watch.rates(), { writes: 0, sends: 0 }, "a second later");
  // A new open starts over.
  watch.observe({ op: "open" }, { me: { id: "a1" }, authority: "shared", version: 0, participants: [], seats: [], changes: [{ revision: 0, state: null }] });
  assert.equal(watch.room.revision, 0);
  assert.equal(watch.canHandOver("b2"), false);
});

test("an error the frame reports is checked and clipped, and named by its file in the release", () => {
  assert.equal(devIssueOf(null), null);
  assert.equal(devIssueOf({ kind: "warning", message: "x" }), null);
  assert.equal(devIssueOf({ kind: "error" }), null);
  assert.deepEqual(devIssueOf({ kind: "error", message: "TypeError: x is undefined", source: "http://127.0.0.1:4174/_activity/k1/app.js",
    line: 12, column: 5, stack: "at go (app.js:12:5)" }), { kind: "error", message: "TypeError: x is undefined",
    source: "http://127.0.0.1:4174/_activity/k1/app.js", line: 12, column: 5, stack: "at go (app.js:12:5)" });
  const long = devIssueOf({ kind: "rejection", message: "m".repeat(900), source: 4, line: -1, column: 1.5, stack: "s".repeat(5000) });
  assert.equal(long.message.length, 512);
  assert.equal(long.stack.length, 2048);
  assert.equal(long.source, undefined);
  assert.equal(long.line, undefined);
  assert.equal(long.column, undefined);
  assert.equal(devIssueOf({ kind: "error", message: "" }).message, "Error");

  assert.equal(thrownWhere({ kind: "error", source: "http://127.0.0.1:4174/_activity/k1/js/app.js", line: 12, column: 5 }),
    "Uncaught error in js/app.js:12:5");
  assert.equal(thrownWhere({ kind: "rejection" }), "Unhandled rejection");
  assert.equal(thrownWhere({ kind: "error", source: "https://game.example/app.js", line: 3 }), "Uncaught error in app.js:3");
  assert.equal(thrownWhere({ kind: "error", source: "not a url" }), "Uncaught error in not a url");
});

test("the dock comes up on the way into full screen, drops after a moment, and a held edge keeps it down", () => {
  let time = 0, inUse = false, touch = false;
  const timers = new Map();
  let next = 0;
  const told = [];
  const dock = createDock({ touch: () => touch, inUse: () => inUse, onChange: state => told.push(state), now: () => time,
    setTimer: (run, ms) => { timers.set(++next, { run, at: time + ms }); return next; }, clearTimer: id => timers.delete(id) });
  const pass = ms => {
    time += ms;
    for (const [id, timer] of [...timers]) if (timer.at <= time) { timers.delete(id); timer.run(); }
  };
  assert.deepEqual(dock.state, { fullscreen: false, visible: false, held: false, height: 0 });
  dock.setHeight(58);
  assert.equal(told.length, 0, "nothing changes outside full screen");

  dock.setFullscreen(true);
  assert.deepEqual(told.at(-1), { fullscreen: true, visible: true, held: false, height: 58 });
  pass(dockTimes.peek);
  assert.deepEqual(told.at(-1), { fullscreen: true, visible: false, held: false, height: 0 });

  // A peek shows it, and another within the gap does not.
  dock.request("a", "peek");
  assert.equal(dock.state.visible, true);
  pass(dockTimes.peek);
  dock.request("a", "peek");
  assert.equal(dock.state.visible, false);
  pass(dockTimes.peekGap);
  dock.request("a", "peek");
  assert.equal(dock.state.visible, true);

  // A hold takes it down at once, unless the player is on it.
  inUse = true;
  dock.request("a", "hold");
  assert.deepEqual(dock.state, { fullscreen: true, visible: true, held: true, height: 58 });
  inUse = false;
  dock.dropSoon();
  pass(dockTimes.linger);
  assert.deepEqual(dock.state, { fullscreen: true, visible: false, held: true, height: 0 });
  // Any frame's hold counts until each lets go; a frame that connects again lets go.
  dock.request("b", "hold");
  dock.request("a", "release");
  assert.equal(dock.state.held, true);
  dock.request("b", "reset");
  assert.equal(dock.state.held, false);

  // On a touch screen the dock stays up unless held.
  touch = true;
  dock.setFullscreen(false);
  dock.setFullscreen(true);
  pass(dockTimes.peek);
  assert.equal(dock.state.visible, true);
  dock.request("a", "hold");
  assert.equal(dock.state.visible, false);
  dock.setFullscreen(false);
  assert.deepEqual(told.at(-1), { fullscreen: false, visible: false, held: false, height: 0 });
  // The frames hear a state only when it changed.
  for (let i = 1; i < told.length; i++) assert.notDeepEqual(told[i], told[i - 1]);
});
