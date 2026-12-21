//! The real engine: start, first picture, sandbox. Needs the engine pack.
#![cfg(any(target_os = "linux", windows))]

mod support;

use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, ToHelper};
use support::{Run, open, shots};

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR"]
fn the_engine_starts_and_paints_the_host_page() {
    let started = Instant::now();
    let mut run = Run::start(
        "boot",
        false,
        &["host-resolver-rules=MAP * ~NOTFOUND".into()],
    )
    .unwrap();
    let hello = started.elapsed();
    run.send(ToHelper::Resize {
        width: 640,
        height: 360,
        scale: 1.0,
    });
    run.send(open(
        "https://boot.test",
        "https://boot.test/_activity/none/index.html",
        &[],
    ));
    let first = run.wait(Duration::from_secs(30), |e| {
        matches!(e, FromHelper::Frame { .. })
    });
    let painted = started.elapsed();
    if first.is_none() {
        panic!(
            "no picture; said {:?}\nhelper log:\n{}\nengine log:\n{}",
            run.said,
            run.helper_log(),
            run.engine_log()
        );
    }
    run.idle(Duration::from_secs(2));
    eprintln!(
        "cold start: hello after {hello:?}, first picture after {painted:?}, {}x{}",
        run.picture.width, run.picture.height
    );
    if let Some(dir) = shots() {
        run.save(&dir.join("boot.ppm"));
    }
    assert_eq!((run.picture.width, run.picture.height), (640, 360));
    // The page asked the helper for its activity and framed it: the frame's
    // address does not resolve here, which the engine reports.
    assert!(
        run.said
            .iter()
            .any(|e| matches!(e, FromHelper::Failed { url, .. }
            if url.starts_with("https://boot.test/_activity/none/index.html#stellarr="))),
        "{:?}",
        run.said
    );
    assert!(
        run.said.iter().any(|e| matches!(
            e,
            FromHelper::Loaded {
                main: true,
                status: 200,
                ..
            }
        )),
        "{:?}",
        run.said
    );
    assert!(
        run.engine
            .close(Duration::from_secs(10))
            .is_some_and(|s| s.success())
    );
}

/// What the engine's own sandbox does on this machine. Prints the outcome;
/// passes either way, since the answer depends on the system. Windows runs
/// the sandbox only under CEF's bootstrap executable, which the packages do
/// not ship.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR"]
fn the_sandbox_on_this_machine() {
    let mut run = Run::start(
        "sandbox",
        true,
        &["host-resolver-rules=MAP * ~NOTFOUND".into()],
    )
    .unwrap();
    run.send(open(
        "https://boot.test",
        "https://boot.test/_activity/none/index.html",
        &[],
    ));
    let painted = run
        .wait(Duration::from_secs(30), |e| {
            matches!(e, FromHelper::Frame { .. })
        })
        .is_some();
    run.idle(Duration::from_secs(1));
    let status = run.engine.close(Duration::from_secs(10));
    eprintln!(
        "sandbox on: painted {painted}, exit {status:?}\nsaid {:?}\nhelper log:\n{}",
        run.said,
        run.helper_log()
    );
}
