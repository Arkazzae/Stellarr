// The runtime's own WebSocket, optionally given a certificate authority.
//
// Node's global WebSocket accepts a `dispatcher` in its options, which is how its TLS settings are
// reached, but the runtime exports no way to build one. The one it uses for its own fetch is a
// plain undici `Agent` kept under a well-known symbol, and that Agent's class builds another with
// a `ca`. That is an undocumented seam of the runtime, measured on Node 22.23.5 and 24.17.0. When
// it is not there, or is not what is expected (a proxy agent installed by the application, a test
// double), `ca` fails with an Error instead of connecting unverified. There is no way to switch
// verification off.
//
// In short: `ca` relies on the runtime's undocumented global dispatcher and fails closed where it is absent;
// it was measured only on Node 22.23.5 and 24.17.0.

const slots = [Symbol.for("undici.globalDispatcher.2"), Symbol.for("undici.globalDispatcher.1")];

function agentClass() {
  // Reading the property is what makes the runtime create its dispatcher.
  void globalThis.WebSocket;
  for (const slot of slots) {
    const found = globalThis[slot]?.constructor;
    if (found?.name === "Agent" && typeof found === "function") return found;
  }
  throw new Error(
    "connectBot: `ca` cannot be applied on this runtime, because its WebSocket exposes no way to add a certificate authority " +
    "(the application replaced the global dispatcher, or the runtime is not Node 22 or later). Nothing was connected. " +
    "Set NODE_EXTRA_CA_CERTS to the authority's file and start the process again instead."
  );
}

function authorities(ca) {
  const list = Array.isArray(ca) ? ca : [ca];
  if (list.length === 0 || list.some(item => !(typeof item === "string" || Buffer.isBuffer(item) || item instanceof Uint8Array) || item.length === 0))
    throw new Error("connectBot: `ca` must be a PEM certificate or authority (a string or Buffer), or a list of them.");
  return list.map(item => (typeof item === "string" ? item : Buffer.from(item)));
}

/**
 * Returns `{ open(url, headers, offered), request, close() }`. `open` makes a WebSocket carrying `headers` and the
 * bot subprotocol, or those that are `offered`; `request` is `fetch` over the same TLS settings. With `ca`, every socket of this dialer verifies the instance against that authority
 * alone (as Node's `ca` option does, it replaces the public ones). Call `close` when the bot stops for good.
 */
export function createDialer({ protocols, ca }) {
  let agent = null;
  let closed = false;
  if (ca !== undefined && ca !== null) {
    const Agent = agentClass();
    agent = new Agent({ connect: { ca: [...authorities(ca)] } });
  }
  return {
    open(url, headers, offered = protocols) {
      if (closed) throw new Error("connectBot: the bot is closed.");
      const options = { protocols: offered, headers };
      if (agent) options.dispatcher = agent;
      return new WebSocket(url, options);
    },
    request(url, options) {
      return fetch(url, agent ? { ...options, dispatcher: agent } : options);
    },
    close() {
      const done = agent;
      agent = null;
      closed = true;
      return done ? Promise.resolve(done.destroy()).catch(() => {}) : Promise.resolve();
    }
  };
}
