/** The keyboard lock of one full-screen activity; see `keyboard.js`. */
export interface KeyboardLock {
  readonly locked: boolean;
  /** For the `requestFullscreen()` that gives the activity the screen. */
  options(): FullscreenOptions;
  /** Follows `fullscreenchange`: whether the activity has the screen now. */
  fullscreen(on: boolean): void;
}
export function createKeyboardLock(options: {
  onChange(locked: boolean): void;
  /** `navigator.keyboard`, where the browser has one. */
  keyboard?: { lock(): Promise<void>; unlock(): void };
}): KeyboardLock;
/** Asks the browser to confirm before the page closes or reloads. Returns what ends it. */
export function confirmClose(page?: Pick<Window, "addEventListener" | "removeEventListener">): () => void;
