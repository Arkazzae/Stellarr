# Measuring desktop chat performance

From the desktop workspace on a machine with the native build dependencies installed, run the following command.

```sh
STELLARR_JSON=1 cargo bench --locked -p stellarr-demo --bench engine > engine.jsonl
```

Each JSON line gives times in ns per operation. The harness warms up for 20 batches and reports the 50th, 95th and 99th percentiles of 201 batch means. A batch of 120 recorded frames yields a mean CPU cost per frame. Its p99 describes batches, so it cannot identify individual dropped frames. Use `cargo run --release --locked -p stellarr-desktop -- --smoke-test` to compare GPU readback with CPU pixels on supported hardware.

## Workloads

- The generated 10,000-row channel includes formatting each fixture string, parsing the message, measuring it and building the timeline. The fixture now transfers ownership of formatted strings directly to rows. That saving applies only to demo construction. Reflow changes the window to 420 × 580 and back.
- The live cases use 1,000 synthetic, shared client messages with ISO timestamps. Initial load starts from an empty connected scene. Reflow resizes that populated scene. Subsequent snapshots project all messages and either preserve all rows or swap the final row with one prebuilt edit. JSON decoding and networking are outside the measurement.
- Plain messages contain no links. Links add a URL every tenth row. Provider uses those same links with the offline GIF provider enabled. Cards add server previews. GIF uses matching provider URLs and exercises visible pending requests. The fixture has no network worker. Decoding, animation and GPU upload are outside these cases.
- Tick advances scene time. Scroll, tick and record also send input and generate a CPU draw list. CPU painting measures full, transcript-only and incremental repaint separately. Each checks pixels against a full redraw after scrolling.

## Comparing revisions

Build each revision in its own directory and target. Save the commit, Rust version, hardware, flags and executable SHA-256. Use the same probe source, fixtures and viewport for both builds. A release without provider or preview support can still run the plain and URL workloads. Keep feature-specific measurements separate.

Run each binary in a fresh process. Alternate A then B and B then A for an even number of pairs. Keep the order, raw JSON and host load. For each case report the median p50 for each revision and the median of `100 × (B.p50 / A.p50 − 1)` across matched pairs. Negative values mean less wall time. Compare within a machine and inspect the spread before attributing changes to code.
