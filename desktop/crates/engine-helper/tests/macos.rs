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
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, ToHelper};
use support::{APP_SANDBOX, CLOSE, Process, Run, open};

unsafe extern "C" {
    /// libSystem's question to the kernel: whether a process's sandbox denies
    /// an operation, or with no operation whether it has a sandbox at all.
    fn sandbox_check(pid: c_int, operation: *const c_char, filter: c_int, ...) -> c_int;
}
/// The question is about a path, and is not written to the system's log.
const PATH: c_int = 1 | 0x4000_0000;

/// Whether the process runs in a sandbox. The kernel says so of one that has
/// ended too: the answer counts only if the process still runs after it.
fn sandboxed(pid: u32) -> bool {
    // SAFETY: a plain question without an operation.
    unsafe { sandbox_check(pid as c_int, std::ptr::null(), 0) == 1 }
}

/// What the kernel answers when asked whether the process may do `operation`
/// to the folder at `path`, which must be there: 0 for yes, 1 for no, and
/// anything else is no answer. It is no as well for a process that has ended.
fn asked(pid: u32, operation: &str, path: &str) -> c_int {
    let (operation, path) = (CString::new(operation), CString::new(path));
    let (operation, path) = (operation.unwrap(), path.unwrap());
    // SAFETY: NUL-terminated strings, and the one argument this filter takes.
    unsafe { sandbox_check(pid as c_int, operation.as_ptr(), PATH, path.as_ptr()) }
}

/// The engine's processes, once each says what it is: one that is ending has
/// no command line any more, and is gone at the next look.
fn family(helper: u32) -> Vec<Process> {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let family = support::family(helper);
        let unnamed = |p: &&Process| p.pid != helper && p.kind.is_empty();
        match family.iter().find(unnamed) {
            None => return family,
            Some(p) => assert!(Instant::now() < end, "{p:?} does not say what it is"),
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

const READ: &str = "file-read-data";
const WRITE: &str = "file-write-data";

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
    // Chromium's own word that it gave a process none is no excuse.
    let given_none = ["--type=gpu-process", "--no-sandbox"];
    assert_eq!(ends(&helper, &given_none), Some(exit::NO_SANDBOX));
}

fn output(program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// The keys browsers keep in the person's keychain for cookies on a disk; a
/// browser of the machine's own may have left some.
fn browser_keys() -> Vec<String> {
    output("security", &["dump-keychain"])
        .lines()
        .filter(|line| line.contains("Safe Storage"))
        .map(String::from)
        .collect()
}

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR and its helper in STELLARR_ENGINE_HELPER"]
fn the_engine_s_processes_run_in_the_sandbox() {
    let keys = browser_keys();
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
    let home = std::env::var("HOME").unwrap();
    let ask = |pid| {
        (
            sandboxed(pid),
            [READ, WRITE].map(|what| asked(pid, what, &home)),
        )
    };
    let answers: Vec<_> = family(helper)
        .into_iter()
        .map(|p| (ask(p.pid), p))
        .collect();
    let after = family(helper);
    let runs = |p: &Process| after.iter().any(|a| (a.pid, &a.kind) == (p.pid, &p.kind));
    let (family, ended): (Vec<_>, Vec<_>) = answers.into_iter().partition(|(_, p)| runs(p));
    for ((sandboxed, [read, write]), Process { pid, kind }) in &family {
        let kind = if *pid == helper { "browser" } else { kind };
        eprintln!(
            "SANDBOX pid {pid} | {kind} | sandboxed {sandboxed} | asked about the home folder: read {read}, write {write}"
        );
    }
    for (_, process) in &ended {
        eprintln!("ended while asked about, which proves nothing: {process:?}");
    }
    assert!(
        loaded,
        "no page; said {:?}\nhelper log:\n{}\nengine log:\n{}",
        run.said,
        run.helper_log(),
        run.engine_log()
    );
    // The questions tell a process without a sandbox from one in it.
    for pid in [std::process::id(), helper] {
        assert_eq!(ask(pid), (false, [0, 0]));
    }
    for kind in [
        "renderer",
        "gpu-process",
        "utility network.mojom.NetworkService",
    ] {
        assert!(family.iter().any(|(_, p)| p.kind == kind), "no {kind}");
    }
    for (answers, process) in family.iter().filter(|(_, p)| p.pid != helper) {
        assert_eq!(
            *answers,
            (true, [1, 1]),
            "{process:?} has no sandbox, or reaches the home folder"
        );
    }
    // Nor was one started without it that ended by itself since.
    let log = run.helper_log();
    assert!(!log.contains("no sandbox"), "{log}");
    let hello = |e: &FromHelper| matches!(e, FromHelper::Hello { sandbox: true, .. });
    assert!(run.said.iter().any(hello), "the helper says otherwise");

    // A program without a place in the Dock or the application switcher.
    let info = output(
        "lsappinfo",
        &["info", "-only", "ApplicationType", &helper.to_string()],
    );
    eprintln!("the helper is {}", info.trim());
    assert!(info.contains("UIElement"), "{info:?}");
    // It would ask the person for that key.
    assert_eq!(browser_keys(), keys);
    assert!(run.engine.close(CLOSE).is_some_and(|s| s.success()));
}
