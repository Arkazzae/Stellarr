// The keyboard of a full-screen activity whose release declares
// `input.keyboardLock`. The web client and `stellarr dev` take it from here.
//
// Only the page itself may lock the keyboard: Chromium refuses
// `navigator.keyboard.lock()` in every frame. So the page locks it while the
// activity has the screen, and the frame hears whether the lock is on
// (`session.shell.keyboard`). Then Esc and the browser's own shortcuts reach
// the frame, and the player leaves full screen by holding Esc, which the
// browser says on the way in.

/**
 * One activity's lock. `options()` goes to the `requestFullscreen()` that
 * gives the activity the screen: Firefox and Safari take the lock there.
 * `fullscreen(on)` follows each `fullscreenchange`: Chromium takes the lock
 * then. `onChange` hears whether it is on. A browser with neither leaves it off.
 */
export function createKeyboardLock({ onChange, keyboard = globalThis.navigator?.keyboard }) {
  let locked = false;
  let entered = false;
  let taken = false;
  let turn = 0;
  function tell(value) {
    if (locked === value) return;
    locked = value;
    onChange(value);
  }
  return {
    get locked() { return locked; },
    options() {
      taken = false;
      // A browser that knows the option reads it, and that is the only sign it gives.
      return { get keyboardLock() { taken = true; return "browser"; } };
    },
    fullscreen(on) {
      if (on === entered) return;
      entered = on;
      const mine = ++turn;
      if (!on) {
        taken = false;
        keyboard?.unlock?.();
        tell(false);
        return;
      }
      if (taken) tell(true);
      if (typeof keyboard?.lock !== "function") return;
      // Refused, the browser keeps its keys and one Esc leaves full screen, as without the permission.
      Promise.resolve(keyboard.lock()).then(() => { if (mine === turn) tell(true); }, () => {});
    },
  };
}

/** Asks the browser to confirm before the page closes or reloads. Returns what ends it. */
export function confirmClose(page = globalThis.window) {
  const ask = event => {
    event.preventDefault();
    // Older browsers ask only for this.
    event.returnValue = true;
  };
  page.addEventListener("beforeunload", ask);
  return () => page.removeEventListener("beforeunload", ask);
}
