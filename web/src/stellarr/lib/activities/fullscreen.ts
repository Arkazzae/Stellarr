import type { KeyboardLock } from "../../../../../sdk/host/keyboard.js";

/** The keyboard lock of each activity panel whose release declares `input.keyboardLock`. */
const locks = new WeakMap<Element, KeyboardLock>();

/** Gives `panel` a lock for as long as it is mounted. Returns what takes it away. */
export function keepKeyboardLock(panel: Element, lock: KeyboardLock): () => void {
  locks.set(panel, lock);
  return () => {
    if (locks.get(panel) === lock) locks.delete(panel);
    lock.fullscreen(false);
  };
}

/**
 * Asks full screen of an element, wherever the button for it stands. An
 * activity's panel asks for the keyboard with it, since Firefox and Safari
 * lock the keyboard only there.
 */
export function enterFullscreen(element: Element | null | undefined): void {
  if (!element) return;
  const lock = locks.get(element);
  void (lock ? element.requestFullscreen?.(lock.options()) : element.requestFullscreen?.())?.catch(() => undefined);
}
