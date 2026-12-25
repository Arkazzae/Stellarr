//! A page whose release declares `input.keyboardLock`, in full screen through
//! the app's own session code with the stand-in helper: Esc is its own there,
//! holding it leaves, and the page hears when it has every key.
use super::super::keyboard::{HINT_MS, HOLD_MS, LINE_MS};
use super::super::window::Target as Bar;
use super::tests::*;
use super::*;
use stellarr_client::chat_ops::activities::View;
use stellarr_engine::fake::Mode as Fake;
use stellarr_ui::input::modifiers::SHIFT;

const GAME: &str = "7e6d5c4b-3a29-4817-a6b5-c4d3e2f1a0b9";
const WAIT: Duration = Duration::from_secs(10);

/// The game in the room column, loaded.
fn game(name: &str, permissions: &[&str]) -> (ChatScene, std::path::PathBuf) {
    let dir = folder(name);
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", GAME, "Gra");
    let page = Page {
        permissions: permissions.iter().map(|p| p.to_string()).collect(),
        ..page(0)
    };
    own(&mut c, handle, page);
    loaded(&mut c);
    (c, dir)
}

/// [game] in full screen by the app's button, with the keyboard.
fn playing(name: &str) -> (ChatScene, std::path::PathBuf) {
    let (mut c, dir) = game(name, &[KEYBOARD]);
    full(&mut c);
    press(&mut c, (400, 300));
    assert!(session(&c).body.focused());
    (c, dir)
}

fn full(c: &mut ChatScene) {
    let full = target(c, Bar::Full).unwrap();
    press(c, (full.x + 4, full.y + 4));
    assert_eq!(c.activity_mode(), Some(Mode::Full));
}

/// A press at a point, now.
fn press(c: &mut ChatScene, (x, y): (i32, i32)) {
    for event in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(event, c.activity.clock);
    }
}

fn esc(c: &mut ChatScene, down: bool, modifiers: u8) {
    let key = RawKey {
        code: "Escape".into(),
        key: None,
        down,
        repeat: false,
        modifiers,
    };
    c.event(Event::Raw(key), c.activity.clock);
}

fn later(c: &mut ChatScene, ms: u64) {
    c.activity_tick(c.activity.clock + ms);
}

