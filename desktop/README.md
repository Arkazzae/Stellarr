# Stellarr Desktop

Stellarr Desktop is a native client for Stellarr servers, written in Rust, for Linux, Windows and Macs with Apple silicon. It has text channels with threads, polls and files, an inbox, scheduled messages and events, direct messages with end-to-end encryption, voice and video calls with screen sharing, activities, and the settings and moderation of a server. The interface is in Polish, English and German.

The app opens its own window with winit and wgpu and draws its interface itself, without a browser. Only HTML activities and YouTube videos in messages run in a browser engine: a Chromium-based one that the packages carry beside the app and start in a process of its own; see [package pages](docs/activities.md#strony-pakietów).

## Get the app

The [installation guide](packaging/README.md) has the downloads for Linux x64, Windows x64 and macOS, how to check them, and what each system needs. The first release is `desktop-v0.1.0`, with notes in [releases/0.1.0.md](releases/0.1.0.md).

To run it from this folder, use stable Rust with a C/C++ toolchain and CMake, then:

```sh
cargo run --release --locked -p stellarr-desktop
```

[DEVELOPMENT.md](DEVELOPMENT.md#set-up) lists the other packages a build needs. Without a server of your own, choose **Otwórz demo** on the first screen.

## Read more

| Document | What it covers |
| --- | --- |
| [Client guide](docs/guide.md) | The app screen by screen, what stays on the computer, environment variables |
| [DEVELOPMENT.md](DEVELOPMENT.md) | Building, checks, tests against a local API, benchmarks, where the code is |
| [Packages](packaging/README.md) | Installing, building and releasing the packages |
| [Parity with the web client](docs/parity.md) | What matches the web client and where the two differ |
| [Voice and video](docs/media.md) | Calls, devices, screen sharing and connection fallback |
| [Encrypted messages](docs/direct-security.md) | Keys, sessions and drafts kept on the computer, and what a changed account does |
| [Notifications](docs/notifications.md), [passkeys](docs/passkeys.md) | How the app uses each system for them |
| [Live updates](docs/live-agenda.md), [profiles](docs/profiles.md), [GIFs](docs/gifs.md), [server emoji](docs/emoji.md), [bidirectional text](docs/bidirectional-text.md) | One area each |
| [Performance](docs/engine-performance.md) | What the benchmarks measure and how drawing stays cheap |
| [Threads](docs/threads.md), [activities](docs/activities.md), [bots](docs/bots.md), [import from Discord](docs/discord-import.md), [custom palettes](docs/custom-themes.md), [screen readers](docs/accessibility.md) | One area each, in Polish |
