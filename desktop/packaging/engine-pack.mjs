#!/usr/bin/env node
// Unpacks the activity engine that packaging/engine/cef.json pins into the
// folder the packages take it from:
//
//   node packaging/engine-pack.mjs <linux64|macosarm64|windows64> [out] [--archive FILE] [--cache DIR]
//
// Run from desktop/. `out` defaults to target/ship. It gets engine/, CEF's
// runtime files and nothing else (never chrome-sandbox, the bootstrap
// executables or the import library), and licences/ with CEF's licence and
// Chromium's credits. On Windows the helper is CEF's bootstrap, which sets up
// the sandbox and then loads the library of its own name beside it, so run
// this after building stellarr-engine-helper into `out`: the bootstrap
// replaces the built stellarr-engine-helper.exe, the built
// stellarr_engine_helper.dll becomes stellarr-engine-helper.dll, and
// chrome_elf.dll, which the bootstrap loads from its own folder, joins them.
// On macOS `out` gets "Stellarr Engine.app" instead of engine/, with the
// helper built there before; see engine/macos.mjs.
// The archive comes from --archive, else from the cache
// folder (default target/cef), else from CEF's build server into that cache;
// its size and SHA-256 must match the pin either way. Linux's libraries come
// with their debug information (libcef.so is 1.5 GB of it) and leave
// stripped, which takes binutils' `strip`.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import * as macos from "./engine/macos.mjs";

const here = path.dirname(fileURLToPath(import.meta.url));
const pin = JSON.parse(fs.readFileSync(path.join(here, "engine", "cef.json"), "utf8"));
const SERVER = "https://cef-builds.spotifycdn.com/";
// No other host serves these archives. The waits, in seconds, between tries of
// the download: a fault of three minutes must not end a build that has already
// run for twenty. One try may take ten minutes.
const WAITS = [10, 30, 60, 90];
const TRY_LIMIT_MS = 600_000;

// The runtime files each platform needs; the pack fails without one.
const REQUIRED = {
  linux64: ["libcef.so", "libvk_swiftshader.so", "libvulkan.so.1", "vk_swiftshader_icd.json", "v8_context_snapshot.bin"],
  windows64: ["libcef.dll", "chrome_elf.dll", "d3dcompiler_47.dll", "vk_swiftshader.dll", "vk_swiftshader_icd.json", "vulkan-1.dll", "v8_context_snapshot.bin"],
};
const RESOURCES = ["icudtl.dat", "resources.pak", "chrome_100_percent.pak", "chrome_200_percent.pak"];
// What never enters the pack: the setuid sandbox helper, CEF's Windows
// bootstrap executables, the import library and debug symbols.
const LEFT_OUT = /^(chrome-sandbox|bootstrapc?\.exe|libcef\.lib)$|\.(pdb|sym)$/;
// The app's own languages, with Chromium's gendered variants of each.
const LOCALE = /^(de|en-US|pl)(_(FEMININE|MASCULINE|NEUTER))?\.pak$/;

function fail(message) {
  console.error(`engine-pack: ${message}`);
  process.exit(1);
}

function options(argv) {
  const positional = [];
  const named = {};
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith("--")) named[argv[i].slice(2)] = argv[++i];
    else positional.push(argv[i]);
  }
  return { positional, named };
}

async function sha256(file) {
  const hash = createHash("sha256");
  await pipeline(fs.createReadStream(file), hash);
  return hash.digest("hex");
}

/// The pinned archive, checked: the one given, the cached one or a download.
async function archive(platform, given, cache) {
  const want = pin.archives[platform];
  const matches = async (file) =>
    fs.existsSync(file) && fs.statSync(file).size === want.bytes && (await sha256(file)) === want.sha256;
  if (given) {
    if (!(await matches(given))) fail(`${given} is not ${want.name} (size or SHA-256 differs from cef.json)`);
    return given;
  }
  const file = path.join(cache, want.name);
  if (await matches(file)) return file;
  fs.mkdirSync(cache, { recursive: true });
  const url = SERVER + encodeURIComponent(want.name);
  console.log(`engine-pack: downloading ${url}`);
  let lastError;
  for (let attempt = 0; attempt <= WAITS.length; attempt++) {
    if (attempt > 0) await sleep(WAITS[attempt - 1] * 1000);
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(TRY_LIMIT_MS) });
      if (!response.ok) throw new Error(`HTTP ${response.status}`);
      await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(`${file}.part`));
      fs.renameSync(`${file}.part`, file);
      if (await matches(file)) return file;
      throw new Error("size or SHA-256 differs from cef.json");
    } catch (error) {
      lastError = error;
      const cause = error.cause?.code ?? error.cause?.message;
      console.warn(`engine-pack: try ${attempt + 1} of ${WAITS.length + 1} failed: ${error.message}${cause ? ` (${cause})` : ""}`);
      fs.rmSync(file, { force: true });
      fs.rmSync(`${file}.part`, { force: true });
    }
  }
  fail(`could not download ${want.name}: ${lastError.message}`);
}

