# Server emoji

Use the smiley button in a channel, thread or DM, or in the bio toolbar under **Profil** in the user settings. Search by shortcode or the terms in the [baked web table](../tools/bake-emoji.mjs), choose a category in the left rail or scroll through the grid. Down enters the grid, arrows move by cell or row, Home and End jump to the ends, and Enter inserts at the caret and closes the picker. Escape or clicking outside dismisses it. Point at a picture to read its name in the footer. The server emoji footer opens the existing full-size preview.

Channel and thread messages store and copy the original text. Known `:name:` tokens in prose and reactions show pictures. Links and code retain their literal labels. Spoiler masks and pointer targets use the same visual runs as the text. The member card displays emoji in status and bio. The bio also recognizes bold, emphasis, labelled and bare HTTP(S) links. Click a link to inspect its destination before opening it. Bio markup is single level. Status links remain text.

## Network and memory

A worker belongs to one login and selected server. Bootstrap creates a fresh scene. The [catalog worker](../crates/client/src/images/emoji.rs) refreshes at startup, on EmojiChanged, after reconnect and on explicit picker requests. It uses the authenticated client, requires the exact local image route for the returned ID and active server, and never derives a request from a message, spoiler, private draft or search term. Selecting the preview explicitly loads the full image. DM message bodies keep the existing text renderer.

Each refresh accepts a 128 KiB catalog response and considers its first 256 entries. It tries up to 64 uncached images in list order, reserving 512 KiB per attempt from a 4 MiB image budget and returning unused bytes on successful transfer. Headers and transport overhead are additional. Reopening the picker can load another batch. Missing, invalid and over-budget pictures fall back to text. An empty or failed catalog clears old pictures. An unchanged catalog skips transcript reflow.

The worker processes one image at a time with a 2048 px per-axis and 24 MiB decoder allocation limit. Cached static thumbnails use at most 48 × 48 RGBA pixels each, 2.25 MiB for 256 images, shared with the UI by reference. This excludes decoder scratch space, draw commands and in-flight snapshots. No new disk cache is used.

## Checks

From desktop, use an existing directory for STELLARR_EMOJI_DIR to save synthetic RGBA captures. The Testing API uses temporary accounts on loopback.

```sh
cargo test --locked -p stellarr-client --lib images::emoji
cargo test --locked -p stellarr-client --test wire
STELLARR_API_BIN="$PWD/../api/target/debug/stellarr-api" cargo test --locked -p stellarr-client --test real_api native_settings -- --ignored --test-threads=1
cargo test --locked -p stellarr-demo --lib -- emoji social::composer --include-ignored --nocapture --test-threads=1
```

At 0a59d74c on Apple M5, macOS arm64, rustc 1.100.0, the unoptimized test build gave the following warm CPU times. Transcript measurements record one body into a 500 px column, 20 warmups and 200 samples of 16 operations. The picker measures layout and drawing commands with one server name using the text fallback and the built-in Unicode table, 10 warmups and 100 single samples. These measurements exclude network, decoding, rasterization, GPU submission and presentation.

| Case | p50 | p95 |
| --- | ---: | ---: |
| 96 Latin bytes, empty catalog | 7.76 µs | 10.45 µs |
| Same text, populated catalog | 7.81 µs | 9.85 µs |
| 16 custom emoji, 96 source bytes | 8.62 µs | 14.32 µs |
| Picker in 320 px area | 95 µs | 164 µs |
| Picker in 820 px area | 147 µs | 162 µs |

Matched native CPU and Chromium production web captures at 320 × 700 and 1280 × 800 used the same six identities, three messages, reaction, profile and synthetic sun. Both showed the known emoji, unknown literal, inline code and concealed spoiler. Both pickers showed five columns at 320 and nine at 1280. Native type, platform emoji, shadows, reaction styling, surrounding controls and spacing differ. The native picker closes on insertion and does not persist recent picks. Check Windows and Linux scaling, system emoji coverage, keyboard and touch on devices.
