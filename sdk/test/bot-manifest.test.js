import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { botManifestLimit, checkBotManifest } from "../dev/bot-manifest.js";

const { base, cases, rawCases } = JSON.parse(await readFile(new URL("./fixtures/bot-manifest-parity.json", import.meta.url)));
const check = patch => checkBotManifest(JSON.stringify({ ...base, ...patch }));

// The same splice as the Rust test: the base without `without`, then the raw members.
const spliced = ({ without, members }) => {
  const kept = JSON.stringify(Object.fromEntries(Object.entries(base).filter(([key]) => !without.includes(key))));
  const body = kept.slice(1, -1);
  return `{${body}${body && members ? "," : ""}${members}}`;
};

test("bot manifest validation matches the production manifest cases", () => {
  for (const { label, fields, valid } of cases) {
    const problems = check(fields);
    assert.equal(problems.length === 0, valid, label + ": " + problems.join(" | "));
  }
});

test("raw bot manifests match Serde's treatment of duplicate and missing fields", () => {
  for (const item of rawCases) {
    const problems = checkBotManifest(spliced(item));
    assert.equal(problems.length === 0, item.valid, item.label + ": " + problems.join(" | "));
  }
});

test("the fixture covers the boundaries of section 2", () => {
  const labels = [...cases, ...rawCases].map(item => item.label).join("\n");
  for (const word of ["64 bytes", "65 bytes", "240 bytes", "241 bytes", "32 commands", "33 commands", "8 options", "9 options",
    "control character", "unknown root", "unknown author", "unknown command", "unknown option", "duplicate root", "duplicate name in the author",
    "duplicate key in a command", "duplicate key in an option", "protocol 2", "unsupported permission", "empty permissions", "duplicate permissions", "messages.send alone", "mentions.respond alone", "history.read alone", "voice.play alone", "unsupported option type", "author url over http"])
    assert.match(labels, new RegExp(word), word);
});

test("the contract's example is valid", () => {
  assert.deepEqual(checkBotManifest(JSON.stringify(base)), []);
});

test("every violation is reported, each naming its field and its rule", () => {
  const problems = check({
    protocol: 2, id: "Dice", version: "1.0", name: " ", extra: true,
    author: { name: "A", url: "http://a.example", more: 1 },
    permissions: ["commands.respond", "admin"],
    commands: [
      { name: "a", description: "D", options: [{ name: "x", description: "D", type: "float", required: "yes" }] },
      { name: "a", description: "D\u0007", options: [] },
    ],
  });
  const expected = [
    /^protocol: .*integer 1/, /^id: /, /^version: .*SemVer/, /^name: .*blank/, /^extra: unknown field/,
    /^author\.more: unknown field/, /^author\.url: .*https/, /^permissions\[1\]: unsupported permission/,
    /^commands\[0\]\.options\[0\]\.type: .*string, integer, boolean/, /^commands\[0\]\.options\[0\]\.required: /,
    /^commands\[1\]\.name: duplicates commands\[0\]/, /^commands\[1\]\.description: .*control character/,
  ];
  assert.equal(problems.length, expected.length, problems.join("\n"));
  for (const pattern of expected) assert.ok(problems.some(problem => pattern.test(problem)), String(pattern) + "\n" + problems.join("\n"));
});

test("duplicate keys at every level are each named", () => {
  const raw = '{"protocol":1,"protocol":1,"id":"a","version":"1.0.0","name":"N","description":"D",' +
    '"author":{"name":"A","name":"B","url":"https://a.example"},"permissions":["commands.respond"],' +
    '"commands":[{"name":"c","description":"D","description":"E","options":[{"name":"o","description":"D","type":"string","required":true,"type":"string"}]}]}';
  assert.deepEqual(checkBotManifest(raw).sort(), [
    "author.name: duplicate key.", "commands[0].description: duplicate key.", "commands[0].options[0].type: duplicate key.", "protocol: duplicate key.",
  ]);
});

test("the file is limited to 64 KiB and must be UTF-8 JSON", () => {
  assert.equal(botManifestLimit, 65536);
  const padded = size => {
    const text = JSON.stringify(base);
    return Buffer.from(text + " ".repeat(size - Buffer.byteLength(text)));
  };
  assert.deepEqual(checkBotManifest(padded(65536)), []);
  assert.match(checkBotManifest(padded(65537)).join(), /at most 65536 bytes/);
  const invalid = Buffer.from(JSON.stringify(base));
  invalid[invalid.indexOf("Dice Club")] = 0xff;
  assert.match(checkBotManifest(invalid).join(), /UTF-8/);
  assert.match(checkBotManifest(Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from(JSON.stringify(base))])).join(), /JSON/);
  assert.match(checkBotManifest("{").join(), /JSON/);
  assert.match(checkBotManifest("[]").join(), /object/);
  assert.match(checkBotManifest("").join(), /JSON/);
});

