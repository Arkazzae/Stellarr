//! Measurements of the real engine: memory of the helper's processes with
//! one activity idle, and CPU while the activity repaints its whole view or
//! one small box at 1280×720 and 2560×1440. Prints `MEASURE` lines; asserts
//! only that the numbers exist. Needs the engine pack, `STELLARR_API_BIN`
//! and `sqlite3`; Linux only (reads `/proc`).
#![cfg(target_os = "linux")]

mod support;

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::{FromHelper, Open, Sandbox, ToHelper};
use support::instance::{Instance, Launch, ORIGIN};
use support::{Run, cpu_ticks, family, kilobytes};

fn open(launch: &Launch, title: &str) -> ToHelper {
    ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: title.into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    })
}

fn package(name: &str) -> std::path::PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    match name {
        "orbita" => here.join("../../examples/activities/orbita"),
        other => here.join("tests").join(other),
    }
}

fn kind(kind: &str) -> &str {
    if kind.is_empty() { "browser" } else { kind }
}

#[test]
#[ignore = "a measurement; needs the engine pack, STELLARR_API_BIN and sqlite3"]
fn memory_with_one_activity_idle() {
    let instance = Instance::start();
    let install = instance.install(&package("orbita"), "orbita");
    let launch = instance.launch(&install);
    let mut run = Run::start("memory", Sandbox::Off, &instance.switches()).unwrap();
    let (host, relayed) = (&instance, launch.clone());
    run.relay = Some(Box::new(move |body| host.relay(&relayed, body)));
    run.send(ToHelper::Resize {
        width: 1280,
        height: 720,
        scale: 1.0,
    });
    run.send(open(&launch, "Orbita"));
    let end = Instant::now() + Duration::from_secs(30);
    while run.find([0x39, 0x31, 0x5b]).is_none() {
        assert!(Instant::now() < end, "orbita drew nothing");
        run.idle(Duration::from_millis(200));
    }
    run.idle(Duration::from_secs(10));
    let mut pss = 0;
    let mut rss = 0;
    for process in family(run.engine.pid().expect("a helper process")) {
        let p = kilobytes(process.pid, "smaps_rollup", "Pss:");
        let r = kilobytes(process.pid, "status", "VmRSS:");
        eprintln!(
            "MEASURE memory {:>8} {:<24} pss {:>7} kB rss {:>7} kB",
            process.pid,
            kind(&process.kind),
            p,
            r
        );
        pss += p;
        rss += r;
    }
    eprintln!(
        "MEASURE memory total pss {pss} kB rss {rss} kB (rss counts shared pages once per process)"
    );
    assert!(pss > 0);
}

/// CPU of every process of the family and of this process (the app's side)
/// over `time`, as percent of one core, with the frames that arrived.
fn sample(run: &mut Run, time: Duration) -> (BTreeMap<String, f64>, f64, usize) {
    let root = run.engine.pid().expect("a helper process");
    let before: Vec<(u32, String, u64)> = family(root)
        .into_iter()
        .map(|p| (p.pid, p.kind.clone(), cpu_ticks(p.pid)))
        .collect();
    let me = std::process::id();
    let mine = cpu_ticks(me);
    let frames = run.frames;
    let start = Instant::now();
    run.idle(time);
    let seconds = start.elapsed().as_secs_f64();
    let mut kinds = BTreeMap::new();
    for (pid, k, ticks) in before {
        let used = cpu_ticks(pid).saturating_sub(ticks) as f64;
        *kinds.entry(kind(&k).to_owned()).or_insert(0.0) += used / seconds;
    }
    let app = cpu_ticks(me).saturating_sub(mine) as f64 / seconds;
    (kinds, app, run.frames - frames)
}

#[test]
#[ignore = "a measurement; needs the engine pack, STELLARR_API_BIN and sqlite3"]
fn cpu_while_the_activity_repaints() {
    let instance = Instance::start();
    let install = instance.install(&package("motion"), "motion");
    let launch = instance.launch(&install);
    let mut run = Run::start("cpu", Sandbox::Off, &instance.switches()).unwrap();
    run.send(ToHelper::Resize {
        width: 1280,
        height: 720,
        scale: 1.0,
    });
    run.send(open(&launch, "Motion"));
    run.wait(
        Duration::from_secs(30),
        |e| matches!(e, FromHelper::Console { text, .. } if text == "motion ready"),
    )
    .unwrap_or_else(|| panic!("motion not ready: {:?}", run.said));
    for (width, height) in [(1280u32, 720u32), (2560, 1440)] {
        run.send(ToHelper::Resize {
            width,
            height,
            scale: 1.0,
        });
        run.idle(Duration::from_secs(1));
        for (third, mode) in [(5, "idle"), (1, "full"), (3, "small")] {
            let said = format!("motion {mode}");
            let mut switched = false;
            for _ in 0..3 {
                run.click((width * third / 6) as i32, (height / 2) as i32);
                if run
                    .wait(
                        Duration::from_secs(2),
                        |e| matches!(e, FromHelper::Console { text, .. } if *text == said),
                    )
                    .is_some()
                {
                    switched = true;
                    break;
                }
            }
            assert!(switched, "the page did not switch to {mode}");
            run.idle(Duration::from_secs(1));
            let (kinds, app, frames) = sample(&mut run, Duration::from_secs(5));
            let total: f64 = kinds.values().sum();
            let parts: Vec<String> = kinds.iter().map(|(k, v)| format!("{k} {v:.1}%")).collect();
            eprintln!(
                "MEASURE cpu {width}x{height} {mode:<5}: {:.1} frames/s; helper family {total:.1}% ({}); app side {app:.1}%",
                frames as f64 / 5.0,
                parts.join(", ")
            );
        }
    }
}
