//! The app's side against the fake helper, as a process and on a thread:
//! no browser engine needed.

#[path = "common/scene.rs"]
mod scene;

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};
use stellarr_engine::fake::Mode;
use stellarr_engine::wire::{Button, Pointer};
use stellarr_engine::{Config, Engine, FromHelper, Open, Picture, Rect, Sandbox, ToHelper};
use stellarr_ui::paint::Surface;

fn workdir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("stellarr-engine-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn config(dir: &std::path::Path) -> Config {
    Config {
        helper: env!("CARGO_BIN_EXE_stellarr-engine-fake").into(),
        engine: dir.join("no-engine"),
        profile: dir.join("profile"),
        runtime: dir.to_path_buf(),
        max_width: 640,
        max_height: 480,
        sandbox: Sandbox::Off,
        apart: String::new(),
        switches: vec!["host-resolver-rules=MAP chat.test 127.0.0.1:1".into()],
        log: None,
        patience: Duration::from_secs(10),
    }
}

fn start(dir: &std::path::Path) -> (Engine, Receiver<FromHelper>) {
    Engine::spawn(&config(dir), None).unwrap()
}

fn next(events: &Receiver<FromHelper>, mut wanted: impl FnMut(&FromHelper) -> bool) -> FromHelper {
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(10))
            .expect("helper went quiet");
        if wanted(&event) {
            return event;
        }
    }
}

fn frame(events: &Receiver<FromHelper>) -> (u32, u32, u32, Rect) {
    match next(events, |e| matches!(e, FromHelper::Frame { .. })) {
        FromHelper::Frame {
            slot,
            width,
            height,
            dirty,
        } => (slot, width, height, dirty),
        _ => unreachable!(),
    }
}

fn open() -> ToHelper {
    ToHelper::Open(Open {
        origin: "https://chat.test".into(),
        src: "https://chat.test/_activity/key/index.html".into(),
        title: "Orbita".into(),
        permissions: vec![],
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    })
}

