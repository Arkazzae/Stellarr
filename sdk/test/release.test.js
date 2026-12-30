import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { mkdir, mkdtemp, readFile, readdir, rm, symlink, utimes, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { packageRelease } from "../dev/release.js";

const run = promisify(execFile);
const cli = fileURLToPath(new URL("../cli.js", import.meta.url));
const icon = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aKioAAAAASUVORK5CYII=", "base64");
const manifest = id => ({ protocol: 1, id, name: id.toUpperCase(), description: "Activity fixture.", version: "1.0.0", icon: "art/icon.png" });

async function activity(folder, id, artwork = true) {
  await mkdir(join(folder, "art"), { recursive: true });
  await writeFile(join(folder, "index.html"), "<title>" + id + "</title>");
  await writeFile(join(folder, "script [1].js"), "export const ready = true;");
  const value = manifest(id);
  if (!artwork) delete value.icon;
  await writeFile(join(folder, "stellarr.json"), JSON.stringify(value));
  if (artwork) await writeFile(join(folder, "art", "icon.png"), icon);
}

function zipPaths(bytes) {
  const end = bytes.length - 22;
  assert.equal(bytes.readUInt32LE(end), 0x06054b50, "ZIP end record");
  const paths = [];
  let at = bytes.readUInt32LE(end + 16);
  const count = bytes.readUInt16LE(end + 10);
  for (let index = 0; index < count; index++) {
    assert.equal(bytes.readUInt32LE(at), 0x02014b50, "ZIP entry");
    const size = bytes.readUInt16LE(at + 28);
    paths.push(bytes.subarray(at + 46, at + 46 + size).toString("utf8"));
    at += 46 + size + bytes.readUInt16LE(at + 30) + bytes.readUInt16LE(at + 32);
  }
  return paths;
}

test("independent release builds produce the same listing, entries and digest", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-release-test-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const first = join(folder, "one");
  const second = join(folder, "two");
  const output = join(first, "release output");
  const secondOutput = join(folder, "independent output");
  await activity(first, "one");
  await activity(second, "two");
  await mkdir(output);
  await writeFile(join(output, "not-an-activity.js"), "do not package");
  await mkdir(join(first, "old release"));
  await writeFile(join(first, "old release", "stellarr-release.json"), "{}");

  const items = await packageRelease([second, first], output);
  assert.deepEqual(items.map(item => item.id), ["one", "two"]);
  const firstIndex = await readFile(join(output, "stellarr-release.json"));
  assert.deepEqual(JSON.parse(firstIndex), { protocol: 1, activities: items });
  for (const item of items) {
    const bytes = await readFile(join(output, item.asset));
    assert.equal(bytes.length, item.bytes);
    assert.equal(createHash("sha256").update(bytes).digest("hex"), item.sha256);
    assert.deepEqual(zipPaths(bytes), ["art/icon.png", "index.html", "script [1].js", "stellarr.json"]);
  }

  // The same browser files produce the same archives after an unrelated checkout or mtime change.
  await rm(join(output, "not-an-activity.js"));
  await utimes(join(first, "index.html"), new Date(0), new Date(0));
  await utimes(join(second, "art", "icon.png"), new Date(0), new Date(0));
  assert.deepEqual(await packageRelease([first, second], secondOutput), items);
  assert.deepEqual(await readFile(join(secondOutput, "stellarr-release.json")), firstIndex);
  for (const item of items)
    assert.deepEqual(await readFile(join(secondOutput, item.asset)), await readFile(join(output, item.asset)));

  const existing = await readdir(output);
  await writeFile(join(first, "index.html"), "<title>Unpublished change</title>");
  await assert.rejects(packageRelease([first, first], output), /Duplicate activity ID/);
  assert.deepEqual(await readFile(join(output, "stellarr-release.json")), firstIndex);
  assert.deepEqual(await readdir(output), existing);
  for (const item of items)
    assert.deepEqual(await readFile(join(output, item.asset)), await readFile(join(secondOutput, item.asset)));
});

