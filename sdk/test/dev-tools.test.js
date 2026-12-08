import assert from "node:assert/strict";
import test from "node:test";
import { corners, keepCorner, nearestCorner, storedCorner } from "../host/dev-tools.js";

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
  assert.equal(storedCorner(storage, "tile-race"), "bl", "bottom left at first");
  keepCorner(storage, "tile-race", "tr");
  assert.equal(storedCorner(storage, "tile-race"), "tr");
  assert.equal(storedCorner(storage, "other"), "bl");
  map.set("stellarr.preview.corner.other", "middle");
  assert.equal(storedCorner(storage, "other"), "bl");
  const denied = { getItem() { throw new Error("denied"); }, setItem() { throw new Error("denied"); } };
  assert.doesNotThrow(() => keepCorner(denied, "tile-race", "tl"));
  assert.equal(storedCorner(denied, "tile-race"), "bl");
  assert.equal(storedCorner(undefined, "tile-race"), "bl");
});
