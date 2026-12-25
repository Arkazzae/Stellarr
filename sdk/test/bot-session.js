// What the tests of @stellarr/sdk/bots share: a bot against the fake gateway, and what it logged.
import { connectBot } from "../bots/index.js";
import { ready, startGateway } from "./fake-gateway.js";

export const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

export function recorder() {
  const lines = [];
  const add = level => (...parts) => lines.push(`${level}: ${parts.map(String).join(" ")}`);
  return { lines, info: add("info"), warn: add("warn"), error: add("error"), text: () => lines.join("\n") };
}

// Short timers, so no test waits for the real ones. random() = 0 puts a delay at half its ceiling.
export const quick = { upgradeTimeoutMs: 400, disabledRetryMs: 60, baseMs: 20, maxMs: 80, random: () => 0 };

export async function until(test, what, timeout = 3000) {
  const deadline = Date.now() + timeout;
  while (!test()) {
    if (Date.now() > deadline) throw new Error("timed out waiting for " + what);
    await sleep(5);
  }
}

/** Opens a gateway, and a bot against it that has been given `ready`. */
export async function session(t, { commands = {}, gateway, ready: frame = {}, ...options } = {}) {
  const gw = gateway ?? (await startGateway());
  if (!gateway) t.after(() => gw.close());
  const logs = recorder();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands, logger: logs, internals: quick, ...options });
  const conn = await gw.connection(0);
  conn.send(ready(frame));
  const bot = await pending;
  t.after(() => bot.close());
  return { gw, conn, bot, logs };
}

/** A bot that is still trying: nothing resolves it, so the test stops it by signal. */
export function trying(t, gw, options = {}) {
  const logs = recorder();
  const stop = new AbortController();
  const pending = connectBot({ instance: gw.origin, token: "tok", allowPlaintext: true, commands: {}, logger: logs, internals: quick, signal: stop.signal, ...options });
  pending.catch(() => {});
  t.after(() => stop.abort());
  return { logs, stop, pending };
}