test("validate and pack require an icon, and accept a valid icon without cover", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-release-cli-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const source = join(folder, "activity");
  const output = join(folder, "release");
  await activity(source, "missing", false);
  for (const args of [["validate"], ["pack", "--out", output]]) {
    await assert.rejects(run(process.execPath, [cli, ...args, "--dir", source]), error =>
      error.code === 1 && /Add an icon path to stellarr.json/.test(error.stderr));
  }
  await activity(source, "valid");
  const validated = await run(process.execPath, [cli, "validate", "--dir", source]);
  assert.match(validated.stdout, /valid 1\.0\.0 · 4 files/);
  const packed = await run(process.execPath, [cli, "pack", "--dir", source, "--out", output]);
  assert.match(packed.stdout, /stellarr-release\.json/);
  assert.equal(JSON.parse(await readFile(join(output, "stellarr-release.json"))).activities[0].id, "valid");
  await assert.rejects(run(process.execPath, [cli, "pack", "--dir", source, "--out", source]), error =>
    error.code === 1 && /separate from the activity root/.test(error.stderr));
});

test("validate and pack respect the target instance's package limit", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-size-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const source = join(folder, "source");
  await activity(source, "large");
  await writeFile(join(source, "map.bin"), Buffer.alloc(1024 * 1024));
  const execute = (args, value) => run(process.execPath, [cli, ...args, "--dir", source], {
    env: { ...process.env, STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB: value },
  });
  for (const args of [["validate"], ["pack", "--out", join(folder, "out")]]) {
    await assert.rejects(execute(args, "1"), /Release exceeds 1 MiB or 8192 files/);
    await execute(args, "2");
  }
  // The inputs fit exactly. Incompressible map data plus ZIP headers no longer do.
  const otherBytes = (await Promise.all(["index.html", "art/icon.png", "stellarr.json", "script [1].js"]
    .map(name => readFile(join(source, name))))).reduce((sum, file) => sum + file.length, 0);
  await writeFile(join(source, "map.bin"), randomBytes(1024 * 1024 - otherBytes));
  await execute(["validate"], "1");
  await assert.rejects(execute(["pack", "--out", join(folder, "out")], "1"), /Release ZIP exceeds the instance's 1 MiB limit/);
  for (const invalid of ["0", "-1", "+1", "1.5", "769", "512MiB", "1e2"])
    await assert.rejects(execute(["validate"], invalid), /STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB must be/);
  await execute(["validate"], " 768 ");
  await execute(["validate"], "");
});

test("validate warns about root-relative src and href in each published HTML file", async t => {
  const source = await mkdtemp(join(tmpdir(), "activity-validate-paths-"));
  t.after(() => rm(source, { recursive: true, force: true }));
  await activity(source, "paths");
  await writeFile(join(source, "index.html"), `<script type="module" src="/assets/game.js"></script>`);
  await writeFile(join(source, "art", "level.HTML"), `
    <link title="Level > Menu" rel="stylesheet"
      HREF = '/assets/level.css?v=2'>
    <img src=/_stellarr-extra/logo.png>
  `);

  const { stdout, stderr } = await run(process.execPath, [cli, "validate", "--dir", source]);
  assert.match(stdout, /paths 1\.0\.0 · 5 files/);
  assert.match(stderr, /index\.html[^\n]*\/assets\/game\.js/);
  assert.match(stderr, /art\/level\.HTML[^\n]*\/assets\/level\.css\?v=2/);
  assert.match(stderr, /art\/level\.HTML[^\n]*\/_stellarr-extra\/logo\.png/);
  assert.match(stderr, /base: "\.\/"/);
});

