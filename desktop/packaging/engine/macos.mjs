// The macOS side of packaging/engine-pack.mjs: the activity engine as an
// application of its own, which Stellarr.app holds in Contents/Frameworks.
//
//   Stellarr Engine.app/Contents
//     Info.plist              no Dock icon, the app's version and languages
//     MacOS/                  the built stellarr-engine-helper
//     Frameworks/             CEF's framework: the library, Chromium's
//                             sandbox and its resources
//
// It leaves signed from the inside out, without a certificate: Apple silicon
// runs nothing unsigned. Whoever copies it into the app signs only the app
// around it, never with --deep, which would replace these signatures.
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";

export const NAME = "Stellarr Engine.app";
const FRAMEWORK = "Chromium Embedded Framework";
const HELPER = "stellarr-engine-helper";

// All the framework needs; the pack fails without one. What stays behind is
// the compiled code of Chromium's own pages and its other languages.
const LIBRARIES = ["libcef_sandbox.dylib", "libvk_swiftshader.dylib", "libvulkan.dylib", "vk_swiftshader_icd.json"];
const RESOURCES = [
  "Info.plist", "icudtl.dat", "resources.pak", "chrome_100_percent.pak", "chrome_200_percent.pak",
  "gpu_shader_cache.bin", "v8_context_snapshot.arm64.bin",
];
const LANGUAGES = ["de", "en", "pl"].flatMap((language) =>
  ["", "_FEMININE", "_MASCULINE", "_NEUTER"].map((variant) => `${language}${variant}.lproj/locale.pak`));

function match(file, pattern) {
  const found = fs.readFileSync(file, "utf8").match(pattern);
  if (!found) throw new Error(`${file} holds no ${pattern}`);
  return found[1];
}

function plist() {
  const version = match("crates/app/Cargo.toml", /^version = "([\d.]+)"/m);
  const system = match(".cargo/config.toml", /^MACOSX_DEPLOYMENT_TARGET = "([\d.]+)"/m);
  return `<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key><string>en</string>
	<key>CFBundleExecutable</key><string>${HELPER}</string>
	<key>CFBundleIdentifier</key><string>online.stellarr.Stellarr.engine</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundleLocalizations</key><array><string>en</string><string>pl</string><string>de</string></array>
	<key>CFBundleName</key><string>Stellarr Engine</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>${version}</string>
	<key>CFBundleVersion</key><string>${version}</string>
	<key>LSMinimumSystemVersion</key><string>${system}</string>
	<key>LSUIElement</key><true/>
</dict>
</plist>
`;
}

/// Makes the application in `out` from the archive's `release` folder and
/// the helper built into `out`; returns its path. Needs macOS for codesign.
export function application(release, out, copy) {
  const app = path.join(out, NAME);
  fs.rmSync(app, { recursive: true, force: true });
  const from = path.join(release, `${FRAMEWORK}.framework`);
  const framework = path.join(app, "Contents/Frameworks", `${FRAMEWORK}.framework`);
  const files = [
    FRAMEWORK,
    ...LIBRARIES.map((name) => `Libraries/${name}`),
    ...[...RESOURCES, ...LANGUAGES].map((name) => `Resources/${name}`),
  ];
  for (const name of files) copy(path.join(from, name), path.join(framework, name));
  const helper = path.join(app, "Contents/MacOS", HELPER);
  copy(path.join(out, HELPER), helper);
  fs.chmodSync(helper, 0o755);
  fs.writeFileSync(path.join(app, "Contents/Info.plist"), plist());

  const codesign = (...args) => execFileSync("codesign", args, { stdio: "inherit" });
  const libraries = LIBRARIES.filter((name) => name.endsWith(".dylib")).map((name) => path.join(framework, "Libraries", name));
  for (const code of [...libraries, framework, app]) codesign("--force", "--sign", "-", code);
  codesign("--verify", "--deep", "--strict", app);
  return app;
}
