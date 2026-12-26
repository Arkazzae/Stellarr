import { authorUrl, semver } from "./files.js";

/**
 * `stellarr.bot.json`, checked as `api/crates/server/src/bots/manifest.rs`
 * checks it (`parse`), and held to it by sdk/test/fixtures/bot-manifest-parity.json.
 * Unlike the activity manifest this one refuses unknown fields at every level,
 * and unlike `manifestOf` it collects every violation instead of stopping at
 * the first: `stellarr bot validate` names each one. The Rust side stops at the
 * first fault; the two agree on whether a manifest is valid, not on the count.
 */

/** `MAX_BYTES` in manifest.rs. */
export const botManifestLimit = 64 * 1024;
/** `PERMISSIONS` in manifest.rs. */
const respond = "commands.respond";
export const sendPermission = "messages.send";
export const mentionPermission = "mentions.respond";
export const historyPermission = "history.read";
export const directPermission = "direct.respond";
export const voicePermission = "voice.play";
const permissionNames = [respond, sendPermission, mentionPermission, historyPermission, directPermission, voicePermission];
/** `OptionKind` in manifest.rs. */
const optionTypes = ["string", "integer", "boolean"];
/** `MAX_COMMANDS` and `MAX_OPTIONS` in manifest.rs. */
const maxCommands = 32;
const maxOptions = 8;
/** `NAME_BYTES` and `DESCRIPTION_BYTES` in manifest.rs. */
const nameBytes = 64;
const descriptionBytes = 240;

const utf8 = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const manifestFields = ["protocol", "id", "version", "name", "description", "author", "permissions", "commands"];
const authorFields = ["name", "url"];
const commandFields = ["name", "description", "options"];
const optionFields = ["name", "description", "type", "required"];

const isObject = value => value?.kind === "object";
const isArray = value => value?.kind === "array";
const isString = value => value?.kind === "string";

// JSON.parse has checked the grammar by the time this runs. It keeps only the
// last of two equal keys, so the tree is read from the source: objects keep
// every member, in order, and numbers keep their token (Serde takes `1.0` and
// `1e0` for a float, not for the integer 1).
function readTree(source) {
  let index = 0;
  const skip = () => { while (" \t\r\n".includes(source[index]) && index < source.length) index++; };
  const string = () => {
    const start = index++;
    while (source[index] !== '"') index += source[index] === "\\" ? 2 : 1;
    return JSON.parse(source.slice(start, ++index));
  };
  const value = () => {
    skip();
    const c = source[index];
    if (c === "{") {
      index++;
      const members = [];
      for (skip(); source[index] !== "}"; skip()) {
        if (source[index] === ",") { index++; skip(); }
        const key = string();
        skip(); index++;
        members.push({ key, value: value() });
      }
      index++;
      return { kind: "object", members };
    }
    if (c === "[") {
      index++;
      const items = [];
      for (skip(); source[index] !== "]"; skip()) {
        if (source[index] === ",") index++;
        items.push(value());
      }
      index++;
      return { kind: "array", items };
    }
    if (c === '"') return { kind: "string", text: string() };
    const start = index;
    while (index < source.length && !",]} \t\r\n".includes(source[index])) index++;
    const token = source.slice(start, index);
    return token === "true" || token === "false" ? { kind: "boolean", token } : token === "null" ? { kind: "null" } : { kind: "number", token };
  };
  return value();
}

const blank = text => !/\P{White_Space}/u.test(text);
// Cc, which is what `char::is_control` is in Rust.
const hasControl = text => /[\u0000-\u001f\u007f-\u009f]/.test(text);

function describe(value) {
  return value === undefined ? "missing" : value.kind === "object" ? "an object" : value.kind === "array" ? "a list" : value.kind === "null" ? "null" : "a " + value.kind;
}

