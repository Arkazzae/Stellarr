// A server standing in for the instance's /hubs/bots, for tests only: it does what the test tells it.
import { createServer as createHttp } from "node:http";
import { createServer as createHttps } from "node:https";
import { accept, offered } from "../bots/testing-socket.js";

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
    plainHeaders: [],
    /** How a request that is no upgrade is answered. */
    plain: (_, response) => response.end(),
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
  const plain = (request, response) => {
    gateway.plainRequests++;
    gateway.plainHeaders.push(request.headers);
    gateway.plain(request, response);
  };
  const server = tls ? createHttps(tls, plain) : createHttp(plain);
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
    const connection = accept(request, socket, protocol ?? offered(request)[0]);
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