test("validate ignores reserved, relative and external URLs and markup shown as text", async t => {
  const source = await mkdtemp(join(tmpdir(), "activity-validate-clean-"));
  t.after(() => rm(source, { recursive: true, force: true }));
  await activity(source, "clean");
  await writeFile(join(source, "index.html"), `
    <!-- <img src="/comment.png"> -->
    <script src="/_stellarr/sdk/v1.js"></script>
    <a href="/_stellarr/help">Help</a>
    <script src="./assets/game.js"></script>
    <img src=../art/icon.png data-src="/example.png" title='example: src="/example.png"'>
    <link href="//cdn.example.org/style.css"><a href="https://example.org/help">Help</a>
    <a href="#start">Start</a><img src="data:image/png;base64,AA==">
    <script>const example = '<img src="/from-script.png">';</script>
    <textarea><link href="/from-textarea.css"></textarea>
  `);

  const { stdout, stderr } = await run(process.execPath, [cli, "validate", "--dir", source]);
  assert.match(stdout, /clean 1\.0\.0 · 4 files/);
  assert.equal(stderr, "");
});

test("validate and pack name every file they leave out, and package unknown types as binary data", async t => {
  const folder = await mkdtemp(join(tmpdir(), "activity-release-files-"));
  t.after(() => rm(folder, { recursive: true, force: true }));
  const source = join(folder, "activity");
  const output = join(folder, "release");
  await activity(source, "files");
  await mkdir(join(source, "packs"));
  await writeFile(join(source, "packs", "level.sep"), Buffer.alloc(1024, 7));
  await writeFile(join(source, "packs", "Rock.KTX2"), "texture");
  await writeFile(join(source, "README"), "notes");
  await writeFile(join(source, ".DS_Store"), "finder");
  await mkdir(join(source, ".git"));
  await writeFile(join(source, ".git", "HEAD"), "ref");
  await mkdir(join(source, "node_modules", "lib"), { recursive: true });
  await writeFile(join(source, "node_modules", "lib", "index.js"), "");
  await writeFile(join(source, "package.json"), "{}");
  await mkdir(join(source, "old"));
  await writeFile(join(source, "old", "stellarr-release.json"), "{}");
  await writeFile(join(source, "old", "files-0123456789abcdef.zip"), "archive");
  await symlink(join(source, "index.html"), join(source, "linked.html"));

  const { stdout, stderr } = await run(process.execPath, [cli, "validate", "--dir", source]);
  assert.match(stdout, /files 1\.0\.0 · 7 files/);
  for (const line of [
    "Not published: .DS_Store (the name starts with a dot).",
    "Not published: .git/ (the name starts with a dot).",
    "Not published: linked.html (it is a symbolic link or not a regular file).",
    "Not published: node_modules/ (the name is reserved).",
    "Not published: old/ (it holds a release (stellarr-release.json)).",
    "Not published: package.json (the name is reserved).",
    "Served as application/octet-stream, (no extension) has no type of its own: README.",
    "Served as application/octet-stream, .sep has no type of its own: packs/level.sep.",
    "Served as application/octet-stream, .ktx2 has no type of its own: packs/Rock.KTX2.",
  ]) assert.ok(stderr.split("\n").includes(line), line + "\n" + stderr);

  const packed = await run(process.execPath, [cli, "pack", "--dir", source, "--out", output]);
  assert.equal(packed.stderr, stderr);
  const [{ asset }] = JSON.parse(await readFile(join(output, "stellarr-release.json"))).activities;
  assert.deepEqual(zipPaths(await readFile(join(output, asset))),
    ["README", "art/icon.png", "index.html", "packs/Rock.KTX2", "packs/level.sep", "script [1].js", "stellarr.json"]);
  // The release folder inside the activity is named the next time instead of packaged.
  const again = await run(process.execPath, [cli, "validate", "--dir", source]);
  assert.match(again.stderr, /^Not published: old\/ \(it holds a release/m);
  await mkdir(join(source, "dist"));
  const nested = await run(process.execPath, [cli, "pack", "--dir", source, "--out", join(source, "dist")]);
  assert.match(nested.stderr, /^Not published: dist\/ \(it is the release output folder\)\.$/m);
});
