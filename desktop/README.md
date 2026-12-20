# Stellarr desktop UI

Run from `desktop/` with stable Rust and Cargo. The native window needs a display and a graphics adapter supported by wgpu. The UI engine and chat scenes use safe Rust and only the standard library. Separate crates handle the native window, GPU rendering, network and cache.

```sh
cargo run --release --locked -p stellarr-desktop
```

## Using the Polish desktop client

Launch the installed app or run the command above. Enter your instance origin (for example `https://chat.example.org`, without a path), username and password, then choose **Zaloguj się**. HTTP is accepted only for loopback development. Tab and Shift+Tab move between controls. Enter submits, and Escape clears the password. The password field is masked and emptied on submission. The worker keeps the session cookie in memory. There is no password command-line option, saved sign-in or two-factor challenge flow.

To explore the UI offline, click **Demo**. Its four channels, participants and history are fixtures. Escape returns to the sign-in form and discards local demo changes. Demo, benchmarks and smoke tests use no accounts or network.

- The client opens the first available text channel. Use the channel arrows to page through groups of four. **Starsze** requests older history when available. Message times are UTC. The client renders plain text and shows incoming edits and deletions. It cannot upload attachments, edit messages or join voice channels.
- The connection status appears above the timeline. The worker posts text over HTTP, listens over WebSocket and reconciles history after reconnecting. Enter or the send arrow submits the draft once. On failure it remains editable. Retrying unchanged text in that channel reuses its message ID. A successful response clears the submitted text only if the draft is unchanged.
- Click the composer to position the caret. Use Left, Right, Home, End, Backspace or Delete to edit. The single-line composer supports IME preedit and commit on Unicode scalar boundaries. Selection, clipboard integration and full text shaping are unavailable.
- Scroll with the wheel, Up, Down, Page Up or Page Down. Home and End jump through history when the composer is unfocused. Resize to see the sidebar become tabs. The timeline follows the end or keeps the top message anchored during reflow. Drafts and scroll anchors stay in memory per channel.
- Use **Wyloguj** to request server logout and clear local state. Wait for confirmation before quitting. Closing the window alone drops the client without requesting server logout.

### Optional environment settings

| Variable | Effect |
| --- | --- |
| `STELLARR_URL` | Prefills the editable instance origin. |
| `STELLARR_SERVER_ID` | Selects a server ID within the instance. Without this setting the API chooses the default server. |
| `STELLARR_CACHE_DIR` | Enables **plaintext** transcript storage. Choose a private directory on a trusted machine. Leave unset for memory only. |

The worker retains up to 1,000 messages per channel in the current channel and three recently visited channels. Older history stops at the cache limit. A disk cache is scoped by origin, user, server and channel. It contains message text, author data, IDs and sync state. Passwords, cookies and drafts are excluded. The cache can survive window close. Explicit logout or a detected loss of access triggers cleanup for the affected scope. Restoring a saved transcript requires sign-in and synchronization.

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

To test against the repository API from `desktop/`, build the server and run the opt-in integration test. It starts a fresh local Testing server with disposable accounts and temporary data. The commands below use POSIX shell syntax.

```sh
(cd ../api && cargo build --locked -p stellarr-api --bin stellarr-api)
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --release --locked -p stellarr-client --test real_api -- --ignored --nocapture
```

To test the dependency-free UI core on a machine without a Cargo registry cache, run these POSIX shell commands. Cargo can still require the native workspace dependency index even with a package filter.

```sh
mkdir -p target
rustc --edition 2024 --test crates/ui/src/lib.rs -o target/offline-core-tests
target/offline-core-tests
```

## Measuring performance

```sh
cargo bench --locked --bench engine
STELLARR_JSON=1 cargo bench --locked --bench engine > target/bench.jsonl
cargo bench --locked --bench cache
cargo run --release --locked -p stellarr-desktop -- --benchmark
```

The second command uses POSIX shell syntax. Compare p50, p95 and p99 on the same machine and toolchain with other workloads idle. These harnesses exclude displayed FPS.

**Headless CPU** reports nanoseconds per operation, using nearest-rank percentiles of 201 batch averages after 20 warmup batches. Setup, correctness checks and image export are outside the timed sections.

- Timeline tests start halfway through 1,000 or 10,000 rows. They measure scroll with visible range lookup, height edits, and appending one message plus prepending 16 or 200. Insertions include allocation.
- Text wrapping consumes every line at 420 px. Scene preparation generates 10,000 messages in the initial channel, measures wrapped heights and indexes rows. A resize round trip changes the window from 1280 × 720 to 420 × 580 and back. The scene stores message bodies and heights, wrapping visible text again for drawing.
- The live snapshot case starts with 10,000 synthetic messages already measured. It compares a 10,001-row snapshot against the warm scene and inserts one new message. It includes the linear comparison and height measurement of the new row. It excludes network, cache decoding, initial layout and drawing. The stress size exceeds the interactive worker’s 1,000-message cap.
- Idle tick samples a settled animation clock. Pointer crossing covers event dispatch between channel targets. Recording builds commands in a reused buffer with cached glyphs.
- CPU draw cases scroll up 17 px per sample. Full repaint draws the whole window, messages repaint fills the history viewport, and incremental scrolling moves pixels and repaints exposed strips. The harness compares pixels to full repaint after reversals, jumps, clamps and each timing run.

**Cache** reports nanoseconds per operation for 101 batches after five warmups. It covers JSON decoding, page and journal merges, lookup, duplicates, edits, snapshot creation and disk persistence. A cold miss uses an empty cache directory. Warm restoration reads previously saved data and may benefit from the OS page cache.

**Native GPU** reports wall times in microseconds for 120 frames after 10 warmups. Each frame scrolls 17 px. Scene recording includes input and animation. Submission includes uploads, instanced UI drawing and the final blit command. Through-submit time combines those stages. Queue wait measures the host blocking until completion and includes driver overhead. Acquisition and presentation are excluded. The benchmark synchronizes every frame, while interactive rendering requests redraws on demand.

## Source map

- [Layout](crates/ui/src/layout.rs), [input](crates/ui/src/input.rs), [animation](crates/ui/src/animation.rs) and [timeline](crates/ui/src/timeline.rs) handle hit testing, focus, transitions and visible rows.
- [Paint](crates/ui/src/paint.rs) implements clipping, compositing, masks, rounded rectangles and scrolling. The [recorder](crates/ui/src/paint/record.rs) shares geometry with the CPU renderer and caches glyphs in a 512 × 512 coverage texture.
- [Text](crates/ui/src/text.rs) uses embedded Outfit masks. Unsupported characters display as `?`. See the [character list](crates/ui/src/text/characters.txt) and [license](crates/ui/src/text/OFL.txt). Only regenerating these assets requires Node 22+ and Chrome via `node tools/bake-font.mjs`.
- [Chat scene](crates/demo/src/lib.rs) and [view](crates/demo/src/view.rs) serve the [native shell](crates/app/src/main.rs), [image exporter](crates/demo/examples/chat.rs) and [engine benchmark](crates/demo/benches/engine.rs).
- [Sign-in form](crates/demo/src/login.rs), [live snapshots](crates/demo/src/live.rs) and [session controller](crates/app/src/session.rs) connect the native window to the [network worker](crates/client/src/worker.rs) and [channel cache](crates/cache/src/lib.rs).
- [GPU presenter](crates/app/src/gpu.rs) and [shader](crates/app/src/ui.wgsl) draw the recorded commands.
- [Packaging](packaging/README.md) covers the Linux AppImage, Windows installer and CI checks.