#[test]
fn frames_bridge_audio_and_input_cross_between_the_app_and_a_helper() {
    let dir = workdir("fake");
    let (engine, events) = start(&dir);
    assert!(matches!(events.recv().unwrap(), FromHelper::Hello { .. }));
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "the picture file has no name once both sides map it"
    );
    engine.send(&open()).unwrap();

    let mut picture = Picture::default();
    let (slot, w, h, dirty) = frame(&events);
    assert_eq!((w, h, dirty), (64, 48, Rect::new(0, 0, 64, 48)));
    picture.take(&engine, slot, w, h, dirty).unwrap();
    // The first band is blue in BGRA, so the app sees it blue in RGBA.
    assert_eq!(&picture.rgba[..4], &[0, 0, 200, 255]);

    let FromHelper::Bridge { id, body } = next(&events, |e| matches!(e, FromHelper::Bridge { .. }))
    else {
        unreachable!()
    };
    assert!(body.contains(r#""op":"open""#), "{body}");
    engine
        .send(&ToHelper::Reply {
            id,
            ok: true,
            body: r#"{"me":{"id":"a"}}"#.into(),
        })
        .unwrap();

    // One second of a 440 Hz tone at 48 kHz: loud, and crossing zero 880 times.
    let mut samples = Vec::new();
    let mut rate = 0;
    loop {
        match next(&events, |e| {
            matches!(
                e,
                FromHelper::AudioStart { .. } | FromHelper::Audio { .. } | FromHelper::AudioStop
            )
        }) {
            FromHelper::AudioStart { rate: r, channels } => {
                rate = r;
                assert_eq!(channels, 2);
            }
            FromHelper::Audio { samples: s, .. } => {
                samples.extend(s.as_chunks::<2>().0.iter().map(|p| p[0]))
            }
            _ => break,
        }
    }
    assert_eq!((rate, samples.len()), (48000, 48000));
    let rms = (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt();
    let crossings = samples
        .windows(2)
        .filter(|p| (p[0] < 0.0) != (p[1] < 0.0))
        .count();
    assert!(rms > 0.3, "{rms}");
    assert!((870..=890).contains(&crossings), "{crossings}");

    let reply = next(&events, |e| matches!(e, FromHelper::Console { .. }));
    assert!(
        matches!(reply, FromHelper::Console { text, .. } if text == r#"reply true {"me":{"id":"a"}}"#)
    );

    engine
        .send(&ToHelper::Resize {
            width: 320,
            height: 200,
            scale: 2.0,
        })
        .unwrap();
    let (slot, w, h, dirty) = frame(&events);
    assert_eq!((w, h, dirty), (320, 200, Rect::new(0, 0, 320, 200)));
    picture.take(&engine, slot, w, h, dirty).unwrap();

    engine
        .send(&ToHelper::Pointer {
            x: 300,
            y: 10,
            event: Pointer::Move,
            modifiers: 0,
        })
        .unwrap();
    assert_eq!(
        next(&events, |e| matches!(e, FromHelper::Cursor(_))),
        FromHelper::Cursor(2)
    );
    let (slot, w, h, dirty) = frame(&events);
    assert_eq!(
        dirty,
        Rect::new(296, 6, 8, 8),
        "only the mark is sent again"
    );
    picture.take(&engine, slot, w, h, dirty).unwrap();
    let at = ((10 * 320 + 300) * 4) as usize;
    assert_eq!(&picture.rgba[at..at + 4], &[255, 255, 255, 255]);
    // Elsewhere the pattern is as it was.
    assert_eq!(&picture.rgba[..4], &[0, 0, 200, 255]);

    // A press the app has no slot free for arrives once it gives one back.
    for x in [20, 40, 60, 80] {
        engine
            .send(&ToHelper::Pointer {
                x,
                y: 100,
                event: Pointer::Down(Button::Left, 1),
                modifiers: 0,
            })
            .unwrap();
    }
    let mut held = Vec::new();
    for _ in 0..3 {
        let (slot, w, h, dirty) = frame(&events);
        picture.apply(engine.frames(), slot, w, h, dirty).unwrap();
        held.push(slot);
    }
    assert!(
        events.recv_timeout(Duration::from_millis(300)).is_err(),
        "every slot is held"
    );
    for slot in held {
        engine.send(&ToHelper::Release { slot }).unwrap();
    }
    let (slot, w, h, dirty) = frame(&events);
    assert_eq!(dirty, Rect::new(76, 96, 8, 8), "the mark that waited");
    picture.take(&engine, slot, w, h, dirty).unwrap();
    for x in [20, 40, 60, 80] {
        let at = ((100 * 320 + x) * 4) as usize;
        assert_eq!(
            &picture.rgba[at..at + 4],
            &[255, 255, 255, 255],
            "mark at {x}"
        );
    }

    engine
        .send(&ToHelper::Push {
            body: r#"{"volume":0.5}"#.into(),
        })
        .unwrap();
    assert!(matches!(
        next(&events, |e| matches!(e, FromHelper::Console { .. })),
        FromHelper::Console { text, .. } if text == r#"push {"volume":0.5}"#
    ));
    let status = engine.close(Duration::from_secs(5)).unwrap();
    assert!(status.success());
    assert_eq!(
        next(&events, |e| matches!(e, FromHelper::Closed)),
        FromHelper::Closed
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_stage_draws_the_picture_with_rounded_corners_and_native_controls_over_it() {
    let dir = workdir("stage");
    let (engine, events) = start(&dir);
    engine.send(&open()).unwrap();
    let mut picture = Picture::default();
    for (scale, width, height) in [(1.0, 480, 270), (2.0, 640, 360)] {
        engine
            .send(&ToHelper::Resize {
                width,
                height,
                scale,
            })
            .unwrap();
        let (slot, w, h, dirty) = loop {
            let f = frame(&events);
            if (f.1, f.2) == (width, height) {
                break f;
            }
            engine.send(&ToHelper::Release { slot: f.0 }).unwrap();
        };
        picture.take(&engine, slot, w, h, dirty).unwrap();
        let margin = (24.0 * scale) as u32;
        let mut surface = Surface::new(width + 2 * margin, height + 2 * margin);
        let rect = stellarr_ui::paint::Rect::new(margin as i32, margin as i32, width, height);
        scene::stage(&mut surface, rect, scale, &picture, "Orbita");
        let px = |x: u32, y: u32| {
            let at = ((y * surface.width() + x) * 4) as usize;
            surface.pixels()[at..at + 4].to_vec()
        };
        let bg = scene::BACKGROUND;
        // The outermost corner pixel of the frame is the stage, not the picture.
        assert_eq!(px(margin, margin), vec![bg.r, bg.g, bg.b, 255]);
        // Inside, away from the controls, the picture shows: pattern pixel (40, 120).
        let (fx, fy) = (40u32, 120u32);
        let source = ((fy * width + fx) * 4) as usize;
        assert_eq!(
            px(margin + fx, margin + fy),
            picture.rgba[source..source + 4].to_vec()
        );
        // The bar over the bottom edge is drawn over the picture.
        let bar = px(margin + width / 2, margin + height - (30.0 * scale) as u32);
        assert_ne!(bar, picture.rgba[..4].to_vec());
        if let Some(out) = std::env::var_os("STELLARR_ENGINE_SHOTS") {
            let path = PathBuf::from(out).join(format!("fake-stage-{scale}x.ppm"));
            scene::save(&surface, &path);
        }
    }
    drop(engine);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_helper_that_never_says_hello_is_stopped() {
    let dir = workdir("silent");
    let mut config = config(&dir);
    // The fake opens the stream, says nothing, and leaves a mark if it is
    // still running two seconds later.
    config.switches.push("fake-silent".into());
    config.patience = Duration::from_millis(300);
    let started = Instant::now();
    let error = Engine::spawn(&config, None)
        .err()
        .expect("no hello, no engine");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
    // The error names the wait that ended; how long the start around it took
    // is the machine's affair.
    assert!(started.elapsed() >= config.patience);
    std::thread::sleep(Duration::from_secs(3));
    assert!(
        !dir.join("profile/silent-alive").exists(),
        "the silent helper kept running"
    );
}

#[test]
fn a_helper_without_the_sandbox_it_must_have_hears_of_no_page() {
    let dir = workdir("no-sandbox");
    let mut config = config(&dir);
    // It says hello without a sandbox and then stays until it is stopped.
    config.switches.push("fake-stubborn".into());
    config.sandbox = Sandbox::Try;
    let (engine, _events) = Engine::spawn(&config, None).unwrap();
    engine.close(Duration::ZERO);
    config.sandbox = Sandbox::On;
    let error = Engine::spawn(&config, None).err().expect("no engine");
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported, "{error}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_helper_that_ended_says_why_with_its_code() {
    let dir = workdir("refused");
    let mut config = config(&dir);
    config.switches.push("fake-refused".into());
    let error = Engine::spawn(&config, None).err().expect("no engine");
    let told = error.to_string();
    assert!(told.ends_with(": 73 (no sandbox here)"), "{told}");
    // One that crashed later is asked at once, before it is closed.
    *config.switches.last_mut().unwrap() = "fake-crash".into();
    let (engine, events) = Engine::spawn(&config, None).unwrap();
    assert_eq!(engine.ended(), None);
    engine.send(&ToHelper::Open(Default::default())).unwrap();
    next(&events, |e| *e == FromHelper::Closed);
    let ended = engine.ended().expect("it crashed");
    assert!(!ended.success());
    assert_eq!(engine.close(Duration::ZERO), Some(ended));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_fake_on_a_thread_paints_answers_and_closes() {
    let dir = workdir("thread");
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = woken.clone();
    let wake = Box::new(move || {
        counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    });
    let (engine, events) = Engine::spawn_fake(&config(&dir), Mode::Normal, Some(wake)).unwrap();
    assert!(matches!(events.recv().unwrap(), FromHelper::Hello { .. }));
    assert_eq!(engine.pid(), None);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "the picture file has no name once both sides map it"
    );
    engine.send(&open()).unwrap();
    let mut picture = Picture::default();
    let (slot, w, h, dirty) = frame(&events);
    assert_eq!((w, h), (64, 48));
    picture.take(&engine, slot, w, h, dirty).unwrap();
    assert_eq!(&picture.rgba[..4], &[0, 0, 200, 255]);
    let FromHelper::Bridge { id, body } = next(&events, |e| matches!(e, FromHelper::Bridge { .. }))
    else {
        unreachable!()
    };
    assert!(body.contains(r#""op":"open""#), "{body}");
    engine
        .send(&ToHelper::Reply {
            id,
            ok: true,
            body: "{}".into(),
        })
        .unwrap();
    assert!(matches!(
        next(&events, |e| matches!(e, FromHelper::Console { .. })),
        FromHelper::Console { text, .. } if text == "reply true {}"
    ));
    // Every message after the hello woke the app's loop.
    assert!(woken.load(std::sync::atomic::Ordering::Relaxed) >= 3);
    assert!(
        engine
            .close(Duration::from_secs(5))
            .is_some_and(|s| s.success())
    );
    assert_eq!(
        next(&events, |e| matches!(e, FromHelper::Closed)),
        FromHelper::Closed
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_last_of_many_sizes_comes_to_an_app_that_was_slow_to_look() {
    let dir = workdir("sizes");
    let (engine, events) = Engine::spawn_fake(&config(&dir), Mode::Normal, None).unwrap();
    // More of them than there are slots, all asked for before the app takes
    // the first picture.
    for width in [100, 200, 300, 400, 500] {
        engine
            .send(&ToHelper::Resize {
                width,
                height: 100,
                scale: 1.0,
            })
            .unwrap();
    }
    engine.send(&ToHelper::Push { body: "all".into() }).unwrap();
    let mut waiting = Vec::new();
    loop {
        match events.recv_timeout(Duration::from_secs(10)).unwrap() {
            FromHelper::Frame {
                slot,
                width,
                height,
                dirty,
            } => waiting.push((slot, width, height, dirty)),
            FromHelper::Console { .. } => break,
            _ => {}
        }
    }
    let seen: Vec<_> = waiting.iter().map(|f| f.1).collect();
    assert_eq!(seen, [100, 200, 300], "every slot is held");
    let mut picture = Picture::default();
    for (slot, w, h, dirty) in waiting {
        picture.take(&engine, slot, w, h, dirty).unwrap();
    }
    let (slot, w, h, dirty) = frame(&events);
    picture.take(&engine, slot, w, h, dirty).unwrap();
    assert_eq!((picture.width, picture.height), (500, 100));
    drop(engine);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_fake_on_a_thread_that_never_says_hello_is_given_up() {
    let dir = workdir("thread-silent");
    let mut config = config(&dir);
    config.patience = Duration::from_millis(300);
    let started = Instant::now();
    let error = Engine::spawn_fake(&config, Mode::Silent, None)
        .err()
        .expect("no hello, no engine");
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut, "{error}");
    // `spawn_fake` waited for the stand-in's thread, which ends only once
    // the app lets go of the stream: coming here at all shows that it did.
    assert!(started.elapsed() >= config.patience);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "the picture file is gone"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_fake_on_a_thread_that_crashes_ends_the_stream_after_its_frame() {
    let dir = workdir("thread-crash");
    let (engine, events) = Engine::spawn_fake(&config(&dir), Mode::Crash, None).unwrap();
    engine.send(&open()).unwrap();
    let mut said = Vec::new();
    loop {
        let event = events
            .recv_timeout(Duration::from_secs(10))
            .expect("helper went quiet");
        let last = event == FromHelper::Closed;
        said.push(event);
        if last {
            break;
        }
    }
    let at = said
        .iter()
        .position(|e| matches!(e, FromHelper::Frame { .. }))
        .unwrap_or_else(|| panic!("no frame before the crash: {said:?}"));
    assert!(at < said.len() - 1, "{said:?}");
    // What it painted before it went is still there to read.
    let FromHelper::Frame {
        slot,
        width,
        height,
        dirty,
    } = said[at]
    else {
        unreachable!()
    };
    let mut picture = Picture::default();
    picture
        .apply(engine.frames(), slot, width, height, dirty)
        .unwrap();
    assert_eq!(&picture.rgba[..4], &[0, 0, 200, 255]);
    assert_eq!(engine.close(Duration::from_secs(1)), None, "a crash");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Whether a process runs; one that ended and waits to be reaped does not.
#[cfg(target_os = "linux")]
fn running(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        stat.rsplit_once(") ")
            .is_some_and(|(_, rest)| !rest.starts_with('Z'))
    })
}

#[cfg(target_os = "linux")]
#[test]
fn dropping_the_engine_returns_at_once_and_stops_the_helper_later() {
    let dir = workdir("drop");
    let mut config = config(&dir);
    // This helper ignores `Close` and has to be stopped.
    config.switches.push("fake-stubborn".into());
    let (engine, events) = Engine::spawn(&config, None).unwrap();
    assert!(matches!(events.recv().unwrap(), FromHelper::Hello { .. }));
    let pid = engine.pid().expect("a helper process");
    let started = Instant::now();
    drop(engine);
    // A drop that waited for this helper would return only once it is gone.
    assert!(running(pid), "dropping waited for the helper to be stopped");
    let end = Instant::now() + Duration::from_secs(60);
    while running(pid) {
        assert!(Instant::now() < end, "the helper was never stopped");
        std::thread::sleep(Duration::from_millis(50));
    }
    let lived = started.elapsed();
    assert!(
        lived >= Duration::from_secs(5),
        "stopped after {lived:?}, before its time to close was up"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// The helper outlives the thread that started it, but not the app: this
/// test runs itself again as the app, which starts the helper from a thread
/// that ends at once and is then killed.
#[cfg(target_os = "linux")]
#[test]
fn the_helper_ends_when_the_app_is_killed() {
    const APP: &str = "STELLARR_ENGINE_TEST_APP";
    if let Some(dir) = std::env::var_os(APP) {
        let dir = PathBuf::from(dir);
        let (engine, _events) = std::thread::spawn({
            let dir = dir.clone();
            move || start(&dir)
        })
        .join()
        .unwrap();
        let pid = engine.pid().expect("a helper process");
        std::fs::write(dir.join("helper.pid.new"), pid.to_string()).unwrap();
        std::fs::rename(dir.join("helper.pid.new"), dir.join("helper.pid")).unwrap();
        std::thread::sleep(Duration::from_secs(60));
        return;
    }
    let dir = workdir("orphan");
    let mut app = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_helper_ends_when_the_app_is_killed"])
        .env(APP, &dir)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let pid: u32 = loop {
        if let Ok(pid) = std::fs::read_to_string(dir.join("helper.pid")) {
            break pid.parse().unwrap();
        }
        assert!(Instant::now() < end, "the app never started its helper");
        std::thread::sleep(Duration::from_millis(50));
    };
    std::thread::sleep(Duration::from_millis(500));
    assert!(
        running(pid),
        "the helper ended with the thread that started it"
    );
    app.kill().unwrap();
    app.wait().unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while running(pid) {
        assert!(Instant::now() < end, "the helper outlived the app");
        std::thread::sleep(Duration::from_millis(50));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
