/** Android's `navigator.platform` in Chromium and Firefox, a constant in both, desktop page or not. */
const ANDROID_PLATFORM = "Linux armv81";

/**
 * Whether this page runs on a phone or a tablet, where Stellarr is a web app
 * to install, with a service worker, push and a badge. Everywhere else it is
 * an ordinary page, and the app to install is the desktop one.
 *
 * The user agent alone does not tell: an iPad calls itself a Mac, and an
 * Android browser asked for the desktop page, which tablets may do on their
 * own, calls itself Linux. A Mac has no touch screen. A Windows laptop with
 * one, and a Chromebook, are computers. The answer must not change with a
 * mouse, a keyboard or the size of the window, since a device that stops
 * being a phone loses its push subscription.
 */
export function isPhoneOrTablet(): boolean {
  const { userAgent, platform, maxTouchPoints } = navigator;
  return (
    /Android|iPhone|iPad|iPod/.test(userAgent) ||
    platform === ANDROID_PLATFORM ||
    (platform === "MacIntel" && maxTouchPoints > 1)
  );
}
