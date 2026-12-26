<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/logo-dark.svg" />
  <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme/logo-light.svg" />
  <img src=".github/assets/readme/logo-dark.svg" alt="Stellarr" width="260" />
</picture>

### Talk on your own server.

**A self-hosted Discord alternative built for you and your friends.**

<p>
  <a href="https://github.com/Arkazzae/Stellarr/blob/main/LICENSE"><img src="https://img.shields.io/badge/License-MIT-6f65d1?style=flat-square&labelColor=18181b" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Docker-amd64%20%7C%20arm64-6f65d1?style=flat-square&labelColor=18181b" alt="Docker amd64 and arm64" />
  <img src="https://img.shields.io/badge/Idle%20RAM-from%2050%20MiB-3dd68c?style=flat-square&labelColor=18181b" alt="From 50 MiB Idle RAM" />
  <a href="https://www.npmjs.com/package/@stellarr/sdk"><img src="https://img.shields.io/npm/v/%40stellarr%2Fsdk?style=flat-square&label=%40stellarr%2Fsdk&labelColor=18181b&color=6f65d1" alt="@stellarr/sdk on npm" /></a>
  <a href="https://arkazzae.github.io/Stellarr/"><img src="https://img.shields.io/badge/Docs-arkazzae.github.io-18181b?style=flat-square&color=6f65d1" alt="Documentation" /></a>
</p>

<p>
  <a href="#try-it"><b>Try it</b></a> &nbsp;·&nbsp;
  <a href="#install-the-client"><b>Download the app</b></a> &nbsp;·&nbsp;
  <a href="#built-for-game-night">Features</a> &nbsp;·&nbsp;
  <a href="#activities--bots-sdk">SDK</a> &nbsp;·&nbsp;
  <a href="#hosting-options">Hosting</a> &nbsp;·&nbsp;
  <a href="#inviting-friends">Inviting friends</a> &nbsp;·&nbsp;
  <a href="https://stellarr.online">Website</a> &nbsp;·&nbsp;
  <a href="https://arkazzae.github.io/Stellarr/">Docs</a>
</p>

<br />

<img src=".github/assets/readme/showcase-hero.webp" alt="A tour of Stellarr: text channels with offline in-browser translation, voice rooms with RNNoise, GTCRN, and Speex noise reduction, dark and light themes, and Stellarr Cockpit." width="100%" />

</div>

<br />

```bash
curl -fsSL https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh | bash
```

