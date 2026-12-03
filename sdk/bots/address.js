// Where a worker may connect (section 5, "Scheme", of sdk/BOT-CONTRACT.md).
// `wss://` always. `ws://` only when the worker says so and the host is one that never leaves
// the machine's own network: loopback, a private range or a name of one label (a sibling container).

export const gatewayPath = "/hubs/bots";
export const subprotocol = "stellarr.bot.v1";

const plaintextHint = "Plain ws:// needs allowPlaintext: true and a loopback address, a private address or a host name of one label.";

function ipv4(host) {
  const parts = host.split(".");
  if (parts.length !== 4 || parts.some(part => !/^\d{1,3}$/.test(part))) return null;
  const bytes = parts.map(Number);
  return bytes.every(byte => byte <= 255) ? bytes : null;
}

function ipv6(host) {
  // `new URL` writes an IPv6 host in its compressed hexadecimal form, an embedded IPv4 tail included.
  const halves = host.split("::");
  if (halves.length > 2) return null;
  const side = text => (text === "" ? [] : text.split(":"));
  const head = side(halves[0]);
  const tail = halves.length === 2 ? side(halves[1]) : [];
  const groups = halves.length === 2 ? [...head, ...Array(Math.max(0, 8 - head.length - tail.length)).fill("0"), ...tail] : head;
  if (groups.length !== 8 || groups.some(group => !/^[0-9a-f]{1,4}$/i.test(group))) return null;
  return groups.map(group => parseInt(group, 16));
}

function sameMachineOrNetworkV4([a, b]) {
  return a === 127 || a === 10 || (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) || (a === 169 && b === 254);
}

/** True for a host a plaintext connection is allowed to: see the file's header. */
export function isLocalHost(hostname) {
  const host = hostname.toLowerCase();
  if (host.startsWith("[") && host.endsWith("]")) {
    const groups = ipv6(host.slice(1, -1));
    if (!groups) return false;
    const [g0, , , , , g5, g6, g7] = groups;
    if (groups.slice(0, 7).every(group => group === 0) && groups[7] === 1) return true; // ::1
    if ((g0 & 0xfe00) === 0xfc00) return true; // fc00::/7
    if ((g0 & 0xffc0) === 0xfe80) return true; // fe80::/10
    // ::ffff:a.b.c.d, which `new URL` writes as ::ffff:xxxx:xxxx
    if (groups.slice(0, 5).every(group => group === 0) && g5 === 0xffff)
      return sameMachineOrNetworkV4([g6 >> 8, g6 & 255, g7 >> 8, g7 & 255]);
    return false;
  }
  const bytes = ipv4(host);
  if (bytes) return sameMachineOrNetworkV4(bytes);
  // One label: no dot. A trailing dot makes a name fully qualified, which is not a container's name.
  return host.length > 0 && !host.includes(".");
}

/**
 * The gateway's WebSocket address for `input`, or an Error saying what to change.
 * Nothing here touches the network.
 */
export function gatewayAddress(input, { allowPlaintext = false } = {}) {
  if (typeof input !== "string" || input.trim() === "")
    throw new Error("connectBot: `instance` must be the instance's address, for example https://stellarr.example.");
  let url;
  try { url = new URL(input.trim()); }
  catch { throw new Error("connectBot: `instance` is not an address: " + input); }
  const scheme = url.protocol;
  if (!["https:", "wss:", "http:", "ws:"].includes(scheme))
    throw new Error(`connectBot: \`instance\` must start with https:// or wss://, found ${scheme}//.`);
  if (url.username || url.password)
    throw new Error("connectBot: `instance` must not carry a user name or password; the token goes in `token`.");
  if (url.search || url.hash || (url.pathname !== "/" && url.pathname !== ""))
    throw new Error("connectBot: `instance` is the instance's origin only, with no path, query or fragment.");
  const secure = scheme === "https:" || scheme === "wss:";
  if (!secure) {
    if (allowPlaintext !== true)
      throw new Error(`connectBot: ${url.origin} is not encrypted. Use https:// or wss://. ${plaintextHint}`);
    if (!isLocalHost(url.hostname))
      throw new Error(`connectBot: ${url.hostname} is not a loopback address, a private address or a host name of one label, so plain ws:// is refused. Use https:// or wss://.`);
  }
  return { url: `${secure ? "wss" : "ws"}://${url.host}${gatewayPath}`, origin: `${secure ? "https" : "http"}://${url.host}`, secure };
}
