import assert from "node:assert/strict";
import test from "node:test";
import { createPlayer, playerToken } from "../host/player.js";

function memoryStorage(entries = {}) {
  const map = new Map(Object.entries(entries));
  return { map, getItem: key => map.get(key) ?? null, setItem: (key, value) => map.set(key, String(value)) };
}

test("a player keeps its token through a reload of the page and nowhere else", () => {
  const kept = "0f8a3c6e-6a43-4d6c-9d4b-3f0b7d5a2e11";
  const fresh = "b2b1d1c4-0d0e-4f6a-8a7b-1c2d3e4f5a6b";
  const uuid = () => fresh;
  const storage = memoryStorage({ "stellarr.preview.player": kept });
  assert.equal(playerToken({ storage, resume: true, uuid }), kept);
  // A new tab, such as New player, starts as somebody else and keeps that.
  assert.equal(playerToken({ storage, resume: false, uuid }), fresh);
  assert.equal(storage.map.get("stellarr.preview.player"), fresh);
  // A second player of the page keeps a token of its own.
  storage.map.set("stellarr.preview.player.1", kept);
  assert.equal(playerToken({ storage, index: 1, resume: true, uuid }), kept);
  assert.equal(storage.map.get("stellarr.preview.player"), fresh);
  // Something that is not a token is not sent to the room.
  storage.map.set("stellarr.preview.player", "not a token");
  assert.equal(playerToken({ storage, resume: true, uuid }), fresh);
  const broken = { getItem() { throw new Error("denied"); }, setItem() { throw new Error("denied"); } };
  assert.equal(playerToken({ storage: broken, resume: true, uuid }), fresh);
});

/** A page with one player, whose frames, room and media host are fakes. */
function page(t, config, { device = () => "desktop", respond, options = {} } = {}) {
  const window = new EventTarget();
  window.location = { origin: "https://stellarr.example" };
  const document = {
    createElement: tag => Object.assign(element(), { tag }),
  };
  const replaced = [];
  function element() {
    return { id: "", className: "", title: "", src: "", attributes: {}, contentWindow: {}, ownerDocument: document,
      setAttribute(name, value) { this.attributes[name] = value; },
      replaceWith(next) { replaced.push([this, next]); } };
  }
  const first = Object.assign(element(), { id: "activity", className: "activity", title: "Game" });
  const calls = [], bound = [], devices = [], ports = [];
  const fetch = async (url, init) => {
    const { token, action } = JSON.parse(init.body);
    calls.push({ url, token, action });
    const given = respond?.(action);
    if (given instanceof Response) return given;
    const value = given ?? (action.op === "open" ? { me: { id: "a1", name: "Player a1b2" }, launchMode: "voice", storage: true,
      embedHosts: ["player.example", "stellarr.example"] } : {});
    return new Response(JSON.stringify(value), { headers: { "Content-Type": "application/json" } });
  };
  let count = 0;
  const uuid = () => "00000000-0000-4000-8000-" + String(++count).padStart(12, "0");
  const bind = options => {
    const media = { options, disposed: false, stopped: [], dispose() { this.disposed = true; }, stop(kind) { this.stopped.push(kind); } };
    bound.push(media);
    return media;
  };
  const token = "0f8a3c6e-6a43-4d6c-9d4b-3f0b7d5a2e11";
  const player = createPlayer({ config: { name: "Game", permissions: ["storage.shared"], embedHosts: [], ...config }, token, frame: first,
    volume: { value: "40" }, controls: {}, device, language: () => "pl-PL", onDevices: kinds => devices.push(kinds),
    window, fetch, bind, uuid, ...options });
  t.after(() => {
    player.dispose();
    for (const port of ports) port.close();
  });
  /** The frame posts its connect message with a new port, as client.js does. */
  function connect(frame, data) {
    const { port1, port2 } = new MessageChannel();
    ports.push(port1, port2);
    window.dispatchEvent(Object.assign(new Event("message"), { source: frame.contentWindow, origin: config.origin, data, ports: [port2] }));
    return port1;
  }
  function ask(port, id, input) {
    return new Promise(resolve => {
      port.onmessage = ({ data }) => { if (data.id === id) resolve(data); };
      port.postMessage({ id, input });
    });
  }
  return { player, first, replaced, calls, bound, devices, connect, ask, token };
}

