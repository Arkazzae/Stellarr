// What a bot reads while it answers somebody (section 5, "Conversations", of sdk/BOT-CONTRACT.md): the messages and
// the files of one interaction, over HTTP with the bot's credential, from the instance's own origin alone.

/** The entry of `ready.features` of an instance on which people can call a bot and a bot can read. */
export const conversationFeature = "conversations";

const reasons = {
  interaction_ended: "it can no longer be answered: its window ended, or something it rests on was taken back",
  not_permitted: "the manifest its server accepted has no \"history.read\"",
  bot_disabled: "the bot is disabled on the instance",
  attachment_limit: "the files asked for in this interaction are over the instance's limit",
  rate_limited: "the bot has read as much as it may for now, and the wait would go past the window",
  not_found: "there is no such message or file for this interaction",
  unauthorized: "the instance does not accept this token",
  invalid_request: "the instance refused the options",
  unsupported: "this instance is older than bots that read",
  closed: "the bot is closed"
};
const ofStatus = { 400: "invalid_request", 401: "unauthorized", 404: "not_found" };

/** Why `history` or `attachment` did not end with what was asked for. */
export class ReadError extends Error {
  constructor(code, { detail, retryAfterMs, cause } = {}) {
    super(`${detail ?? reasons[code] ?? "the instance refused the read"} (${code}).`, cause === undefined ? undefined : { cause });
    this.name = "ReadError";
    this.code = code;
    if (retryAfterMs !== undefined) this.retryAfterMs = retryAfterMs;
  }
}

const filled = value => typeof value === "string" && value !== "";
const wrong = detail => new ReadError("invalid_request", { detail });

/**
 * The reads of one interaction. `request` is `fetch` with the dialer's TLS settings, `supported` says whether the
 * instance has the feature, `left` how many milliseconds the interaction has, and `ended` is its AbortController: a
 * read that finds it over aborts it.
 */
export class Reader {
  constructor({ origin, token, request, supported, left, ended, id, messageId }) {
    this.base = `${origin}/api/bot/interactions/${encodeURIComponent(id)}/`;
    this.token = token;
    this.request = request;
    this.supported = supported;
    this.left = left;
    this.ended = ended;
    this.messageId = messageId;
    this.message = null;
    this.repliedTo = null;
  }

  async history({ limit, before } = {}) {
    if (limit !== undefined && !(Number.isInteger(limit) && limit >= 1 && limit <= 100)) throw wrong("`limit` must be a whole number from 1 to 100");
    if (before !== undefined && !filled(before)) throw wrong("`before` must be the id of a message, or left out");
    const query = new URLSearchParams(Object.entries({ limit, before }).filter(([, value]) => value !== undefined));
    const page = await this.read(`messages${query.size ? `?${query}` : ""}`, response => response.json());
    const messages = page.messages.toReversed();
    if (before === undefined && this.messageId !== undefined) {
      this.message = messages.find(message => message.id === this.messageId) ?? null;
      this.repliedTo = page.repliedTo ?? null;
    }
    return { ...page, messages };
  }

  async attachment(file, { preview = false } = {}) {
    const id = typeof file === "string" ? file : file?.id;
    if (!filled(id)) throw wrong("the first argument must be an attachment of a message, or its id");
    return this.read(`attachments/${encodeURIComponent(id)}${preview ? "?preview=1" : ""}`, async response => ({
      bytes: Buffer.from(await response.arrayBuffer()),
      type: response.headers.get("content-type") ?? "application/octet-stream"
    }));
  }

  /** Reads `path`, waiting for the rate as long as the interaction lasts. */
  async read(path, take) {
    if (!this.supported()) throw new ReadError("unsupported");
    const { signal } = this.ended;
    for (;;) {
      signal.throwIfAborted();
      let failure;
      try {
        // Not followed, so that the token goes nowhere but to the instance.
        const response = await this.request(this.base + path, { headers: { Authorization: `Bearer ${this.token}` }, redirect: "manual", signal });
        if (response.status === 200) return await take(response);
        failure = await refusal(response);
      } catch (error) {
        signal.throwIfAborted();
        throw new ReadError("failed", { detail: `the instance could not be asked: ${error?.cause?.code ?? error?.message ?? error}`, cause: error });
      }
      if (failure.code === "interaction_ended") this.ended.abort(failure);
      if (failure.code !== "rate_limited" || !(failure.retryAfterMs < this.left())) throw failure;
      await pause(failure.retryAfterMs, signal);
    }
  }
}

async function refusal(response) {
  const text = await response.text();
  let code;
  try { code = JSON.parse(text).code; } catch { /* not the instance's own answer */ }
  if (!filled(code)) code = ofStatus[response.status];
  if (code === undefined) return new ReadError("failed", { detail: `the instance answered ${response.status}` });
  const seconds = Number(response.headers.get("retry-after"));
  return new ReadError(code, seconds > 0 ? { retryAfterMs: seconds * 1000 } : {});
}

/** Waits `ms`, or rejects with the signal's reason when the interaction ends first. */
function pause(ms, signal) {
  return new Promise((resolve, reject) => {
    const over = () => { clearTimeout(timer); reject(signal.reason); };
    const timer = setTimeout(() => { signal.removeEventListener("abort", over); resolve(); }, ms);
    signal.addEventListener("abort", over, { once: true });
  });
}
