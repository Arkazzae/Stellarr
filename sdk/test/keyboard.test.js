import assert from "node:assert/strict";
import test from "node:test";
import { connect } from "../client.js";
import { createRoom } from "../dev/room.js";
import { confirmClose, createKeyboardLock } from "../host/keyboard.js";

const settled = () => new Promise(resolve => setImmediate(resolve));

/** `navigator.keyboard` as Chromium has it: a lock is refused or given when `answer` says so. */
function chromium() {
  const calls = [];
  const pending = [];
  return { calls, pending,
    lock: () => new Promise((resolve, reject) => { calls.push("lock"); pending.push({ resolve, reject }); }),
    unlock: () => { calls.push("unlock"); } };
}

test("Chromium gets the lock once the activity has the screen and gives it back after", async () => {
  const keyboard = chromium();
  const heard = [];
  const lock = createKeyboardLock({ keyboard, onChange: value => heard.push(value) });
  lock.fullscreen(false);
  assert.deepEqual(keyboard.calls, [], "nothing to give back yet");
  // Chromium does not read the option.
  assert.ok("keyboardLock" in lock.options());
  lock.fullscreen(true);
  lock.fullscreen(true);
  assert.deepEqual(keyboard.calls, ["lock"]);
  assert.deepEqual(heard, [], "not before the browser answers");
  keyboard.pending[0].resolve();
  await settled();
  assert.deepEqual(heard, [true]);
  assert.equal(lock.locked, true);
  lock.fullscreen(false);
  assert.deepEqual(keyboard.calls, ["lock", "unlock"]);
  assert.deepEqual(heard, [true, false]);
});

test("a refused lock and one that comes too late leave the keyboard with the browser", async () => {
  const keyboard = chromium();
  const heard = [];
  const lock = createKeyboardLock({ keyboard, onChange: value => heard.push(value) });
  lock.fullscreen(true);
  keyboard.pending[0].reject(new Error("refused"));
  await settled();
  lock.fullscreen(false);
  lock.fullscreen(true);
  lock.fullscreen(false);
  keyboard.pending[1].resolve();
  await settled();
  assert.deepEqual(heard, []);
  assert.equal(lock.locked, false);
});

test("Firefox and Safari take the lock with the request for full screen, and a browser with neither has none", () => {
  const heard = [];
  const lock = createKeyboardLock({ keyboard: undefined, onChange: value => heard.push(value) });
  // What a browser that knows the option does with it.
  assert.equal(lock.options().keyboardLock, "browser");
  lock.fullscreen(true);
  assert.deepEqual(heard, [true]);
  lock.fullscreen(false);
  assert.deepEqual(heard, [true, false]);
  // Entered in another way, such as by the activity itself, without the option.
  lock.fullscreen(true);
  lock.fullscreen(false);
  assert.deepEqual(heard, [true, false]);
});

test("the page asks before it closes only until the question ends", () => {
  const page = new EventTarget();
  const closing = () => {
    const event = new Event("beforeunload", { cancelable: true });
    page.dispatchEvent(event);
    return event.defaultPrevented;
  };
  assert.equal(closing(), false);
  const end = confirmClose(page);
  assert.equal(closing(), true);
  end();
  assert.equal(closing(), false);
});

