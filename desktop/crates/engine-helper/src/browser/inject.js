// The helper's own script in every frame of the page, run before the
// frame's scripts. The top frame is the helper's host page and is left
// alone; in the frames under it the script stands in for two things a
// windowless engine lacks:
// - pointer lock: `requestPointerLock` asks the app, which holds the
//   pointer and sends its motion back as `movementX`/`movementY`;
// - the system clipboard: what the frame copies, by the keyboard, by
//   `execCommand` or by `navigator.clipboard`, goes to the app as text.
// It also tells the app's log why a video provider's player plays nothing.
// Its only way out is the helper's binding, which it takes and removes
// before any page script can see it.
(() => {
  "use strict";
  const send = globalThis.__stellarrHelper;
  try {
    delete globalThis.__stellarrHelper;
  } catch {}
  if (typeof send !== "function" || window === window.top) return;
  const { defineProperty, getOwnPropertyDescriptor, freeze } = Object;
  const apply = Reflect.apply;
  const stringify = JSON.stringify;
  const later = setTimeout;
  const then = Promise.prototype.then;
  const dispatchEvent = EventTarget.prototype.dispatchEvent;
  const post = message => {
    try {
      send(stringify(message));
    } catch {}
  };
  const dispatch = (target, event) => apply(dispatchEvent, target, [event]);
  const replace = (proto, name, value) => {
    const own = getOwnPropertyDescriptor(proto, name);
    if (own) defineProperty(proto, name, { ...own, value });
  };
  const getter = (proto, name, get) => {
    const own = getOwnPropertyDescriptor(proto, name);
    if (own) defineProperty(proto, name, { ...own, get });
  };
  const activeOf = getOwnPropertyDescriptor(globalThis.UserActivation?.prototype ?? {}, "isActive")?.get;
  const activation = navigator.userActivation;
  const active = () => !activeOf || !activation || apply(activeOf, activation, []);

  // --- Pointer lock. ---

  /** The element holding the pointer. */
  let held = null;
  /** A request the app has not answered: `{ element, resolve, reject }`. */
  let asked = null;
  /** The page let go itself, so it may take the pointer again without a gesture. */
  let mayRelock = false;
  /** Where the pointer was when it was taken, which events keep reporting. */
  let at = { clientX: 0, clientY: 0, screenX: 0, screenY: 0 };
  let buttons = 0;
  let keys = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  let restX = 0;
  let restY = 0;

  const changed = () => dispatch(document, new Event("pointerlockchange", { bubbles: true }));
  const failed = (reject, name, text) => {
    later(() => dispatch(document, new Event("pointerlockerror", { bubbles: true })));
    reject?.(new DOMException(text, name));
  };
  const current = () => (held?.isConnected ? held : null);
  /** `node` as seen from `scope`: itself, or the shadow host it lies under. */
  const seen = (node, scope) => {
    while (node) {
      const root = node.getRootNode();
      if (root === scope) return node;
      if (!(root instanceof ShadowRoot)) return null;
      node = root.host;
    }
    return null;
  };

  replace(Element.prototype, "requestPointerLock", function requestPointerLock() {
    const element = this;
    return new Promise((resolve, reject) => {
      if (!(element instanceof Element) || !element.isConnected || element.ownerDocument !== document) {
        failed(reject, "WrongDocumentError", "The element is not in this document.");
        return;
      }
      if (held) {
        // Held already: it moves to the new element at once.
        const before = held;
        held = element;
        if (before !== element) later(changed);
        resolve();
        return;
      }
      if (!active() && !mayRelock) {
        failed(reject, "NotAllowedError", "Taking the pointer needs a click or a key first.");
        return;
      }
      if (asked) failed(asked.reject, "AbortError", "A newer request replaced this one.");
      asked = { element, resolve, reject };
      post({ kind: "lock" });
    });
  });
  replace(Document.prototype, "exitPointerLock", function exitPointerLock() {
    if (this !== document) return;
    if (asked) {
      const { reject } = asked;
      asked = null;
      post({ kind: "unlock" });
      failed(reject, "AbortError", "The request was withdrawn.");
      return;
    }
    if (!held) return;
    held = null;
    mayRelock = true;
    post({ kind: "unlock" });
    later(changed);
  });
  getter(Document.prototype, "pointerLockElement", function () {
    return this === document ? seen(current(), document) : null;
  });
  getter(globalThis.ShadowRoot?.prototype ?? {}, "pointerLockElement", function () {
    return seen(current(), this);
  });

  // The pointer's place, buttons and keys, from the engine's own events.
  const track = event => {
    if (!event.isTrusted) return;
    if (!held) at = { clientX: event.clientX, clientY: event.clientY, screenX: event.screenX, screenY: event.screenY };
    buttons = event.buttons;
    keys = { ctrlKey: event.ctrlKey, shiftKey: event.shiftKey, altKey: event.altKey, metaKey: event.metaKey };
  };
  for (const type of ["mousemove", "mousedown", "mouseup"]) addEventListener(type, track, { capture: true, passive: true });
  for (const type of ["keydown", "keyup"]) {
    addEventListener(type, event => {
      if (event.isTrusted) keys = { ctrlKey: event.ctrlKey, shiftKey: event.shiftKey, altKey: event.altKey, metaKey: event.metaKey };
    }, { capture: true, passive: true });
  }
  // While held the pointer does not move over the page: the engine's own
  // moves and crossings are not the page's to see.
  const crossings = ["mousemove", "pointermove", "pointerrawupdate", "mouseover", "mouseout", "mouseenter",
    "mouseleave", "pointerover", "pointerout", "pointerenter", "pointerleave"];
  for (const type of crossings) {
    addEventListener(type, event => {
      if (held && event.isTrusted) event.stopImmediatePropagation();
    }, { capture: true, passive: true });
  }
  // Presses go to the element holding the pointer, wherever it stands.
  const copyOf = event => {
    const init = {
      bubbles: event.bubbles, cancelable: event.cancelable, composed: event.composed, view: window,
      detail: event.detail, ...at, ...keys, button: event.button, buttons: event.buttons,
    };
    if (event instanceof PointerEvent) {
      Object.assign(init, {
        pointerId: event.pointerId, pointerType: event.pointerType, isPrimary: event.isPrimary,
        width: event.width, height: event.height, pressure: event.pressure,
      });
    }
    if (event instanceof WheelEvent) {
      Object.assign(init, { deltaX: event.deltaX, deltaY: event.deltaY, deltaZ: event.deltaZ, deltaMode: event.deltaMode });
    }
    return new event.constructor(event.type, init);
  };
  const presses = ["pointerdown", "pointerup", "mousedown", "mouseup", "click", "auxclick", "dblclick", "contextmenu", "wheel"];
  for (const type of presses) {
    addEventListener(type, event => {
      const element = current();
      if (!element || !event.isTrusted || event.target === element) return;
      event.stopImmediatePropagation();
      if (type !== "wheel") event.preventDefault();
      dispatch(element, copyOf(event));
    }, { capture: true });
  }
  addEventListener("pagehide", () => {
    if (held || asked) post({ kind: "unlock" });
  });

  // What the helper calls in this frame, by name, never enumerated.
  const receiver = freeze({
    /** The app's answer to a request (true), or the pointer taken back. */
    lock(granted) {
      if (granted) {
        if (!asked) {
          post({ kind: "unlock" });
          return;
        }
        const { element, resolve, reject } = asked;
        asked = null;
        if (!element.isConnected) {
          post({ kind: "unlock" });
          failed(reject, "WrongDocumentError", "The element left the document.");
          return;
        }
        held = element;
        mayRelock = false;
        restX = 0;
        restY = 0;
        changed();
        resolve();
        return;
      }
      if (asked) {
        const { reject } = asked;
        asked = null;
        failed(reject, "NotAllowedError", "The pointer was not given.");
      }
      if (held) {
        held = null;
        mayRelock = false;
        changed();
      }
    },
    /** How far the held pointer moved, in whole steps kept across calls. */
    move(dx, dy) {
      const element = current();
      if (!element) {
        if (held) {
          held = null;
          post({ kind: "unlock" });
          changed();
        }
        return;
      }
      restX += dx;
      restY += dy;
      const movementX = Math.trunc(restX);
      const movementY = Math.trunc(restY);
      restX -= movementX;
      restY -= movementY;
      if (movementX === 0 && movementY === 0) return;
      const init = {
        bubbles: true, cancelable: true, composed: true, view: window,
        ...at, ...keys, buttons, movementX, movementY,
      };
      dispatch(element, new PointerEvent("pointermove", { ...init, pointerId: 1, pointerType: "mouse", isPrimary: true }));
      dispatch(element, new MouseEvent("mousemove", init));
    },
  });
  defineProperty(window, "__stellarrInput", { value: receiver });

  // --- Why a video provider's player plays nothing. ---

  // It tells the frame around it with a number, which goes to the app's
  // log, and nothing else of what it says does. 0: it waits for a press.
  const providers = ["https://www.youtube-nocookie.com", "https://www.youtube.com"];
  const parse = JSON.parse;
  addEventListener("message", event => {
    if (event.origin !== providers[0] && event.origin !== providers[1]) return;
    let said = event.data;
    if (typeof said === "string") {
      // It tells how far it is several times a second; those are not read.
      if (said.length > 400 || !/"on(Error|AutoplayBlocked)"/.test(said)) return;
      try {
        said = parse(said);
      } catch {
        return;
      }
    }
    const code = said?.event === "onAutoplayBlocked" ? 0 : said?.event === "onError" ? said.info : null;
    if (Number.isInteger(code)) post({ kind: "video", code });
  });

  // --- What the frame copies. ---

  const MOST = 1 << 20;
  const copied = text => {
    if (typeof text === "string" && text.length > 0 && text.length <= MOST) post({ kind: "copy", text });
  };
  /** The text a copy takes when the page leaves it alone. */
  const selected = () => {
    const field = document.activeElement;
    if (field instanceof HTMLInputElement && field.type === "password") return "";
    if (field instanceof HTMLInputElement || field instanceof HTMLTextAreaElement) {
      try {
        const { selectionStart: from, selectionEnd: to, value } = field;
        if (from !== null && to !== null && to > from) return value.slice(from, to);
      } catch {}
    }
    return String(getSelection() ?? "");
  };
  let copying = null;
  const setData = DataTransfer.prototype.setData;
  replace(DataTransfer.prototype, "setData", function (type, data) {
    if (copying && /^text(\/plain)?$/i.test(String(type))) copying.text = String(data);
    return apply(setData, this, [type, data]);
  });
  for (const type of ["copy", "cut"]) {
    addEventListener(type, event => {
      if (!event.isTrusted) return;
      const own = { text: null };
      const selection = selected();
      copying = own;
      // After the page's own listeners and the engine's copy.
      later(() => {
        if (copying === own) copying = null;
        copied(event.defaultPrevented ? own.text : selection);
      });
    }, { capture: true });
  }
  const clipboard = globalThis.Clipboard?.prototype;
  if (clipboard) {
    const writeText = clipboard.writeText;
    const write = clipboard.write;
    replace(clipboard, "writeText", function (text) {
      const done = apply(writeText, this, [text]);
      apply(then, done, [() => copied(String(text)), () => {}]);
      return done;
    });
    replace(clipboard, "write", function (items) {
      const done = apply(write, this, [items]);
      apply(then, done, [async () => {
        for (const item of items ?? []) {
          if (item?.types?.includes("text/plain")) {
            copied(await (await item.getType("text/plain")).text());
            return;
          }
        }
      }, () => {}]);
      return done;
    });
  }
})();
