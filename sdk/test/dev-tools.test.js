import assert from "node:assert/strict";
import test from "node:test";
import { corners, nearestCorner, networkLabel } from "../host/dev-tools.js";
import { keepSetting, readSetting } from "../host/simulator.js";

test("a dropped pill settles in the nearest corner, and never at the bottom centre", () => {
  const size = { width: 1280, height: 800 };
  assert.equal(nearestCorner({ x: 40, y: 760 }, size), "bl");
  assert.equal(nearestCorner({ x: 1240, y: 760 }, size), "br");
  assert.equal(nearestCorner({ x: 40, y: 40 }, size), "tl");
  assert.equal(nearestCorner({ x: 900, y: 300 }, size), "tr");
  // Over the dock it goes to a bottom corner.
  for (const x of [600, 639, 640, 641, 700]) assert.match(nearestCorner({ x, y: 780 }, size), /^b[lr]$/);
  for (const x of [0, 320, 960, 1280]) for (const y of [0, 400, 800]) assert.ok(Object.hasOwn(corners, nearestCorner({ x, y }, size)));
});

test("the pill's corner is kept for each activity", () => {
  const map = new Map();
  const storage = { getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, String(value)) };
  const corner = (store, id) => readSetting(store, id, "corner", "bl", value => Object.hasOwn(corners, value));
  assert.equal(corner(storage, "tile-race"), "bl", "bottom left at first");
  keepSetting(storage, "tile-race", "corner", "tr");
  assert.equal(corner(storage, "tile-race"), "tr");
  assert.equal(corner(storage, "other"), "bl");
  map.set("stellarr.preview.corner.other", JSON.stringify("middle"));
  assert.equal(corner(storage, "other"), "bl");
  map.set("stellarr.preview.corner.other", "{not json");
  assert.equal(corner(storage, "other"), "bl");
  const denied = { getItem() { throw new Error("denied"); }, setItem() { throw new Error("denied"); } };
  assert.doesNotThrow(() => keepSetting(denied, "tile-race", "corner", "tl"));
  assert.equal(corner(denied, "tile-race"), "bl");
  assert.equal(corner(undefined, "tile-race"), "bl");
});

test("the pill names the network only when it is not as usual", () => {
  assert.equal(networkLabel({ delay: 0, offline: false }), "");
  assert.equal(networkLabel({ delay: 300, offline: false }), "300 ms");
  assert.equal(networkLabel({ delay: 1000, offline: false }), "1 s");
  assert.equal(networkLabel({ delay: 1000, offline: true }), "Offline");
});
