//! Fingers in an activity's page, through the real helper: that the page
//! hears of each as a browser tells it, and that taps, scrolling, holding
//! still, a pinch and an open `<select>` list work as they do there. The
//! `fingers` package (`tests/fingers`) logs each finding to the console as
//! `probe <what> <json>`. Needs the engine pack and `STELLARR_API_BIN`.

mod support;

use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::wire::Touch;
use stellarr_engine::{Open, ToHelper};
use support::instance::{Instance, ORIGIN};
use support::{APP_SANDBOX, Run, expect, finding};

const SOON: Duration = Duration::from_secs(10);
/// The backgrounds of the page's `#pad`, of its `#free`, and of the options,
/// which only the open list shows.
const PAD: [u8; 3] = [0x33, 0x44, 0x55];
const FREE: [u8; 3] = [90, 30, 60];
const OPTION: [u8; 3] = [12, 200, 34];

/// The pointers of a laptop with a touch screen, in Chromium's numbers, as
/// the app names them on Linux.
const LAPTOP: &str = "blink-settings=availablePointerTypes=6,primaryPointerType=4,availableHoverTypes=2,primaryHoverType=2,maxTouchPoints=10";

fn open(instance: &Instance, name: &str) -> Run<'static> {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fingers");
    let install = instance.install(&package, "fingers");
    let launch = instance.launch(&install);
    let mut switches = instance.switches();
    if cfg!(target_os = "linux") {
        switches.push(LAPTOP.into());
    }
    let mut run = Run::start(name, APP_SANDBOX, &switches).unwrap();
    run.send(ToHelper::Resize {
        width: 800,
        height: 600,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Fingers".into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    }));
    assert!(
        expect(&mut run, "ready", Duration::from_secs(30)).is_some(),
        "the page did not load: {:?}",
        run.said
    );
    run.send(ToHelper::Focus(true));
    assert!(run.shows(PAD, Duration::from_secs(30)).is_some());
    run
}

fn finger(run: &Run, number: u8, (x, y): (f32, f32), event: Touch) {
    run.send(ToHelper::Finger {
        number,
        x,
        y,
        event,
    })
}

fn tap(run: &mut Run, at: (f32, f32)) {
    finger(run, 0, at, Touch::Down);
    run.idle(Duration::from_millis(60));
    finger(run, 0, at, Touch::Up);
}

fn read(value: Option<String>) -> Value {
    value.map_or(Value::Null, |v| serde_json::from_str(&v).unwrap())
}

/// Waits until the page's last word on `what` passes `wanted`, and gives it.
fn hears(run: &mut Run, what: &str, wanted: impl Fn(&Value) -> bool) -> Value {
    let end = Instant::now() + SOON;
    loop {
        let last = read(finding(run, what));
        if wanted(&last) || Instant::now() > end {
            return last;
        }
        run.idle(Duration::from_millis(30));
    }
}

/// How much of the picture has this colour.
fn amount(run: &Run, rgb: [u8; 3]) -> usize {
    let pixels = run.picture.rgba.as_chunks::<4>().0;
    pixels.iter().filter(|p| p[..3] == rgb).count()
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_page_hears_every_finger_and_its_taps_scrolls_and_holds() {
    let instance = Instance::start();
    let mut run = open(&instance, "fingers");
    let pointer = read(finding(&run, "pointer"));
    eprintln!("REPORT pointers: {pointer}");
    if cfg!(target_os = "linux") {
        let laptop = json!({"points":10,"coarse":false,"fine":true,"anyCoarse":true,
            "anyFine":true,"hover":true,"anyHover":true});
        assert_eq!(pointer, laptop);
    }

    // Two on an element that takes them itself, one of which the system
    // takes away.
    finger(&run, 0, (50.25, 60.0), Touch::Down);
    finger(&run, 1, (120.0, 60.0), Touch::Down);
    run.idle(Duration::from_millis(50));
    finger(&run, 0, (90.5, 100.0), Touch::Move);
    run.idle(Duration::from_millis(50));
    finger(&run, 0, (90.5, 100.0), Touch::Up);
    run.idle(Duration::from_millis(50));
    finger(&run, 1, (120.0, 60.0), Touch::Cancel);
    let told = hears(&mut run, "pad", |v| {
        v.as_array().is_some_and(|v| v.len() >= 5)
    });
    let wanted = json!([
        ["touchstart", 1, [[50.25, 60]]],
        ["touchstart", 2, [[120, 60]]],
        ["touchmove", 2, [[90.5, 100]]],
        ["touchend", 1, [[90.5, 100]]],
        ["touchcancel", 0, [[120, 60]]],
    ]);
    assert_eq!(told, wanted);
    let told = hears(&mut run, "pointers", |v| {
        v.as_array().is_some_and(|v| v.len() >= 4)
    });
    let wanted = json!([
        ["pointerdown", "touch", true],
        ["pointerdown", "touch", false],
        ["pointerup", "touch", true],
        ["pointercancel", "touch", false],
    ]);
    assert_eq!(told, wanted);

    // A finger pushes the list up and lets go while it moves: there it rests.
    finger(&run, 0, (200.0, 550.0), Touch::Down);
    for step in 1..=12 {
        run.idle(Duration::from_millis(12));
        finger(&run, 0, (200.0, 550.0 - 20.0 * step as f32), Touch::Move);
    }
    finger(&run, 0, (200.0, 310.0), Touch::Up);
    let rests = hears(&mut run, "rests", |v| !v.is_null());
    eprintln!("REPORT rests at {rests}");
    assert!(rests.as_f64() >= Some(200.0), "{rests}");
    assert_eq!(rests, read(finding(&run, "scrolled")));

    // A tap after that is one press, which the engine makes after the
    // touches. One right after it would only stop the list, as in a browser.
    run.idle(Duration::from_secs(1));
    tap(&mut run, (320.0, 50.0));
    let told = hears(&mut run, "tapped", |v| !v.is_null());
    let order = ["touchstart", "touchend", "mousedown", "mouseup", "click"];
    assert_eq!(told, json!([order, "touch", true]));

    // Held still on a word, it takes the word.
    finger(&run, 0, (280.0, 140.0), Touch::Down);
    run.idle(Duration::from_millis(1200));
    finger(&run, 0, (280.0, 140.0), Touch::Up);
    let word = hears(&mut run, "selected", |v| v == "orbita");
    assert_eq!(word, "orbita");
    eprintln!("REPORT menu asked for: {:?}", finding(&run, "menu"));
    run.engine.close(Duration::from_secs(5));
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_finger_picks_from_a_list_and_two_make_the_page_larger() {
    let instance = Instance::start();
    let mut run = open(&instance, "fingers-list");
    assert!(run.find(OPTION).is_none());
    tap(&mut run, (520.0, 35.0));
    let list = run.shows(OPTION, SOON).expect("no list");
    eprintln!("REPORT list at {list:?}");
    assert!(list.1 > 45, "the list covers what opened it");
    // Its rows are some 20 pixels high: this is the second.
    run.idle(Duration::from_millis(300));
    tap(&mut run, (520.0, list.1 as f32 + 28.0));
    let picked = hears(&mut run, "pick", |v| !v.is_null());
    assert!(picked == "two" || picked == "three", "{picked}");
    let end = Instant::now() + SOON;
    while run.find(OPTION).is_some() && Instant::now() < end {
        run.idle(Duration::from_millis(50));
    }
    assert!(run.find(OPTION).is_none(), "the list stayed");

    // Two fingers that part make all of it larger, as a browser does.
    let before = amount(&run, FREE);
    finger(&run, 0, (600.0, 450.0), Touch::Down);
    finger(&run, 1, (620.0, 450.0), Touch::Down);
    for step in 1..=12 {
        run.idle(Duration::from_millis(16));
        let apart = 8.0 * step as f32;
        finger(&run, 0, (600.0 - apart, 450.0), Touch::Move);
        finger(&run, 1, (620.0 + apart, 450.0), Touch::Move);
    }
    finger(&run, 0, (504.0, 450.0), Touch::Up);
    finger(&run, 1, (716.0, 450.0), Touch::Up);
    let end = Instant::now() + SOON;
    while amount(&run, FREE) * 2 < before * 3 && Instant::now() < end {
        run.idle(Duration::from_millis(50));
    }
    let after = amount(&run, FREE);
    eprintln!("REPORT {before} pixels of the page's part, then {after}");
    assert!(after * 2 >= before * 3, "{before}, then {after}");
    run.engine.close(Duration::from_secs(5));
}
