// The text of a message as the instance measures it, how to cut a long one into messages, and how to show a text
// somebody else wrote as they wrote it.

/** The most UTF-16 units of a message, once it is trimmed: of a command's reply, and of one the bot sends on its own. */
export const messageUnits = 2000;
/** The most of an answer to somebody who called the bot. What is over 20,000 has to be fenced code, which the instance checks. */
export const answerUnits = 100000;

// Mirrors `trimmed` in api/crates/server/src/messages/mod.rs, `trim_matches(char::is_whitespace)`: the Unicode
// White_Space set. It is not what JavaScript's `trim()` strips (that has U+0085 missing and U+FEFF extra).
const whiteSpace = /[\t-\r \u0085\u00a0\u1680\u2000-\u200a\u2028\u2029\u202f\u205f\u3000]/;
const lineEnd = /[\n\r\u0085\u2028\u2029]/;

/** `text` as the instance stores it: with no white space at either end. */
export function trimmed(text) {
  let start = 0, end = text.length;
  while (start < end && whiteSpace.test(text[start])) start++;
  while (end > start && whiteSpace.test(text[end - 1])) end--;
  return text.slice(start, end);
}

const characters = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** The last place at or before `limit` where a unit of `kind` stands, or -1. */
function last(text, limit, kind) {
  for (let at = limit; at > 0; at--) if (kind.test(text[at])) return at;
  return -1;
}

/** Where to cut a text that has no white space in reach: before the character that would not fit whole. */
function insideWord(text, limit) {
  const start = characters.segment(text.slice(0, 2 * limit)).containing(limit).index;
  // An odd number of backslashes before the cut: the last one belongs to the character after it.
  const escaping = /\\*$/.exec(text.slice(0, start))[0].length % 2;
  if (start > escaping) return start - escaping;
  // One character longer than a message. Its code points are kept whole at least.
  return /[\udc00-\udfff]/.test(text[limit]) && limit > 1 ? limit - 1 : limit;
}

/**
 * Cuts `text` into parts of at most `limit` UTF-16 units: at a line end when that leaves a part at least half full,
 * then at white space, then between two characters. Parts are trimmed and never blank; a blank text has none.
 */
export function splitText(text, limit = messageUnits) {
  if (typeof text !== "string") throw new TypeError("splitText: the text must be a string.");
  if (!Number.isInteger(limit) || limit < 1) throw new TypeError("splitText: the limit must be a whole number of at least 1.");
  const parts = [];
  let rest = trimmed(text);
  while (rest.length > limit) {
    const line = last(rest, limit, lineEnd);
    const space = last(rest, limit, whiteSpace);
    const at = line >= limit / 2 ? line : space > 0 ? space : insideWord(rest, limit);
    parts.push(trimmed(rest.slice(0, at)));
    rest = trimmed(rest.slice(at));
  }
  if (rest) parts.push(rest);
  return parts;
}

/**
 * `text` with a backslash before every character that would format it, so that a message shows it as it is: no
 * emphasis, spoiler, code, server emoji or link. For text that is not the bot's own. Mirrors `escapeMarkup` in
 * web/src/stellarr/lib/messages/inline.ts, without the mentions that a bot's message never has.
 */
export function escapeText(text) {
  if (typeof text !== "string") throw new TypeError("escapeText: the text must be a string.");
  return text
    .replace(/[\\`*_~|[\]]/g, "\\$&")
    .replace(/:(?=[a-zA-Z0-9_-]{2,64}:)/g, "\\:")
    .replace(/(https?):\/\//gi, "$1\\://");
}
