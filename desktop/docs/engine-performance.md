# Measuring performance

This document covers the CPU benchmark of the scene, the measurements a window makes of itself, and how the client avoids drawing and copying what has not changed.

From the desktop workspace on a machine with the native build dependencies installed, run the following command.

```sh
STELLARR_JSON=1 cargo bench --locked -p stellarr-demo --bench engine > engine.jsonl
```

Each JSON line gives times in ns per operation. The harness warms up for 20 batches and reports the 50th, 95th and 99th percentiles of 201 batch means. A batch of 120 recorded frames yields a mean CPU cost per frame. Its p99 describes batches, so it cannot identify individual dropped frames. `STELLARR_CASES` takes a comma-separated list and runs only the cases whose names contain one of its entries. Without `STELLARR_JSON` the harness prints a table.

## Workloads

- The generated 10,000-row channel includes formatting each fixture string, parsing the message, measuring it and building the timeline. Reflow changes the window to 420 × 580 and back.
- The live cases use 1,000 synthetic, shared client messages with ISO timestamps. Initial load starts from an empty connected scene. Reflow resizes that populated scene. Subsequent snapshots project all messages and either preserve all rows or swap the final row with one prebuilt edit. JSON decoding and networking are outside the measurement.
- Plain messages contain no links. Links add a URL every tenth row. Provider uses those same links with the offline GIF provider enabled. Cards add server previews. GIF uses matching provider URLs and exercises visible pending requests. The fixture has no network worker. Decoding, animation and GPU upload are outside these cases.
- Tick advances scene time. Scroll, tick and record also send input and generate a CPU draw list. CPU painting measures full, transcript-only and incremental repaint separately. Each checks pixels against a full redraw after scrolling.

## Comparing revisions

Build each revision in its own directory and target. Save the commit, Rust version, hardware, flags and executable SHA-256. Use the same probe source, fixtures and viewport for both builds.

Run each binary in a fresh process. Alternate A then B and B then A for an even number of pairs. Keep the order, raw JSON and host load. For each case report the median p50 for each revision and the median of `100 × (B.p50 / A.p50 − 1)` across matched pairs. Negative values mean less wall time. Compare within a machine and inspect the spread before attributing changes to code.

## Native window

The application measures its own window. From the desktop workspace run `cargo run --release --locked -p stellarr-desktop --features stage-bench -- --benchmark`, or `--idle`, `--pacing` or `--smoke-test` in place of `--benchmark`.

- `--benchmark` scrolls the long fixture channel for 120 frames after 10 warmups. It reports percentiles for CPU recording, GPU submission and the queue wait, the bytes written to the GPU per frame and the pictures left out because the sprite space was full. `STELLARR_BENCH_STAGE=main`, `popout` or `pip` shows a call stage with eight cameras and a screen at 960 × 540 instead, and first compares each window's picture with the CPU's. `STELLARR_BENCH_RESIZE=1` moves the right edge by 40 px on every frame and adds the time each resize took.
- `--idle` lets the window settle for 3 s, on macOS for 15 s, and then counts wakeups, frames and process CPU time over three phases of `STELLARR_IDLE_SECONDS` (20 by default): without the focus, with it, and covered. With `STELLARR_BENCH_STAGE=main` it idles on the call stage, and with `popout` it also counts the frames of the stage's own window. `STELLARR_BENCH_TRAFFIC=n` then sends an update of a busy server every n ms through the worker's path, in turn a message in another channel, the same count again, that channel read elsewhere and a person's presence.
- `--pacing` measures how evenly frames reach the display on the path a person's session takes, with the real clock, the event loop, and acquire and present included. It shows three rooms of 1,000 made-up messages each, with pictures, moving ones, link cards, code and emoji. They come as a server's do: a room opens empty and its messages follow 30 ms later, the first one's 300 ms after the window, and a picture is made on another thread once the scene asks for it. A script on a thread of its own scrolls the pictures for 3 s with 125 touchpad reports a second at 900 px a second, lets them run on with momentum, turns eight wheel notches that ease, and goes three times through the rooms and the settings. See [Pacing](#pacing) for what it prints. With `STELLARR_PACING=hand` it waits until the window has the keyboard and then measures 15 s of your own scrolling and changes of room.
- `--smoke-test` compares the GPU's readback with the CPU's picture on eight frames and fails on a difference above 2 in any channel. `STELLARR_SMOKE_LOSE_GPU=n` destroys the device after frame n, as a driver reset does, and every later frame must match on the new device. `STELLARR_SMOKE_PANIC=n` panics while frame n is acquired; the run must report the panic and exit with code 1, not abort.

