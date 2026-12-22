//! The engine as the package for macOS ships it, seen from outside: the
//! kernel's own word that each of its processes runs in Chromium's sandbox
//! and what the sandbox keeps from it, no place in the Dock and nothing in
//! the person's keychain. Prints a row for each process of the engine, pass
//! or fail. Needs the pack's helper in `STELLARR_ENGINE_HELPER` and its
//! framework in `STELLARR_ENGINE_DIR`.
#![cfg(target_os = "macos")]

mod support;

use std::ffi::{CString, c_char, c_int};
use std::process::Command;
use std::time::Duration;
use stellarr_engine::{FromHelper, ToHelper};
use support::{APP_SANDBOX, CLOSE, Run, open};

unsafe extern "C" {
    /// libSystem's question to the kernel: whether a process's sandbox denies
    /// an operation, or with no operation whether it has a sandbox at all.
    fn sandbox_check(pid: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
}
/// The question is about a path, and is not written to the system's log.
const PATH: c_int = 1 | 0x4000_0000;

fn sandboxed(pid: u32) -> bool {
    // SAFETY: a plain question without an operation.
    unsafe { sandbox_check(pid as c_int, std::ptr::null(), 0) == 1 }
}

/// Whether the process may do `operation` to the file or folder at `path`.
fn may(pid: u32, operation: &str, path: &str) -> bool {
    let (operation, path) = (CString::new(operation), CString::new(path));
    let (operation, path) = (operation.unwrap(), path.unwrap());
    // SAFETY: NUL-terminated strings, and the one argument this filter takes.
    unsafe { sandbox_check(pid as c_int, operation.as_ptr(), PATH, path.as_ptr()) == 0 }
}

/// How a program that must end by itself ended.
fn ends(program: &str, args: &[&str]) -> Option<i32> {
    let out = Command::new(program).args(args).output().unwrap();
    eprintln!("{program} {args:?}: {out:?}");
    out.status.code()
}

/// A helper that must have the sandbox and gets none does not start, and
/// neither does a process of the engine that is not in one: before either
/// loads the engine.
#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR and its helper in STELLARR_ENGINE_HELPER"]
fn nothing_of_the_engine_runs_without_the_sandbox() {
    use stellarr_engine_helper::exit;
    const PROBE: &str = "--stellarr-sandbox-probe";
    let helper = std::env::var("STELLARR_ENGINE_HELPER").unwrap();
    assert_eq!(ends(&helper, &[PROBE]), Some(0));
    // The system gives no sandbox inside another one.
    let taken = ["-p", "(version 1)(allow default)", helper.as_str()];
    let within = |arg| ends("/usr/bin/sandbox-exec", &[&taken[..], &[arg]].concat());
    assert_eq!(within(PROBE), Some(1));
    assert_eq!(within("--stellarr-sandbox"), Some(exit::NO_SANDBOX));
    assert_eq!(ends(&helper, &["--type=renderer"]), Some(exit::NO_SANDBOX));
}

fn output(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR and its helper in STELLARR_ENGINE_HELPER"]
fn the_engine_s_processes_run_in_the_sandbox() {
    let mut run = Run::start(
        "macos",
        APP_SANDBOX,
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
    let painted = run.wait(Duration::from_secs(60), |e| {
        matches!(e, FromHelper::Frame { .. })
    });
    let loaded = painted.is_some()
        && run.hears(Duration::from_secs(30), |e| {
            matches!(e, FromHelper::Loaded { main: true, .. })
        });
    let helper = run.engine.pid().unwrap();
    let family = support::family(helper);
    let home = std::env::var("HOME").unwrap();
    for process in &family {
        let pid = process.pid;
        eprintln!(
            "SANDBOX pid {pid} | {} | sandboxed {} | reads the home folder {} | writes there {}",
            if pid == helper {
                "browser"
            } else {
                &process.kind
            },
            sandboxed(pid),
            may(pid, "file-read-data", &home),
            may(pid, "file-write-create", &format!("{home}/x")),
        );
    }
    assert!(
        loaded,
        "no page; said {:?}\nhelper log:\n{}\nengine log:\n{}",
        run.said,
        run.helper_log(),
        run.engine_log()
    );
    // The question tells a process without a sandbox from one in it.
    assert!(!sandboxed(std::process::id()) && !sandboxed(helper));
    assert!(may(std::process::id(), "file-read-data", &home));
    for kind in [
        "renderer",
        "gpu-process",
        "utility network.mojom.NetworkService",
    ] {
        assert!(family.iter().any(|p| p.kind == kind), "no {kind}");
    }
    for process in family.iter().filter(|p| p.pid != helper) {
        let pid = process.pid;
        assert!(sandboxed(pid), "{process:?} runs without a sandbox");
        assert!(!may(pid, "file-read-data", &home), "{process:?} reads");
        let new = format!("{home}/x");
        assert!(!may(pid, "file-write-create", &new), "{process:?} writes");
    }
    let hello = |e: &FromHelper| matches!(e, FromHelper::Hello { sandbox: true, .. });
    assert!(run.said.iter().any(hello), "the helper says otherwise");

    // A program without a place in the Dock or the application switcher.
    let info = output(
        "lsappinfo",
        &["info", "-only", "ApplicationType", &helper.to_string()],
    );
    eprintln!("the helper is {}", info.trim());
    assert!(info.contains("UIElement"), "{info:?}");
    // Chromium's key for cookies on a disk, which it asks the person for.
    let keychain = output("security", &["dump-keychain"]);
    assert!(!keychain.contains("Safe Storage"), "{keychain}");
    assert!(run.engine.close(CLOSE).is_some_and(|s| s.success()));
}
