# Working on Stellarr Desktop

This document is for someone who changes the client: how to build it, what to run before a commit, how to test it against the repository's API and where to look in the code. The [client guide](docs/guide.md) describes the app from the outside. The commands run from `desktop/`.

## Set up

rustup installs the Rust release that [`rust-toolchain.toml`](rust-toolchain.toml) names on first use. The window needs a graphical session and a driver for Vulkan, DirectX 12, Metal or OpenGL.

- **Linux:** a C/C++ toolchain, CMake, pkg-config and the ALSA and Opus development packages, `libasound2-dev` and `libopus-dev` on Ubuntu. `libpulse-dev` builds `stellarr-monitor`, the helper that records the system's sound.
- **Windows:** the x64 MSVC toolchain, the Windows SDK and CMake.
- **macOS:** a Mac with Apple silicon, Xcode's command line tools (`xcode-select --install`) and CMake. Set `OPUS_NO_PKG=1`, as CI does, so that the bundled Opus is built in and not a copy from Homebrew.

If CMake 4 rejects the policy version of the bundled Opus sources, set `CMAKE_POLICY_VERSION_MINIMUM=3.5`.

```sh
cargo run --release --locked -p stellarr-desktop
```

`stellarr-desktop --version`, or `-V`, prints the version and exits before any window opens. `--smoke-test`, `--benchmark` and `--idle` run beside a copy that is already open. [FFmpeg](packaging/README.md#build-packages) for video and the activity engine for [HTML activities](docs/activities.md#strony-pakietów) are built separately; without them the app runs and leaves those parts out.

## Checks and snapshots

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node tools/bake-labels.mjs --check
cargo run --release --locked -p stellarr-desktop -- --smoke-test
```

The smoke test presents eight frames, starting at sign-in and going on to a sample chat, and compares each with the CPU's picture of the same frame. Without a display, the `chat` example draws the sample chat on the CPU into a binary PPM. Its arguments are the output path, the scroll distance from the end, the width and the height. The default size is 1280 × 800, and a negative distance shows older messages.

```sh
cargo run --release --locked --example chat -- target/chat.ppm
cargo run --release --locked --example chat -- target/older.ppm -240 420 580
```

Many tests marked `ignored` draw a screen to a PPM instead of checking one. They write to the folder `STELLARR_PREVIEW_DIR` names. To drive the running app from a script, build it with `--features shots`: it takes one command a line on its standard input, clicks and keys among them, and saves the GPU's picture. [`shots.rs`](crates/app/src/shots.rs) lists the commands. No package turns the feature on.

## Test against the repository's API

These tests start a fresh API in its Testing environment for each run, with disposable accounts and temporary data on the loopback address. They need no mail server. Install the `sqlite3` command line tool, which sets up a few accounts in the disposable databases, and Node.js 24 or later, which runs the web client's own TypeScript for the encryption tests.

```sh
cargo build --manifest-path ../api/Cargo.toml --locked -p stellarr-api --bin stellarr-api
export STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api"
cargo test --release --locked -p stellarr-client --features fixtures --test real_api -- --ignored --nocapture
cargo test --release --locked -p stellarr-client --lib passkey_loopback -- --ignored
cargo test --release --locked -p stellarr-client --lib chat_ops::activities::tests::real_activity -- --ignored
```

The encryption is held to the web's code in both directions, messages as well as SFrame for Opus, VP8 and VP9. This needs Node.js and no API:

```sh
cargo test --release --locked -p stellarr-client --lib -- --ignored web_message_interop web_sframe_interop
```

The video tests use generated pictures and open no camera, microphone or screen. Give them the FFmpeg the packages carry, because FFmpeg's options change between versions. They run it in real time, so run the second line one test at a time:

```sh
bash packaging/ffmpeg.sh build linux
export STELLARR_FFMPEG="$PWD/target/ffmpeg/linux/ffmpeg"
cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored --nocapture
cargo test --locked -p stellarr-client --lib -- --ignored --test-threads=1 video::capture:: video::clip::
```

On Linux the client's sound goes through PulseAudio or PipeWire. These tests start each of them in a session of its own, with made-up speakers and microphones that nobody hears, and let a call's own code list, open and lose them. They need the packages the script names:

```sh
bash tools/sound-server-test.sh
```

[Activities](docs/activities.md), [threads](docs/threads.md), [profiles](docs/profiles.md), [passkeys](docs/passkeys.md), [encrypted messages](docs/direct-security.md#reproducing-the-checks) and [calls](docs/media.md) name the tests of their own areas.

CI runs these checks when a change touches `desktop/` or the web and API files they depend on: the workspace checks and the video tests on Ubuntu and Windows, the API and encryption tests on Ubuntu. It also builds the [packages](packaging/README.md) and installs, starts and removes them on each system they are tested on.

macOS goes through the same checks in a run of its own, [`desktop-macos.yml`](../.github/workflows/desktop-macos.yml). GitHub does not always have a Mac free and drops a job it found none for within a quarter of an hour. [`desktop-macos-again.yml`](../.github/workflows/desktop-macos-again.yml) then asks for it again, six times in all. If that one is red, there was no Mac and nothing was checked; if `desktop-macos.yml` is red and it is not, the checks failed. To ask by hand, run `gh run rerun RUN_ID --failed`.

Whether the code compiles for macOS shows without a Mac: on Linux, `bash tools/check-macos.sh` runs clippy for Apple silicon over the whole workspace. It links nothing and compiles no C, so it needs clang but no Apple SDK. CI does the same in its Linux checks.

## What to try on real hardware

The tests use generated media and simulated authenticators. Before a release, try by hand on Linux, Windows and macOS what they cannot reach:

- a microphone, speakers and a camera, changing each during a call, echo, and unplugging one in use;
- screen sharing with the system's sound: WASAPI on Windows, the portal with PipeWire on Wayland, and X11;
- a call with a web client, with several cameras and an encrypted conversation;
- the talk key and the mutes while another program is in front: a full-screen game, a program run as administrator on Windows, the permission on macOS, the questions of KDE, GNOME and Hyprland on Wayland, and a key let go of while the computer sleeps;
- notifications, their sound, and a click on one whose channel is gone;
- signing in with a real identity provider and with a real security key;
- files dragged from a file manager onto the window, let go of there and carried away again, on Wayland and on X11;
- starting with the system, and an AppImage that has moved since that was turned on;
- on a Mac, opening the downloaded disk image as the [installation guide](packaging/README.md#macos) says, and an update: the keychain's question, the permissions asked again and the login item;
- an update of the deb, of the rpm and of the Arch package, where the system asks for the administrator's password;
- NVDA, Orca and VoiceOver on the main screens;
- a finger, an input method and a change of the display's scale.

Use disposable accounts.

## Where the code is

| Crate | What it holds |
| --- | --- |
| [`ui`](crates/ui/src/lib.rs) | Drawing, text, icons, layout, input and motion. Knows nothing of Stellarr. |
| [`demo`](crates/demo/src/lib.rs) | Every screen of the app as one scene, `ChatScene`, shared by the window, the snapshots and the benchmarks. The scripted runs show the same scene on made-up data. |
| [`app`](crates/app/src/main.rs) | The `stellarr-desktop` program: windows, the GPU, system input, notifications, the log. |
| [`client`](crates/client/src/lib.rs) | The account's session, requests, live updates, encryption, files, calls. |
| [`cache`](crates/cache/src/lib.rs) | The bounded history of one text channel. |
| [`denoise`](crates/denoise/src/lib.rs) | The web client's noise suppressors, speech detector, gate and leveller. |
| [`downloads`](crates/downloads/src/lib.rs) | How a file somebody else sent is saved. |
| [`engine`](crates/engine/src/lib.rs), [`engine-helper`](crates/engine-helper/src/lib.rs) | The app's side of the activity engine, and the helper program that runs Chromium. |
| [`updater`](crates/updater/src/lib.rs) | Finds, checks and installs new versions of the app, with the program the deb, the rpm and the Arch package run as root for it. |
| [`monitor`](crates/monitor/src/main.rs) | The Linux helper that records the system's sound for a shared screen. |
| [`translate`](crates/translate/src/lib.rs) | The translation of messages, on the web client's models. Its [README](crates/translate/README.md) says whose code it is. |

One [worker](crates/client/src/worker.rs) owns the session, the connection to the server and the history. The [session controller](crates/app/src/session.rs) passes the scene's commands to it and its events back to the scene, and the scene never waits for a request or the disk.

- **Drawing:** the [paint](crates/ui/src/paint.rs) module is both the CPU reference renderer and, through its [recorder](crates/ui/src/paint/record.rs), the source of the GPU's draw list, so the two draw from the same calls. The recorder keeps glyph and icon masks in a texture 2048 pixels wide, 4096 rows at scale 1 and more on denser displays, and the frame sends only the rows it wrote. The [GPU presenter](crates/app/src/gpu.rs) and its [shader](crates/app/src/ui.wgsl) draw the list, and [blur](crates/app/src/blur.rs) makes what lies behind a dialog. The [performance notes](docs/engine-performance.md) say which pictures stay on the GPU and when a window draws.
- **Motion:** [`motion`](crates/ui/src/motion.rs) holds the web's transitions, keyframes and leaving overlays. What moves is said where it is drawn, and a window draws again only while something in it moves.
- **Account screens:** [pages](crates/demo/src/login/pages.rs) puts each page together from the controls in [pen](crates/demo/src/login/pen.rs), and [check](crates/demo/src/login/check.rs) ports the web's rules for passwords, usernames and invites.
- **Channels:** [transcript](crates/demo/src/transcript.rs) draws a message, [composer](crates/demo/src/composer.rs) the message box, [reading](crates/demo/src/reading.rs) keeps the unread line and the jumps, and [outgoing](crates/demo/src/outgoing.rs) your own messages on their way. The rail is in [navigation](crates/demo/src/shell/navigation.rs).
- **Direct messages:** [social](crates/demo/src/social.rs) in the scene, [social](crates/client/src/social.rs) and [e2ee](crates/client/src/e2ee.rs) in the client.
- **Translation of messages:** [translation](crates/demo/src/translation.rs) in the scene says which messages on screen want it, the nearest first, and keeps what came of them. [translation](crates/client/src/translation.rs) in the client fetches the models from the server and translates on a thread of its own, which lets a model go after five idle minutes.
- **Settings and administration:** [settings_frame](crates/demo/src/settings_frame.rs) is the frame all settings share, [appearance](crates/demo/src/appearance.rs) holds the user's panes and [sheet](crates/demo/src/chat_ops/sheet.rs) the server's and the channels'. Requests go through [chat_ops](crates/client/src/chat_ops.rs).
- **Calls:** [voice](crates/client/src/voice/mod.rs) holds the call, [peer](crates/client/src/voice/peer.rs) its connection, [sframe](crates/client/src/voice/sframe.rs) its encryption, and [media](crates/demo/src/shell/media.rs) draws the room and the dock. Its keys in other programs are heard by [outside](crates/app/src/outside.rs), which asks the [keyboard](crates/client/src/keyboard.rs) or the desktop's portal.
- **Faces and server icons:** [faces](crates/demo/src/images/faces.rs) scales them to the display's pixels, once for each size. Lists hold 64 px files. A face drawn larger than that is fetched at 128 or 256 px when it is first drawn so, and the small one stands in until it comes.

## Generated files

The app carries its labels, fonts, icons and art as generated files, so neither a build nor the running app needs Node.js, Chrome or the web client. Run the tool after changing its source and commit the result.

| Tool | Makes | Needs |
| --- | --- | --- |
| `node tools/bake-labels.mjs` | The labels taken from `locales/`; CI compares them with `--check` | Node.js |
| `node tools/bake-font.mjs` | The Outfit masks and their widths; name masks such as `11-600` to make only those | Node.js, Chrome |
| `node tools/bake-outfit.mjs` | Outfit as TrueType, for displays above 100 % and systems without fonts | Node.js |
| `node tools/bake-art.mjs` | The icons, the mark and the mascot; `--paths` makes only the icons' outlines | Node.js, Chrome |
| `node tools/bake-icons.mjs` | The app's icon for Windows and the Linux packages | Node.js |
| `node tools/bake-emoji.mjs` | The emoji of direct messages and their search terms, from the web's table | Node.js |
| `node tools/bake-denoise.mjs` | The sources of the noise suppressors, from the commits and models the web's recipes pin | git, a C compiler, the network, and for GTCRN uv, CMake and protobuf |
| `node tools/bake-translate.mjs` | What the web client makes of the messages in `crates/translate/tests/messages`, for the test that compares the app with it; `--models DIR` only lays out the models for that test | Node.js, tar, the network, Chrome |
| `node tools/bake-cef.mjs` | The activity helper's bindings to CEF | Headers of the pinned CEF, bindgen, libclang |

- **Labels:** a text the web client has comes from its catalog: `web!("room.tabLinks")`, or `web_form!("key")` for one with `{parameters}`, which `language::filled` puts the values into. Write `tr!` and `tr_fmt!`, with Polish, English and German side by side, only for what the web client does not say. Keep names and identifiers in the arguments. Errors from the worker are translated by a [table](crates/demo/src/language/errors.rs), and one that is missing there appears in Polish.
- **Text:** the masks come from Chrome's page text, so at 100 % the letters are the web's. A face is an element's CSS size and weight, and one that is not baked resolves to the nearest baked cut as CSS matches fonts. Pairs kern by Chrome's own measurements. Each letter lands on the nearest quarter pixel, as in the browser. Other scripts come from the [system's fonts](crates/ui/src/text/fallback.rs). [bake.txt](crates/ui/src/text/bake.txt) records the Chrome build and the fonts behind the masks. See the [characters](crates/ui/src/text/characters.txt) and the [licence](crates/ui/src/text/OFL.txt).
- **Pictures built in:** the mascot of the sign-in page and the default avatars are baked. The other mascot pictures are the web client's WebP files, decoded on first use.
- **Noise suppressors:** the [oracle test](crates/denoise/tests/oracle.rs) holds them to the web's records, Speex and RNNoise sample for sample and GTCRN to within 0.25 dB for each 10 ms block. The [capture test](crates/denoise/tests/capture.rs) does the same for the speech detector.

## Measuring performance

```sh
cargo bench --locked --bench engine
STELLARR_JSON=1 cargo bench --locked --bench engine > target/bench.jsonl
cargo bench --locked --bench cache
cargo run --release --locked -p stellarr-desktop -- --benchmark
```

The first two time the scene and its CPU drawing, the third the history of a channel and the last the window on the GPU. Compare p50, p95 and p99 on the same machine and toolchain with nothing else running. None of them counts the frames a display shows. The [performance notes](docs/engine-performance.md) describe the workloads, how to compare two revisions, and the switches for call windows, resizing and an idle window.

## Documents

[releases/](releases/0.2.0.md) and the [client guide](docs/guide.md) are for people who use the app. The rest of [docs](docs/parity.md) is for people who change it. When a change alters what a person sees, correct the guide and, where the web client behaves differently, the [parity table](docs/parity.md) in the same change. Buttons are named in the documents by their Polish labels, in bold. Most subject documents are in English and a few in Polish; keep each in its language.
