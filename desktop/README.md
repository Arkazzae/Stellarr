# Stellarr Desktop

Stellarr Desktop is a native Rust client for Stellarr servers. Its interface uses the same scene code for the desktop window, snapshots and rendering benchmarks. The window uses winit and wgpu, and the app draws its interface itself, without a browser. Only HTML activities run in a browser engine: a Chromium-based one that the packages carry beside the app and start in a process of its own; see [package pages](docs/activities.md#strony-pakietów).

See the [installation guide](packaging/README.md) for the Linux x64 and Windows x64 downloads, checksums and packaging. The first release is `desktop-v0.1.0`, with notes in [releases/0.1.0.md](releases/0.1.0.md).

The [development handoff of 20 December 2026](DEVELOPMENT.md), in Polish, covers changes on `dev` up to `ae0f51886`, with the gaps and test results at that point. Sentences that later changes made untrue were corrected for 0.1.0, but the later changes themselves are not in it.

## Run from source

Use stable Rust and Cargo in `desktop/`. A graphical session and a compatible graphics driver are required for the window. Install a C/C++ toolchain and CMake for native dependencies. On Linux, install pkg-config and the ALSA and Opus development packages (`libasound2-dev` and `libopus-dev` on Ubuntu). On Windows, use the x64 MSVC toolchain and the Windows SDK. If CMake 4 rejects the bundled Opus project's policy version, set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in the build environment.

```sh
cargo run --release --locked -p stellarr-desktop
```

`stellarr-desktop --version`, or `-V`, prints the version, for example `stellarr-desktop 0.1.0`, and exits before any window opens. `--smoke-test` and `--benchmark` run beside a copy that is already open.

On macOS with Homebrew Opus, set `OPUS_LIB_DIR` to the installation prefix, for example `OPUS_LIB_DIR=/opt/homebrew/opt/opus` on Apple silicon. The published packages target Linux and Windows.

## Use the client

The [client guide](docs/guide.md) goes through the app screen by screen.

## Checks and snapshots

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run --release --locked -p stellarr-desktop -- --smoke-test
cargo run --release --locked --example chat -- target/chat.ppm
cargo run --release --locked --example chat -- target/older.ppm -240 420 580
```

The native smoke test presents eight scripted frames starting at sign-in and entering Demo and compares the rendered UI against the CPU reference. For headless use, the chat example writes a binary PPM. Its arguments are output path, signed scroll delta from the end, width and height. The default is 1280 × 800. Negative deltas reveal older messages.

To test against the repository API from `desktop/`, build the server and run the opt-in integration suite. Each test starts a fresh local Testing server with disposable accounts and temporary data. Install the `sqlite3` CLI to set a test MFA policy, seed a synthetic reset token and import a legacy PIN backup in disposable databases. No external mail is required. Encrypted DM and call compatibility tests use Node.js 24 or later on PATH to run the web client’s TypeScript code. The video tests need FFmpeg with libvpx: build it with `bash packaging/ffmpeg.sh build linux` and set `STELLARR_FFMPEG` to `target/ffmpeg/linux/ffmpeg`, then run `cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored` and `cargo test --locked -p stellarr-client --lib -- --ignored video::capture:: video::clip::`. They use generated frames without opening a microphone, camera or desktop capture device. CI uses Node.js 26. The commands below use POSIX shell syntax. The SFrame test checks both directions against the web implementation for Opus, VP8 and VP9. DM integration tests cover the web safety code, encrypted messages, a new conversation key after another device, history, file transfer and migration of a web-generated PIN backup. They use synthetic identities and media. Email delivery, live desktop-to-browser calls and physical capture devices on Windows and Linux remain unverified.

```sh
cargo test --release --locked -p stellarr-client --lib web_sframe_interop -- --ignored
cargo test --locked -p stellarr-client --lib synthetic_video -- --ignored --nocapture
(cd ../api && cargo build --locked -p stellarr-api --bin stellarr-api)
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --release --locked -p stellarr-client --test real_api -- --ignored --nocapture
```

## Measuring performance

See [desktop chat performance](docs/engine-performance.md) for workload definitions, the offline GIF fixture and guidance on comparing batch percentiles.

```sh
cargo bench --locked --bench engine
STELLARR_JSON=1 cargo bench --locked --bench engine > target/bench.jsonl
cargo bench --locked --bench cache
cargo run --release --locked -p stellarr-desktop -- --benchmark
STELLARR_BENCH_STAGE=popout cargo run --release --locked -p stellarr-desktop --features stage-bench -- --benchmark
```

The second command uses POSIX shell syntax. Compare p50, p95 and p99 on the same machine and toolchain with other workloads idle. These harnesses exclude displayed FPS.

**Headless CPU** reports nanoseconds per operation, using nearest-rank percentiles of 201 batch averages after 20 warmup batches. Setup, correctness checks and image export are outside the timed sections.

- Timeline tests start halfway through 1,000 or 10,000 rows. They measure scroll with visible range lookup, height edits, and appending one message plus prepending 16 or 200. Insertions include allocation.
- Text wrapping consumes every line at 420 px. Scene preparation generates 1,000 or 10,000 messages in the initial channel, measures wrapped heights and indexes rows. A resize round trip changes the window from 1280 × 720 to 420 × 580 and back. The scene stores message bodies and heights, wrapping visible text again for drawing.
- Live cases use 1,000 synthetic client messages. They measure initial load, resize, unchanged snapshots and replacement of the final row. Separate variants include links, preview cards and pending GIF requests. They exclude networking, JSON decoding and GPU uploads.
- Idle tick samples a settled animation clock. Pointer crossing covers event dispatch between channel targets. Recording builds commands in a reused buffer with cached glyphs.
- CPU draw cases scroll up 17 px per sample. Full repaint draws the whole window, messages repaint fills the history viewport, and incremental scrolling moves pixels and repaints exposed strips. The harness compares pixels to full repaint after reversals, jumps, clamps and each timing run.

**Cache** reports nanoseconds per operation for 101 batches after five warmups. It covers JSON decoding, page and journal merges, lookup, duplicates, edits, snapshot creation and disk persistence. A cold miss uses an empty cache directory. Warm restoration reads previously saved data and may benefit from the OS page cache.

**Native GPU** reports wall times in microseconds for 120 frames after 10 warmups. Each frame scrolls 17 px. Scene recording includes input and animation. Submission includes uploads, instanced UI drawing and the final blit command. Through-submit time combines those stages. Queue wait measures the host blocking until completion and includes driver overhead. Acquisition and presentation are excluded. The benchmark synchronizes every frame, while interactive rendering requests redraws on demand.

**Call windows** uses the `stage-bench` feature, which builds a detached call into the app; never ship that build. The call has eight people with cameras and a focused shared screen whose pictures change before every main-window frame, outside the timed part. `STELLARR_BENCH_STAGE` puts the stage in the main window (`main`), in its own window (`popout`) or pins the screen (`pip`). The other windows draw continuously alongside the main one. The run reports the same times for each window, reads each window's first frame back against the CPU picture, and prints the GPU memory each window holds with the process's resident memory on Linux.

## Source map

- [Layout](crates/ui/src/layout.rs), [input](crates/ui/src/input.rs), [animation](crates/ui/src/animation.rs) and [timeline](crates/ui/src/timeline.rs) handle hit testing, focus, transitions and visible rows.
- [Paint](crates/ui/src/paint.rs) implements clipping, compositing, masks, rounded rectangles, pictures cropped to fill a rounded rectangle, and scrolling. The [recorder](crates/ui/src/paint/record.rs) shares geometry with the CPU renderer and caches glyphs in a 2048 × 2048 coverage texture that holds every baked glyph phase and icon at once. The renderer copies only the rows each frame writes. A separate 504 × 600 RGBA texture holds the mascot scenes and default avatars.
- [Language](crates/demo/src/language.rs) applies locale changes on the UI thread. The [worker message table](crates/demo/src/language/errors.rs) handles known static client errors and notices. Unmapped messages can still appear in Polish.
- Shared static labels use `web!("room.tabLinks")`. Run `node tools/bake-labels.mjs` from this directory after changing keys or catalogs and commit the generated Rust file. CI runs `node tools/bake-labels.mjs --check`. Rust builds and the native client use only the generated code. Use `tr!` and `tr_fmt!` for native wording and parameterized labels, keeping user input and identifiers in arguments.
- [Text](crates/ui/src/text.rs) uses embedded Outfit masks and [system font fallback](crates/ui/src/text/fallback.rs) for additional grapheme clusters. Latin-1 and Latin Extended-A are baked too: the first 130 characters at four phases, the rest at whole pixels with their full ink; the letters Outfit lacks come from the system, as in the browser. See the [character list](crates/ui/src/text/characters.txt) and [license](crates/ui/src/text/OFL.txt). Run `node tools/bake-font.mjs` to rebuild the masks from the web client’s Outfit files, or name masks such as `11-semibold` to rebuild only those. The masks are cut from Chrome’s page text, as the web shows it; canvas text carries about a tenth more ink and reads bolder. Text is set by a face, the element’s CSS size and weight with its tabular figures and letter-spacing, as the web sets it: body text is 400 up to 15 px, and a size and weight that are not baked resolve as CSS font matching does among the baked cuts. Pairs kern by Chrome’s own measurements of the same faces, spaces included, so a run is as wide as on the page to a fraction of a pixel; carets and selections stand where kerned glyphs start. A line that fits however its pairs kern is measured without reading them. Each glyph is baked at four quarter-pixel phases and, as in the browser, lands on the nearest quarter pixel with the matching mask, so spacing follows the font’s advances rather than whole pixels. Styled runs in a message go on from the unrounded end of the run before, so a space at a style change keeps its width. The tool writes [bake.txt](crates/ui/src/text/bake.txt) with the Chrome build, platform, command and font hashes it used. Chrome 159.0.8154.108 on macOS arm64 made the committed masks. On a system with no fonts at all, the fallback shapes with the web's Outfit subsets compiled into the app, which `node tools/bake-outfit.mjs` converts to TrueType and `--check` compares with a fresh conversion.
- [Icons and art](crates/ui/src/icons.rs) use the broken stroke variant from `packages/stellarr-icons`, the mark from `website/src/images/logo/small.svg`, and the login illustration, welcome sticker and 20 default avatars from `web/public/`. Run `node tools/bake-art.mjs` to rebuild them. Both generators work with Node 24+ and local Chrome. The compiled application embeds the generated files and needs neither tool at runtime. Friends empty states and the other account screens also embed WebP images from `web/public/mascot` at build time and decode each on first use, so the first sign-in frame decodes nothing. Run `node tools/bake-emoji.mjs` to refresh the curated DM emoji and search terms from the web table.
- [Chat scene](crates/demo/src/lib.rs) and [view](crates/demo/src/view.rs) serve the [native shell](crates/app/src/main.rs), [image exporter](crates/demo/examples/chat.rs) and [engine benchmark](crates/demo/benches/engine.rs).
- [Account screens](crates/demo/src/login.rs) compose each page in [pages](crates/demo/src/login/pages.rs) from the controls in [pen](crates/demo/src/login/pen.rs); [check](crates/demo/src/login/check.rs) ports the web password, username and invite rules and [cells](crates/demo/src/login/cells.rs) draws code cells. [Live snapshots](crates/demo/src/live.rs) and [session controller](crates/app/src/session.rs) connect the native window to the [network worker](crates/client/src/worker.rs) and [channel cache](crates/cache/src/lib.rs).
- [Channel operations](crates/client/src/chat_ops.rs), [administration](crates/client/src/chat_ops/admin.rs), [moderation](crates/client/src/chat_ops/moderation.rs), [direct messages](crates/client/src/social.rs), [encrypted messages](crates/client/src/e2ee.rs) and [voice](crates/client/src/voice/mod.rs) use the signed-in session.
- [Noise suppressors](crates/denoise/src/lib.rs) compile SpeexDSP, RNNoise and GTCRN from the commits and models the web's recipes pin, run them as the web's worklets do, and hold them to the web's suppressor records in the [oracle test](crates/denoise/tests/oracle.rs): Speex and RNNoise sample for sample, GTCRN to within 0.25 dB per 10 ms block. GTCRN's network is C that the web recipe's generator, rewrite_gru.py and onnx2c, writes from the model. The same crate holds the web's [speech detector](crates/denoise/src/detector.rs), its gate and leveller, which the [capture test](crates/denoise/tests/capture.rs) holds to the web's capture records. Run `node tools/bake-denoise.mjs` to make the engines' sources again and `--check` to compare. It needs git, a C compiler and the network, and for GTCRN uv with Python 3.12, cmake and protobuf.
- [GPU presenter](crates/app/src/gpu.rs) and [shader](crates/app/src/ui.wgsl) draw the recorded commands.
- [Packaging](packaging/README.md) covers the Linux AppImage, deb and rpm, the Windows installer and the CI checks.
