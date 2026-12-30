#!/usr/bin/env node
import { readFile, realpath } from "node:fs/promises";
import { parseArgs } from "node:util";
import { checkBotManifest, directPermission, historyPermission, mentionPermission, sendPermission, voicePermission } from "./dev/bot-manifest.js";
import { describeFiles, readRelease } from "./dev/files.js";
import { warnAboutHtmlPaths } from "./dev/html-paths.js";
import { packageRelease } from "./dev/release.js";
import { startLocal } from "./dev/local.js";

const warnAll = lines => { for (const line of lines) console.warn(line); };

const usage = [
  "stellarr dev [--dir <published folder>] [--port <port>] [--mode personal|voice] [--dedicated-origin]",
  "stellarr dev [--dir <published folder>] --instance <origin> [--pair | --stop <invite>]",
  "stellarr validate [--dir <published folder>]",
  "stellarr pack [--dir <published folder> ...] [--out <release folder>]",
  "stellarr bot validate <manifest file>",
  "STELLARR_ACTIVITY_PACKAGE_LIMIT_MIB sets the release limit for local dev, validate and pack (1–768, default 256).",
].join("\n");

// `stellarr bot validate <file>`: every fault of a stellarr.bot.json, one to a line.
async function validateBot(file) {
  let bytes;
  try { bytes = await readFile(file); } catch (error) { throw new Error("Cannot read " + file + ": " + (error.code ?? error.message)); }
  const problems = checkBotManifest(bytes);
  if (problems.length) {
    for (const problem of problems) console.error(file + ": " + problem);
    process.exitCode = 1;
    return;
  }
  const manifest = JSON.parse(bytes.toString("utf8"));
  const { commands, permissions } = manifest;
  const does = [];
  if (commands.length) does.push(commands.length + (commands.length === 1 ? " command" : " commands"));
  if (permissions.includes(mentionPermission)) does.push("answers mentions and replies");
  if (permissions.includes(directPermission)) does.push("answers private messages");
  if (permissions.includes(historyPermission)) does.push("reads recent messages when it is called");
  if (permissions.includes(voicePermission)) does.push("plays in the voice channel it is called from");
  if (permissions.includes(sendPermission)) does.push("posts messages of its own");
  console.log(manifest.id + " " + manifest.version + " · " + does.join(" · "));
}

async function main() {
  const { positionals, values } = parseArgs({ allowPositionals: true, options: {
    dir: { type: "string", multiple: true }, out: { type: "string" }, port: { type: "string" }, mode: { type: "string" },
    instance: { type: "string" }, stop: { type: "string" }, pair: { type: "boolean" }, help: { type: "boolean" },
    "dedicated-origin": { type: "boolean" },
  } });
  if (positionals[0] === "bot") {
    if (values.help || positionals[1] !== "validate" || positionals.length !== 3) {
      console.log(usage);
      if (!values.help) process.exitCode = 1;
      return;
    }
    await validateBot(positionals[2]);
    return;
  }
  const command = positionals.join(" ");
  if (values.help || !["dev", "validate", "pack"].includes(command)) {
    console.log(usage);
    if (!values.help) process.exitCode = 1;
    return;
  }
  const directories = values.dir ?? ["."];
  const instance = values.instance !== undefined;
  const paired = instance || values.stop !== undefined || values.pair;
  const dedicated = values["dedicated-origin"] === true;
  if (command !== "dev" && (paired || values.port !== undefined || values.mode !== undefined || dedicated))
    throw new Error("--instance, --pair, --stop, --port, --mode and --dedicated-origin are options for stellarr dev.");
  if (command !== "pack" && values.out !== undefined) throw new Error("--out is an option for stellarr pack.");
  if (command === "pack") {
    const output = values.out ?? ".stellarr-release";
    if (!output.trim()) throw new Error("Choose a nonempty release output folder.");
    const report = directories.length > 1
      ? (dir, files) => warnAll(describeFiles(files).map(line => dir + ": " + line))
      : (_, files) => warnAll(describeFiles(files));
    const activities = await packageRelease(directories, output, { report });
    console.log("Release in " + output + ": " + activities.map(item => item.asset).join(", ") + " and stellarr-release.json");
    return;
  }
  if (directories.length !== 1) throw new Error(command + " accepts one activity folder.");
  const root = await realpath(directories[0]);
  if (command === "validate") {
    const release = await readRelease(root);
    warnAboutHtmlPaths(release.assets);
    warnAll(describeFiles(release));
    console.log(release.manifest.id + " " + release.manifest.version + " · " + release.assets.size + " files");
    return;
  }
  if (instance) {
    if (values.port !== undefined || values.mode !== undefined || dedicated)
      throw new Error("--port, --mode and --dedicated-origin are only available in a local preview.");
    if (values.stop === "") throw new Error("Enter the tester invitation to stop.");
    const { registerPreview } = await import("./dev/pairing-cli.js");
    await registerPreview({ instance: values.instance, dir: root, stop: values.stop, pair: values.pair });
    return;
  }
  if (paired) throw new Error("--stop and --pair require --instance.");
  const port = values.port ?? "4174";
  if (!/^\d+$/.test(port)) throw new Error("Invalid port.");
  const { origin, manifest } = await startLocal(root, Number(port), { mode: values.mode, dedicated });
  console.log(manifest.name + " — " + origin + "/");
  console.log(dedicated
    ? "The activity has an origin of its own, as on an instance with STELLARR_ACTIVITY_DOMAIN."
    : "The activity runs as on a default instance: an opaque origin without browser storage (keep saves in session.progress). Add --dedicated-origin to preview an instance with STELLARR_ACTIVITY_DOMAIN.");
}
main().catch(error => { console.error(error.message); process.exitCode = 1; });