const opaque = { opaque: true, origin: "null", frame: "http://127.0.0.1:4174/_activity/key/index.html" };

test("an opaque frame connects once with its launch's nonce, and a reload starts another launch as the same player", async t => {
  const { player, first, replaced, calls, bound, devices, connect, ask, token } = page(t, opaque);
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  assert.equal(first.src, opaque.frame + "#stellarr=" + nonce);
  assert.match(first.attributes.sandbox, /allow-scripts/);
  assert.equal(first.referrerPolicy, "no-referrer");
  assert.equal(bound.length, 1);
  assert.equal(bound[0].options.frame, first);
  assert.equal(bound[0].options.nonce, nonce);

  connect(first, { type: "stellarr:dev-connect:v1", nonce: "someone else" });
  assert.equal(player.connected, false);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  assert.equal(player.connected, true);
  const frameId = player.frameId;
  // A second connect with the same nonce is somebody else's.
  connect(first, { type: "stellarr:dev-connect:v1", nonce });
  assert.equal(player.frameId, frameId);

  const opened = await ask(port, 1, { op: "open", initialState: {} });
  assert.deepEqual(calls.at(-1), { url: "/_stellarr/dev/room", token, action: { op: "open", initialState: {}, frame: frameId } });
  assert.equal(opened.value.standalone, true);
  assert.equal(opened.value.volume, 0.4);
  assert.equal(opened.value.hostedEmbeds, true);
  assert.equal(opened.value.storageFiles, true);
  assert.equal(opened.value.locale, "pl-PL");
  assert.equal(opened.value.device, "desktop");
  assert.deepEqual(opened.value.embedHosts, ["player.example"], "the page's own address is not an embed host of the opaque frame");
  assert.deepEqual(player.me, { id: "a1", name: "Player a1b2" });

  await player.reload();
  assert.deepEqual(calls.at(-1).action, { op: "disconnect", frame: frameId }, "the room hears the old frame leave");
  assert.equal(bound[0].disposed, true);
  assert.deepEqual(devices.at(-1), [], "devices of the old frame end with it");
  assert.equal(replaced.length, 1);
  const [gone, next] = replaced[0];
  assert.equal(gone, first);
  assert.deepEqual([next.id, next.className, next.title], ["activity", "activity", "Game"]);
  const [again] = /[0-9a-f-]{36}$/.exec(next.src);
  assert.notEqual(again, nonce);
  assert.equal(bound[1].options.frame, next);
  assert.equal(bound[1].options.nonce, again);
  assert.equal(player.connected, false);

  // Neither the old frame nor the old nonce reaches the new launch.
  connect(first, { type: "stellarr:dev-connect:v1", nonce: again });
  connect(next, { type: "stellarr:dev-connect:v1", nonce });
  assert.equal(player.connected, false);
  const reopened = connect(next, { type: "stellarr:dev-connect:v1", nonce: again });
  assert.notEqual(player.frameId, frameId);
  await ask(reopened, 2, { op: "read" });
  assert.equal(calls.at(-1).token, token, "the reloaded frame is the same player");
  assert.equal(calls.at(-1).action.frame, player.frameId);

  player.stop("microphoneLevel");
  assert.deepEqual(bound[1].stopped, ["microphoneLevel"]);
});

test("a dedicated frame that connects again lets go of its last connection", async t => {
  const dedicated = { opaque: false, origin: "http://game-0123.localhost:4174", frame: "http://game-0123.localhost:4174/index.html" };
  const { player, first, calls, connect, ask } = page(t, dedicated);
  await player.launch();
  assert.equal(first.src, dedicated.frame);
  connect(first, "stellarr:dev-connect:v1");
  const before = player.frameId;
  const port = connect(first, "stellarr:dev-connect:v1");
  assert.deepEqual(calls.at(-1).action, { op: "disconnect", frame: before });
  const opened = await ask(port, 1, { op: "open" });
  assert.equal(opened.value.hostedEmbeds, false);
  assert.deepEqual(opened.value.embedHosts, ["player.example", "stellarr.example"]);
});

