//! The real engine: start, first picture, sandbox. Needs the engine pack.
#![cfg(any(target_os = "linux", windows))]

mod support;

use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, ToHelper};
use support::{APP_SANDBOX, Run, open, shots};

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR"]
fn the_engine_starts_and_paints_the_host_page() {
    let started = Instant::now();
    // As the app starts it: in the engine's sandbox on Windows.
    let mut run = Run::start(
        "boot",
        APP_SANDBOX,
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
    let sandboxed = run
        .said
        .iter()
        .any(|e| matches!(e, FromHelper::Hello { sandbox: true, .. }));
    eprintln!(
        "cold start: hello after {hello:?}, first picture after {painted:?}, {}x{}, sandbox {sandboxed}",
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

/// A package that asks to try the sandbox gets it where the kernel lets the
/// helper make Chromium's namespaces and goes without it where the kernel
/// refuses; the hello says which, and the page paints either way. In the
/// sandbox a renderer has a PID namespace of its own and a seccomp filter.
/// `STELLARR_ENGINE_SANDBOX_EXPECTED`, `on` or `off`, names what this
/// machine gives: the CI runner allows the namespaces, Ubuntu 24.04 refuses
/// them to a program without an AppArmor profile. `required` asks for the
/// sandbox as the deb and rpm do, for the installed helper under its
/// profile. Windows has its own test of the sandbox, in `sandbox.rs`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR"]
fn a_tried_sandbox_runs_where_the_system_allows_it() {
    use stellarr_engine::Sandbox;
    let expected = std::env::var("STELLARR_ENGINE_SANDBOX_EXPECTED").unwrap_or_default();
    let mut run = Run::start(
        "sandbox",
        if expected == "required" {
            Sandbox::On
        } else {
            Sandbox::Try
        },
        &["host-resolver-rules=MAP * ~NOTFOUND".into()],
    )
    .unwrap();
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
    let painted = run.wait(Duration::from_secs(30), |e| {
        matches!(e, FromHelper::Frame { .. })
    });
    assert!(
        painted.is_some(),
        "no picture; said {:?}\nhelper log:\n{}",
        run.said,
        run.helper_log()
    );
    let sandboxed = run
        .said
        .iter()
        .find_map(|e| match e {
            FromHelper::Hello { sandbox, .. } => Some(*sandbox),
            _ => None,
        })
        .expect("a hello");
    let root = run.engine.pid().expect("a helper process");
    let status = |pid: u32, key: &str| {
        std::fs::read_to_string(format!("/proc/{pid}/status"))
            .unwrap_or_default()
            .lines()
            .find_map(|l| l.strip_prefix(key).map(|v| v.trim().to_owned()))
            .unwrap_or_default()
    };
    let renderers: Vec<u32> = support::family(root)
        .into_iter()
        .filter(|p| p.kind == "renderer")
        .map(|p| p.pid)
        .collect();
    assert!(!renderers.is_empty(), "no renderer");
    for pid in renderers {
        // One PID per namespace the process is seen from: two in its own.
        let own_space = status(pid, "NSpid:").split_whitespace().count() > 1;
        let filtered = status(pid, "Seccomp:") == "2";
        assert_eq!(
            (own_space, filtered),
            (sandboxed, sandboxed),
            "renderer {pid}, sandbox {sandboxed}"
        );
    }
    eprintln!("sandbox tried: {}", if sandboxed { "on" } else { "off" });
    match expected.as_str() {
        "on" | "required" => assert!(sandboxed, "the sandbox should run here"),
        "off" => assert!(!sandboxed, "the kernel should refuse the sandbox here"),
        _ => {}
    }
    assert!(
        run.engine
            .close(Duration::from_secs(10))
            .is_some_and(|s| s.success())
    );
}
