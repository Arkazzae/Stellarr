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

## Apple M5 measurements, 20 December 2026

Rust 1.100.0 on macOS arm64, optimized builds from independent Git archives using the same locked external release libraries. The baseline was 0.3.0 (`707782ea`). First we measured development commit `d55b8c62`. The optimized scene used `d16defdad` with the changes in `3e0ff7db`, `13020382`, `f10c307b` and `d7c73455`. The connected workload also included the timestamp change from `66dabdea`. This isolates the measured edits from concurrent server import and translation work. For the older development build a test adapter set the offline provider without a request handle.

Six pairs per comparison used the 10,000-row fixture. Each percentage compares with 0.3.0 in the same series. Times in the last two columns come from the optimized series only. The reflow round trip here returned to 1280 × 800. The permanent benchmark returns to 1280 × 720.

| CPU case | Initial dev vs 0.3.0 | Optimized vs 0.3.0 | 0.3.0 p50 | Optimized p50 |
| --- | ---: | ---: | ---: | ---: |
| Scroll, tick and record, 1280 × 800 | −37.9% | −37.5% | 53.5 µs | 33.3 µs |
| Full paint, 1280 × 720 | +0.9% | +4.0% | 869 µs | 881 µs |
| Incremental paint, 1280 × 720 | 0.0% | +4.2% | 148 µs | 148 µs |
| Full paint, 1920 × 1080 | +9.9% | +3.8% | 1.72 ms | 1.65 ms |
| Incremental paint, 1920 × 1080 | +4.1% | −4.7% | 434 µs | 426 µs |
| Demo preparation | +18.1% | −44.9% | 6.82 ms | 4.32 ms |
| Demo reflow | +4.8% | −27.9% | 7.47 ms | 5.61 ms |

Recording, demo preparation and reflow improved in all six optimized pairs. Paint results varied in both directions. For example, 1080p full paint ranged from −21.6% to +50.1% across pairs. Background work affected scheduling. An independent native smoke test on the shared checkout matched Metal readback to CPU pixels on all eight frames before the clock change.

### Connected workload after caption and snapshot changes

The follow-up used `d8c8bc62` plus `a6eacbce` and `770f4af3`. Each baseline ran in eight alternating pairs with the same optimized executable and wire projection. The table gives median p50 times from the 0.3.0 comparison. Both percentage columns use within-pair changes. Host load differed from the earlier ten-pair series below.

| 1,000 messages | 0.3.0 p50 | Follow-up p50 | vs 0.3.0 | vs d8c8bc62 |
| --- | ---: | ---: | ---: | ---: |
| Plain initial load | 270 µs | 194 µs | −25.7% | −38.2% |
| Plain unchanged | 12.2 µs | 11.3 µs | −9.0% | −22.2% |
| Plain one edit | 12.2 µs | 11.3 µs | −9.3% | −20.8% |
| Plain scroll, tick and record | 12.3 µs | 8.0 µs | −37.4% | +3.6% |
| Links initial load | 269 µs | 242 µs | −10.5% | −39.0% |
| Links unchanged | 12.4 µs | 11.3 µs | −9.0% | −17.7% |
| Links one edit | 12.5 µs | 11.7 µs | −6.2% | −17.5% |
| Links scroll, tick and record | 11.7 µs | 7.8 µs | −36.1% | +1.2% |

Each initial load improved in all eight pairs against `d8c8bc62`. Against 0.3.0 plain load improved in eight pairs and links in six. Every repeated snapshot case in the table improved in seven pairs against 0.3.0. Plain unchanged p95 rose from 13.6 to 20.7 µs and plain one-edit p95 from 16.7 to 21.3 µs. The plain tick alone rose from 0.7 to 4.2 ns. Recorded scroll results against `d8c8bc62` varied from −18.6% to +8.6% for plain text and −27.8% to +24.1% for links.

Initial load now defers localized author captions until the row is drawn. Local time conversion, day boundaries and grouping remain eager. Repeated snapshots skip text comparisons only when both projections use the same immutable client message and its own display name and content. In the 0.3.0 series, enabling the offline provider on ordinary links took 11.0 µs unchanged and 11.8 µs with one edit. The corresponding figures were 11.3 and 13.0 µs with cards, 12.6 and 12.8 µs with matching GIF URLs. These feature cases have no 0.3.0 equivalent.

### Connected workload before caption and snapshot changes

Ten pairs per comparison (four followed by six) used the live projection from `d8270a89`. The same optimized binary ran against both baselines. These figures measure the UI after the wire messages have arrived.

