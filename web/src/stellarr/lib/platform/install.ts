import { isPhoneOrTablet } from "./device";

/** Where the server gives this instance's web app manifest. */
const MANIFEST_PATH = "/api/client/manifest.webmanifest";

interface InstallPrompt extends Event {
  prompt(): Promise<void>;
  userChoice: Promise<{ outcome: "accepted" | "dismissed" }>;
}

let available: InstallPrompt | null = null;
let installed = false;
const listeners = new Set<() => void>();
const notify = () => listeners.forEach((listener) => listener());

/**
 * On a phone or tablet, links the manifest that makes the page installable and
 * captures the browser's one-use prompt before the lazy signed-in shell loads.
 * The link is not in the document, because Chrome and Edge on a computer put
 * an install button beside the address of any page that has one. The entry
 * adds it before the page's `load` event, and browsers read it no earlier:
 * Chrome when the page has loaded, Safari when the person adds the page to the
 * Home Screen.
 */
export function observeInstallation() {
  if (!isPhoneOrTablet()) return;
  const manifest = document.createElement("link");
  manifest.rel = "manifest";
  manifest.href = MANIFEST_PATH;
  document.head.append(manifest);
  window.addEventListener("beforeinstallprompt", (event) => {
    event.preventDefault();
    available = event as InstallPrompt;
    installed = false;
    notify();
  });
  window.addEventListener("appinstalled", () => {
    installed = true;
    available = null;
    notify();
  });
  window.matchMedia("(display-mode: standalone)").addEventListener("change", notify);
}

export function subscribeInstallation(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

/** How Stellarr is installed here: on a computer as the desktop app, elsewhere as this page. */
export function installationMode() {
  if (!isPhoneOrTablet()) return "computer";
  const device = navigator as Navigator & { standalone?: boolean };
  if (installed || device.standalone || window.matchMedia("(display-mode: standalone)").matches) return "installed";
  if (!window.isSecureContext) return "insecure";
  if (available) return "prompt";
  if (/iPad|iPhone|iPod/.test(device.userAgent) || (device.platform === "MacIntel" && device.maxTouchPoints > 1)) return "ios";
  return "menu";
}

export async function promptInstallation() {
  const event = available;
  if (!event) return;
  available = null;
  notify();
  try {
    await event.prompt();
    if ((await event.userChoice).outcome === "accepted") installed = true;
  } finally {
    notify();
  }
}

const INVITE_OFFER = "stellarr.offer-install";
const OFFER_SEEN = "stellarr.install-offered";

export function offerInstallAfterInvite() {
  try {
    if (!localStorage.getItem(OFFER_SEEN)) sessionStorage.setItem(INVITE_OFFER, "1");
  } catch { /* Installation is always reachable from the rail. */ }
}

/**
 * Whether to offer the app now: once after an invitation, on every device.
 * The first ordinary launch from a phone's icon can also point to device
 * enrollment.
 */
export function takeInstallOffer() {
  try {
    if (window.location.search) return false;
    if (installationMode() === "installed") {
      sessionStorage.removeItem(INVITE_OFFER);
      const key = "stellarr.installed-welcome";
      if (localStorage.getItem(key) || !("Notification" in window) || Notification.permission !== "default") return false;
      localStorage.setItem(key, "1");
      return true;
    }
    if (!sessionStorage.getItem(INVITE_OFFER)) return false;
    sessionStorage.removeItem(INVITE_OFFER);
    if (localStorage.getItem(OFFER_SEEN)) return false;
    localStorage.setItem(OFFER_SEEN, "1");
    return true;
  } catch { return false; }
}
