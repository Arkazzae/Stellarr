# Stellarr Desktop

Stellarr Desktop is a native Rust client for Stellarr servers. Its Polish interface uses the same scene code for the desktop window, snapshots and rendering benchmarks. The window uses winit and wgpu. There is no embedded browser.

See the [0.2.0 release notes](releases/0.2.0.md) for changes since [0.1.0](releases/0.1.0.md) and the [installation guide](packaging/README.md) for Linux x64 and Windows x64 downloads, checksums and packaging.

## Run from source

Use stable Rust and Cargo in `desktop/`. A graphical session and a compatible graphics driver are required for the window. Install a C/C++ toolchain and CMake for native dependencies. On Linux, install pkg-config and the ALSA and Opus development packages (`libasound2-dev` and `libopus-dev` on Ubuntu). On Windows, use the x64 MSVC toolchain and the Windows SDK. If CMake 4 rejects the bundled Opus project's policy version, set `CMAKE_POLICY_VERSION_MINIMUM=3.5` in the build environment.

```sh
cargo run --release --locked -p stellarr-desktop
```

On macOS with Homebrew Opus, set `OPUS_LIB_DIR` to the installation prefix, for example `OPUS_LIB_DIR=/opt/homebrew/opt/opus` on Apple silicon. The published packages target Linux and Windows.

## Sign in or try Demo

Enter an instance origin such as `https://chat.example.org` without a path. The app accepts HTTP only for loopback development. Sign-in requires access to a server with at least one visible text channel.

- **Zaloguj się** submits your login or email and password. If challenged, select an available method, enter the authenticator, email or recovery code, then choose **Potwierdź kod**. **Wyślij kod e-mailem** requests an email code when supported.
- **SSO w przeglądarce** opens the default browser for approval on supported instances. Check the instance and approve only a request you just started. Return to the app to continue. **Załóż konto** and **Nie pamiętam hasła** open registration and recovery separately. Use the web app for direct passkey flows and mandatory security enrollment.
- **Demo** opens four local channels with sample members and history. Escape closes an open panel or message action, then returns from Demo to sign-in. Demo does not exercise server features.

Use Tab and Shift+Tab to move between controls and Enter to activate the focused control. Escape dismisses dialogs. In narrow windows, use the menu button to open the server rail and channel list.

## Use text channels

- **Navigate.** Select a server and a text channel. Click a group heading to collapse or expand it. The members button opens the roster and presence. Live unread counts start at zero on server load. A connected channel sends a read receipt when you reach its latest message.
- **Compose.** Enter sends, Shift+Enter adds a line. Click to position the caret, drag to select, or hold Shift while moving with the arrow keys. Use Ctrl+A, C, X or V for selection and clipboard operations. On macOS use Command. The composer supports multiline paste and IME preedit. Sending the same failed message again in that channel reuses its client ID when the text and target match.
- **Format.** Use the formatting button or Ctrl+B for bold, Ctrl+I for italic, Ctrl+Shift+S for strikethrough and Ctrl+E for inline code. Use Command on macOS. Styling applies to inline spans. System fonts supplement the bundled Outfit masks. Glyphs and emoji depend on local fonts, and full paragraph bidirectional layout is unavailable.
- **Read.** Scroll with the wheel or Page Up and Page Down. **Starsze** loads another page when available. Open search to query the server for text, media or links. Leave the field empty to browse the index. Use **Następna strona** for older results. Indexed results, pinned messages and threads can extend beyond the loaded transcript.
- **Act on a message.** Hover over its row to reply, copy or toggle a heart. You can edit or delete your own messages. The more menu offers reactions, including server shortcodes, thread replies, pinning and attachment downloads. Access depends on server permissions.
- **Poll.** Choose **+ → Utwórz ankietę**. Enter the question and two to ten answers, choose a duration from one hour to one week and set whether several answers are allowed. Select **Opublikuj ankietę**. Use the message menu to vote, withdraw a vote or end your own poll.
- **Attach.** Choose **+ → Wybierz plik z komputera** or drop a file on the window. Check the channel, add an optional caption and confirm. Press Escape to cancel an active transfer. Once the message request starts, cancellation is unavailable. If confirmation is lost, choose **Ponów tę samą wiadomość** to retry the same submission without uploading the file again. The app accepts one regular file per post, up to 64 MiB. The server validates media types and can enforce a lower limit. Image and avatar previews use same-instance assets with a 4 MiB download cap. Animated images show a still frame.
- **Download.** Choose **Pobierz** on a file in the message menu. The app saves a uniquely named file under `Downloads` in your home directory, with a 64 MiB limit. It does not open files automatically. Check the source before opening a download.
- **Bots.** Choose **+ → Polecenia botów**. Select a command, fill in required options and submit. For a pending result, select **Sprawdź wynik**. Arguments are sent to the installed bot via your instance. Only submit information you intend to share with it.

## Direct messages and encryption

Open **DM** on the server rail. Enter a username to send a friend request. Accept or decline incoming requests, manage friends and blocked users, or open a conversation to read, send text and load earlier messages. **Rozmowa bez E2EE** identifies an unencrypted conversation. Treat its contents as readable by the server.

**Existing v2 encrypted conversations support text under the current key only.** In a locked conversation, enter the 64-hex-digit recovery code and select **Odblokuj**. Spaces and hyphens are accepted. This code is separate from the recovery codes used for sign-in. Failed recovery attempts can deplete the server's backup allowance. Avoid guessing. The client refuses to use the last remaining attempt.

Keep a device with working keys. The desktop app cannot set up or rotate keys, verify safety codes, unlock legacy PIN backups, read previous key periods or decrypt attachments. An unavailable key can leave a conversation in preview mode. Direct messages and active keys stay in memory and are excluded from the optional channel cache.

