import { confirmClose } from "../../../../../sdk/host/keyboard.js";

/** What each open question would take back: see `confirmBeforeClosing`. */
const questions = new Set<() => void>();

/**
 * Asks the browser to confirm before this page closes or reloads, for a tab a
 * player may close by accident, such as with Ctrl+W in a game. Returns what
 * ends it. The page's own way out asks nothing: see `leavingOnPurpose`.
 */
export function confirmBeforeClosing(): () => void {
  const end = confirmClose();
  questions.add(end);
  return () => {
    questions.delete(end);
    end();
  };
}

/** Called right before the page itself navigates or reloads, so nothing asks about it. */
export function leavingOnPurpose(): void {
  for (const end of questions) end();
  questions.clear();
}

/** Loads this page again, as the page itself or a button of it asked. */
export function reloadPage(): void {
  leavingOnPurpose();
  window.location.reload();
}
