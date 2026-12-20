# Stellarr Desktop

Run from `desktop/` with stable Rust and Cargo. The native window needs a display and a graphics adapter supported by wgpu. The UI engine and chat scenes use safe Rust and only the standard library. Separate crates handle the native window, GPU rendering, network and cache.

```sh
cargo run --release --locked -p stellarr-desktop
```

See [0.1.0 release notes](releases/0.1.0.md) for downloads, checksum instructions and the features that still require the web app.

## Sign in or try Demo

The interface is in Polish. Enter an instance origin such as `https://chat.example.org` without a path. HTTP is accepted only for loopback development. Enter the login or email and password of an existing account, then choose **Zaloguj się**. The account needs access to a text channel on the selected server.

Tab and Shift+Tab move between controls. Enter activates the focused button or submits the form from a field. **Pokaż** reveals the password and **Ukryj** masks it again. Escape clears it. The form clears the password on submission and the worker keeps the session cookie in memory.

Native sign-in requires a password login that returns a session immediately. There is no saved sign-in, MFA challenge, passkey or SSO flow. **Nie pamiętam hasła** opens password recovery in the browser. **Otwórz w przeglądarce** opens the web login page. The two apps have separate sessions.

Choose **Demo** for four local channels with sample members and history. Escape dismisses an open panel or message action first. When none is open, Escape returns from Demo to sign-in and discards local changes. Demo, benchmarks and smoke tests work without an account or a network connection.

## Use text channels

- **Navigate.** Choose a server on the left, then a text channel. Click a group heading to collapse or expand it. In narrow windows, open the channel list with the menu button. The members button shows the roster and presence. Avatars come from the bundled defaults. Unread counts start at zero when a server opens and track live activity. The client sends a read acknowledgement when you reach the latest message in a connected channel.
- **Write.** Click to position the caret. Use Left, Right, Home, End, Backspace or Delete. Paste plain text with Ctrl+V or Command+V on macOS. The single-line composer replaces pasted line breaks and tabs with spaces. Enter or the send arrow submits the draft. After a failed post, retrying the same text and reply target in that channel reuses its message ID.
- **Act on a message.** Hover over a row to reply, copy the full text or toggle a heart. You can edit or delete your own messages. Submit edits with Enter. Deletion requires confirmation. Escape cancels a message action.
- **Read and search.** Use the wheel, Up, Down, Page Up or Page Down to scroll. Home and End jump through history when no text field has focus. **Starsze** loads another page when available. The magnifying glass searches the current channel's loaded message bodies. Use the arrows to move between matches.
- **Sign out.** Use the sign-out icon beside your account and wait for confirmation. Closing the window drops the local session without requesting server logout.

The composer supports IME preedit and commit. Editing operates on Unicode scalar boundaries. Text selection, rich formatting and full text shaping are unavailable. The [bundled character set](crates/ui/src/text/characters.txt) covers printable ASCII, Polish and German letters and selected punctuation. Other characters, including most emoji, appear as `?`.

## Optional environment settings

| Variable | Effect |
| --- | --- |
| `STELLARR_URL` | Prefills the editable instance origin. |
| `STELLARR_SERVER_ID` | Selects the initial server ID within the instance. Without this setting the API chooses the default server. |
| `STELLARR_CACHE_DIR` | Enables **plaintext** transcript storage. Choose a private directory on a trusted machine. Leave unset for memory only. |

## History, synchronization and privacy

Drafts stay in memory per channel. **Server switching is blocked while messages are sending or any channel has a draft.** Wait for pending sends and send or clear each draft. Switching clears the previous server’s transcript cache.

The network worker keeps the current channel and three recently visited channels in memory, with up to 1,000 messages per channel. WebSocket delivers live events. HTTP supplies history and reconciles missed changes on reconnect. After a sync reset or eight journal pages without catching up, the worker can replace the cached window with the latest history page. Only the latest page gets a fresh reaction snapshot on reconnect. Older reactions and quoted replies can be stale.

If you enable disk storage, use a private directory dedicated to the app. **Files contain plaintext** message bodies, quoted text, author data, IDs, reactions and sync state. They exclude passwords, cookies and drafts. The cache is scoped by origin, user, server and channel. Files can survive window close. Sign-in and an access check precede restoration. Restored data can appear while synchronization is in progress. Logout and detected loss of access trigger cleanup. Check for cleanup errors before leaving a shared device.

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
- [Paint](crates/ui/src/paint.rs) implements clipping, compositing, masks, rounded rectangles and scrolling. The [recorder](crates/ui/src/paint/record.rs) shares geometry with the CPU renderer and caches glyphs in a 1024 × 1024 coverage texture. A separate 504 × 600 RGBA texture holds the mascot scenes and default avatars.
- [Text](crates/ui/src/text.rs) uses embedded Outfit masks. Unsupported characters display as `?`. See the [character list](crates/ui/src/text/characters.txt) and [license](crates/ui/src/text/OFL.txt). Run `node tools/bake-font.mjs` to rebuild the masks from the web client’s Outfit files.
- [Icons and art](crates/ui/src/icons.rs) use the broken stroke variant from `packages/stellarr-icons`, the mark from `website/src/images/logo/small.svg`, and the login illustration, welcome sticker and 20 default avatars from `web/public/`. Run `node tools/bake-art.mjs` to rebuild them. Both generators work with Node 24+ and local Chrome. The compiled application embeds the generated files and needs neither tool at runtime.
- [Chat scene](crates/demo/src/lib.rs) and [view](crates/demo/src/view.rs) serve the [native shell](crates/app/src/main.rs), [image exporter](crates/demo/examples/chat.rs) and [engine benchmark](crates/demo/benches/engine.rs).
- [Sign-in form](crates/demo/src/login.rs), [live snapshots](crates/demo/src/live.rs) and [session controller](crates/app/src/session.rs) connect the native window to the [network worker](crates/client/src/worker.rs) and [channel cache](crates/cache/src/lib.rs).
- [GPU presenter](crates/app/src/gpu.rs) and [shader](crates/app/src/ui.wgsl) draw the recorded commands.
- [Packaging](packaging/README.md) covers the Linux AppImage, Windows installer and CI checks.
