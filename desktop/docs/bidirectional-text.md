# Bidirectional chat text

Arabic, Hebrew and mixed prose use the existing cosmic-text system font shaper. An initial left-to-right mark provides the web chat's left-to-right paragraph context. The app keeps logical UTF-8 order for copying, editing and storage. Ordinary supported Latin text stays on the Outfit atlas. Monospace code keeps its logical column grid.

A line's resolved glyph positions drive hit testing, caret placement and selection in the chat composer. Styled portions of a visual run paint in the same order used for link and spoiler hit boxes. Concealed text still contributes to measurement and direction. Only the mask reaches the recorded draw list. Keyboard movement follows logical graphemes. Direction boundaries can have two valid caret positions, and the editor shows one. Other single-line forms can still rely on prefix widths.

Each shaping job covers at most 1,024 UTF-8 bytes at grapheme boundaries. One oversized cluster displays a replacement glyph. Long lines may change joining or visual order at chunk boundaries. Rich spans can also interrupt joining. Isolates and overrides spanning line breaks are resolved line by line. The selected fallback font, mixed-script advances and weight can vary by OS.

The rendering thread keeps one recent fitting width per shaped run. The cache charges entries for byte length and potential raster area, clearing at a budget of 1,024 units. Wide images rasterize in tiles of up to 2,048 pixels. Login, session and protected conversation transitions release the shaped strings, scratch storage and images, retaining the system font catalogue. These caches live in process memory only. Eviction releases allocations without any guarantee of physical memory erasure.

## Checks

From the desktop workspace run the following commands.

```sh
cargo test --locked -p stellarr-ui -p stellarr-demo --lib
STELLARR_JSON=1 cargo bench --locked -p stellarr-demo --bench engine > engine.jsonl
```

Unit tests cover mixed numbers, Hebrew caret order, composition and selection, malformed controls, oversized clusters, changing width and size, reset and redraw, hidden spoilers and link targets. A clipped CPU draw and a replay of recorded RGBA tiles must match pixel for pixel.

A synthetic four-message chat was checked on macOS at 320 × 700 and 1280 × 800 against a local production web build with loopback fixtures. Both broke the mixed message before the last Arabic word at 320 and kept it on one line at 1280. Hebrew numerals, the Arabic author and the link to the left of the spoiler appeared in the same order. Font widths and baseline spacing differed. Account details, connection state and timestamps were independent fixtures.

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
