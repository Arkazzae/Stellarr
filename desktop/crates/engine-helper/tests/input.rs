//! Input the engine has no window for, through the real helper: pointer
//! lock stood in for by the helper's own script and held by the app, what a
//! page copies reaching the app, keys held down with their place on the
//! keyboard, and `<select>` lists drawn into the picture. The `input`
//! package (`tests/input`) logs each finding to the console as
//! `input <what> <json>`. Needs the engine pack and `STELLARR_API_BIN`.

mod support;

use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::wire::{Key, KeyKind, Pointer, modifiers};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{Instance, ORIGIN};
use support::{APP_SANDBOX, Place, Run, native, place};

/// The `<option>` background the page sets, which only the list shows.
const OPTION: [u8; 3] = [12, 200, 34];
/// The background of the page's `#pad`.
const PAD: [u8; 3] = [0x33, 0x44, 0x55];

fn findings(run: &Run, what: &str) -> Vec<String> {
    run.said
        .iter()
        .filter_map(|e| match e {
            FromHelper::Console { text, .. } => {
                let rest = text.strip_prefix("input ")?;
                let (w, value) = rest.split_once(' ').unwrap_or((rest, ""));
                (w == what).then(|| value.trim().to_owned())
            }
            _ => None,
        })
        .collect()
}

/// Waits until the page logged `what` with `value`, or anything for `what`
/// when `value` is None; the last value logged for it.
fn expect(run: &mut Run, what: &str, value: Option<&str>, patience: Duration) -> Option<String> {
    let end = Instant::now() + patience;
    loop {
        let seen = findings(run, what);
        let hit = match value {
            Some(v) => seen.iter().any(|s| s == v).then(|| v.to_owned()),
            None => seen.last().cloned(),
        };
        if hit.is_some() || Instant::now() > end {
            return hit;
        }
        run.idle(Duration::from_millis(30));
    }
}

/// The helper with the input package open at 800 × 600, its page loaded,
/// painted and focused; in the engine's sandbox on Windows, as the app
/// starts it.
fn open(instance: &Instance, name: &str) -> Run<'static> {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/input");
    let install = instance.install(&package, "input");
    let launch = instance.launch(&install);
    let mut run = Run::start(name, APP_SANDBOX, &instance.switches()).unwrap();
    run.send(ToHelper::Resize {
        width: 800,
        height: 600,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Input".into(),
        permissions: launch.permissions.clone(),
        embed_hosts: vec![],
        locale: "pl".into(),
        volume: 1.0,
        ..Default::default()
    }));
    expect(&mut run, "ready", None, Duration::from_secs(30))
        .unwrap_or_else(|| panic!("the page did not load: {:?}", run.said));
    run.send(ToHelper::Focus(true));
    assert!(
        run.shows(PAD, Duration::from_secs(30)).is_some(),
        "the page was not painted: {:?}",
        run.said
    );
    run
}

/// Waits until the page says that keys come to it, or to its text field: a
/// key sent earlier can overtake the click that gives it the focus.
fn focused(run: &mut Run, who: &str) {
    let who = format!("{who:?}");
    let told = expect(run, "focused", Some(&who), Duration::from_secs(30));
    assert!(told.is_some(), "no focus came to the page: {:?}", run.said);
}

fn key(run: &Run, kind: KeyKind, vk: i32, at: Place, character: char, mods: u32) {
    let c = character as u16;
    run.send(ToHelper::Key(Key {
        kind,
        code: vk,
        native: native(at),
        character: c,
        unmodified: c,
        modifiers: mods,
    }));
}

