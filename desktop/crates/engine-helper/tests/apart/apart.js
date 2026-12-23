// Every finding goes to the console as one line: "probe <what> <json>". All
// of the page's files, and what its workers fetch, are the package's, which
// the server gives nobody without the launch's cookie.
import { bridge, data } from "./asks.js";

const log = (what, value = "") => console.log("probe " + what + " " + JSON.stringify(value));
const on = (id, act) => { document.getElementById(id).onclick = act; };

log("place", [location.origin, location.hash, document.referrer]);
log("style", getComputedStyle(document.body).backgroundColor);
log("cookie", document.cookie);
log("stored", localStorage.getItem("kept"));
localStorage.setItem("kept", "yes");
try { log("parent", typeof parent.document); } catch (e) { log("parent", e.name); }

// A frame of the same origin, read before anything of it has loaded.
const blank = document.createElement("iframe");
document.body.append(blank);
log("binding", [typeof blank.contentWindow.__stellarrHelper, typeof self.__stellarrHelper]);
blank.remove();

log("page", [await data(), await bridge()]);
const worker = new Worker("worker.js", { type: "module" });
worker.onmessage = e => log("worker", e.data);
worker.onerror = e => log("worker", "error " + e.message);
const shared = new SharedWorker("shared.js", { type: "module" });
shared.port.onmessage = e => log("shared", e.data);
shared.onerror = e => log("shared", "error " + e.message);
navigator.serviceWorker.register("service.js")
  .then(() => log("service", "registered"), e => log("service", e.name));

on("again", () => location.reload());
on("leave", () => { log("leaving"); location.href = "https://other.test/"; });
on("away", () => { log("leaving"); location.href = "/test-away"; });
on("near", () => fetch("https://near.test/video")
  .then(() => log("near", "reached"), e => log("near", e.name)));
on("freeze", () => {
  log("frozen");
  const end = performance.now() + 4000;
  while (performance.now() < end);
  log("thawed");
});

// The session as the SDK opens it from an origin of its own: by the word
// alone, whatever frame it comes from.
const calls = new MessageChannel();
calls.port1.onmessage = ({ data }) => log("answer", {
  id: data.id, status: data.status ?? 200,
  embeds: [data.value?.hostedEmbeds ?? null, data.value?.embedHosts ?? null], me: data.value?.me?.avatar ?? null,
});
const forged = new MessageChannel();
forged.port1.onmessage = () => log("forged", "answered");
parent.postMessage({ type: "stellarr:dev-connect:v1", nonce: "x" }, "*", [forged.port2]);
forged.port1.postMessage({ id: 1, input: { op: "open", initialState: {} } });
parent.postMessage("stellarr:dev-connect:v1", "*", [calls.port2]);
calls.port1.postMessage({ id: 1, input: { op: "open", initialState: {} } });
