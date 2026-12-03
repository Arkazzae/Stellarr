// A minimal RFC 6455 server standing in for the instance's /hubs/bots, for tests only.
// It is deliberately small: text and close frames out (unmasked), masked client frames in.
import { createHash } from "node:crypto";
import { createServer as createHttp } from "node:http";
import { createServer as createHttps } from "node:https";

const GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

function frame(opcode, payload) {
  const length = payload.length;
  const head = length < 126 ? Buffer.from([0x80 | opcode, length])
    : length < 65536 ? Buffer.from([0x80 | opcode, 126, length >> 8, length & 255])
    : Buffer.concat([Buffer.from([0x80 | opcode, 127]), (() => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(length)); return b; })()]);
  return Buffer.concat([head, payload]);
}

/** One accepted WebSocket. `received` holds the JSON frames the client sent, `closedWith` its close code. */
class Connection {
  constructor(socket, request) {
    this.socket = socket;
    this.request = request;
    this.received = [];
    this.raw = [];
    this.closedWith = null;
    this.ended = false;
    this.waiters = [];
    this.buffer = Buffer.alloc(0);
    this.sentClose = false;
    this.fragments = [];
    socket.on("data", chunk => { this.buffer = Buffer.concat([this.buffer, chunk]); this.#parse(); });
    socket.on("close", () => { this.ended = true; this.#wake(); });
    socket.on("error", () => {});
  }

  #parse() {
    for (;;) {
      const b = this.buffer;
      if (b.length < 2) return;
      const fin = (b[0] & 0x80) !== 0;
      const opcode = b[0] & 15;
      const masked = (b[1] & 0x80) !== 0;
      let length = b[1] & 127;
      let at = 2;
      if (length === 126) { if (b.length < 4) return; length = b.readUInt16BE(2); at = 4; }
      else if (length === 127) { if (b.length < 10) return; length = Number(b.readBigUInt64BE(2)); at = 10; }
      const total = at + (masked ? 4 : 0) + length;
      if (b.length < total) return;
      const mask = masked ? b.subarray(at, at + 4) : null;
      const payload = Buffer.from(b.subarray(at + (masked ? 4 : 0), total));
      if (mask) for (let i = 0; i < payload.length; i++) payload[i] ^= mask[i & 3];
      this.buffer = b.subarray(total);
      this.#frame(fin, opcode, payload);
    }
  }

  #frame(fin, opcode, payload) {
    if (opcode === 0 || opcode === 1) {
      this.fragments.push(payload);
      if (!fin) return;
      const text = Buffer.concat(this.fragments).toString("utf8");
      this.fragments = [];
      this.raw.push(text);
      try { this.received.push(JSON.parse(text)); } catch { this.received.push({ unreadable: text }); }
    } else if (opcode === 8) {
      this.closedWith = payload.length >= 2 ? payload.readUInt16BE(0) : 1005;
      if (!this.sentClose) { this.sentClose = true; this.socket.write(frame(8, payload.subarray(0, 2))); }
      this.socket.end();
    } else if (opcode === 9) this.socket.write(frame(10, payload));
    this.#wake();
  }

  #wake() {
    for (const waiter of [...this.waiters]) waiter();
  }

  /** Sends an object as one JSON text frame. */
  send(value) { this.sendText(JSON.stringify(value)); }
  sendText(text) { if (!this.ended) this.socket.write(frame(1, Buffer.from(text))); }
  /** A protocol Ping, which the runtime answers by itself and shows to nobody. */
  protocolPing() { this.socket.write(frame(9, Buffer.alloc(0))); }

  /** Sends a close frame and waits for the client's echo, as a real server does. */
  close(code = 1000, reason = "") {
    if (this.ended || this.sentClose) return;
    this.sentClose = true;
    const body = Buffer.alloc(2 + Buffer.byteLength(reason));
    body.writeUInt16BE(code);
    body.write(reason, 2);
    this.socket.write(frame(8, body));
    setTimeout(() => this.socket.destroy(), 1000).unref();
  }

  /** Writes a close frame and destroys the socket at once, as a proxy that gives up may: the client never gets to answer. */
  closeAbruptly(code, reason = "") {
    const body = Buffer.alloc(2 + Buffer.byteLength(reason));
    body.writeUInt16BE(code);
    body.write(reason, 2);
    this.sentClose = true;
    this.socket.write(frame(8, body), () => this.socket.destroy());
  }

  /** Drops the TCP connection with no closing handshake. */
  drop() { this.socket.destroy(); }

  /** Resolves with the first received frame after `from` for which `test` holds. */
  async frame(test, { from = 0, timeout = 3000 } = {}) {
    const find = () => this.received.slice(from).find(test);
    return this.until(find, timeout, "a matching frame");
  }

  async until(find, timeout = 3000, what = "a condition") {
    const found = find();
    if (found) return found;
    return new Promise((resolve, reject) => {
      const done = () => {
        const value = find();
        if (!value) return;
        clearTimeout(timer);
        this.waiters.splice(this.waiters.indexOf(done), 1);
        resolve(value);
      };
      const timer = setTimeout(() => {
        this.waiters.splice(this.waiters.indexOf(done), 1);
        reject(new Error(`timed out waiting for ${what}; received ${JSON.stringify(this.received)}`));
      }, timeout);
      this.waiters.push(done);
    });
  }

  async hasEnded(timeout = 3000) {
    await this.until(() => this.ended || undefined, timeout, "the connection to end");
    return true;
  }
}

/**
 * Starts a gateway on a free loopback port. `plan` is a queue of what to do with the next upgrades:
 * "accept" (the default when empty), { status, headers } to refuse, "silent" to never answer, or
 * a function (request, socket) -> one of those.
 */
export async function startGateway({ tls, protocol } = {}) {
  const gateway = {
    upgrades: [],
    connections: [],
    plan: [],
    plainRequests: 0,
    waiters: [],
    async connection(index = 0, timeout = 3000) {
      const deadline = Date.now() + timeout;
      while (!gateway.connections[index]) {
        if (Date.now() > deadline) throw new Error(`connection ${index} never arrived (${gateway.upgrades.length} upgrades)`);
        await new Promise(resolve => setTimeout(resolve, 5));
      }
      return gateway.connections[index];
    },
    async upgrade(index = 0, timeout = 3000) {
      const deadline = Date.now() + timeout;
      while (!gateway.upgrades[index]) {
        if (Date.now() > deadline) throw new Error(`upgrade ${index} never arrived`);
        await new Promise(resolve => setTimeout(resolve, 5));
      }
      return gateway.upgrades[index];
    }
  };
  const sockets = new Set();
  const server = tls ? createHttps(tls, (_, response) => { gateway.plainRequests++; response.end(); }) : createHttp((_, response) => { gateway.plainRequests++; response.end(); });
  server.on("connection", socket => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });
  server.on("secureConnection", socket => { sockets.add(socket); socket.on("close", () => sockets.delete(socket)); });
  server.on("upgrade", (request, socket) => {
    socket.on("error", () => {});
    gateway.upgrades.push({ url: request.url, headers: request.headers, at: Date.now() });
    let action = gateway.plan.length ? gateway.plan.shift() : "accept";
    if (typeof action === "function") action = action(request, socket);
    if (action === "silent") return;
    if (action !== "accept") {
      const { status = 401, headers = {} } = action;
      const lines = Object.entries(headers).map(([name, value]) => `${name}: ${value}\r\n`).join("");
      socket.end(`HTTP/1.1 ${status} Refused\r\n${lines}Content-Length: 0\r\nConnection: close\r\n\r\n`);
      return;
    }
    const key = request.headers["sec-websocket-key"];
    const offered = String(request.headers["sec-websocket-protocol"] ?? "").split(",").map(item => item.trim()).filter(Boolean);
    const chosen = protocol ?? offered[0];
    const accept = createHash("sha1").update(key + GUID).digest("base64");
    socket.write(
      "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
      `Sec-WebSocket-Accept: ${accept}\r\n${chosen ? `Sec-WebSocket-Protocol: ${chosen}\r\n` : ""}\r\n`
    );
    const connection = new Connection(socket, request);
    gateway.connections.push(connection);
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  const { port } = server.address();
  gateway.port = port;
  gateway.host = `127.0.0.1:${port}`;
  gateway.origin = `${tls ? "https" : "http"}://127.0.0.1:${port}`;
  gateway.close = async () => {
    for (const socket of sockets) socket.destroy();
    await new Promise(resolve => server.close(resolve));
  };
  return gateway;
}

/** A `ready` frame with short intervals, the way a test wants it. */
export function ready(overrides = {}) {
  return {
    type: "ready",
    instanceId: "i1",
    appId: "a7",
    serverTime: "2026-11-26T11:59:40Z",
    pingIntervalMs: 20000,
    maxFrameBytes: 32768,
    revisionGraceDays: 30,
    revisions: { current: "1.0.0", pinned: ["1.0.0"] },
    features: [],
    ...overrides
  };
}

export function invoke(overrides = {}) {
  return {
    type: "command.invoke",
    interactionId: "q9",
    installationId: "n4",
    serverId: "s2",
    channelId: "c8",
    actorId: "u3",
    manifestVersion: "1.0.0",
    name: "rzut",
    args: { dice: "2d6" },
    expiresAt: new Date(Date.now() + 15000).toISOString(),
    ttlMs: 15000,
    ...overrides
  };
}
