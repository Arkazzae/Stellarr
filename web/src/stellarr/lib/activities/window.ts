/** Where your own activity may run as a window: wherever the rail stands beside the room. */
export const ACTIVITY_WINDOW_MEDIA = "(min-width: 768px)";

/** Whether the screen has room for the window now; without media queries, it does. */
export const activityWindowsFit = (): boolean =>
  typeof window === "undefined" ||
  typeof window.matchMedia !== "function" ||
  window.matchMedia(ACTIVITY_WINDOW_MEDIA).matches;