## Voice channels

Select a speaker-marked channel in the sidebar. You join muted. Use the voice bar to enable the microphone, deafen or leave. Deafening also mutes your microphone. Enable the microphone separately after restoring playback. Opening the social panel mutes the microphone. Check its state before speaking.

While the window has focus, press **Ctrl+Shift+M** to mute, **Ctrl+Shift+D** to deafen and mute, or **Ctrl+Shift+L** to leave. Use Command instead of Ctrl on macOS. Repeating a shortcut never turns the microphone back on. The voice strip stays visible in direct messages, settings and file dialogs inside the app. Select **Wycisz** while the microphone is live or **Rozłącz** to leave, even during a pending request.

The app uses the system's default audio devices and mono Opus at 48 kHz. Allow microphone access in your OS and use headphones to reduce echo. The media server must be reachable over UDP. The client has no TURN or TCP relay fallback, in-app device selector, echo cancellation, noise suppression, private calls, camera or screen sharing.

## Settings and moderation

Choose the gear beside the server name. **Mój profil i preferencje** edits the display name, custom status, bio and pronouns and saves account preferences on the server. These switches can affect other clients. Saving a setting such as email or push notifications does not establish a delivery service.

The server's permissions determine which administration controls appear. You can edit the server name and description, create and edit text or voice channels, manage roles, create and copy invite links, revoke invitations, remove members, ban with an optional reason and lift bans. Check invite destinations before sharing. Role assignment replaces the member's role selection. Confirm the displayed target or choose **Anuluj**. Access can change while a dialog is open, and the server may require fresh authentication.

Deleting a channel reloads the server. Finish sends and clear drafts first. A newly created voice channel may require reloading the server. Use the web app for advanced overrides, account security setup, bot installation and activities.

## History, synchronization and privacy

| Variable | Effect |
| --- | --- |
| `STELLARR_URL` | Prefills the editable instance origin. |
| `STELLARR_SERVER_ID` | Selects the initial server ID. If unset, the API chooses the default server. |
| `STELLARR_CACHE_DIR` | Enables **plaintext** channel history on disk. Leave unset for memory only. |

The network worker keeps the current text channel and three recent channels in memory, up to 1,000 messages each. WebSocket events update the view. HTTP history and the change journal reconcile missed updates. Reconnecting refreshes viewer-specific metadata across loaded pages within a bounded request budget. A sync reset or a long gap can replace older pages with recent history. Counts, quotes and previews may lag after connection trouble.

Drafts stay in memory. Server switching waits for pending sends and requires you to send or clear drafts. Switching clears the previous server's transcript cache. **If disk caching is enabled, choose a dedicated private directory.** Files can contain author details, text, quotes, IDs, reactions, polls, link and attachment metadata and sync cursors. They exclude passwords, session cookies, drafts and private conversations. Restoration follows sign-in and an access check. Previously saved rows may be visible during synchronization.

Use the sign-out control beside your account and wait for confirmation. Sign-out and detected loss of access trigger channel-cache cleanup. Check for errors before leaving a shared device. Closing the window drops the in-memory session without requesting server logout. Cache files can survive closing the window. Downloaded files and clipboard contents remain outside cache cleanup.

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

To test against the repository API from `desktop/`, build the server and run the opt-in integration suite. Each test starts a fresh local Testing server with disposable accounts and temporary data. The encrypted DM round trip requires Node.js 24 or later on PATH to run the web client’s TypeScript encryption code. CI uses Node.js 26. The commands below use POSIX shell syntax.

```sh
(cd ../api && cargo build --locked -p stellarr-api --bin stellarr-api)
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --release --locked -p stellarr-client --test real_api -- --ignored --nocapture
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
- [Text](crates/ui/src/text.rs) uses embedded Outfit masks and [system font fallback](crates/ui/src/text/fallback.rs) for additional grapheme clusters. See the [character list](crates/ui/src/text/characters.txt) and [license](crates/ui/src/text/OFL.txt). Run `node tools/bake-font.mjs` to rebuild the masks from the web client’s Outfit files.
- [Icons and art](crates/ui/src/icons.rs) use the broken stroke variant from `packages/stellarr-icons`, the mark from `website/src/images/logo/small.svg`, and the login illustration, welcome sticker and 20 default avatars from `web/public/`. Run `node tools/bake-art.mjs` to rebuild them. Both generators work with Node 24+ and local Chrome. The compiled application embeds the generated files and needs neither tool at runtime.
- [Chat scene](crates/demo/src/lib.rs) and [view](crates/demo/src/view.rs) serve the [native shell](crates/app/src/main.rs), [image exporter](crates/demo/examples/chat.rs) and [engine benchmark](crates/demo/benches/engine.rs).
- [Sign-in form](crates/demo/src/login.rs), [live snapshots](crates/demo/src/live.rs) and [session controller](crates/app/src/session.rs) connect the native window to the [network worker](crates/client/src/worker.rs) and [channel cache](crates/cache/src/lib.rs).
- [Channel operations](crates/client/src/chat_ops.rs), [administration](crates/client/src/chat_ops/admin.rs), [moderation](crates/client/src/chat_ops/moderation.rs), [direct messages](crates/client/src/social.rs), [encrypted text](crates/client/src/e2ee.rs) and [voice](crates/client/src/voice/mod.rs) use the signed-in session.
- [GPU presenter](crates/app/src/gpu.rs) and [shader](crates/app/src/ui.wgsl) draw the recorded commands.
- [Packaging](packaging/README.md) covers the Linux AppImage, Windows installer and CI checks.