test("an activity that does not run on this device is not loaded, and a reload asks again", async t => {
  let device = "phone";
  const { player, first, replaced, bound } = page(t, { ...opaque, devices: ["desktop"] }, { device: () => device });
  await player.launch();
  assert.equal(first.src, "", "the frame never loads");
  assert.equal(bound.length, 0);
  const [gone, note] = replaced[0];
  assert.equal(gone, first);
  assert.equal(note.textContent, "Available on: desktop");
  device = "desktop";
  await player.reload();
  const [shown, frame] = replaced[1];
  assert.equal(shown, note);
  assert.match(frame.src, /#stellarr=[0-9a-f-]{36}$/);
  assert.equal(bound.length, 1);
});

test("the page's network delays calls, fails them offline without a status, and loses some messages", async t => {
  const network = { delay: 0, offline: false, loss: false };
  let chance = 0.5;
  const { player, first, calls, connect, ask } = page(t, opaque, { options: { network: () => network, random: () => chance } });
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  await ask(port, 1, { op: "open" });

  network.offline = true;
  const before = calls.length;
  const failed = await ask(port, 2, { op: "read" });
  assert.equal(calls.length, before, "nothing reaches the room");
  assert.equal(failed.status, undefined, "no status, so the activity sees reconnecting");
  assert.equal(failed.code, undefined);
  assert.match(failed.error, /offline/);
  network.offline = false;

  network.delay = 60;
  const started = Date.now();
  await ask(port, 3, { op: "read" });
  assert.ok(Date.now() - started >= 55, "the call waits");
  network.delay = 0;

  network.loss = true;
  chance = 0.05;
  const lost = await ask(port, 4, { op: "send", message: { hi: 1 } });
  assert.deepEqual(lost.value, { accepted: true }, "the activity is told it went");
  assert.notEqual(calls.at(-1).action.op, "send", "the room never hears it");
  chance = 0.5;
  await ask(port, 5, { op: "send", message: { hi: 2 } });
  assert.equal(calls.at(-1).action.op, "send");
  // Only messages are lost.
  chance = 0.05;
  await ask(port, 6, { op: "write", patch: {} });
  assert.equal(calls.at(-1).action.op, "write");
});

test("the frame hears the page's theme and an older host's flags, and the page hears every answer", async t => {
  const heard = [];
  const theme = { mode: "light", colors: { accent: "#2fae74" } };
  const respond = action => {
    if (action.op === "open") return { me: { id: "a1", name: "Player a1b2" }, authority: "host", limits: { stateBytes: 1024 },
      storage: true, storageMine: true, storageWatch: true, version: 1, epoch: 3, host: "a1", seats: ["a1", "b2"],
      participants: [{ id: "a1", connected: true }, { id: "b2", connected: true }], changes: [{ revision: 0, state: {} }] };
    if (action.op === "write") return new Response("Only the host can write.", { status: 403, headers: { "X-Stellarr-Code": "not-host" } });
    if (action.op === "transfer") return { version: 2, epoch: 4, host: "b2", seats: ["a1", "b2"],
      participants: [{ id: "a1", connected: true }, { id: "b2", connected: true }] };
  };
  const { player, first, calls, connect, ask } = page(t, opaque, { respond, options: {
    theme: () => theme,
    features: answer => { delete answer.storageMine; delete answer.storageWatch; return answer; },
    onAnswer: (_, input, outcome) => heard.push([input.op, outcome]) } });
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  const opened = await ask(port, 1, { op: "open" });
  assert.deepEqual(opened.value.theme, theme);
  assert.equal(opened.value.storageMine, undefined);
  assert.equal(opened.value.storageWatch, undefined);
  assert.equal(opened.value.storage, true);
  assert.deepEqual((await ask(port, 2, { op: "read" })).value.theme, theme);
  assert.equal(player.room.host, "a1");
  assert.equal(player.canHandOver("b2"), true);
  assert.equal(player.canHandOver("a1"), false, "not to yourself");

  const refused = await ask(port, 3, { op: "write", patch: {} });
  assert.equal(refused.status, 403);
  assert.equal(refused.code, "not-host");
  const [op, outcome] = heard.at(-1);
  assert.equal(op, "write");
  assert.equal(outcome.error.status, 403);
  assert.equal(outcome.error.message, "Only the host can write.");

  await player.transfer("b2");
  assert.deepEqual(calls.at(-1).action, { op: "transfer", to: "b2", epoch: 3, frame: player.frameId });
  assert.equal(player.room.host, "b2");
  assert.equal(player.canHandOver("b2"), false, "no longer the host");
});

test("the page answers an error report and the dock itself, before the network and the room", async t => {
  const issues = [], asked = [];
  let dock = { fullscreen: false, visible: false, held: false, height: 0 };
  const network = { delay: 0, offline: true, loss: false };
  const { player, first, calls, connect, ask } = page(t, opaque, { options: {
    network: () => network,
    shell: { dock: () => dock, request: (who, request) => asked.push([who, request]) },
    onIssue: (who, issue) => issues.push([who, issue]) } });
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  assert.deepEqual(asked.at(-1), [player, "reset"], "a frame that connects starts without a hold");
  network.offline = false;
  const opened = await ask(port, 1, { op: "open" });
  assert.equal(opened.value.devIssues, true);
  assert.deepEqual(opened.value.shell, { dock });
  network.offline = true;
  const before = calls.length;

  const reported = await ask(port, 2, { op: "devIssue", kind: "error", message: "TypeError: boom", source: "app.js", line: 3, column: 9,
    stack: "at go" });
  assert.deepEqual(reported, { id: 2, value: {} });
  assert.deepEqual(issues, [[player, { kind: "error", message: "TypeError: boom", source: "app.js", line: 3, column: 9, stack: "at go" }]]);
  assert.deepEqual(await ask(port, 3, { op: "devIssue", kind: "nonsense" }), { id: 3, value: {} }, "never refused");
  assert.equal(issues.length, 1, "but not listed");

  assert.deepEqual(await ask(port, 4, { op: "shell", dock: "hold" }), { id: 4, value: {} });
  assert.deepEqual(asked.at(-1), [player, "hold"]);
  const wrong = await ask(port, 5, { op: "shell", dock: "open" });
  assert.equal(wrong.status, 400);
  assert.equal(wrong.error, "Unknown session operation.");
  assert.equal(calls.length, before, "the room heard none of it");

  const told = new Promise(resolve => { port.onmessage = ({ data }) => resolve(data); });
  dock = { fullscreen: true, visible: true, held: false, height: 58 };
  player.tellShell();
  assert.deepEqual(await told, { shell: { dock } });

  player.dispose();
  assert.deepEqual(asked.at(-1), [player, "reset"], "a frame that goes lets go of the edge");
});

test("the page's keyboard goes with its dock, and a frame that goes lets go of it", async t => {
  const dock = { fullscreen: false, visible: false, held: false, height: 0 };
  const edge = [], keys = [];
  let locked = false;
  const { player, first, connect, ask } = page(t, opaque, { options: { shell: { dock: () => dock, request: (who, asked) => edge.push(asked),
    keyboard: { state: () => ({ locked }), request: (who, asked) => keys.push([who, asked]) } } } });
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  assert.deepEqual(keys, [[player, "reset"]], "a frame that connects starts without a hold");
  assert.deepEqual((await ask(port, 1, { op: "open" })).value.shell, { dock, keyboard: { locked: false } });

  assert.deepEqual(await ask(port, 2, { op: "shell", keyboard: "hold" }), { id: 2, value: {} });
  assert.deepEqual(keys.at(-1), [player, "hold"]);
  assert.equal((await ask(port, 3, { op: "shell", keyboard: "peek" })).status, 400);
  assert.deepEqual(edge, ["reset"], "the dock heard none of it");

  const told = new Promise(resolve => { port.onmessage = ({ data }) => resolve(data); });
  locked = true;
  player.tellShell();
  assert.deepEqual(await told, { shell: { dock, keyboard: { locked: true } } });

  player.dispose();
  assert.deepEqual(keys.at(-1), [player, "reset"]);
});

test("a page without a dock refuses shell requests, as a host without one does", async t => {
  const { player, first, connect, ask } = page(t, opaque);
  await player.launch();
  const [nonce] = /[0-9a-f-]{36}$/.exec(first.src);
  const port = connect(first, { type: "stellarr:dev-connect:v1", nonce });
  const opened = await ask(port, 1, { op: "open" });
  assert.equal(opened.value.shell, undefined);
  assert.equal((await ask(port, 2, { op: "shell", dock: "peek" })).status, 400);
  assert.equal((await ask(port, 3, { op: "shell", keyboard: "hold" })).status, 400);
});