/// Waits for the helper to say this.
fn heard(run: &mut Run, wanted: &FromHelper, patience: Duration) -> bool {
    run.said.contains(wanted) || run.wait(patience, |e| e == wanted).is_some()
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn pointer_lock_is_stood_in_for_and_held_by_the_app() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-lock");
    // A press asks the app, which holds the pointer and says so.
    run.click(100, 100);
    assert!(
        heard(
            &mut run,
            &FromHelper::PointerLock(true),
            Duration::from_secs(5)
        ),
        "no request: {:?}",
        findings(&run, "lockfailed")
    );
    run.send(ToHelper::PointerLock(true));
    assert_eq!(
        expect(
            &mut run,
            "lockchange",
            Some("\"pad\""),
            Duration::from_secs(5)
        )
        .as_deref(),
        Some("\"pad\"")
    );
    assert!(expect(&mut run, "locked", Some("true"), Duration::from_secs(2)).is_some());
    // Motion in device units adds up to whole steps.
    for _ in 0..4 {
        run.send(ToHelper::Motion { dx: 3.5, dy: -2.0 });
    }
    assert_eq!(
        expect(&mut run, "moved", Some("[14,-8]"), Duration::from_secs(5)).as_deref(),
        Some("[14,-8]"),
        "moved {:?}",
        findings(&run, "moved")
    );
    // The engine's own moves do not reach the page while it is held, and a
    // press still lands on the element holding it.
    for x in [300, 500, 700] {
        run.send(ToHelper::Pointer {
            x,
            y: 400,
            event: Pointer::Move,
            modifiers: 0,
        });
    }
    run.click(700, 500);
    assert_eq!(
        expect(
            &mut run,
            "padclick",
            Some("\"pad\""),
            Duration::from_secs(5)
        )
        .as_deref(),
        Some("\"pad\"")
    );
    assert_eq!(
        findings(&run, "moved").last().map(String::as_str),
        Some("[14,-8]")
    );
    eprintln!(
        "REPORT pointer moves while held: {:?}; helper script before the page's: {:?}",
        findings(&run, "pointermoves").last(),
        findings(&run, "early").last()
    );

    // The app lets go, as Esc does.
    run.send(ToHelper::PointerLock(false));
    assert!(expect(&mut run, "lockchange", Some("null"), Duration::from_secs(5)).is_some());

    // The page lets go itself: the app hears it.
    run.said.clear();
    run.click(100, 100);
    assert!(heard(
        &mut run,
        &FromHelper::PointerLock(true),
        Duration::from_secs(5)
    ));
    run.send(ToHelper::PointerLock(true));
    assert!(
        expect(
            &mut run,
            "lockchange",
            Some("\"pad\""),
            Duration::from_secs(5)
        )
        .is_some()
    );
    key(&run, KeyKind::Down, 0x55, place::U, 'u', 0);
    key(&run, KeyKind::Up, 0x55, place::U, 'u', 0);
    assert!(heard(
        &mut run,
        &FromHelper::PointerLock(false),
        Duration::from_secs(5)
    ));
    assert!(expect(&mut run, "lockchange", Some("null"), Duration::from_secs(5)).is_some());

    // The app refuses: the page hears an error.
    run.said.clear();
    run.click(100, 100);
    assert!(heard(
        &mut run,
        &FromHelper::PointerLock(true),
        Duration::from_secs(5)
    ));
    run.send(ToHelper::PointerLock(false));
    assert_eq!(
        expect(&mut run, "lockfailed", None, Duration::from_secs(5)).as_deref(),
        Some("\"NotAllowedError\"")
    );
    assert!(expect(&mut run, "lockerror", None, Duration::from_secs(2)).is_some());
    run.engine.close(Duration::from_secs(5));
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn what_the_page_copies_reaches_the_app() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-copy");
    // The clipboard API, after a click.
    run.click(520, 275);
    let written = FromHelper::Clipboard {
        text: "napisane ż".into(),
    };
    assert!(
        heard(&mut run, &written, Duration::from_secs(5)),
        "written {:?}",
        findings(&run, "written")
    );
    // A selection copied with the keyboard.
    run.click(200, 275);
    focused(&mut run, "text");
    let command = if cfg!(target_os = "macos") {
        modifiers::COMMAND
    } else {
        modifiers::CONTROL
    };
    for (vk, at, c) in [(0x41, place::A, 'a'), (0x43, place::C, 'c')] {
        key(&run, KeyKind::Down, vk, at, c, command);
        key(&run, KeyKind::Up, vk, at, c, command);
    }
    let copied = FromHelper::Clipboard {
        text: "kopia ą".into(),
    };
    assert!(
        heard(&mut run, &copied, Duration::from_secs(5)),
        "copy event {:?}",
        findings(&run, "copyevent")
    );
    run.engine.close(Duration::from_secs(5));
}

