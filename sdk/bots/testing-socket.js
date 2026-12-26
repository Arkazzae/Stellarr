// The server's side of a WebSocket (RFC 6455), as small as a test needs: text and close frames out (unmasked),
// masked client frames in, text and binary. The runtime has a client only. `bots/testing.js` and the SDK's own tests use it.
import { createHash } from "node:crypto";

const GUID = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

function frame(opcode, payload) {
  const length = payload.length;
  const head = length < 126 ? Buffer.from([0x80 | opcode, length])
    : length < 65536 ? Buffer.from([0x80 | opcode, 126, length >> 8, length & 255])
    : Buffer.concat([Buffer.from([0x80 | opcode, 127]), (() => { const b = Buffer.alloc(8); b.writeBigUInt64BE(BigInt(length)); return b; })()]);
  return Buffer.concat([head, payload]);
}

/** One accepted WebSocket. `received` holds the JSON frames the client sent, `closedWith` its close code. */
export class Connection {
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
    this.binary = [];
    this.isBinary = false;
    this.listener = null;
    this.binaryListener = null;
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
    if (opcode <= 2) {
      if (opcode !== 0) this.isBinary = opcode === 2;
      this.fragments.push(payload);
      if (!fin) return;
      const message = Buffer.concat(this.fragments);
      this.fragments = [];
      if (this.isBinary) {
        this.binary.push(message);
        this.binaryListener?.(message);
        this.#wake();
        return;
      }
      const text = message.toString("utf8");
      this.raw.push(text);
      try { this.received.push(JSON.parse(text)); } catch { this.received.push({ unreadable: text }); }
      this.listener?.(this.received.at(-1));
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

  /** Calls `listener` with every frame the client sends from now on. */
  listen(listener) { this.listener = listener; }
  /** The same for every binary message, as a Buffer; `binary` holds them all. */
  listenBinary(listener) { this.binaryListener = listener; }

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

/** Answers an upgrade request with 101 and `protocol`, and returns its Connection. */
export function accept(request, socket, protocol) {
  const answer = createHash("sha1").update(request.headers["sec-websocket-key"] + GUID).digest("base64");
  socket.write(
    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n" +
    `Sec-WebSocket-Accept: ${answer}\r\n${protocol ? `Sec-WebSocket-Protocol: ${protocol}\r\n` : ""}\r\n`
  );
  return new Connection(socket, request);
}

/** The subprotocols an upgrade request offers. */
export const offered = request => String(request.headers["sec-websocket-protocol"] ?? "").split(",").map(item => item.trim()).filter(Boolean);