<sub>Requires [Docker](https://docs.docker.com/get-docker/) with Compose 2.24+. See [Try it](#try-it) for details or manual setup, or [read the script](install.sh) first.</sub>

> [!WARNING]
> Stellarr is an early preview and may still have breaking changes before v1.0. Optional 1:1 end-to-end encryption is experimental and has not been independently audited yet.

Hop into voice, stream your game in 4K 60 fps without paying for Nitro, spam the soundboard, bring over your favorite theme, and keep your group's chats on your own hardware.

---

## Built for game night

- Stream games and screens up to 4K 60 fps with stereo audio and mid-stream quality switching, talk in Opus up to 256 kb/s, and clean up noisy mics on your own device with Speex, RNNoise, or GTCRN.
- Join from the browser or from the [desktop app](#install-the-client) for Windows, macOS, and Linux, where push to talk can work while your game is in front.
- Play activities together in a voice channel or open one solo, or build your own with the [Activity SDK](docs/sdk/getting-started.md). Add [incoming webhooks](docs/admin/webhooks.md), and [bots](docs/admin/bots.md) that answer commands or whoever writes to them. A bot reads a channel only while it answers somebody there, and only if the server's owner agreed to that.
- Run public and private channels with roles, threads, polls, and voice messages. Bring your own emojis, hit the server soundboard, or set a walk-on clip for when you join voice.
- [Import from Discord](docs/admin/servers-and-features.md#import-from-discord) to copy selected public channels and message history into a new private Stellarr server. Copy attachments from the import report.
- Make the app yours with dark and light themes, custom colors, and wallpapers. Share themes with friends as a file, or import a BetterDiscord theme.
- Use the chat client and Cockpit in English, Polish, or German, and translate messages on your own device, offline and without character limits, starting with English and Polish.

<br />

<div align="center">
  <img src=".github/assets/readme/screen-voice.webp" alt="Stellarr voice channel alongside Voice and video settings showing RNNoise, GTCRN, and Speex noise reduction." width="100%" />
</div>

---

## Activities & Bots SDK

Activities are multiplayer apps and party games that run right inside a voice channel (or solo). Official activities live in [Arkazzae/StellarrActivities](https://github.com/Arkazzae/StellarrActivities) — paste that repository URL into **Cockpit → Activities** once to install **SyncTube**, **Whiteboard**, **Arcade Chess**, **Doodle Drift**, **Gif Me a Break**, or **Pyre** (with **Kings Reigns** and **Terminal Breach** also in the repository).

<div align="center">
  <a href="https://github.com/Arkazzae/StellarrActivities">
    <img src="https://raw.githubusercontent.com/Arkazzae/StellarrActivities/main/docs/hero.webp" alt="Stellarr Activities: SyncTube, Whiteboard, Arcade Chess, Doodle Drift, Gif Me a Break, Pyre, Kings Reigns and Terminal Breach" width="100%" />
  </a>
</div>

<br />

Want to build your own? With [`@stellarr/sdk`](https://www.npmjs.com/package/@stellarr/sdk), an activity is just a static web app (`stellarr.json` + `index.html` + assets) with no game server, auth flow, or WebRTC plumbing to run. Stellarr isolates the bundle and gives you `connect()` for conflict-free shared state, host commands, secret player hands, cross-device saves, and consented mic/camera overlays. The same package ships `@stellarr/sdk/bots` for slash-command bots that reply only to invoked commands without reading channel history.

```bash
npx @stellarr/sdk dev --dir .
```

The built-in simulator runs a local multi-tab room so you can test multiplayer state before packaging a release for Cockpit.

[Official activities repo](https://github.com/Arkazzae/StellarrActivities) · [SDK overview](sdk/README.md) · [Getting started](docs/sdk/getting-started.md) · [Rooms, state & saves](docs/sdk/rooms-and-state.md) · [Writing a bot](docs/sdk/bots.md)

---

## Private by design

- Your server stays on your machine with no cloud accounts, ads, quests, or subscriptions. Noise suppression and message translation run on your own device, and link previews are fetched by your server, so a preview never makes a friend's device ping the site (you can turn previews off too).
- Flip on optional 1:1 end-to-end encryption for private DMs, file uploads, and voice or video calls, with a recovery code made on your device for your key backup and safety codes for verifying contacts.
- Lock down accounts with passkeys, TOTP, email codes, or your own OIDC provider, and schedule automatic daily backups to disk or Cloudflare R2.

---

## Hosting options

<div align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/architecture-dark.png" />
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme/architecture-light.png" />
    <img src=".github/assets/readme/architecture-dark.png" alt="Stellarr single-container architecture: Nginx, Rust API and WebSocket hub, Rust str0m WebRTC SFU, optional coturn, and one persistent /data/stellarr volume." width="100%" />
  </picture>
</div>

<br />

The **single-container release** runs on `amd64` and `arm64`, starting from 50 MiB of RAM at idle. Nginx serves the web client and Cockpit. Stellarr Init supervises Nginx, the Rust API, the WebRTC media server, and optional TURN. SQLite and uploaded files live under `/data/stellarr`.

**Compose services** builds a separate image for each service. Choose it if you want to restart the API independently or collect web and media logs separately. [Deployment guide](deploy/services/README.md)

For a live backup, download a full archive from **Cockpit → Backups**. To copy the data volume by hand, stop the container first and save your `.env` alongside it. [Backup and restore](docs/install/upgrading.md)

### Coming next

- Dedicated mobile clients alongside the web and desktop apps.
- More languages for offline translation beyond English and Polish.

---

## Try it

<div align="center">
  <img src=".github/assets/readme/server-launch.webp" alt="Stellarr mascot assembling a home server rack and launching into orbit." width="100%" />
</div>

<br />

Install [Docker](https://docs.docker.com/get-docker/) with Compose 2.24 or newer, then run:

```bash
curl -fsSL https://raw.githubusercontent.com/Arkazzae/Stellarr/main/install.sh | bash
```

The installer checks the machine, writes `docker-compose.yml` and `.env`, starts the container, and prints your address and a one-time setup code. It follows the latest stable release; to update later, run the same command again. Open the address (default `https://localhost/setup`) and enter the code to create your owner account and first server. The operator panel is at `/cockpit`.

You can [read the script](install.sh) before running it. It downloads the installer for your platform from `stellarr.online/server-downloads/` and checks its SHA-256 sum. If the [GitHub CLI](https://cli.github.com/) is installed and signed in, it also verifies the installer's release attestation.

<details>
<summary><b>Set up by hand</b></summary>

<br />

To skip the installer, check out the latest server release:

```bash
git clone --depth 1 --branch "server-v$(curl -fsSL https://stellarr.online/server-downloads/latest)" https://github.com/Arkazzae/Stellarr.git &&
  cd Stellarr &&
  cp .env.example .env
```

Compose runs the `latest` image, which follows stable releases. To stay on one version, set `STELLARR_VERSION` in `.env`. Review the ports and data volume in `docker-compose.yml`. To host friends, [set the public address](#inviting-friends) in `.env` before starting. For a trial on this computer, the defaults work.

```bash
docker compose up -d --wait
docker compose logs stellarr | grep 'Setup code'
```

The [quick start](docs/install/quick-start.md) also covers the installer's options and building from source.

</details>

---

## Install the client

### Desktop app

<div align="center">
  <img src="website/src/images/readme/desktop-app.webp" alt="Stellarr Desktop with the general channel of a server called Friday Co-op open, where Jonas, Maya, Ola and Claire plan a game night." width="100%" />
</div>

<br />

| System | Download |
| --- | --- |
| **Windows** 10 or later, 64-bit Intel or AMD | [Installer](https://stellarr.online/desktop-downloads/windows) or [portable ZIP](https://stellarr.online/desktop-downloads/windows-portable) |
| **macOS** 13 or later, Apple silicon | [Disk image](https://stellarr.online/desktop-downloads/macos) |
| **Linux**, 64-bit Intel or AMD, from Ubuntu 22.04 or Debian 12 on | [deb](https://stellarr.online/desktop-downloads/deb) for Debian and Ubuntu, [rpm](https://stellarr.online/desktop-downloads/rpm) for Fedora and openSUSE, [Arch package](https://stellarr.online/desktop-downloads/arch), or [AppImage](https://stellarr.online/desktop-downloads/appimage) |

At the first start, enter your server's address, then sign in or use your invite. The server needs Stellarr 0.7.0 or later and an `https://` address. If its certificate is self-signed, the app first shows the fingerprint for you to compare.

The files are not signed by a known publisher, so the system may stop the first start. Compare the file with `SHA256SUMS` from [its release](https://github.com/Arkazzae/Stellarr/releases?q=desktop-v), then:

- **Windows:** when SmartScreen says **Windows protected your PC**, choose **More info**, then **Run anyway**.
- **macOS:** choose **Done**, then **Open Anyway** in **System Settings → Privacy & Security**.

From 0.2.0 on, the app updates itself; the deb, the rpm, and the Arch package ask for your administrator's password first. The [installation guide](desktop/packaging/README.md#install-a-release) has the commands for each Linux package, and the [comparison with the web client](desktop/docs/parity.md) lists what still differs.

### In the browser

Open your instance over trusted HTTPS. Nothing has to be installed, on a computer or on a phone.

On a phone or tablet, you can also install Stellarr as an app from the browser: after joining, choose **Install Stellarr** from the menu beneath the server list. Chrome on Android offers an install dialog. In Safari on iPhone or iPad, choose **Share → Add to Home Screen**. The icon opens all your servers on that instance, and with [Web Push](docs/admin/notifications.md#web-push) mentions and direct messages reach the phone while the app is closed. On a computer, **Install Stellarr** leads to the desktop app.

---

## Inviting friends

Local testing works right away on your machine. A friend must be able to reach both the web address in the invitation and the address advertised for calls:

1. Set `STELLARR_DOMAIN` in `.env` to your hostname, such as `chat.example.com`. Set `STELLARR_PUBLIC_IP=auto` if its DNS A record points to your Docker host or router. Behind an HTTP CDN, set the host's reachable IPv4 address instead. Restart with `docker compose up -d`.
2. Forward HTTPS on `443/tcp` and media on `49000/udp` and `49000/tcp`, or the ports configured for your instance. Voice and video use direct UDP when available and can fall back to ICE-TCP. Enable and forward TURN separately if you need a relay. [Requirements](docs/install/requirements.md#behind-nat)
3. Add a browser-trusted HTTPS certificate or put Stellarr behind Caddy or Nginx so browsers allow mic, camera, and screen capture ([Reverse proxy and TLS](docs/install/reverse-proxy-and-tls.md)).

Before sharing the link, open it on a phone using mobile data and join the same voice channel from both devices. Check that each side can hear the other.

> [!TIP]
> Running Unraid? There is a ready-to-use container template and walkthrough in the [Unraid guide](docs/install/unraid.md). Behind CGNAT or unable to forward ports? See [Hosting without port forwarding](docs/install/no-port-forwarding.md).

---

## Documentation

Read the full docs at [arkazzae.github.io/Stellarr](https://arkazzae.github.io/Stellarr/) or browse [`docs/`](docs/README.md):

| Area | Guides |
| --- | --- |
| **Self-hosting** | [Quick start](docs/install/quick-start.md) · [Requirements](docs/install/requirements.md) · [Configuration](docs/install/configuration.md) · [Reverse proxy and TLS](docs/install/reverse-proxy-and-tls.md) · [Hosting without port forwarding](docs/install/no-port-forwarding.md) · [Unraid](docs/install/unraid.md) · [Upgrading](docs/install/upgrading.md) |
| **Administration** | [Servers and features](docs/admin/servers-and-features.md) · [Stellarr Cockpit](docs/admin/cockpit.md) · [Operator CLI](docs/admin/cli.md) · [Bots](docs/admin/bots.md) · [Incoming webhooks](docs/admin/webhooks.md) · [Account security](docs/admin/account-security.md) · [Automatic backups](docs/admin/backups.md) · [Cloudflare R2](docs/admin/cloudflare-r2.md) · [Notifications](docs/admin/notifications.md) |
| **Activity & Bot SDK** | [Getting started](docs/sdk/getting-started.md) · [Rooms, state, and saves](docs/sdk/rooms-and-state.md) · [Media, manifest, and publishing](docs/sdk/media-and-publishing.md) · [Writing a bot](docs/sdk/bots.md) · [API and CLI reference](docs/sdk/api-reference.md) |
| **Reference** | [Architecture](docs/architecture.md) · [Themes and appearance](docs/themes.md) · [RTC and ports](docs/rtc-and-ports.md) · [Voice and RTC protocol](docs/rtc-protocol.md) · [Stellarr Media SFU](docs/stellarr-media.md) · [Localization](docs/localization.md) |
| **Development** | [Local setup](docs/development/local-setup.md) · [Codebase and testing](docs/development/codebase-and-testing.md) |

---

## How it started

This started as a for-fun "let's build our own chat app where we can do whatever we want" side project. Building a real-time chat and voice platform turned out to be much harder than expected. The first attempt was **Voicephy**, which honestly ended up as what people call AI slop.

A second attempt began in the summer with a much more thought-out architecture, though too many pieces still didn't quite fit together. **Stellarr** is the version that came out of those mistakes and rough edges, built around real user needs and actual performance rather than just getting a prototype to run.

## About the name

Stellarr is its own project. It is not part of the Servarr (*arr) family of media apps and does not need any of them.

## License

Source code is licensed under the [MIT License](LICENSE).
