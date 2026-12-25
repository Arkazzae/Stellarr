export type DesktopPackage = "windows" | "windows-portable" | "macos" | "deb" | "rpm" | "arch" | "appimage";

/** The project's site, which redirects each of these to the file of the newest desktop release. */
export function desktopPackageUrl(name: DesktopPackage): string {
  return `https://stellarr.online/desktop-downloads/${name}`;
}

/**
 * The package for the computer this page runs on, or null when there is none,
 * as on a Chromebook. A browser seldom names its Linux distribution, and the
 * AppImage runs on any.
 */
export function ownDesktopPackage(agent = navigator.userAgent): DesktopPackage | null {
  if (/Windows NT/.test(agent)) return "windows";
  if (/Macintosh/.test(agent)) return "macos";
  if (!/Linux x86_64/.test(agent)) return null;
  if (/Ubuntu|Debian/.test(agent)) return "deb";
  return /Fedora/.test(agent) ? "rpm" : "appimage";
}
