// How Stellarr frames an activity: the iframe's attributes and the headers of
// the files the frame loads. The web client, `stellarr dev` and the paired
// preview take them from here. The server writes the same values in
// api/crates/server/src/activities/live.rs, and
// sdk/test/fixtures/frame-parity.json holds both to the same cases.
//
// An instance frames a release in one of two ways:
// - opaque, the default: the files come from the instance's own address under
//   /_activity/<key>/ and the frame has no allow-same-origin, so its origin is
//   opaque. Browser storage, cookies, service workers and shared workers are
//   unavailable there; `session.progress` keeps saves.
// - dedicated, with STELLARR_ACTIVITY_DOMAIN: each release has an origin of its
//   own, with its own storage.

const sandbox = ["allow-scripts", "allow-forms", "allow-presentation", "allow-downloads"];
const features = ["autoplay", "encrypted-media", "fullscreen", "picture-in-picture"];
// Never delegated, whatever the manifest says.
const denied = ["microphone", "camera", "display-capture"];

/**
 * What a declared permission adds to the frame once the instance owner has
 * installed the release that declares it. Undeclared, each stays off.
 */
const grants = [
  { permission: "input.pointerLock", sandbox: "allow-pointer-lock" },
  { permission: "clipboard.write", feature: "clipboard-write" },
  { permission: "display.wakeLock", feature: "screen-wake-lock" },
];

/** The permissions that change the frame itself rather than an SDK call. */
export const framePermissions = grants.map(grant => grant.permission);

const declared = (permissions, grant) => permissions.includes(grant.permission);

/** The iframe's `sandbox`: what the frame may do, in the order the server writes it. */
export function frameSandbox({ opaque, permissions = [] }) {
  const tokens = opaque ? [...sandbox] : [sandbox[0], "allow-same-origin", ...sandbox.slice(1)];
  for (const grant of grants) if (grant.sandbox && declared(permissions, grant)) tokens.push(grant.sandbox);
  return tokens.join(" ");
}

/** The iframe's `allow`: the features the page delegates to the frame. */
export function frameAllow({ permissions = [] }) {
  const delegated = [...features];
  for (const grant of grants) if (grant.feature && declared(permissions, grant)) delegated.push(grant.feature);
  return delegated.join("; ");
}

export function frameAttributes({ opaque, permissions = [] }) {
  return { sandbox: frameSandbox({ opaque, permissions }), allow: frameAllow({ permissions }) };
}

/** `Permissions-Policy` of every file of the frame: never the devices, and a granted feature for the frame alone. */
export function permissionsPolicy(permissions = []) {
  const entries = denied.map(feature => feature + "=()");
  for (const grant of grants) {
    if (grant.feature) entries.push(grant.feature + (declared(permissions, grant) ? "=(self)" : "=()"));
  }
  return entries.join(", ");
}

const directive = (name, ...sources) => [name, ...sources.flat().filter(Boolean)].join(" ");

/**
 * The headers of a file the frame loads, without its type and length. `files`
 * is the frame's package address, `<origin>/_activity/<key>/`, in the opaque
 * frame; leave it out for a dedicated origin. `origin` is the page that frames
 * the activity.
 */
export function frameHeaders({ origin, files, connects = [], permissions = [] }) {
  const external = connects.map(entry => "https://" + entry.host);
  if (files) {
    const sdk = origin + "/_stellarr/sdk/";
    return {
      "Access-Control-Allow-Origin": "*",
      // A cross-origin frame reads these of a range it asked for.
      "Access-Control-Expose-Headers": "Content-Range, Accept-Ranges",
      "Content-Security-Policy": [
        directive("sandbox", frameSandbox({ opaque: true, permissions })),
        directive("default-src", "'none'"),
        directive("script-src", files, sdk, "'unsafe-inline'", "'wasm-unsafe-eval'", external),
        directive("style-src", files, "'unsafe-inline'", external),
        directive("img-src", files, origin + "/assets/", "data:", "blob:", external),
        directive("media-src", files, "blob:", external),
        directive("font-src", files, "data:", external),
        // blob: lets a loader that fetches a URL read what `session.assets.url()` made in this frame.
        directive("connect-src", files, sdk, "blob:", external),
        directive("worker-src", files, "blob:"),
        directive("frame-src", external.length ? external : "'none'"),
        directive("frame-ancestors", origin),
        directive("base-uri", "'none'"),
        directive("form-action", "'none'"),
        directive("object-src", "'none'"),
      ].join("; "),
      "Referrer-Policy": "strict-origin",
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
      "Permissions-Policy": permissionsPolicy(permissions),
    };
  }
  return {
    "Cache-Control": "no-store",
    "Content-Security-Policy": [
      directive("default-src", "'self'", external),
      directive("script-src", "'self'", "'unsafe-inline'", "'wasm-unsafe-eval'", external),
      directive("style-src", "'self'", "'unsafe-inline'", external),
      directive("img-src", "'self'", "data:", "blob:", origin + "/assets/", external),
      directive("media-src", "'self'", "blob:", external),
      // What default-src gives, and blob: as in the opaque frame.
      directive("connect-src", "'self'", "blob:", external),
      directive("worker-src", "'self'", "blob:"),
      directive("frame-ancestors", origin),
      directive("object-src", "'none'"),
      directive("base-uri", "'none'"),
      directive("form-action", "'none'"),
    ].join("; "),
    "X-Content-Type-Options": "nosniff",
    "Referrer-Policy": "strict-origin-when-cross-origin",
    "Permissions-Policy": permissionsPolicy(permissions),
  };
}

/** The SDK modules the opaque frame imports from `<origin>/_stellarr/sdk/`. */
export const sdkHeaders = {
  "Content-Type": "text/javascript",
  "Access-Control-Allow-Origin": "*",
  "Cache-Control": "no-cache",
  "X-Content-Type-Options": "nosniff",
};

/** `/_stellarr/sdk/embed-frame.js`: postMessage must come from the provider's immediate parent. */
export const embedFrameScript = `import { attachEmbed } from "./media.js"; window.mountStellarrEmbed = attachEmbed;`;

/**
 * `<files>_stellarr/embed.html`, the page the opaque frame's embeds run in:
 * only Stellarr's scripts, framing the approved hosts other than the instance.
 */
export function embedDocument({ origin, connects = [] }) {
  const hosts = connects.map(entry => "https://" + entry.host).filter(host => host !== origin);
  return {
    headers: {
      "Content-Type": "text/html; charset=utf-8",
      "Content-Security-Policy": [
        directive("default-src", "'none'"),
        directive("script-src", origin + "/_stellarr/sdk/embed-frame.js", origin + "/_stellarr/sdk/media.js"),
        directive("style-src", "'unsafe-inline'"),
        directive("frame-src", hosts.length ? hosts : "'none'"),
        directive("frame-ancestors", origin),
        directive("base-uri", "'none'"),
        directive("form-action", "'none'"),
      ].join("; "),
      "Referrer-Policy": "strict-origin",
      "Cache-Control": "no-store",
      "X-Content-Type-Options": "nosniff",
      "Permissions-Policy": denied.map(feature => feature + "=()").join(", "),
    },
    body: `<!doctype html><html><head><script type="module" src="/_stellarr/sdk/embed-frame.js"></script><title>Embed</title></head><body style="margin:0;height:100vh"></body></html>`,
  };
}
