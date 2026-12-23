//! Copying and pasting in an activity's page, through the real helper: that
//! what each way of copying takes reaches the app, for the system's
//! clipboard, and that a page gets what the person pastes and nothing it
//! asks for itself. The `clipboard` package (`tests/clipboard`) logs each
//! finding to the console as `probe <what> <json>`. Needs the engine pack
//! and `STELLARR_API_BIN`.

mod support;

use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};
use stellarr_engine::wire::{Key, KeyKind, modifiers};
use stellarr_engine::{FromHelper, Open, ToHelper};
use support::instance::{Instance, ORIGIN};
use support::{APP_SANDBOX, Place, Run, expect, finding, native, place};

const SOON: Duration = Duration::from_secs(10);
/// The background of the page's `#board`.
const BOARD: [u8; 3] = [0x33, 0x44, 0x55];
/// Its copying buttons, from the left.
const WAYS: [&str; 6] = ["kept", "moment", "shadow", "set", "write", "item"];
const READ: i32 = 6;
/// Where its fields are.
const RICH: (i32, i32) = (100, 115);
const TEXT: (i32, i32) = (320, 115);
const PAD: (i32, i32) = (540, 115);

fn open(instance: &Instance, name: &str) -> Run<'static> {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clipboard");
    let install = instance.install(&package, "clipboard");
    let launch = instance.launch(&install);
    let mut run = Run::start(name, APP_SANDBOX, &instance.switches()).unwrap();
    run.send(ToHelper::Resize {
        width: 800,
        height: 400,
        scale: 1.0,
    });
    run.send(ToHelper::Open(Open {
        origin: ORIGIN.into(),
        src: launch.src.clone(),
        title: "Clipboard".into(),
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
    assert!(run.shows(BOARD, Duration::from_secs(30)).is_some());
    run
}

/// Everything the page copied, in order.
fn copied(run: &Run) -> Vec<String> {
    let text = |e: &FromHelper| match e {
        FromHelper::Clipboard { text } => Some(text.clone()),
        _ => None,
    };
    run.said.iter().filter_map(text).collect()
}

/// What the page copies next, None when nothing comes.
fn copies(run: &mut Run) -> Option<String> {
    let before = copied(run).len();
    let end = Instant::now() + Duration::from_secs(3);
    while copied(run).len() == before && Instant::now() < end {
        run.idle(Duration::from_millis(30));
    }
    copied(run).get(before).cloned()
}

fn command() -> u32 {
    if cfg!(target_os = "macos") {
        modifiers::COMMAND
    } else {
        modifiers::CONTROL
    }
}

/// Ctrl and a letter.
fn chord(run: &Run, code: i32, at: Place, c: char) {
    for kind in [KeyKind::Down, KeyKind::Up] {
        run.send(ToHelper::Key(Key {
            kind,
            code,
            native: native(at),
            character: c as u16,
            unmodified: c as u16,
            modifiers: command(),
        }));
    }
}

fn focus(run: &mut Run, (x, y): (i32, i32), id: &str) {
    run.click(x, y);
    let wanted = format!("{id:?}");
    let end = Instant::now() + SOON;
    while finding(run, "focused").as_deref() != Some(&wanted) {
        assert!(Instant::now() < end, "no focus in {id}: {:?}", run.said);
        run.idle(Duration::from_millis(30));
    }
}

/// The page's next word on `what`, None when it says nothing.
fn next(run: &mut Run, what: &str) -> Option<Value> {
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        if let Some(found) = finding(run, what) {
            return Some(serde_json::from_str(&found).unwrap());
        }
        if Instant::now() > end {
            return None;
        }
        run.idle(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn every_way_a_page_copies_reaches_the_app() {
    let instance = Instance::start();
    let mut run = open(&instance, "clipboard-copy");
    let mut got = vec![];
    for at in 0..WAYS.len() as i32 {
        run.click(at * 90 + 40, 15);
        got.push(copies(&mut run));
    }
    run.click(100, 230);
    got.push(copies(&mut run));
    // The keys: a copy of formatted words, then of a field's and a cut there.
    for (at, id) in [(RICH, "rich"), (TEXT, "text")] {
        focus(&mut run, at, id);
        chord(&run, 0x41, place::A, 'a');
        chord(&run, 0x43, place::C, 'c');
        got.push(copies(&mut run));
    }
    chord(&run, 0x58, place::X, 'x');
    got.push(copies(&mut run));
    eprintln!("REPORT copied {got:?}");
    let cut = next(&mut run, "input");
    assert_eq!(cut, Some(json!(["text", "deleteByCut", ""])));
    let all = WAYS.iter().chain(&["inner", "rich", "text", "text"]);
    let all: Vec<_> = all.map(|way| Some((*way).to_owned())).collect();
    assert_eq!(got, all);
    run.engine.close(Duration::from_secs(5));
}

#[test]
#[ignore = "needs the engine pack and STELLARR_API_BIN"]
fn a_page_gets_what_the_person_pastes_and_nothing_it_asks_for() {
    let instance = Instance::start();
    let mut run = open(&instance, "clipboard-paste");
    // It copies something itself, so that there is something to read.
    run.click(4 * 90 + 40, 15);
    assert_eq!(copies(&mut run).as_deref(), Some("write"));
    run.click(READ * 90 + 40, 15);
    let read = next(&mut run, "read");
    assert_eq!(
        read,
        Some(json!([false, "NotAllowedError", "NotAllowedError"]))
    );
    assert!(next(&mut run, "paste").is_none());

    // The person's own paste comes as one, in a field and outside of it. An
    // engine with the system's clipboard takes what is there by now.
    let words = if cfg!(target_os = "linux") {
        "wklejone ą"
    } else {
        "write"
    };
    for (at, id) in [(TEXT, "text"), (PAD, "board")] {
        focus(&mut run, at, id);
        run.said.clear();
        run.send(ToHelper::Paste { text: words.into() });
        let paste = next(&mut run, "paste");
        assert_eq!(paste, Some(json!([id, true, words, false])));
    }
    let typed = format!("text{words}");
    focus(&mut run, TEXT, "text");
    run.said.clear();
    run.send(ToHelper::Paste { text: words.into() });
    let typed = json!(["text", "insertFromPaste", format!("{typed}{words}")]);
    assert_eq!(next(&mut run, "input"), Some(typed));
    // What the page copied comes back whole.
    focus(&mut run, RICH, "rich");
    chord(&run, 0x41, place::A, 'a');
    chord(&run, 0x43, place::C, 'c');
    assert_eq!(copies(&mut run).as_deref(), Some("rich"));
    run.said.clear();
    run.send(ToHelper::Paste {
        text: "rich".into(),
    });
    let paste = next(&mut run, "paste");
    assert_eq!(paste, Some(json!(["rich", true, "rich", true])));
    run.engine.close(Duration::from_secs(5));
}