| 1,000 messages | 0.3.0 p50 | Optimized p50 | Paired change |
| --- | ---: | ---: | ---: |
| Plain initial load | 460 µs | 539 µs | +36.0% |
| Plain reflow | 312 µs | 141 µs | −57.3% |
| Plain unchanged | 24.0 µs | 22.3 µs | +1.2% |
| Plain one edit | 26.9 µs | 30.2 µs | +3.8% |
| Plain scroll, tick and record | 25.0 µs | 13.4 µs | −42.6% |
| Links initial load | 456 µs | 677 µs | +63.0% |
| Links reflow | 320 µs | 153 µs | −49.6% |
| Links unchanged | 20.8 µs | 25.6 µs | +17.1% |
| Links one edit | 20.6 µs | 23.7 µs | +21.2% |
| Links scroll, tick and record | 24.8 µs | 13.8 µs | −40.3% |

The initial load still costs more than in 0.3.0. The newer app converts timestamps to local time and prepares rich text and link metadata. The unchanged and one-edit link cases were slower in nine of ten pairs. Plain snapshots varied in both directions. The idle scene tick rose from about 1 ns to 6 ns per call without a provider. The input and recording measurement includes that cost.

In the same series the offline provider with ordinary links took 22.7 µs for an unchanged snapshot and 23.9 µs for one edit. Adding 100 server previews took 26.3 and 25.1 µs respectively. Matching GIF URLs took 28.4 and 26.8 µs. Differences between those medians are sensitive to host load. Release 0.3.0 lacked these features.

Against `d55b8c62`, initial load improved in every pair for each workload. The median paired reductions were 23.6% for plain messages, 21.9% for links, 21.2% with the provider enabled, 22.2% with previews and 22.3% with matching GIF URLs. This comparison includes all the measured edits. It does not isolate the effect of timestamp formatting. Repeated snapshots varied in both directions. The largest median increase was 9.2% for unchanged cards, with individual changes from −35.7% to +43.1%.

## First append after a snapshot

The [bidirectional text notes](bidirectional-text.md) cover warm wrapping, recording and scrolling. A separate probe isolated the engine benchmark's first append. The untimed setup loads an exact-size history. The timed snapshot compares every row and adds one. This case uses projected strings with no raw message, network or worker.

On the same Apple M5, six alternating pairs per comparison used 20 warmups and 201 single-operation samples per process. The initial comparison of `420703382` with `eb9a0c555` showed a 10,000 + 1 p50 rise from 121.5 to 145.3 µs (+19.8% paired). Reserving exactly the initial length required a new allocation on the next append. Commit `985c318e` leaves 1/16 extra capacity rounded up, capped at 256 rows. A deterministic test checks both the pointer and capacity across unchanged and first-append snapshots at 50 and 1,000 rows.

The candidate below applies only that change to `eb9a0c555`. Each baseline has its own six-pair series. Values are median p50 and p95 in µs. Paired percentages compare p50 within each pair.

| Baseline | History + 1 | Baseline p50 | Candidate p50 | Paired change | Baseline p95 | Candidate p95 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| eb9a0c555 | 50 | 1.52 | 1.42 | −6.6% | 1.63 | 1.54 |
| eb9a0c555 | 1,000 | 13.00 | 14.10 | +6.3% | 14.90 | 16.92 |
| eb9a0c555 | 10,000 | 152.27 | 136.94 | −6.2% | 203.38 | 172.60 |
| 420703382 | 50 | 1.31 | 1.23 | −3.4% | 1.42 | 1.31 |
| 420703382 | 1,000 | 11.52 | 12.13 | +6.8% | 13.27 | 13.90 |
| 420703382 | 10,000 | 111.06 | 117.73 | +6.7% | 181.96 | 139.27 |

The 10,000-row candidate improved against `eb9a0c555` in all six pairs and remained slower at p50 than `420703382` in four. The 1,000-row case retained a small slowdown. Allocator behavior and host load vary across platforms. The timings cannot establish the size of the effect on another CI runner.

## Native window

The application measures its own window. From the desktop workspace run `cargo run --release --locked -p stellarr-desktop --features stage-bench -- --benchmark`, or `--idle` or `--smoke-test` in place of `--benchmark`.