const cli = fileURLToPath(new URL("../cli.js", import.meta.url));

async function run(args, files = {}) {
  const dir = await mkdtemp(join(tmpdir(), "stellarr-bot-"));
  try {
    for (const [name, text] of Object.entries(files)) await writeFile(join(dir, name), text);
    const result = spawnSync(process.execPath, [cli, ...args], { cwd: dir, encoding: "utf8" });
    return { status: result.status, out: result.stdout, err: result.stderr };
  } finally { await rm(dir, { recursive: true, force: true }); }
}

test("stellarr bot validate confirms a valid manifest and exits 0", async () => {
  const result = await run(["bot", "validate", "stellarr.bot.json"], { "stellarr.bot.json": JSON.stringify(base) });
  assert.equal(result.status, 0, result.err);
  assert.equal(result.out, "dice 1.0.0 · 1 command\n");
  assert.equal(result.err, "");
});

test("stellarr bot validate says what a bot does besides its commands", async () => {
  for (const [patch, line] of [
    [{ permissions: ["commands.respond", "messages.send"] }, "dice 1.0.0 · 1 command · posts messages of its own\n"],
    [{ permissions: ["messages.send"], commands: [] }, "dice 1.0.0 · posts messages of its own\n"],
    [{ permissions: ["mentions.respond"], commands: [] }, "dice 1.0.0 · answers mentions and replies\n"],
    [{ permissions: ["direct.respond"], commands: [] }, "dice 1.0.0 · answers private messages\n"],
    [{ permissions: ["commands.respond", "history.read"] }, "dice 1.0.0 · 1 command · reads recent messages when it is called\n"],
    [{ permissions: ["commands.respond", "voice.play"] }, "dice 1.0.0 · 1 command · plays in the voice channel it is called from\n"],
  ]) {
    const result = await run(["bot", "validate", "stellarr.bot.json"], { "stellarr.bot.json": JSON.stringify({ ...base, ...patch }) });
    assert.equal(result.status, 0, result.err);
    assert.equal(result.out, line);
  }
});

test("a permission and its commands come together, and the fault names which is missing", () => {
  const known = "commands.respond, messages.send, mentions.respond, history.read, direct.respond, voice.play";
  assert.deepEqual(check({ permissions: [] }), [`permissions: must list at least one of ${known}.`]);
  assert.deepEqual(check({ permissions: ["messages.send"] }), ["permissions: must contain commands.respond when there are commands."]);
  assert.deepEqual(check({ permissions: ["messages.send", "commands.respond"], commands: [] }), ["commands: between 1 and 32 commands, found 0."]);
  assert.deepEqual(check({ permissions: ["messages.read"], commands: [] }), [`permissions[0]: unsupported permission, this version knows ${known}.`]);
  assert.deepEqual(check({ permissions: ["messages.send", "history.read"], commands: [] }), ["permissions: must contain commands.respond or mentions.respond beside history.read."]);
  assert.deepEqual(check({ permissions: ["voice.play"], commands: [] }), ["permissions: must contain commands.respond or mentions.respond beside voice.play."]);
});

test("stellarr bot validate prints every violation and exits 1", async () => {
  const text = JSON.stringify({ ...base, protocol: 2, id: "Dice", extra: 1 });
  const result = await run(["bot", "validate", "bad.json"], { "bad.json": text });
  assert.equal(result.status, 1);
  assert.equal(result.out, "");
  const lines = result.err.trim().split("\n");
  assert.equal(lines.length, 3, result.err);
  assert.ok(lines.every(line => line.startsWith("bad.json: ")), result.err);
});

test("stellarr bot validate refuses a missing file and the wrong arguments", async () => {
  const missing = await run(["bot", "validate", "nothing.json"]);
  assert.equal(missing.status, 1);
  assert.match(missing.err, /Cannot read nothing\.json/);
  for (const args of [["bot"], ["bot", "validate"], ["bot", "check", "a.json"], ["bot", "validate", "a.json", "b.json"]]) {
    const result = await run(args);
    assert.equal(result.status, 1, args.join(" "));
    assert.match(result.out, /stellarr bot validate <manifest file>/);
  }
  const help = await run(["--help"]);
  assert.equal(help.status ?? 0, 0);
  assert.match(help.out, /stellarr bot validate <manifest file>/);
});