On X11, `WINIT_X11_SCALE_FACTOR=1.5` draws at 150 %. A machine without a GPU can run all four under Xvfb with Mesa's lavapipe (`VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/lvp_icd.json WGPU_BACKEND=vulkan`). The queue wait then measures a CPU rasterizer rather than a GPU.

### Pacing

`--pacing` works from a package too, on macOS as `/Applications/Stellarr.app/Contents/MacOS/stellarr-desktop --pacing`. It fills the screen with the window and keeps it over all others for the 21 s it takes; leave the pointer alone meanwhile. A window that another one covers all the same draws nothing: the script waits up to 20 s for it to show, and a part it was covered in counts as not measured. The first line names the graphics card, its driver, the window system on Linux, the present mode and the ones the surface offers; the log has it from every start. The report begins with how many frames there were, when, and how long the window was covered or without the keyboard. Then it prints the 50th, 95th and 99th percentile and the largest value of the following for each part.

- **Between frames:** the time from one frame to the next, and how many took more than one and a half refreshes. On macOS the display itself says when it showed each frame. Elsewhere it is the time the app presented them, which says less, because frames can wait in a queue.
- **Waiting for a picture:** the time the event loop stood still in acquire until a picture to draw into was free.
- **Drawing:** from there through submission.
- **From the moment a frame shows to the display:** a motion is drawn as it stands at one moment. What matters is not how long ago that was but that it is the same for every frame, so the width that 90 % of them stay within is printed as well.
- **Steps off the even ones:** how many pixels each step between two frames differs from what the scrolled distance or the easing curve gives for the time between them. Messages move by whole pixels, and a touchpad's reports do not come in step with the display, so a few pixels remain.
- **Frames by reports in them:** how many touchpad reports each frame took in. A frame without one shows nothing new.

After the parts it prints how long the app took over what came in, such as a touchpad's report, a change of view, a room's messages or a picture, and the eight frames that held it up longest. Each of those is split into what was taken in before it, moving, painting, handing it to the GPU with the bytes that went there, and what came afterwards: presenting it and telling a screen reader.

### Reference figures

One run per column on 21 December 2026: AMD Ryzen 9 9900X, Ubuntu 24.04, Rust 1.100.1, release build with `stage-bench`, Xvfb and lavapipe, on a shared host. Two runs of one build differ by a few µs there, so use the table as an order of magnitude and compare builds only as described above.

| `--benchmark`, 1280 × 800 | 100 % | 150 % |
| --- | ---: | ---: |
| CPU recording p50 / p95 | 28 / 62 µs | 132 / 210 µs |
| Through submission p50 / p95 | 59 / 111 µs | 229 / 368 µs |
| Queue wait p50 | 1.45 ms | 2.77 ms |
| Written to the GPU per frame p50 / p95 | 68 / 93 KiB | 68 / 102 KiB |
| GPU memory | 40.9 MiB | 68.4 MiB |

With `--idle` the chat scene woke 6 times a minute without the focus and 3 times with it or covered, and drew nothing. On macOS 26, on a virtual M1, it drew nothing either and woke 21 to 27 times a minute with the focus and 6 to 9 times covered. For the first 8 to 11 s after a start macOS itself woke it about a hundred times a second, and did the same to an app with one empty window, so `--idle` begins to count there after 15 s.

## When a window draws

A window draws only while something in it changes, and only the window it changes in.