- `--benchmark` scrolls the long fixture channel for 120 frames after 10 warmups. It reports percentiles for CPU recording, GPU submission and the queue wait, the bytes written to the GPU per frame and the pictures left out because the sprite space was full. `STELLARR_BENCH_STAGE=main`, `popout` or `pip` shows a call stage with eight cameras and a screen at 960 × 540 instead, and first compares each window's picture with the CPU's. `STELLARR_BENCH_RESIZE=1` moves the right edge by 40 px on every frame and adds the time each resize took.
- `--idle` lets the window settle for 3 s and then counts wakeups, frames and process CPU time over three phases of `STELLARR_IDLE_SECONDS` (20 by default): without the focus, with it, and covered. With `STELLARR_BENCH_STAGE=main` it idles on the call stage, and with `popout` it also counts the frames of the stage's own window. `STELLARR_BENCH_TRAFFIC=n` then sends an update of a busy server every n ms through the worker's path, in turn a message in another channel, the same count again, that channel read elsewhere and a person's presence.
- `--smoke-test` compares the GPU's readback with the CPU's picture on eight frames and fails on a difference above 2 in any channel. `STELLARR_SMOKE_LOSE_GPU=n` destroys the device after frame n, as a driver reset does, and every later frame must match on the new device. `STELLARR_SMOKE_PANIC=n` panics while frame n is acquired; the run must report the panic and exit with code 1, not abort.

On X11, `WINIT_X11_SCALE_FACTOR=1.5` draws at 150 %. The runs below used Xvfb with a 3840 × 2160 screen and Mesa's lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json WGPU_BACKEND=vulkan`), so the queue wait measures a CPU rasterizer rather than a GPU.

### Ubuntu with lavapipe, 21 December 2026

AMD Ryzen 9 9900X, Ubuntu 24.04.5, Rust 1.100.1, release builds with `stage-bench`, one run per row on a shared host. Stage 1 is `5dce8dbb9` to `2f7699c20`, measured on top of `3d8c15d75` before it reached dev.

The chat scene idles the same before and after stage 1 at 1×: 6 wakeups a minute without the focus, 3 with it and 3 covered, no frames, and at most 0.5 ms of CPU a second. It has no deadlines, so it cannot show the deadline and covered-window changes. On the call stage at 1× after stage 1, the window woke 186 times a minute without the focus and 183 with it, drew 123 frames a minute and used 108.5 and 109.5 ms of CPU a second. Covered, it woke 6 times a minute, drew nothing and used no measurable CPU. The call stage was not measured before stage 1.

The device-loss smoke test at 150 % lost the device after frame 3, took a new one and matched the CPU on all eight frames.

At 150 % stage 1 still drew 1280 × 800 and stretched it, and stage 2 draws 1920 × 1200 device pixels. The first four columns compare the two before stage 2 moved onto the kerned text, and at 1× nothing changes there. The last two are stage 2 as it lands, on top of the kerned text:

| Scroll benchmark, 1280 × 800 | Stage 1, 1× | Stage 2, 1× | Stage 1, 150 % | Stage 2, 150 % | Landed, 1× | Landed, 150 % |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| CPU recording p50 / p95 | 22 / 46 µs | 22 / 42 µs | 62 / 98 µs | 116 / 171 µs | 28 / 62 µs | 132 / 210 µs |
| Through submission p50 / p95 | 50 / 98 µs | 51 / 98 µs | 149 / 245 µs | 205 / 308 µs | 59 / 111 µs | 229 / 368 µs |
| Queue wait p50 | 1.57 ms | 1.48 ms | 2.41 ms | 2.78 ms | 1.45 ms | 2.77 ms |
| Written to the GPU per frame p50 / p95 | 68 / 94 KiB | 68 / 94 KiB | 68 / 94 KiB | 68 / 101 KiB | 68 / 93 KiB | 68 / 102 KiB |
| GPU memory | 36.9 MiB | 36.9 MiB | 51.6 MiB | 60.4 MiB | 40.9 MiB | 68.4 MiB |

Most of the extra recording time is text and icons made at the device size, and the extra memory is the canvas at the window's own size and a mask atlas twice as tall. As landed the atlas has twice the rows again, for the kerned text's larger bake, which is 4 MiB more at 1× and 8 MiB at 150 %. The landed timings differ from the first columns by less than two runs of one build differ on this host. With every resize at 150 %, stage 1 took 674 µs at p50 and 1,636 µs at p95, and the frame after it wrote up to 5.2 MiB. Device pixels first made that 1,581 and 3,121 µs and 9.2 MiB, because each resize started a new atlas. Keeping the atlas across a resize brought it to 497 and 609 µs and 101 KiB. At 1× a resize now takes 272 µs at p50. As landed it takes 453 µs at p50 and 539 µs at p95 at 150 %, and 278 µs at p50 at 1×.