/// What a Mac's menus and key bindings do in a text field, which a view
/// without a window has neither of.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn command_moves_and_edits_in_a_field() {
    use modifiers::{ALT, COMMAND, SHIFT};
    let instance = Instance::start();
    let mut run = open(&instance, "input-command");
    run.click(200, 275);
    focused(&mut run, "text");
    let mut field = |vk: i32, at: Place, mods: u32, typed: Option<char>, value: Option<&str>| {
        run.said.clear();
        let c = typed.unwrap_or('\0');
        key(&run, KeyKind::Down, vk, at, c, mods);
        if typed.is_some() {
            key(&run, KeyKind::Char, c as i32, at, c, mods);
        }
        key(&run, KeyKind::Up, vk, at, c, mods);
        let soon = Duration::from_secs(5);
        // Once it is let go, nothing of this key comes later than the next.
        let up = expect(&mut run, "keyup", None, soon);
        assert!(up.is_some(), "key {vk:#x} with {mods:#x} is not let go");
        if let Some(value) = value {
            let value = format!("{value:?}");
            assert_eq!(
                expect(&mut run, "input", Some(&value), soon).as_deref(),
                Some(value.as_str()),
                "key {vk:#x} with {mods:#x}"
            );
            assert_eq!(findings(&run, "keydown").len(), 1, "one key, one keydown");
        }
    };
    const LEFT: i32 = 0x25;
    const RIGHT: i32 = 0x27;
    const BACK: i32 = 0x08;
    field(LEFT, place::LEFT, COMMAND, None, None);
    field(0x41, place::A, 0, Some('a'), Some("akopia ą"));
    field(RIGHT, place::RIGHT, COMMAND, None, None);
    field(0x43, place::C, 0, Some('c'), Some("akopia ąc"));
    // An arrow alone moves by one, and with Option by a word.
    field(LEFT, place::LEFT, 0, None, None);
    field(0x48, place::H, 0, Some('h'), Some("akopia ąhc"));
    field(LEFT, place::LEFT, ALT, None, None);
    field(0x4d, place::M, 0, Some('m'), Some("akopia mąhc"));
    field(BACK, place::BACKSPACE, COMMAND, None, Some("ąhc"));
    field(0x5a, place::Z, COMMAND, None, Some("akopia mąhc"));
    field(0x5a, place::Z, COMMAND | SHIFT, None, Some("ąhc"));
    field(RIGHT, place::RIGHT, COMMAND | SHIFT, None, None);
    field(0x57, place::W, 0, Some('w'), Some("w"));
    field(0x41, place::A, COMMAND, None, None);
    field(0x58, place::X, COMMAND, None, Some(""));
    let cut = FromHelper::Clipboard { text: "w".into() };
    assert!(heard(&mut run, &cut, Duration::from_secs(5)));
    run.engine.close(Duration::from_secs(5));
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn held_keys_reach_the_page_with_their_place() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-keys");
    // Keys go where the person clicked, as they do in a game: to the page,
    // once the click gave it the focus.
    run.click(700, 500);
    focused(&mut run, "page");
    // W held: down, the system's repeat, and up only when it is let go.
    key(&run, KeyKind::Down, 0x57, place::W, 'w', 0);
    key(
        &run,
        KeyKind::Down,
        0x57,
        place::W,
        'w',
        modifiers::IS_REPEAT,
    );
    assert!(
        expect(
            &mut run,
            "keydown",
            Some(r#"["w","KeyW",true]"#),
            Duration::from_secs(5)
        )
        .is_some(),
        "keydown {:?}",
        findings(&run, "keydown")
    );
    run.idle(Duration::from_millis(300));
    assert!(findings(&run, "keyup").is_empty(), "let go too early");
    key(&run, KeyKind::Up, 0x57, place::W, 'w', 0);
    assert!(
        expect(
            &mut run,
            "keyup",
            Some(r#"["w","KeyW"]"#),
            Duration::from_secs(5)
        )
        .is_some()
    );
    assert_eq!(findings(&run, "keydown")[0], r#"["w","KeyW",false]"#);
    // A layout where A sits on Q's place: the page hears both.
    key(&run, KeyKind::Down, 0x41, place::Q, 'a', 0);
    key(&run, KeyKind::Up, 0x41, place::Q, 'a', 0);
    assert!(
        expect(
            &mut run,
            "keydown",
            Some(r#"["a","KeyQ",false]"#),
            Duration::from_secs(5)
        )
        .is_some(),
        "keydown {:?}",
        findings(&run, "keydown")
    );
    run.engine.close(Duration::from_secs(5));
}

/// Enter on an activity's stop, or a screen reader's focus, gives it the
/// keyboard without a press. The engine's focus is then on the host page
/// alone, and that page hands it on to the frame.
#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_page_given_the_keyboard_without_a_press_hears_keys() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-given");
    let soon = Duration::from_secs(5);
    let push = r#"{"keys":true}"#.to_owned();
    run.send(ToHelper::Push { body: push });
    focused(&mut run, "page");
    key(&run, KeyKind::Down, 0x57, place::W, 'w', 0);
    key(&run, KeyKind::Up, 0x57, place::W, 'w', 0);
    let up = r#"["w","KeyW"]"#;
    assert_eq!(
        expect(&mut run, "keyup", Some(up), soon).as_deref(),
        Some(up)
    );
    assert_eq!(findings(&run, "keydown"), [r#"["w","KeyW",false]"#]);
    run.engine.close(soon);
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn select_lists_are_drawn_into_the_picture() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-select");
    assert!(run.find(OPTION).is_none());
    run.click(520, 35);
    let end = Instant::now() + Duration::from_secs(5);
    while run.find(OPTION).is_none() && Instant::now() < end {
        run.idle(Duration::from_millis(50));
    }
    let shown = run.find(OPTION);
    if let Some(dir) = support::shots() {
        run.save(&dir.join("input-select.ppm"));
    }
    eprintln!("REPORT list at {shown:?}");
    assert!(shown.is_some_and(|(_, y)| y > 50), "the list is not drawn");
    // The app knows where, and again when it is gone.
    let listed = |run: &Run| {
        run.said.iter().rev().find_map(|e| match e {
            FromHelper::List(at) => Some(*at),
            _ => None,
        })
    };
    let (x, y) = shown.unwrap();
    let at = listed(&run).expect("the app was not told of the list");
    let inside = |v: u32, from: u32, size: u32| v >= from && v < from + size;
    assert!(
        inside(x, at.x, at.width) && inside(y, at.y, at.height),
        "{at:?}"
    );
    // Down and Enter pick the second; the list goes.
    for vk in [0x28, 0x0d] {
        let at = if vk == 0x28 {
            place::DOWN
        } else {
            place::ENTER
        };
        key(&run, KeyKind::Down, vk, at, '\0', 0);
        if vk == 0x0d {
            key(&run, KeyKind::Char, 13, at, '\r', 0);
        }
        key(&run, KeyKind::Up, vk, at, '\0', 0);
        run.idle(Duration::from_millis(150));
    }
    assert!(expect(&mut run, "pick", Some("\"two\""), Duration::from_secs(5)).is_some());
    let end = Instant::now() + Duration::from_secs(5);
    while run.find(OPTION).is_some() && Instant::now() < end {
        run.idle(Duration::from_millis(50));
    }
    assert!(run.find(OPTION).is_none(), "the list stayed drawn");
    assert!(listed(&run).is_some_and(|at| at.is_empty()));
    run.engine.close(Duration::from_secs(5));
}

/// CPU of the helper's processes over `time`, in percent of one core, the
/// pictures a second the app got, and what the page said of its last
/// second: animation frames, timer ticks of ten a second, visibility.
#[cfg(target_os = "linux")]
fn sample(run: &mut Run, time: Duration) -> (f64, f64, String) {
    use support::{cpu_ticks, family};
    let root = run.engine.pid().expect("a helper process");
    let before: Vec<(u32, u64)> = family(root)
        .into_iter()
        .map(|p| (p.pid, cpu_ticks(p.pid)))
        .collect();
    let frames = run.frames;
    let start = Instant::now();
    run.idle(time);
    let seconds = start.elapsed().as_secs_f64();
    let used: u64 = before
        .into_iter()
        .map(|(pid, ticks)| cpu_ticks(pid).saturating_sub(ticks))
        .sum();
    let second = findings(run, "second").pop().unwrap_or_default();
    (
        used as f64 / seconds,
        (run.frames - frames) as f64 / seconds,
        second,
    )
}

/// Why a page out of the app's sight runs on at full speed: the web client
/// parks an activity's frame with `visibility: hidden` in a shown page, and
/// the engine keeps animating such a frame of another origin. What a page
/// repainting every frame costs meanwhile. A measurement read from `/proc`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement; needs the engine pack and STELLARR_API_BIN"]
fn a_hidden_frame_animates_on_as_on_the_web() {
    let instance = Instance::start();
    let mut run = open(&instance, "input-hidden");
    run.click(700, 200);
    focused(&mut run, "page");
    key(&run, KeyKind::Down, 0x4d, place::M, 'm', 0);
    key(&run, KeyKind::Up, 0x4d, place::M, 'm', 0);
    assert!(expect(&mut run, "second", None, Duration::from_secs(5)).is_some());
    let (cpu, frames, second) = sample(&mut run, Duration::from_secs(5));
    eprintln!(
        "REPORT repainting every frame: helper {cpu:.1}% of a core, {frames:.1} pictures/s; the page's last second [frames, ticks, visibility]: {second}"
    );
    let shown = expect(&mut run, "inner", None, Duration::from_secs(3));
    key(&run, KeyKind::Down, 0x48, place::H, 'h', 0);
    key(&run, KeyKind::Up, 0x48, place::H, 'h', 0);
    run.idle(Duration::from_millis(3500));
    let hidden = findings(&run, "inner").pop();
    eprintln!(
        "REPORT a frame of another origin: shown {shown:?}, hidden {hidden:?} animation frames a second"
    );
    let rate = |v: &Option<String>| v.as_deref().and_then(|v| v.parse::<u32>().ok());
    assert!(rate(&hidden).is_some_and(|n| n >= 30), "{hidden:?}");
    run.engine.close(Duration::from_secs(5));
}
