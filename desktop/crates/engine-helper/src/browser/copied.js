// What a video provider's player copies, such as the film's address from its
// own menu, on a system whose clipboard the engine does not reach. It runs in
// every frame of the page, in a world of its own: the player sees nothing of
// it and stays as its provider wrote it. It lets the player copy and then
// hands the same words to the helper's binding, which only this world has.
(() => {
  "use strict";
  const MOST = 1 << 20;
  if (window === window.top) return;
  for (const type of ["copy", "cut"]) {
    addEventListener(type, event => {
      if (!event.isTrusted) return;
      const text = selected();
      setTimeout(() => {
        // Words the player put there itself are not known here.
        if (event.defaultPrevented || !text || text.length > MOST) return;
        globalThis.__stellarrHelper?.(JSON.stringify({ kind: "copy", text }));
      });
    }, { capture: true });
  }
})();