The call stage's figures in this paragraph are from before its pictures were drawn from planes of their own. At 150 % it recorded in 751 µs at p50 and wrote 11.9 MiB to the GPU on every frame, as at every scale, because each picture was copied again at the size it was drawn. Now a picture goes to the GPU once, whole, at the stream's own size, and a frame that shows the same one again uploads none of it. The benchmark gives every stream a new picture on every frame, so there it writes 17.8 MiB a frame. At 200 % (2560 × 1600) recording took 1,040 µs and the lavapipe queue wait 8.7 ms. Idling on the call stage at 150 % the window drew 120 frames a minute and used 209.5 ms of CPU a second, most of it lavapipe filling 2.25 times the pixels, and covered it drew nothing. As landed the call stage records in 818 µs at 150 % and 1,068 µs at 200 %, where the queue wait is 9.6 ms. Idling on it at 150 % the window draws 120 frames a minute without the focus and 123 with it and uses 205 ms of CPU a second, and covered it wakes 6 times a minute and draws nothing.

The smoke test matched the CPU at 1×, 125 %, 150 % and 200 %, and at 150 % after losing the device, before and as landed. As landed, `STELLARR_SMOKE_PANIC=3` at 150 % reported the panic and did not abort. The stage benchmark's first pictures matched within 2 at 1×, 125 % and 200 %. At 150 % one dark pixel of the main window and of the popout differed by 3 (GPU 26, 26, 30 against CPU 24, 24, 27), in the rounded corner of a camera tile, where its fill, picture and border overlap the panel. Why the GPU and the CPU disagree there is not known yet. The picture-in-picture window matched exactly. The landed run gave the same pixels.

Timed interface states no longer keep the window drawing. Copying an invite link, previewing a sound, recording or playing back a voice message, and testing a device each used to ask for a frame on every tick while they lasted. At 60 Hz that is about 84 frames for the 1.4 s "Copied" label, 300 for a five-second microphone test and 36,000 for a ten-minute recording. Each now tells the frame loop when its next visible change is due: the label's end, a preview's end, the recording clock's next second (then every 20 ms until it turns), and a device test every 50 ms. That makes 2 frames for the label, about one a second while recording, and twenty a second during a device test. Local players are also checked once a second, so an early device error still shows. These counts follow from the code, since no benchmark holds the window in those states. The idle chat scene is unchanged at 6, 3 and 3 wakeups a minute and no frames.

Eased scrolling adds no work to a frame that is not scrolling. While a wheel or key scroll runs, the scene samples one cubic-bezier curve per frame and replays the step as an ordinary pixel scroll, so the drawing cost is that of a direct scroll of the same distance. Frames come through the existing redraw-after-present path only while the curve runs, and they stop when it lands. The scroll benchmark drives pixel scrolls with easing off, so it does not measure the eased path itself. Runs before and after it at 1× and 150 % differed by less than run-to-run noise, and GPU memory stayed at 40.9 and 68.4 MiB.

Pictures that stay the same from frame to frame are kept on the GPU. Avatars, server icons, link and attachment previews, GIF frames, activity icons and covers, the wallpaper, the photo viewer's picture, custom emoji and the pictures built into the app are each copied once, by an id and a version, into rows below the frame's own sprites, and a frame that draws them again uploads nothing of theirs. The kept space starts at 256 rows of 2,048 pixels (2 MiB) when a picture first needs it and doubles up to 8,192 rows (64 MiB), or to what the GPU's largest texture leaves beside the 2,048 rows of the frame's own sprites. Once three quarters of it is taken it starts over, growing first if the last frame alone drew more than half of it, and a picture that finds no room goes to the frame's own sprites as before. Once 600 frames in a row draw under an eighth of a grown space, it starts over at the size they need and the GPU's texture is made again at that size. It counts frames, not time, so a window that draws nothing, hidden or idle, keeps its rows until it draws again. A window's first canvas takes the GPU's largest texture as its bound. Camera and screen pictures, in the call's other windows as well, go to the GPU as planes of their own, once for each new picture. An activity page's picture, voice clips and banners made for each frame still copy into the frame's 16 MiB sprite space.