/// What the page last heard of its keyboard.
fn hears(c: &ChatScene, locked: bool) -> bool {
    let lines = setup(c).watch.lines(1);
    let last = lines.iter().rfind(|l| l.contains(r#""keyboard":"#));
    last.is_some_and(|l| l.contains(&format!(r#""keyboard":{{"locked":{locked}}}"#)))
}

fn said(c: &ChatScene, line: &str) -> usize {
    let lines = setup(c).watch.lines(1);
    lines.iter().filter(|l| *l == line).count()
}

const DOWN: &str = "key Down 27 0 0";
const UP: &str = "key Up 27 0 0";

#[test]
fn escape_is_the_games_in_full_screen_and_leaves_only_when_held() {
    let (mut c, dir) = game("keyboard", &[KEYBOARD]);
    // In the room it is the app's, as in a browser's window.
    until(&mut c, "the first word", |c| hears(c, false));
    assert!(!c.wants_escape() && c.keyboard_line().is_none());
    full(&mut c);
    assert!(c.wants_escape());
    until(&mut c, "the lock", |c| hears(c, true));
    // How to leave is said for a moment, and drawn.
    let (at, words) = c.keyboard_line().unwrap();
    assert!(words.contains("Esc"));
    let with = shot(&c, "keyboard-line");
    later(&mut c, LINE_MS);
    assert!(c.keyboard_line().is_none());
    let middle = (at.x + 4, at.y + at.height as i32 / 2);
    let without = shot(&c, "keyboard-none");
    assert_ne!(pixel(&with, 1280, middle), pixel(&without, 1280, middle));

    // The pointer is the game's as well, and a press on Esc frees neither.
    press(&mut c, (400, 300));
    c.event(Event::Text("fake:lock".into()), c.activity.clock);
    until(&mut c, "the pointer", |c| c.pointer_lock());
    c.pointer_held(true);
    esc(&mut c, true, 0);
    later(&mut c, 100);
    esc(&mut c, false, 0);
    until(&mut c, "Esc", |c| said(c, DOWN) == 1 && said(c, UP) == 1);
    assert!(c.pointer_lock() && c.wants_escape());
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    // The game lets the pointer go itself and has the keyboard still.
    c.event(Event::Text("fake:unlock".into()), c.activity.clock);
    until(&mut c, "the pointer let go", |c| !c.pointer_lock());
    assert!(hears(&c, true));

    // Held, the game hears it, the line says what it does, then full screen
    // ends and the pointer is free.
    c.event(Event::Text("fake:lock".into()), c.activity.clock);
    until(&mut c, "the pointer", |c| c.pointer_lock());
    c.pointer_held(true);
    esc(&mut c, true, 0);
    later(&mut c, HINT_MS - 1);
    assert!(c.keyboard_line().is_none());
    later(&mut c, 1);
    assert!(c.keyboard_line().is_some());
    later(&mut c, HOLD_MS - HINT_MS - 1);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    later(&mut c, 1);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    assert!(!c.pointer_lock() && !c.wants_escape() && c.keyboard_line().is_none());
    until(&mut c, "the end of the lock", |c| hears(c, false));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pressed_over_and_over_escape_says_how_to_leave() {
    let (mut c, dir) = playing("keyboard-presses");
    later(&mut c, LINE_MS);
    let tap = |c: &mut ChatScene, modifiers, apart| {
        esc(c, true, modifiers);
        later(c, 50);
        esc(c, false, modifiers);
        later(c, apart);
    };
    // Far apart they are the game's alone.
    for _ in 0..4 {
        tap(&mut c, 0, 600);
    }
    assert!(c.keyboard_line().is_none());
    later(&mut c, 1000);
    for _ in 0..3 {
        assert!(c.keyboard_line().is_none());
        tap(&mut c, 0, 100);
    }
    assert!(c.keyboard_line().is_some());
    // With another key it is a shortcut of the game, held or not.
    later(&mut c, LINE_MS);
    esc(&mut c, true, SHIFT);
    later(&mut c, HOLD_MS * 2);
    assert!(c.keyboard_line().is_none());
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_keyboard_lock_waits_for_the_window_and_for_the_apps_own_controls() {
    let (mut c, dir) = playing("keyboard-window");
    until(&mut c, "the lock", |c| hears(c, true));
    // The window without the keyboard has no lock, and Esc held as it went
    // leaves nothing.
    esc(&mut c, true, 0);
    c.event(Event::Blur, c.activity.clock);
    assert!(!c.wants_escape());
    until(&mut c, "the end of the lock", |c| hears(c, false));
    later(&mut c, HOLD_MS * 2);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    c.caret_back(c.activity.clock);
    until(&mut c, "the lock again", |c| hears(c, true));

    // Tab is the game's, and Esc on one of the dock's controls takes the
    // keyboard back to the game, which does not hear that press.
    c.event(Event::Tab { reverse: false }, c.activity.clock);
    let tab = |l: &String| l.starts_with("key Down 9 ");
    until(&mut c, "Tab", |c| setup(c).watch.lines(1).iter().any(tab));
    c.event(Event::Move(640, 755), c.activity.clock);
    later(&mut c, 100);
    let settings = target(&c, Bar::Settings).unwrap();
    press(&mut c, (settings.x + 4, settings.y + 4));
    assert!(session(&c).settings && !session(&c).body.focused());
    let heard = said(&c, DOWN);
    esc(&mut c, true, 0);
    esc(&mut c, false, 0);
    assert!(!session(&c).settings && session(&c).body.focused());
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    esc(&mut c, true, 0);
    until(&mut c, "Esc", |c| said(c, DOWN) > heard);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(said(&c, DOWN), heard + 1);
    esc(&mut c, false, 0);

    // The lock goes with the activity.
    deliver(&mut c, View::Closed("room-1".into(), ""));
    assert!(!c.wants_escape() && c.keyboard_line().is_none());
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_calls_game_has_escape_on_the_full_screen_of_its_stage() {
    let dir = folder("keyboard-call");
    let (mut c, _) = scene(1280, 760, Some(Setup::fake(Fake::Normal, &dir, WAIT)));
    in_call(&mut c);
    let (handle, _rx, _calls) = Handle::page_fixture("room-1", GAME, "Gra");
    let page = Page {
        permissions: vec![KEYBOARD.into()],
        ..page(0)
    };
    let state = super::tests::playing(page);
    deliver(&mut c, View::Playing(CALL.into(), handle, state));
    loaded(&mut c);
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    assert!(!c.wants_escape());
    c.activity_full_screen(true);
    c.sync_body();
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    assert!(c.wants_escape() && c.keyboard_line().is_some());
    until(&mut c, "the lock", |c| hears(c, true));
    press(&mut c, (400, 300));
    esc(&mut c, true, 0);
    esc(&mut c, false, 0);
    until(&mut c, "Esc", |c| said(c, DOWN) == 1 && said(c, UP) == 1);
    assert_eq!(c.activity_mode(), Some(Mode::Full));
    esc(&mut c, true, 0);
    later(&mut c, HOLD_MS);
    assert_eq!(c.activity_mode(), Some(Mode::Stage));
    assert!(!c.wants_escape());
    until(&mut c, "the end of the lock", |c| hears(c, false));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_the_permission_one_press_on_escape_leaves() {
    let (mut c, dir) = game("keyboard-none", &["input.pointerLock"]);
    full(&mut c);
    assert!(!c.wants_escape() && c.keyboard_line().is_none());
    c.event(Event::Key(Key::Escape), c.activity.clock);
    assert_eq!(c.activity_mode(), Some(Mode::Room));
    assert!(!hears(&c, true));
    drop(c);
    let _ = std::fs::remove_dir_all(&dir);
}
