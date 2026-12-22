//! An app that dies without closing its helper, as after a crash or a kill,
//! leaves no process of the engine behind. Needs the engine pack.

mod support;

use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, ToHelper};
use support::{APP_SANDBOX, Run, open};

/// Set in the test's own second process, which stands in for the app.
const APP: &str = "STELLARR_ENGINE_TEST_APP";
const NAME: &str = "a_killed_app_leaves_no_engine_process";
/// What the stand-in writes before the helper's process id, after what the
/// test harness writes on the same line.
const HELPER: &str = "stellarr-engine-helper pid ";
/// How long the engine's processes may outlive the app.
const PATIENCE: Duration = Duration::from_secs(3);

#[test]
#[ignore = "needs the engine pack in STELLARR_ENGINE_DIR"]
fn a_killed_app_leaves_no_engine_process() {
    if std::env::var_os(APP).is_some() {
        stand_in_app();
    }
    let mut app = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            NAME,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(APP, "1")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let helper = BufReader::new(app.stdout.take().unwrap())
        .lines()
        .map_while(Result::ok)
        .find_map(|line| line.rsplit_once(HELPER)?.1.trim().parse::<u32>().ok());
    let Some(helper) = helper else {
        let _ = app.kill();
        panic!(
            "the stand-in app ended before its page painted: {:?}",
            app.wait()
        );
    };
    let family = family(helper);
    assert!(
        family.contains(&helper) && family.len() > 1,
        "the helper and the engine's processes run: {family:?}"
    );

    let workdir = support::workdir_of("killed-app", app.id());
    app.kill().unwrap();
    app.wait().unwrap();
    let killed = Instant::now();
    let mut left = family.clone();
    while !left.is_empty() && killed.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(50));
        left = running(&left);
    }
    let gone = killed.elapsed();
    for pid in &left {
        stop(*pid);
    }
    let _ = std::fs::remove_dir_all(workdir);
    assert!(
        left.is_empty(),
        "{left:?} of {family:?} still ran {PATIENCE:?} after the app was killed"
    );
    eprintln!(
        "{} processes of the engine gone {gone:?} after the app",
        family.len()
    );
}

/// The app's part: a helper with a painted page, its process id on standard
/// output, then nothing until the test kills this process.
fn stand_in_app() -> ! {
    // As the app starts it: in the engine's sandbox on Windows, whose own
    // jobs sit inside the app's, and on macOS.
    let mut run = Run::start(
        "killed-app",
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
    let painted = run.wait(Duration::from_secs(30), |e| {
        matches!(e, FromHelper::Frame { .. })
    });
    assert!(painted.is_some(), "no picture:\n{}", run.helper_log());
    // Long enough for the page's renderer to start beside the GPU process.
    run.idle(Duration::from_secs(1));
    let sandboxed = run
        .said
        .iter()
        .any(|e| matches!(e, FromHelper::Hello { sandbox: true, .. }));
    eprintln!("the stand-in app's engine runs with its sandbox {sandboxed}");
    let mut out = std::io::stdout();
    writeln!(out, "{HELPER}{}", run.engine.pid().unwrap()).unwrap();
    out.flush().unwrap();
    loop {
        run.idle(Duration::from_secs(60));
    }
}

/// The helper and the processes below it.
#[cfg(unix)]
fn family(helper: u32) -> BTreeSet<u32> {
    support::family(helper).into_iter().map(|p| p.pid).collect()
}

/// Every helper process: CEF starts its own processes from the helper's
/// executable, and nothing else on a test machine runs one.
#[cfg(windows)]
fn family(_helper: u32) -> BTreeSet<u32> {
    let out = Command::new("tasklist")
        .args([
            "/FO",
            "CSV",
            "/NH",
            "/FI",
            "IMAGENAME eq stellarr-engine-helper.exe",
        ])
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| line.split("\",\"").nth(1)?.parse().ok())
        .collect()
}

/// Those of `pids` that still run.
#[cfg(target_os = "linux")]
fn running(pids: &BTreeSet<u32>) -> BTreeSet<u32> {
    // A process that ended but is not yet collected counts as gone.
    let alive = |pid: &u32| {
        std::fs::read_to_string(format!("/proc/{pid}/stat"))
            .ok()
            .and_then(|stat| Some(stat[stat.rfind(')')? + 2..].starts_with('Z')))
            .is_some_and(|zombie| !zombie)
    };
    pids.iter().copied().filter(alive).collect()
}

/// Those of `pids` that still run: each is the root of a family with it in.
#[cfg(target_os = "macos")]
fn running(pids: &BTreeSet<u32>) -> BTreeSet<u32> {
    let runs = |pid: &u32| !support::family(*pid).is_empty();
    pids.iter().copied().filter(runs).collect()
}

/// Those of `pids` that still run, from one listing of the system's.
#[cfg(windows)]
fn running(pids: &BTreeSet<u32>) -> BTreeSet<u32> {
    family(0).intersection(pids).copied().collect()
}

/// Stops a process the test found still running, so none outlives it.
fn stop(pid: u32) {
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", &pid.to_string()])
        .status();
    #[cfg(windows)]
    let _ = Command::new("taskkill")
        .args(["/F", "/PID", &pid.to_string()])
        .status();
}
