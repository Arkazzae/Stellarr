//! A game's canvas through every change of size full screen brings, as the
//! app asks for them: drawn by WebGPU, by WebGL 2 and in 2D. The page
//! (`tests/screen`) paints the corners of its canvas in four colours and
//! turns a block in the middle, so a picture that is cut, black or stopped
//! shows. Needs the engine pack; WebGPU is left out where the engine has no
//! adapter for it, which macOS always has.

mod support;

use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::provider::{ORIGIN, Provider};
use support::{APP_SANDBOX, Run, finding, findings};

const CORNERS: [[u8; 3]; 4] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [255, 255, 255]];
const PATIENCE: Duration = Duration::from_secs(20);
/// How long a picture of a new size may take.
const SOON: Duration = Duration::from_secs(5);

type Size = (u32, u32, f32);

/// Full screen and the window it is entered from, as the app asks for their
/// pictures: a display of 1920x1080, one of 2560x1440, whose picture is
/// smaller by what one may hold, and one of 3024x1964 with two pixels to
/// each of the page's.
const SCREENS: [[Size; 2]; 3] = [
    [(1920, 1080, 1.), (788, 500, 1.)],
    [(2048, 1152, 0.8), (788, 500, 1.)],
    [(2048, 1330, 2048. / 1512.), (1576, 1000, 2.)],
];

fn near(a: [u8; 4], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.abs_diff(y) < 24)
}

/// The picture's corners and its middle.
fn looks(run: &Run) -> Option<([[u8; 4]; 4], [u8; 4])> {
    let (w, h) = (run.picture.width, run.picture.height);
    if w < 9 || h < 9 {
        return None;
    }
    let corners = [(4, 4), (w - 5, 4), (4, h - 5), (w - 5, h - 5)];
    let corners = corners.map(|(x, y)| run.pixel(x, y));
    Some((corners, run.pixel(w / 2, h / 2)))
}

fn drawn(run: &Run) -> bool {
    let near = |(corners, _): ([[u8; 4]; 4], _)| {
        let mut pairs = corners.into_iter().zip(CORNERS);
        pairs.all(|(a, b)| near(a, b))
    };
    looks(run).is_some_and(near)
}

fn sized(run: &Run, (w, h, _): Size) -> bool {
    let p = &run.picture;
    p.width.abs_diff(w) <= 1 && p.height.abs_diff(h) <= 1
}

/// Takes pictures until `done`, for as long as `patience`.
fn until(run: &mut Run, patience: Duration, done: impl Fn(&Run) -> bool) -> bool {
    let end = Instant::now() + patience;
    while !done(run) {
        if Instant::now() > end {
            return false;
        }
        run.idle(Duration::from_millis(5));
    }
    true
}

/// The canvas fills a picture of this size and goes on being painted.
fn fills(run: &mut Run, size: Size, what: &str) {
    let whole = until(run, SOON, |run| sized(run, size) && drawn(run));
    if !whole && let Some(dir) = support::shots() {
        run.save(&dir.join("screen.ppm"));
    }
    let p = &run.picture;
    let shown = format!("{}x{} {:?}", p.width, p.height, looks(run));
    assert!(whole, "{what} at {size:?}: {shown}\n{}", run.engine_log());
    let middle = |run: &Run| looks(run).unwrap().1;
    for _ in 0..2 {
        let before = middle(run);
        let turned = until(run, SOON, |run| middle(run) != before);
        assert!(turned, "{what} at {size:?} stopped: {shown}");
    }
}

fn resize(run: &Run, (width, height, scale): Size) {
    run.send(ToHelper::Resize {
        width,
        height,
        scale,
    });
}

/// The page with a canvas of this kind, painted in its window. None where
/// the engine has nothing to draw it with.
fn open(kind: &str, provider: &Provider) -> Option<Run<'static>> {
    let name = format!("screen-{kind}");
    let mut run = Run::start(&name, APP_SANDBOX, &provider.names()).unwrap();
    resize(&run, SCREENS[0][1]);
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: format!("https://chat.test/embed/film?{kind}"),
        title: "Screen".into(),
        permissions: vec!["input.pointerLock".into()],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    }));
    until(&mut run, PATIENCE, |run| {
        ["ready", "failed"]
            .iter()
            .any(|w| finding(run, w).is_some())
    });
    if let Some(why) = finding(&run, "failed") {
        assert!(kind == "webgpu" && !cfg!(target_os = "macos"), "{why}");
        eprintln!("REPORT {kind}: left out, {why}");
        run.engine.close(support::CLOSE);
        return None;
    }
    assert!(finding(&run, "ready").is_some(), "no page: {:?}", run.said);
    eprintln!("REPORT {kind}: {:?}", finding(&run, "renderer"));
    fills(&mut run, SCREENS[0][1], "the window");
    Some(run)
}

#[test]
#[ignore = "needs the engine pack"]
fn a_canvas_fills_full_screen_and_the_window_every_time() {
    let provider = Provider::start(include_str!("screen/index.html"));
    for kind in ["webgpu", "webgl2", "2d"] {
        let Some(mut run) = open(kind, &provider) else {
            continue;
        };
        for sizes in SCREENS {
            // As the app's own button does it, and with the window gone from
            // sight on the way, as macOS moves it to a screen of its own.
            for hides in [false, false, true] {
                for (size, what) in sizes.into_iter().zip(["full screen", "the window"]) {
                    if hides {
                        run.send(ToHelper::Seen(false));
                    }
                    resize(&run, size);
                    if hides {
                        run.idle(Duration::from_millis(200));
                        run.send(ToHelper::Seen(true));
                    }
                    fills(&mut run, size, &format!("{kind} in {what}"));
                }
            }
        }
        let bad = |(what, _): &(String, String)| what == "lost" || what == "error";
        let bad: Vec<_> = findings(&run).into_iter().filter(bad).collect();
        assert!(bad.is_empty(), "{kind}: {bad:?}");
        run.engine.close(support::CLOSE);
    }
}