/** A session in a page that offers `shell`, or in an older one without it. */
async function open(t, shell) {
  const previous = globalThis.window;
  const room = createRoom();
  const page = globalThis.window = new EventTarget();
  const asked = [];
  let bridge;
  page.parent = { postMessage(kind, _, [port]) {
    if (kind !== "stellarr:dev-connect:v1") return;
    bridge = port;
    port.onmessage = ({ data: { id, input } }) => {
      if (input.op === "shell") { asked.push(input); port.postMessage({ id, value: {} }); return; }
      const value = room({ id: "alice", name: "Alice" }, input);
      if (input.op === "open" && shell) value.shell = shell;
      port.postMessage({ id, value });
    };
  } };
  const session = await connect();
  t.after(async () => {
    await session.close().catch(() => {});
    bridge?.close();
    if (previous) globalThis.window = previous;
    else delete globalThis.window;
  });
  // `component` is the element whose shadow tree holds the target, where there is one.
  const press = (key, held = {}, target = {}, component = target) => {
    const event = new Event("keydown", { cancelable: true });
    for (const [name, value] of Object.entries({ key, ctrlKey: false, altKey: false, metaKey: false, ...held,
      target: component, composedPath: () => [target, component] }))
      Object.defineProperty(event, name, { value });
    page.dispatchEvent(event);
    return event.defaultPrevented ? "kept" : "browser";
  };
  const told = state => new Promise(resolve => {
    const stop = session.shell.keyboard.subscribe(value => { if (value.locked === state.keyboard.locked) { queueMicrotask(() => stop()); resolve(value); } });
    bridge.postMessage({ shell: state });
  });
  return { session, asked, press, told };
}
const dock = { fullscreen: false, visible: false, held: false, height: 0 };

test("while an activity holds the keys the browser's shortcuts stay with it, and typing goes on in a field", async t => {
  const { session, asked, press, told } = await open(t, { dock, keyboard: { locked: false } });
  assert.ok(session.capabilities.includes("shell.keyboard"));
  assert.equal(press("w", { ctrlKey: true }), "browser", "nothing is kept before a hold");

  const round = session.shell.keyboard.hold();
  const chat = session.shell.keyboard.hold();
  assert.equal(press("w", { ctrlKey: true }), "kept");
  assert.equal(press("s", { metaKey: true }), "kept");
  assert.equal(press("ArrowLeft", { altKey: true }), "kept");
  assert.equal(press("F5"), "kept");
  assert.equal(press("F11"), "browser", "full screen stays the browser's");
  assert.equal(press("F12"), "browser", "and so do its developer tools");
  assert.equal(press("w"), "browser", "a plain key is never touched");
  assert.equal(press("Control", { ctrlKey: true }), "browser", "nor is Ctrl alone, which a game crouches with");
  const field = { tagName: "INPUT" };
  assert.equal(press("v", { ctrlKey: true }, field), "browser", "paste works");
  assert.equal(press("ą", { ctrlKey: true, altKey: true }, field), "browser", "AltGr writes letters");
  assert.equal(press("Backspace", { altKey: true }, { isContentEditable: true }), "browser");
  assert.equal(press("ą", { ctrlKey: true, altKey: true }, field, { tagName: "GAME-CHAT" }), "browser", "in a component's field too");
  assert.equal(press("w", { ctrlKey: true }, field), "kept");

  round.release();
  round.release();
  assert.equal(press("w", { ctrlKey: true }), "kept", "another hold is still in force");
  chat.release();
  assert.equal(press("w", { ctrlKey: true }), "browser");
  await settled();
  while (asked.length < 2) await settled();
  assert.deepEqual(asked.map(({ keyboard }) => keyboard), ["hold", "release"], "the page hears the first hold and the last release");

  assert.deepEqual(session.shell.keyboard.get(), { locked: false });
  assert.deepEqual(await told({ dock, keyboard: { locked: true, extra: "dropped" } }), { locked: true });

  session.shell.keyboard.hold();
  await session.close();
  assert.equal(press("w", { ctrlKey: true }), "browser", "a closed session holds nothing");
});

test("a page that offers no keyboard leaves it out of capabilities, and a hold does nothing", async t => {
  const { session, asked, press } = await open(t, { dock });
  assert.ok(session.capabilities.includes("shell.dock"));
  assert.ok(!session.capabilities.includes("shell.keyboard"));
  session.shell.keyboard.hold();
  assert.equal(press("w", { ctrlKey: true }), "browser");
  await settled();
  assert.deepEqual(asked, []);
  assert.deepEqual(session.shell.keyboard.get(), { locked: false });
});
