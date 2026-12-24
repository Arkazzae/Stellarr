// Sends the visitor to the newest package of Stellarr Desktop, so that no page
// has to name a version. It finds the release the way the app itself does: the
// highest desktop-vX.Y.Z tag whose update file can be fetched. A tag whose
// release is still a draft gives none. The tags come from git's own list,
// which has no hourly limit, unlike GitHub's API for callers without a token.
const repository = "https://github.com/Arkazzae/Stellarr";
const releases = repository + "/releases?q=desktop-v";
const tag = /refs\/tags\/(desktop-v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*))\n/g;
// What the update file calls each package.
const packages = new Map([
  ["windows", "windows-x64-installer"],
  ["windows-portable", "windows-x64-portable"],
  ["macos", "macos-arm64"],
  ["deb", "linux-x64-deb"],
  ["rpm", "linux-x64-rpm"],
  ["arch", "linux-x64-pacman"],
  ["appimage", "linux-x64-appimage"],
]);

async function newest(name) {
  const refs = await fetch(repository + ".git/info/refs?service=git-upload-pack");
  if (!refs.ok) return null;
  const tags = [...(await refs.text()).matchAll(tag)].map(([, tag, ...version]) => ({ tag, version: version.map(Number) }));
  tags.sort(({ version: a }, { version: b }) => b[0] - a[0] || b[1] - a[1] || b[2] - a[2]);
  for (const { tag } of tags.slice(0, 5)) {
    const files = repository + "/releases/download/" + tag + "/";
    const update = await fetch(files + "stellarr-desktop-update.json");
    if (update.status === 404) continue;
    if (!update.ok) return null;
    // The signatures stand above the JSON, a line for each key.
    const text = await update.text();
    const file = JSON.parse(text.slice(text.indexOf("{"))).packages?.[name]?.file;
    if (file) return files + encodeURIComponent(file);
  }
  return null;
}

export async function onRequest({ request, params, waitUntil }) {
  const { method } = request;
  if (method !== "GET" && method !== "HEAD") return new Response(null, { status: 405, headers: { Allow: "GET, HEAD" } });
  const name = packages.get(params.package);
  if (!name) return new Response(null, { status: 404 });
  const key = new URL("/desktop-downloads/" + params.package, request.url).href;
  const known = await caches.default.match(key);
  if (known) return known;
  const location = await newest(name).catch(() => null);
  if (!location) return new Response(null, { status: 302, headers: { Location: releases, "Cache-Control": "no-store" } });
  const answer = new Response(null, { status: 302, headers: { Location: location, "Cache-Control": "public, max-age=300" } });
  waitUntil(caches.default.put(key, answer.clone()));
  return answer;
}
