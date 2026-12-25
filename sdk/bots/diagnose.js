// Why a connection could not be opened, in words the bot's operator can act on. The runtime's WebSocket says only
// that it failed, so the gateway is asked once over plain HTTP: at the same origin, with no credential, and
// without following a redirect.
import { gatewayPath } from "./address.js";

// api/crates/websocket/src/handshake.rs: what the gateway says to a request that is no upgrade.
const notAnUpgrade = "Not a WebSocket upgrade";

const untrusted = new Set(["DEPTH_ZERO_SELF_SIGNED_CERT", "SELF_SIGNED_CERT_IN_CHAIN", "UNABLE_TO_VERIFY_LEAF_SIGNATURE", "UNABLE_TO_GET_ISSUER_CERT", "UNABLE_TO_GET_ISSUER_CERT_LOCALLY", "CERT_SIGNATURE_FAILURE"]);
const silent = new Set(["ETIMEDOUT", "EHOSTUNREACH", "ENETUNREACH", "EHOSTDOWN", "UND_ERR_CONNECT_TIMEOUT", "UND_ERR_HEADERS_TIMEOUT"]);

function ofFailure({ origin }, error, ca) {
  const cause = error?.cause ?? error;
  const code = cause?.code ?? cause?.errors?.[0]?.code;
  const { hostname } = new URL(origin);
  if (code === "ENOTFOUND" || code === "EAI_AGAIN") return `the name ${hostname} does not resolve. Check the address, and the network of the machine this bot runs on.`;
  if (code === "ECONNREFUSED") return `nothing listens at ${origin}. Check the address and its port, and that the instance is running.`;
  if (silent.has(code) || error?.name === "TimeoutError") return `${origin} does not answer. Check the address, and that no firewall is in the way.`;
  if (untrusted.has(code)) return ca
    ? `the certificate of ${origin} is neither the one given as \`ca\` nor signed by it.`
    : `the certificate of ${origin} is not signed by an authority this machine trusts. Pass the certificate, or its authority, as \`ca\`.`;
  if (code === "CERT_HAS_EXPIRED") return `the certificate of ${origin} has expired.`;
  if (code === "ERR_TLS_CERT_ALTNAME_INVALID") return `the certificate of ${origin} is for another name.`;
  if (code === "EPROTO" || code?.startsWith?.("ERR_SSL_")) return `${origin} does not speak TLS on that port. An instance on your own network without HTTPS needs http:// and allowPlaintext: true.`;
  return `${origin} could not be reached (${code ?? cause?.message ?? "no cause given"}).`;
}

function redirected(response, { origin }) {
  let to = "";
  try {
    const target = new URL(response.headers.get("location"), origin);
    if (target.origin !== origin) to = ` to ${target.origin}`;
  } catch { /* no address to name */ }
  return `${origin} redirects${to}. A redirect is never followed, so that the token goes nowhere else. Give the address the instance itself answers at.`;
}

/** `request` is `fetch` with the dialer's own TLS settings. */
export async function diagnose(address, { request, ca, timeoutMs }) {
  const { origin } = address;
  let response, text;
  try {
    response = await request(origin + gatewayPath, { redirect: "manual", signal: AbortSignal.timeout(timeoutMs) });
    if (response.status === 400) text = await response.text();
    else await response.body?.cancel();
  } catch (error) {
    return ofFailure(address, error, ca);
  }
  const { status } = response;
  if (status >= 300 && status < 400) return redirected(response, address);
  if (text?.trim() === notAnUpgrade) return `${origin} is an instance, but the WebSocket does not get through to it. A reverse proxy in front of it must pass WebSocket upgrades on for ${gatewayPath}, and the Authorization header with them.`;
  if (status === 429) {
    const seconds = Number(response.headers.get("retry-after"));
    return `the instance refuses this machine for now, after too many attempts that failed${seconds > 0 ? `; it listens again in ${seconds} s` : ""}.`;
  }
  if (status === 404) return `there is no bot gateway at ${origin}: it is not a Stellarr instance, or one from before bots.`;
  if (status >= 500) return `${origin} answers ${status}: the instance is starting, or does not run behind its proxy.`;
  return `${origin} answers ${status} where the bot gateway should be. Something else is at this address, or stands in front of the instance.`;
}