- **Motion** is declared where it is drawn (`stellarr_ui::motion`), so each window knows by itself whether it needs another frame.
- **In step with the display.** On macOS 14 and newer a frame wanted within 25 ms of the last one waits for the display's next refresh (`CADisplayLink`), takes in all input that came until then and draws what moves as it stands at that refresh. Drawn as soon as something asks for them, the first frames of a motion fill the display's queue with pictures of its beginning, and every later one waits in acquire, where the event loop stands still. A frame that comes alone is drawn at once, one for a new window size as well, and 100 ms after the last frame the display is not listened to any more. Listened to again, it takes a refresh or two to begin to tell; until then a frame goes one refresh after the last one, by a clock of its own at the display's rate. A frame drawn less than 8 ms before a refresh is shown by the one after it, so that refresh draws none: it would stay a frame behind for the rest of the motion. Where the system does not tell, on Windows, X11 and macOS 13, that clock is all there is: at most one frame a refresh, so the queue stays short, though not in step with the display. What moves is then drawn as it stands once the surface has a picture to draw into.
- **Frames take turns on the display.** The app names the present mode, since the first one a driver offers may wait for no refresh: Mesa's on X11 is `Immediate` and Direct3D 12's is `Mailbox`, and a motion drew hundreds of frames a second there. It takes `Fifo`. On Wayland, where winit draws only once the compositor asks for a frame, it takes `Mailbox` if there is one, so that a driver does not wait for the compositor again inside present.
- **Pictures of the call** are drawn when their turn comes. A decoder hands each one over as soon as it has it, and it is due at the time its sender gave it plus the delay the last 64 of its stream needed, at most 40 ms more than the fastest of them. A window draws at the refresh a picture is due at, one of a stream each, and leaves one out only when the next is overdue as well. A stream that sends nothing wakes nothing.
- **Timed states** tell the frame loop when their next visible change is due: the end of a "copied" label or of a preview, the next second of a recording's clock, and every 50 ms while a device is tested. Local players are also looked at once a second, so an early device error still shows.
- **Eased scrolling** samples one cubic curve per frame and replays the step as an ordinary pixel scroll. It costs what a direct scroll of that distance costs, and frames stop when it lands. The scroll benchmark runs with easing off.
- **Updates from the server** draw only the windows they can change. Messages, counts, typing, presence, threads, sends and notices that only the rooms show draw the main window. A read, and a count the rail already shows, draw nothing. A picture of the call draws the windows that show it. Anything else draws both.
- **First uses that would hold a frame up** are prepared on threads of their own. One looks for the system's fonts from the start of the app; emoji, code and letters outside the bundled face need them. Another makes the pipelines of the blur behind dialogs after the first frame, except on OpenGL. Whoever needs either sooner waits for it. A person's default scene is decoded on another as well when their card or the settings first show it, and their hue holds its place for that frame or two, as on the web. The scripted runs that compare pictures or time a benchmark find them at their first use.
- **Looking for devices** draws only when it finds a change, and a measurement of the call's link only while the pointer rests on the clock that shows it. The call's clock draws once a second.

## What stays on the GPU

- **Letters, icons and rounded corners** are masks in one atlas, made once at the display's pixels under a key. The atlas is kept across a resize.
- **Pictures that stay the same** from frame to frame are kept too: avatars, server icons, previews, GIF frames, activity icons and covers, the wallpaper, the viewer's picture, custom emoji and the pictures built into the app. Each is copied once, by an id and a version, into rows below the frame's own sprites, and a frame that draws it again uploads nothing of it. The space starts at 256 rows of 2,048 pixels (2 MiB) when a picture first needs it and doubles up to 8,192 rows (64 MiB), or to what the GPU's largest texture leaves beside the 2,048 rows of the frame's own sprites. Once three quarters of it is taken it starts over, growing first if the last frame alone drew more than half of it. When it grows for one picture more, the GPU copies the others over, and letters and icons are never sent again for it. A picture that finds no room goes to the frame's own sprites. Once 600 frames in a row draw under an eighth of a grown space, it shrinks to what they need. It counts frames, not time, so a hidden or idle window keeps its rows until it draws again.
- **A picture drawn at another size than its own** is sampled as it is drawn: each pixel takes the mean of one to eight bilinear taps a side, by how far the picture shrinks, and at its own size a single texel. No scaled copy is made, except of faces and server icons, which are kept at the size they are drawn.
- **Camera and screen pictures**, in the call's other windows as well, go to the GPU as planes of their own, whole, once for each new picture. The stage benchmark gives every stream a new picture on every frame.
- **Everything else**, such as an activity page's picture, copies into the frame's own 16 MiB of sprites.

These tests measure or check the parts above. The ones that need a GPU run on lavapipe as well.

```sh
cargo test --release --locked -p stellarr-desktop time_pictures -- --ignored --nocapture
cargo test --locked -p stellarr-desktop kept_pictures_draw -- --ignored --nocapture
cargo test --release --locked -p stellarr-demo --lib gif_cost -- --ignored --nocapture
cargo test --release --locked -p stellarr-demo --lib profile_cost -- --ignored --nocapture
cargo test --release --locked -p stellarr-desktop accessibility_cost -- --ignored --nocapture
```

`time_pictures` draws pictures at several sizes. `kept_pictures_draw` compares kept pictures with the CPU's at 100 % and 150 %, after a new version, on a new device and after the kept space grew and shrank. `gif_cost` draws the GIF picker, `profile_cost` the profile page of the settings. `accessibility_cost` times an update of the accessibility tree with a screen reader on. Each item finds its earlier node by scanning the earlier items, which a hash map did not beat at the few dozen items a window has.
