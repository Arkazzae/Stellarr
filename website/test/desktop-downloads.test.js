import assert from "node:assert/strict";
import test from "node:test";
import { onRequest } from "../functions/desktop-downloads/[package].js";

const repository = "https://github.com/Arkazzae/Stellarr";
const files = {
  "windows-x64-installer": "Stellarr-Setup-x64.exe",
  "windows-x64-portable": "Stellarr-Portable-x64.zip",
  "macos-arm64": "Stellarr-arm64.dmg",
  "linux-x64-deb": version => `stellarr-desktop_${version}_amd64.deb`,
  "linux-x64-rpm": version => `stellarr-desktop-${version}-1.x86_64.rpm`,
  "linux-x64-pacman": version => `stellarr-desktop-${version}-1-x86_64.pkg.tar.zst`,
  "linux-x64-appimage": "Stellarr-x86_64.AppImage",
};

/** The file a release carries for the app's updater: signatures, then JSON. */
function update(version, without = []) {
  const packages = Object.fromEntries(Object.entries(files)
    .filter(([name]) => !without.includes(name))
    .map(([name, file]) => [name, { file: typeof file === "function" ? file(version) : file, size: 1, sha256: "0" }]));
  return "release-1 c2lnbmF0dXJl\nspare-1 c2lnbmF0dXJl\n" + JSON.stringify({ format: 1, version, packages }, null, 2) + "\n";
}

/** GitHub with these tags; a tag has the text of its update file, or a status. */
function github(t, tags) {
  const fetch = t.mock.method(globalThis, "fetch", async url => {
    if (url === repository + ".git/info/refs?service=git-upload-pack") {
      if (typeof tags === "number") return new Response(null, { status: tags });
      const line = ref => "0000" + "a".repeat(40) + " " + ref + "\n";
      return new Response("001e# service=git-upload-pack\n" + ["refs/heads/desktop-v9.0.0", ...Object.keys(tags).flatMap(tag => ["refs/tags/" + tag, "refs/tags/" + tag + "^{}"])].map(line).join("") + "0000");
    }
    const tag = url.match(/\/releases\/download\/([^/]+)\/stellarr-desktop-update\.json$/)?.[1];
    if (!(tag in tags)) throw new Error("unexpected fetch of " + url);
    return typeof tags[tag] === "number" ? new Response(null, { status: tags[tag] }) : new Response(tags[tag]);
  });
  const kept = new Map();
  globalThis.caches = { default: {
    match: async key => kept.get(key)?.clone(),
    put: async (key, answer) => { kept.set(key, answer); },
  } };
  t.after(() => { delete globalThis.caches; });
  return { fetch, kept };
}

function request(name, { method = "GET", query = "" } = {}) {
  return onRequest({
    request: new Request("https://stellarr.online/desktop-downloads/" + name + query, { method }),
    params: { package: name },
    waitUntil() {},
  });
}

test("every package leads to its file in the newest release", async t => {
  github(t, { "desktop-v0.2.0": update("0.2.0"), "desktop-v0.10.1": update("0.10.1"), "desktop-v0.9.0": update("0.9.0"), "server-v3.0.0": 200 });
  for (const [name, file] of Object.entries({
    windows: "Stellarr-Setup-x64.exe",
    "windows-portable": "Stellarr-Portable-x64.zip",
    macos: "Stellarr-arm64.dmg",
    deb: "stellarr-desktop_0.10.1_amd64.deb",
    rpm: "stellarr-desktop-0.10.1-1.x86_64.rpm",
    arch: "stellarr-desktop-0.10.1-1-x86_64.pkg.tar.zst",
    appimage: "Stellarr-x86_64.AppImage",
  })) {
    const answer = await request(name);
    assert.equal(answer.status, 302);
    assert.equal(answer.headers.get("Location"), `${repository}/releases/download/desktop-v0.10.1/${file}`);
  }
});

test("drafts, test versions and releases without the package are passed over", async t => {
  github(t, {
    "desktop-v0.3.0": 404,
    "desktop-v0.3.0-rc.1": update("0.3.0-rc.1"),
    "desktop-v0.2.1": update("0.2.1", ["macos-arm64"]),
    "desktop-v0.2.0": update("0.2.0"),
  });
  assert.match((await request("windows")).headers.get("Location"), /\/desktop-v0\.2\.1\//);
  assert.match((await request("macos")).headers.get("Location"), /\/desktop-v0\.2\.0\//);
});

test("an answer is kept, whatever the query, and GitHub is not asked again", async t => {
  const { fetch, kept } = github(t, { "desktop-v0.2.0": update("0.2.0") });
  const first = await request("deb");
  const asked = fetch.mock.callCount();
  const second = await request("deb", { method: "HEAD", query: "?again" });
  assert.equal(second.headers.get("Location"), first.headers.get("Location"));
  assert.equal(second.headers.get("Cache-Control"), "public, max-age=300");
  assert.equal(fetch.mock.callCount(), asked);
  assert.deepEqual([...kept.keys()], ["https://stellarr.online/desktop-downloads/deb"]);
});

test("where GitHub gives no answer the visitor gets the releases, and that is not kept", async t => {
  for (const tags of [429, {}, { "desktop-v0.2.0": 503 }, { "desktop-v0.2.0": "not a file" }]) {
    const { kept } = github(t, tags);
    const answer = await request("windows");
    assert.equal(answer.status, 302);
    assert.equal(answer.headers.get("Location"), repository + "/releases?q=desktop-v");
    assert.equal(answer.headers.get("Cache-Control"), "no-store");
    assert.equal(kept.size, 0);
    t.mock.restoreAll();
  }
});

test("other names and methods never reach GitHub", async t => {
  const { fetch } = github(t, {});
  for (const name of ["linux", "constructor", "windows.exe", ""]) assert.equal((await request(name)).status, 404);
  assert.equal((await request("windows", { method: "POST" })).status, 405);
  assert.equal(fetch.mock.callCount(), 0);
});