/** A name or a description: `text_rule` in manifest.rs. */
function checkText(problems, path, value, maximum) {
  if (!isString(value)) return problems.push(`${path}: expected text, found ${describe(value)}.`);
  if (blank(value.text)) problems.push(`${path}: must not be blank.`);
  if (Buffer.byteLength(value.text) > maximum) problems.push(`${path}: must be at most ${maximum} UTF-8 bytes.`);
  if (hasControl(value.text)) problems.push(`${path}: must not contain a control character.`);
}

/** A slug: `slug` in manifest.rs, `^[a-z][a-z0-9-]{0,31}$`. */
function checkSlug(problems, path, value) {
  if (!isString(value)) return problems.push(`${path}: expected text, found ${describe(value)}.`);
  if (!/^[a-z][a-z0-9-]{0,31}$/.test(value.text))
    problems.push(`${path}: must be 1 to 32 characters of a-z, 0-9 and -, starting with a letter.`);
}

/** The members of an object, with unknown fields, duplicates and missing fields reported. */
function members(problems, path, value, fields) {
  const found = new Map();
  for (const { key, value: member } of value.members) {
    const name = path + key;
    if (!key.isWellFormed()) problems.push(`${path}${JSON.stringify(key)}: contains an invalid Unicode escape.`);
    else if (!fields.includes(key)) problems.push(`${name}: unknown field.`);
    else if (found.has(key)) problems.push(`${name}: duplicate key.`);
    else found.set(key, member);
  }
  for (const field of fields) if (!found.has(field)) problems.push(`${path}${field}: missing.`);
  return found;
}

/** Every string in the tree must be well formed: Serde refuses a lone surrogate escape. */
function checkWellFormed(problems, path, value) {
  if (isString(value) && !value.text.isWellFormed()) problems.push(`${path}: contains an invalid Unicode escape.`);
  else if (isArray(value)) value.items.forEach((item, at) => checkWellFormed(problems, `${path}[${at}]`, item));
  else if (isObject(value)) for (const { key, value: member } of value.members) checkWellFormed(problems, `${path}.${key}`, member);
}

function checkUnique(problems, path, names, kind) {
  const first = new Map();
  names.forEach((name, at) => {
    if (name === undefined) return;
    if (first.has(name)) problems.push(`${path}[${at}].name: duplicates ${path}[${first.get(name)}] (${kind} names must be unique).`);
    else first.set(name, at);
  });
}

function checkOption(problems, path, option) {
  if (!isObject(option)) return problems.push(`${path}: expected an object, found ${describe(option)}.`);
  const found = members(problems, path + ".", option, optionFields);
  if (found.has("name")) checkSlug(problems, path + ".name", found.get("name"));
  if (found.has("description")) checkText(problems, path + ".description", found.get("description"), descriptionBytes);
  const type = found.get("type");
  if (type !== undefined && (!isString(type) || !optionTypes.includes(type.text)))
    problems.push(`${path}.type: must be ${optionTypes.join(", ")}.`);
  const required = found.get("required");
  if (required !== undefined && required.kind !== "boolean") problems.push(`${path}.required: expected true or false, found ${describe(required)}.`);
  return found.get("name")?.text;
}

function checkCommand(problems, path, command) {
  if (!isObject(command)) return problems.push(`${path}: expected an object, found ${describe(command)}.`);
  const found = members(problems, path + ".", command, commandFields);
  if (found.has("name")) checkSlug(problems, path + ".name", found.get("name"));
  if (found.has("description")) checkText(problems, path + ".description", found.get("description"), descriptionBytes);
  const options = found.get("options");
  if (options !== undefined) {
    if (!isArray(options)) problems.push(`${path}.options: expected a list, found ${describe(options)}.`);
    else {
      if (options.items.length > maxOptions) problems.push(`${path}.options: at most ${maxOptions} options, found ${options.items.length}.`);
      const names = options.items.map((option, at) => checkOption(problems, `${path}.options[${at}]`, option));
      checkUnique(problems, path + ".options", names, "option");
    }
  }
  return found.get("name")?.text;
}

