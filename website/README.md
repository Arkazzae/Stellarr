# Stellarr Project Website (`website/`)

Source for `https://stellarr.online`—a zero-dependency vanilla JavaScript and [Vite](https://vite.dev) landing page featuring interactive previews of Stellarr's voice DSP controls, offline chat translation, and theme studio, plus the `/install.sh`, `/server-downloads/*` and `/desktop-downloads/*` endpoints.

`website/` is a standalone npm project outside the root workspaces and is excluded from the Stellarr container image. Always build from a full repository checkout because the build also reads the shared Outfit files and `../install.sh`.

## Local development

```bash
cd website
npm ci
npm run dev       # Vite dev server with hot reload
npm run build     # emit static site + /install.sh into dist/
npm run preview   # preview production build locally
```

## Directory layout and shared assets

| Path | Role |
| --- | --- |
| `index.html` | Landing page copy, install snippet, interactive demos, and inline SVG icon sprite |
| `src/styles.css`, `src/main.js` | Layout/tokens and interactive logic (announcement, mobile menu, top bar that hides while scrolling down, the hero's download for the visitor's system, copy button; voice, translation and themes sharing one app window, Discord import and `/roll` bot demos) |
| `src/sky.js` | The hero's WebGL night sky (nebula, stars, a planet placed behind the app screenshot), rendered below device resolution at about 30 fps, paused off-screen and in hidden tabs, drawn once under `prefers-reduced-motion`; the CSS gradient under it stays where WebGL is missing |
| `src/drift.js` | Light spring physics for the portrait mascot illustrations beside the sections: a slow bob, a short lag behind scrolling, and a rubber-band pull that springs back on release; it moves them, never rotates them, and runs only while one is on screen (no bob or lag, and no overshoot, under `prefers-reduced-motion`) |
| `src/images/` | WebP exports from StellarrBranding: mascot illustrations (`mascot/`, `560 px` wide), profile banner scenes used for the friend cards and wallpapers (`rooms/`, `1200 px` wide), avatars (`avatars/`), and the README's voice screenshot and a picture of the desktop app (`readme/`) |
| `functions/server-downloads/` | Cloudflare Pages Function resolving stable release channels and serving installer bundles from public GHCR OCI artifacts |
| `functions/desktop-downloads/` | Pages Function that redirects `/desktop-downloads/<package>` (`windows`, `windows-portable`, `macos`, `deb`, `rpm`, `arch`, `appimage`) to that file in the newest published `desktop-v*` release, or to the list of those releases when GitHub does not answer. It reads the file names from the release's `stellarr-desktop-update.json`, so a new release needs no change here |
| `src/images/logo/` | Logos shared with the documentation and the web client build |
| `../web/public/fonts/`, `../install.sh` | Outfit and the installer served at `/install.sh` |

## Deployment (`stellarr.online`)

Pushes to `main` touching `website/`, the shared fonts, or `install.sh` trigger the `website-deploy` job in [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) (`wrangler pages deploy` to Cloudflare Pages project `stellarr`).

Manual deployment from a full checkout:

```bash
cd website && npm ci && npm run build
npx wrangler pages deploy dist --project-name stellarr --branch main
```