`cargo test --release --locked -p stellarr-demo --lib gif_cost -- --ignored --nocapture` draws the GIF picker with twelve results of 280 × 168. Before, each frame copied 2.26 MB of pictures and recorded in 47.4 µs at p50. With the frames kept, and the picker's built-in pictures too, it hands the GPU no picture bytes once the first frames have copied them, and records in 7.6 µs. The two scenes without GIFs record in about 17.2 µs either way. On lavapipe, `cargo test --locked -p stellarr-desktop kept_pictures_draw -- --ignored --nocapture` draws kept pictures at their size, halved, round, covered and clipped beside a frame's own picture, at 1× and at 150 %. It matched the CPU within 1 in every channel on the first frame, after a new version, on a new device, after the kept space grew and after 601 quiet frames shrank it again. A frame that drew the same pictures again uploaded none of their rows, and a new version only the rows its copy took. Growing and shrinking changed the texture by exactly the kept rows added or taken away. The scroll benchmark draws no pictures, and the smoke test's sign-in screen draws no kept ones, so neither changes.

An update from the server draws only the windows it can change. Each used to draw the main window and the stage's own window again, whatever it was. Now the messages, counts, typing, presence, threads, sends and notices that only the rooms show draw the main window. A read, and a count the rail already shows, draw nothing. The call's pictures draw only the windows showing them, as before, and anything else draws both. With the stage popped out at 1× and an update every 60 ms (`STELLARR_BENCH_STAGE=popout STELLARR_BENCH_TRAFFIC=60 --idle`), the main window drew 1,089 frames a minute before and 612 after, and the stage's window 1,017 before and none after. Without the focus the process used 2,208 ms of CPU a second before and 294 after. Most of that was the popped-out stage drawn again: with the main window covered, the stage's window still drew 1,059 frames a minute and used 1,765 ms of CPU a second, and now it draws none and uses 1.5 ms. The stage's own recording takes 63 µs at p50 (`STELLARR_BENCH_STAGE=popout --benchmark`), so nearly all of that time was the GPU's side, which lavapipe runs on the processor. With no updates the same scene draws 123 frames a minute in the main window and none in the stage's, and uses 57 ms of CPU a second.

A window draws while something in it moves, and only that window. What moves is said where it is drawn (`stellarr_ui::motion`), so each window knows by itself whether it needs another frame. With the stage popped out and the rail's channel menu opened from a script (`--idle` in a build with `stage-bench,shots`, whose `state` line counts both windows' frames), the main window drew 12, 17 and 25 frames in the first 130 ms of three openings, whose entrance takes 110 ms, and at most 3 more until it rested, 0 in the next 5 s with the menu open, 1 to close it and 0 in the 2 s after that. The stage's window drew 0 throughout. Xvfb does not hold frames back to a refresh rate. A window presents in step with its display, so at 60 Hz the entrance has room for about 7 frames.

With nobody touching it, the window draws only what changes by itself. A script opened 87 states of the app at 1280 × 800, its menus, dialogs, conversations and settings pages among them, let each one settle and counted the frames of the next 5 s. 83 drew none. The three with a call in view drew 5, one for each second of the call's clock, and the one that had lost its server drew 1. Before, the voice page of the settings drew 10, because looking for new devices twice a second drew the window each time, and a call 9, because each measurement of its link did too. A look for devices now draws only when it finds a change, and a measurement only while the pointer rests on the clock, which shows it.

An open profile or activity picker no longer repacks the mask atlas on every frame. Their cards hid square corners under masks painted in the sheet's colour and handed to the frame as fresh bytes. The atlas cannot key bytes it does not own, so it started over at the end of each such frame, and the next frame packed and uploaded every letter and icon it drew again. Now each corner is made once at the display's pixels under a key and stays in the atlas. `cargo test --release --locked -p stellarr-demo --lib -- --ignored profile_cost --nocapture` draws the profile at 1280 × 800 for 100 frames after 10 warmups. Before the change it recorded in 51.0 µs at p50 and 56.2 µs at p95 and wrote 76 KiB of atlas rows on every frame. After it, two runs recorded in 22.7 and 21.1 µs at p50 and 23.2 and 22.2 µs at p95 and wrote no atlas rows. The activity picker drew its cover's corners the same way and now makes the same call, but no benchmark covers it.

With a screen reader on, `cargo test --release --locked -p stellarr-desktop accessibility_cost -- --ignored --nocapture` times an update of the accessibility tree. Moving the focus on every update, it took 16.8 µs at p50 with the 28 items of a 1280 × 800 window and 27.9 µs with the 39 of a 2560 × 1600 one, and an unchanged snapshot took a few nanoseconds. Each item finds its earlier node by scanning the earlier items, which grows with the square of their number. Grouping them in a hash map first was no faster at these counts: in one run each way it was 6 to 20 % slower, within what this host varies by. The scan stays.