/**
 * Every way `bytes` (a Buffer, or the text) breaks section 2 of
 * sdk/BOT-CONTRACT.md; an empty list is a valid manifest.
 */
export function checkBotManifest(bytes) {
  const size = typeof bytes === "string" ? Buffer.byteLength(bytes) : bytes.length;
  if (size > botManifestLimit) return [`file: at most ${botManifestLimit} bytes, found ${size}.`];
  let source;
  try { source = typeof bytes === "string" ? bytes : utf8.decode(bytes); } catch { return ["file: not valid UTF-8."]; }
  try { JSON.parse(source); } catch (error) { return ["file: not valid JSON: " + error.message]; }
  const tree = readTree(source);
  if (!isObject(tree)) return [`file: expected a JSON object, found ${describe(tree)}.`];

  const problems = [];
  const found = members(problems, "", tree, manifestFields);
  for (const [key, value] of found) checkWellFormed(problems, key, value);

  const protocol = found.get("protocol");
  if (protocol !== undefined && !(protocol.kind === "number" && protocol.token === "1"))
    problems.push("protocol: must be the integer 1.");
  if (found.has("id")) checkSlug(problems, "id", found.get("id"));
  const version = found.get("version");
  if (version !== undefined && !(isString(version) && semver(version.text))) problems.push("version: must be a SemVer version.");
  if (found.has("name")) checkText(problems, "name", found.get("name"), nameBytes);
  if (found.has("description")) checkText(problems, "description", found.get("description"), descriptionBytes);

  const author = found.get("author");
  if (author !== undefined) {
    if (!isObject(author)) problems.push(`author: expected an object, found ${describe(author)}.`);
    else {
      const fields = members(problems, "author.", author, authorFields);
      if (fields.has("name")) checkText(problems, "author.name", fields.get("name"), nameBytes);
      const url = fields.get("url");
      if (url !== undefined && !(isString(url) && authorUrl(url.text))) problems.push("author.url: must be an https:// link of printable ASCII with a lowercase DNS host, at most 2048 bytes.");
    }
  }

  // Whether the manifest asks to answer commands, once its list can be read.
  let answers;
  const permissions = found.get("permissions");
  if (permissions !== undefined) {
    if (!isArray(permissions)) problems.push(`permissions: expected a list, found ${describe(permissions)}.`);
    else {
      const seen = new Set();
      permissions.items.forEach((item, at) => {
        if (!isString(item) || !permissionNames.includes(item.text))
          problems.push(`permissions[${at}]: unsupported permission, this version knows ${permissionNames.join(", ")}.`);
        else if (seen.has(item.text)) problems.push(`permissions[${at}]: duplicates an earlier entry.`);
        else seen.add(item.text);
      });
      if (!permissions.items.length) problems.push(`permissions: must list at least one of ${permissionNames.join(", ")}.`);
      else answers = seen.has(respond);
      // What may be read is read while answering, and a voice channel is joined when somebody
      // in it calls, so a bot nobody can call has no use for either.
      for (const name of [historyPermission, voicePermission])
        if (seen.has(name) && !seen.has(respond) && !seen.has(mentionPermission))
          problems.push(`permissions: must contain ${respond} or ${mentionPermission} beside ${name}.`);
    }
  }

  const commands = found.get("commands");
  if (commands !== undefined) {
    if (!isArray(commands)) problems.push(`commands: expected a list, found ${describe(commands)}.`);
    else {
      // This permission is what delivers commands, so neither is without the other.
      const count = commands.items.length;
      if (answers === false && count > 0) problems.push(`permissions: must contain ${respond} when there are commands.`);
      if (count > maxCommands || (answers && count < 1)) problems.push(`commands: between 1 and ${maxCommands} commands, found ${count}.`);
      const names = commands.items.map((command, at) => checkCommand(problems, `commands[${at}]`, command));
      checkUnique(problems, "commands", names, "command");
    }
  }
  return problems;
}
