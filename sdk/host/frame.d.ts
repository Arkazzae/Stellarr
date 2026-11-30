/** The permissions that change the frame itself: `input.pointerLock`, `clipboard.write` and `display.wakeLock`. */
export const framePermissions: readonly string[];
export interface FrameOptions {
  /** The default frame on the instance's own address, with an opaque origin. False for a dedicated origin. */
  opaque: boolean;
  /** The installed release's manifest permissions, which its owner approved. */
  permissions?: readonly string[];
}
export function frameSandbox(options: FrameOptions): string;
export function frameAllow(options: Pick<FrameOptions, "permissions">): string;
export function frameAttributes(options: FrameOptions): { sandbox: string; allow: string };
export function permissionsPolicy(permissions?: readonly string[]): string;
export function frameHeaders(options: {
  origin: string;
  files?: string;
  connects?: readonly { host: string }[];
  permissions?: readonly string[];
}): Record<string, string>;
export const sdkHeaders: Record<string, string>;
export const embedFrameScript: string;
export function embedDocument(options: { origin: string; connects?: readonly { host: string }[] }): {
  headers: Record<string, string>;
  body: string;
};
