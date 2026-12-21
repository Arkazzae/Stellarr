# Bidirectional chat text

Arabic, Hebrew and mixed prose use the existing cosmic-text system font shaper. An initial left-to-right mark provides the web chat's left-to-right paragraph context. The app keeps logical UTF-8 order for copying, editing and storage. Ordinary supported Latin text stays on the Outfit atlas. Monospace code keeps its logical column grid.

A line's resolved glyph positions drive hit testing, caret placement and selection in the chat composer. Styled portions of a visual run paint in the same order used for link and spoiler hit boxes. Concealed text still contributes to measurement and direction. Only the mask reaches the recorded draw list. Keyboard movement follows logical graphemes. Direction boundaries can have two valid caret positions, and the editor shows one. Other single-line forms can still rely on prefix widths.

Each shaping job covers at most 1,024 UTF-8 bytes at grapheme boundaries. One oversized cluster displays a replacement glyph. Long lines may change joining or visual order at chunk boundaries. Rich spans can also interrupt joining. Isolates and overrides spanning line breaks are resolved line by line. The selected fallback font, mixed-script advances and weight can vary by OS.

The rendering thread keeps one recent fitting width per shaped run. The cache charges entries for byte length and potential raster area, clearing at a budget of 1,024 units. Line breaks are kept apart from that cache, up to about 4 MiB: each fit is remembered with the size, the width and the bytes measuring it read, about two lines from where the line starts, and answers for any later text that starts with those bytes. The chat wraps every visible message and the composer breaks its whole body on every frame, so a long paste used to outgrow the shaping cache and be shaped again each frame; now a repeated wrap shapes nothing. A keystroke shapes no line before it. The lines after it are fitted again until their breaks fall where they were, which in prose may not happen before the paragraph ends. Wide images rasterize in tiles of up to 2,048 pixels. Login, session and protected conversation transitions release the shaped strings, scratch storage and images, retaining the system font catalogue. These caches live in process memory only. Eviction releases allocations without any guarantee of physical memory erasure.

## Checks

From the desktop workspace run the following commands.

```sh
cargo test --locked -p stellarr-ui -p stellarr-demo --lib
STELLARR_JSON=1 cargo bench --locked -p stellarr-demo --bench engine > engine.jsonl
```

Unit tests cover mixed numbers, Hebrew caret order, composition and selection, malformed controls, oversized clusters, changing width and size, reset and redraw, hidden spoilers and link targets. A clipped CPU draw and a replay of recorded RGBA tiles must match pixel for pixel.

A synthetic four-message chat was checked on macOS at 320 × 700 and 1280 × 800 against a local production web build with loopback fixtures. Both broke the mixed message before the last Arabic word at 320 and kept it on one line at 1280. Hebrew numerals, the Arabic author and the link to the left of the spoiler appeared in the same order. Font widths and baseline spacing differed. Account details, connection state and timestamps were independent fixtures.

## Long pastes

`cargo test --release --locked -p stellarr-ui --lib -- --ignored right_to_left_wrapping_cost --nocapture` wraps a ten-line Arabic and Hebrew message and one-paragraph pastes of 10 and 32 KB at 380 and 700 px. Each is wrapped as the chat does and broken into lines as the composer does, first after emptying the caches and then again, keeping the best of three repeats. Then one letter is typed at the end of the text and one in its middle, and the composer breaks each new text once.

On 21 December 2026 an AMD Ryzen 9 9900X with Ubuntu 24.04 and Rust 1.100.1 ran the test once before and once after `e0cc3c7d4`, on a shared host, when the pastes still repeated one sentence. The first pass did not change. Repeated passes:

| Case | Chat before | Chat after | Composer before | Composer after |
| --- | ---: | ---: | ---: | ---: |
| Message, 10 lines, 380 px | 10.4 µs | 1.35 µs | 1.23 µs | 0.44 µs |
| Paste, 10 KB, 380 px | 333 µs | 89 µs | 53.3 ms | 8.2 µs |
| Paste, 10 KB, 700 px | 59.3 ms | 49 µs | 59.5 ms | 4.9 µs |
| Paste, 32 KB, 380 px | 1.10 ms | 0.34 ms | 173 ms | 59 µs |
| Paste, 32 KB, 700 px | 187 ms | 0.18 ms | 192 ms | 32 µs |

The same day the pastes changed to words in an order that does not repeat, as a real paste's do not, and the same host ran the test once before and once after line breaks were kept by the text they read. In the composer:

| Case | First pass | Key at the end, before | Key at the end, after | Key in the middle, before | Key in the middle, after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Paste, 10 KB, 380 px | 54–68 ms | 54.6 ms | 0.66 ms | 55.2 ms | 34.4 ms |
| Paste, 10 KB, 700 px | 61–64 ms | 62.5 ms | 0.04 ms | 62.0 ms | 30.9 ms |
| Paste, 32 KB, 380 px | 176–180 ms | 176 ms | 0.06 ms | 176 ms | 72.9 ms |
| Paste, 32 KB, 700 px | 192–195 ms | 197 ms | 0.58 ms | 216 ms | 3.1 ms |

A key in the middle fits every line after it again until the breaks fall back in step. At 700 px in the 32 KB paste they soon did, and in the other three they did not before the end. The first wrap of a paste still takes 55 to 195 ms in the chat and in the composer, because each line is fitted by shaping its prefixes. A new width, as in a resize, pays that again.

## Warm CPU results on Apple M5

Rust 1.100.0 on macOS arm64, optimized builds using locked release dependencies. The baseline was `7de0f6df`. The candidate used that archive with only the text, editor, inline and cache changes from `98497687`, `aa6de09e`, `b6d3426c`, `5cca1fe3` and `8192cc55`. Eight paired runs alternated AB and BA in fresh processes. Each case used 20 warmups and 201 measured batches of 16 operations, or 120 frames for the 10,000-row scroll. Values are median batch percentiles in ns/op. Percentage changes are medians of within-pair p50 changes.

| Case | Baseline p50 | Candidate p50 | Paired change | Baseline p95 | Candidate p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Latin wrap 225 px | 171.9 | 177.1 | +3.0% | 186.2 | 186.2 |
| Latin record | 437.5 | 410.2 | −6.3% | 442.8 | 427.1 |
| Arabic wrap 225 px | 1218.8 | 121.1 | −90.1% | 1403.7 | 132.8 |
| Arabic record | 1799.5 | 233.1 | −87.1% | 1868.5 | 242.2 |
| Mixed wrap 225 px | 820.3 | 224.0 | −72.7% | 843.8 | 233.1 |
| Mixed record | 1157.6 | 268.3 | −77.2% | 1192.7 | 277.4 |
| Latin scroll + tick + record | 11724.8 | 11316.3 | −3.3% | 12878.0 | 12281.8 |

The mixed wrap result before caching a fit was 817.7 to 1144.5 ns (+39.0% in a separate series). Repeated widths now reuse that fit. These warm tests exclude first-time font discovery, new unique lines, GPU presentation and input latency. Latin wrap varied from −39% to +17% across pairs. The shared host had other active workloads.
