# Bidirectional chat text

Arabic, Hebrew and mixed prose use the existing cosmic-text system font shaper. An initial left-to-right mark provides the web chat's left-to-right paragraph context. The app keeps logical UTF-8 order for copying, editing and storage. Ordinary supported Latin text stays on the Outfit atlas. Monospace code keeps its logical column grid.

A line's resolved glyph positions drive hit testing, caret placement and selection in the chat composer. Styled portions of a visual run paint in the same order used for link and spoiler hit boxes. Concealed text still contributes to measurement and direction. Only the mask reaches the recorded draw list. Keyboard movement follows logical graphemes. Direction boundaries can have two valid caret positions, and the editor shows one. Other single-line forms can still rely on prefix widths.

Each shaping job covers at most 1,024 UTF-8 bytes at grapheme boundaries. One oversized cluster displays a replacement glyph. Long lines may change joining or visual order at chunk boundaries. Rich spans can also interrupt joining. Isolates and overrides spanning line breaks are resolved line by line. The selected fallback font, mixed-script advances and weight can vary by OS.

The rendering thread keeps one recent fitting width per shaped run. The cache charges entries for byte length and potential raster area, clearing at a budget of 1,024 units. Line breaks are kept apart from that cache, up to about 4 MiB: each fit is remembered with the size, the width and the bytes measuring it read, about two lines from where the line starts, and answers for any later text that starts with those bytes. The chat wraps every visible message and the composer breaks its whole body on every frame; a repeated wrap shapes nothing. A keystroke shapes no line before it. The lines after it are fitted again until their breaks fall where they were, which in prose may not happen before the paragraph ends. Wide images rasterize in tiles of up to 2,048 pixels. Login, session and protected conversation transitions release the shaped strings, scratch storage and images, retaining the system font catalogue. These caches live in process memory only. Eviction releases allocations without any guarantee of physical memory erasure.

## Checks

From the desktop workspace run the following commands.

```sh
cargo test --locked -p stellarr-ui -p stellarr-demo --lib
STELLARR_JSON=1 cargo bench --locked -p stellarr-demo --bench engine > engine.jsonl
```

Unit tests cover mixed numbers, Hebrew caret order, composition and selection, malformed controls, oversized clusters, changing width and size, reset and redraw, hidden spoilers and link targets. A clipped CPU draw and a replay of recorded RGBA tiles must match pixel for pixel.

## Long pastes

`cargo test --release --locked -p stellarr-ui --lib -- --ignored right_to_left_wrapping_cost --nocapture` wraps a ten-line Arabic and Hebrew message and one-paragraph pastes of 10 and 32 KB at 380 and 700 px. Each is wrapped as the chat does and broken into lines as the composer does, first after emptying the caches and then again, keeping the best of three repeats. Then one letter is typed at the end of the text and one in its middle, and the composer breaks each new text once.

On 21 December 2026 an AMD Ryzen 9 9900X with Ubuntu 24.04 and Rust 1.100.1 gave these times in the composer, on a shared host:

| Case | First pass | Key at the end | Key in the middle |
| --- | ---: | ---: | ---: |
| Paste, 10 KB, 380 px | 54–68 ms | 0.66 ms | 34.4 ms |
| Paste, 10 KB, 700 px | 61–64 ms | 0.04 ms | 30.9 ms |
| Paste, 32 KB, 380 px | 176–180 ms | 0.06 ms | 72.9 ms |
| Paste, 32 KB, 700 px | 192–195 ms | 0.58 ms | 3.1 ms |

A key in the middle fits every line after it again until the breaks fall back in step. In the last row they soon did, and in the other three they did not before the end. The first wrap of a paste is the expensive one, in the chat as in the composer, because each line is fitted by shaping its prefixes. A new width, as in a resize, pays that again.
