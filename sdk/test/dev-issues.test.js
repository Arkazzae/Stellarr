import assert from "node:assert/strict";
import test from "node:test";
import { createRoom } from "../dev/room.js";

// The frame's window in a browser; here an EventTarget the SDK listens on from
// the moment it loads. Each test loads its own copy of client.js.
globalThis.ErrorEvent ??= class ErrorEvent extends Event {
  constructor(type, init = {}) {
    super(type);
    Object.assign(this, { message: "", filename: "", lineno: 0, colno: 0, error: null }, init);
  }
};

async function loadClient(name) {
  const target = new EventTarget();
  globalThis.addEventListener = target.addEventListener.bind(target);
  globalThis.removeEventListener = target.removeEventListener.bind(target);
  const { connect } = await import("../client.js?" + name);
  return { target, connect };
}

/** A page around one frame: the room answers, and `issues` holds what the frame reported. */
function host(t, { devIssues }) {
  const room = createRoom();
  const ports = new Set();
  const issues = [];
  const previous = globalThis.window;
  const page = new EventTarget();
  globalThis.window = page;
  page.parent = { postMessage(kind, _, [port]) {
    ports.add(port);
    if (kind !== "stellarr:dev-connect:v1") return;
    port.onmessage = ({ data: { id, input } }) => {
      if (input.op === "devIssue") {
        issues.push(input);
        return port.postMessage({ id, value: {} });
      }
      try {
        const value = room({ id: "alice", name: "Alice" }, input);
        if (input.op === "open" && devIssues) value.devIssues = true;
        port.postMessage({ id, value });
      } catch (error) { port.postMessage({ id, error: error.message, status: error.status ?? 0 }); }
    };
  } };
  t.after(() => {
    for (const port of ports) port.close();
    if (previous) globalThis.window = previous;
    else delete globalThis.window;
  });
  return { issues };
}

const settle = () => new Promise(resolve => setTimeout(resolve, 30));
const thrown = init => new ErrorEvent("error", init);
function rejected(reason) {
  const event = new Event("unhandledrejection");
  event.reason = reason;
  return event;
}

test("errors the activity throws reach a host that shows them, kept from before connect", async t => {
  const { target, connect } = await loadClient("shown");
  const { issues } = host(t, { devIssues: true });
  // Before connect: kept.
  target.dispatchEvent(thrown({ message: "Uncaught TypeError: x is not a function", filename: "http://127.0.0.1:4174/_activity/k/app.js",
    lineno: 12, colno: 5, error: new TypeError("x is not a function") }));
  target.dispatchEvent(rejected("no room"));
  // Something that is not a script error is not an issue.
  target.dispatchEvent(new Event("error"));
  const session = await connect();
  await settle();
  assert.equal(issues.length, 2);
  const [error, rejection] = issues;
  assert.equal(error.op, "devIssue");
  assert.equal(error.kind, "error");
  assert.equal(error.message, "TypeError: x is not a function");
  assert.equal(error.source, "http://127.0.0.1:4174/_activity/k/app.js");
  assert.equal(error.line, 12);
  assert.equal(error.column, 5);
  assert.match(error.stack, /x is not a function/);
  assert.equal(error.frame.length, 36);
  assert.deepEqual([rejection.kind, rejection.message, rejection.stack], ["rejection", "no room", undefined]);

  // After connect: sent as they come, clipped, and at most ten a second.
  target.dispatchEvent(rejected(Object.assign(new Error("m".repeat(600)), { stack: "s".repeat(3000) })));
  await settle();
  const long = issues.at(-1);
  assert.equal(long.message.length, 512);
  assert.equal(long.stack.length, 2048);
  for (let i = 0; i < 20; i++) target.dispatchEvent(rejected("burst " + i));
  await settle();
  assert.equal(issues.length, 10, "ten in the second");
  assert.equal(issues.at(-1).message, "burst 6");
  await session.close();
});

test("a host that does not show errors never hears of them, and nothing is kept", async t => {
  const { target, connect } = await loadClient("hidden");
  const { issues } = host(t, { devIssues: false });
  target.dispatchEvent(rejected("before"));
  const session = await connect();
  target.dispatchEvent(rejected("after"));
  await settle();
  assert.deepEqual(issues, []);
  await session.close();
});