function run(command, args, cwd) {
  const result = spawnSync(command, args, { cwd, stdio: "inherit", shell: process.platform === "win32" });
  return result.status === 0;
}

/// Unpacks the archive into `dir`. Windows' own tar may lack bzip2, so there
/// 7-Zip goes first when it is installed, as on CI's images.
function unpack(file, dir) {
  fs.rmSync(dir, { recursive: true, force: true });
  fs.mkdirSync(dir, { recursive: true });
  const absolute = path.resolve(file);
  if (process.platform === "win32") {
    // The first pass leaves the inner .tar in `dir`, the second unpacks it.
    const tar = path.basename(file).replace(/\.bz2$/, "");
    if (run("7z", ["x", "-y", "-o.", `"${absolute}"`], dir) && run("7z", ["x", "-y", "-o.", `"${tar}"`], dir)) {
      fs.rmSync(path.join(dir, tar), { force: true });
      return;
    }
    console.warn("engine-pack: 7-Zip did not unpack the archive; trying tar");
  }
  if (!run("tar", ["-xjf", absolute], dir)) fail(`could not unpack ${file}`);
}

function copy(from, to) {
  fs.mkdirSync(path.dirname(to), { recursive: true });
  fs.copyFileSync(from, to);
  fs.chmodSync(to, 0o644);
}

/// Fills `out`/engine for Linux or Windows from the unpacked archive.
function folder(platform, root, release, out) {
  const engine = path.join(out, "engine");
  fs.rmSync(engine, { recursive: true, force: true });
  for (const name of fs.readdirSync(release)) {
    const from = path.join(release, name);
    if (LEFT_OUT.test(name) || !fs.statSync(from).isFile()) continue;
    copy(from, path.join(engine, name));
  }
  if (platform === "linux64") {
    for (const name of fs.readdirSync(engine).filter((n) => /\.so(\.\d+)*$/.test(n))) {
      if (!run("strip", ["--strip-unneeded", path.join(engine, name)])) fail(`could not strip ${name}`);
    }
  }
  const resources = path.join(root, "Resources");
  for (const name of RESOURCES) copy(path.join(resources, name), path.join(engine, name));
  for (const name of fs.readdirSync(path.join(resources, "locales"))) {
    if (LOCALE.test(name)) copy(path.join(resources, "locales", name), path.join(engine, "locales", name));
  }
  for (const name of REQUIRED[platform]) {
    if (!fs.existsSync(path.join(engine, name))) fail(`${name} is missing from ${platform}'s Release folder`);
  }
  for (const name of ["de.pak", "en-US.pak", "pl.pak"]) {
    if (!fs.existsSync(path.join(engine, "locales", name))) fail(`locales/${name} is missing`);
  }
  if (fs.existsSync(path.join(engine, "chrome-sandbox"))) fail("chrome-sandbox entered the pack");

  if (platform === "windows64") {
    const built = path.join(out, "stellarr_engine_helper.dll");
    if (!fs.existsSync(built)) fail(`${built} is missing: build stellarr-engine-helper into ${out} first`);
    copy(path.join(release, "bootstrap.exe"), path.join(out, "stellarr-engine-helper.exe"));
    copy(built, path.join(out, "stellarr-engine-helper.dll"));
    copy(path.join(release, "chrome_elf.dll"), path.join(out, "chrome_elf.dll"));
  }
  return engine;
}

async function main() {
  const { positional, named } = options(process.argv.slice(2));
  const [platform, out = "target/ship"] = positional;
  if (!pin.archives[platform]) fail("usage: engine-pack.mjs <linux64|macosarm64|windows64> [out] [--archive FILE] [--cache DIR]");
  const file = await archive(platform, named.archive, named.cache ?? "target/cef");

  const scratch = path.join(out, ".engine-unpack");
  unpack(file, scratch);
  const root = path.join(scratch, pin.archives[platform].name.replace(/\.tar\.bz2$/, ""));
  if (!fs.existsSync(path.join(root, "Release"))) fail(`${file} holds no ${path.basename(root)}/Release`);

  const release = path.join(root, "Release");
  const engine = platform === "macosarm64" ? macos.application(release, out, copy) : folder(platform, root, release, out);

  const licences = path.join(out, "licences");
  copy(path.join(root, "LICENSE.txt"), path.join(licences, "CEF-LICENSE.txt"));
  copy(path.join(root, "CREDITS.html"), path.join(licences, "CHROMIUM-CREDITS.html"));
  fs.rmSync(scratch, { recursive: true, force: true });

  let files = 0;
  let bytes = 0;
  const walk = (dir) => {
    for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
      const at = path.join(dir, entry.name);
      if (entry.isDirectory()) walk(at);
      else {
        files += 1;
        bytes += fs.statSync(at).size;
      }
    }
  };
  walk(engine);
  console.log(`engine-pack: CEF ${pin.version} for ${platform} in ${engine}: ${files} files, ${(bytes / 1e6).toFixed(0)} MB`);
}

await main();
