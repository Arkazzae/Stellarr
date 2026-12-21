// The camera tiles behind the SDK's media host. The app draws people's
// cameras itself, over the page's picture, so no camera comes in here. The
// media host still makes a video element for each place the activity names and
// lays it out as on the web, with its clipping and its scrolling. This tells
// the app where those elements are and whose they are; they stay empty.
import { bridge } from "./bridge.js";

/** The ids people have. The app has no camera of anyone else. */
const person = /^[\w-]{1,64}$/;
const round = value => Math.round(value * 100) / 100;

/** The media host's camera side (`camera` of `bindMediaHost`). */
export function cameraTiles() {
  /** Whose each stream is. A stream stands for one element and holds no track. */
  const people = new Map();
  let told = "[]";
  let telling = false;
  let disposed = false;

  function places() {
    // The frame in its own full screen hides what lies beside it.
    if (disposed || document.fullscreenElement) return [];
    const tiles = [];
    for (const video of document.querySelectorAll("video")) {
      const user = people.get(video.srcObject);
      if (!user || video.style.visibility === "hidden") continue;
      const { left, top, width, height } = video.getBoundingClientRect();
      if (width > 0 && height > 0) tiles.push({ user, box: [left, top, width, height].map(round) });
    }
    return tiles;
  }
  // One request at a time, and then what holds by then: a scroll moves the
  // tiles more often than the app needs to hear of it.
  async function tell() {
    if (telling) return;
    telling = true;
    try {
      for (;;) {
        const tiles = places();
        const now = tiles.length ? JSON.stringify([tiles, innerWidth, innerHeight]) : "[]";
        if (now === told) return;
        told = now;
        await bridge({ kind: "tiles", tiles, view: [innerWidth, innerHeight] });
      }
    } catch (error) {
      told = undefined;
      if (!disposed) console.error("tiles: " + (error?.message ?? error));
    } finally {
      telling = false;
    }
  }

  const changes = new MutationObserver(tell);
  changes.observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ["style", "hidden"] });
  addEventListener("resize", tell);
  document.addEventListener("fullscreenchange", tell);

  return {
    watch(participant, show) {
      if (!person.test(participant)) return () => undefined;
      const stream = new MediaStream();
      people.set(stream, participant);
      show(stream);
      void tell();
      return () => {
        people.delete(stream);
        void tell();
      };
    },
    dispose() {
      disposed = true;
      changes.disconnect();
      removeEventListener("resize", tell);
      document.removeEventListener("fullscreenchange", tell);
      void tell();
    },
  };
}
