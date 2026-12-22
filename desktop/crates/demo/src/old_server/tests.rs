use super::*;
use crate::accessibility::Snapshot;
use accesskit::{Live, Role};
use stellarr_client::voice::{Update, fixture};

const OLD: Option<Version> = Some(Version(0, 6, 1));

fn scene(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::new(w, h, 200);
    c.scroll_by(i64::MAX);
    c
}
/// The same on a server of that version, as a session tells it.
fn told(w: u32, h: u32, version: Option<Version>, file: Option<&PathBuf>) -> ChatScene {
    let mut c = scene(w, h);
    c.old_server_update(Age::Older(version), file.cloned());
    c
}
fn button(c: &ChatScene) -> Option<Rect> {
    let mut all = c.controls().into_iter();
    Some(all.find(|(b, _)| *b == OldServerClose)?.1)
}
fn click(c: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for event in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(event, 0);
    }
}
fn inside(outer: Rect, r: Rect) -> bool {
    r.intersection(outer) == Some(r)
}
fn foot(r: Rect) -> i32 {
    r.y + r.height as i32
}

#[test]
fn the_card_stands_over_the_messages_in_every_window_and_language() {
    for locale in language::Locale::ALL {
        language::sign_in(locale);
        for (w, h) in [
            (1440, 900),
            (1280, 800),
            (1024, 768),
            (768, 700),
            (420, 720),
        ] {
            for version in [OLD, None] {
                let bare = scene(w, h).geometry.viewport;
                let c = told(w, h, version, None);
                let (g, at) = (&c.geometry, format!("{locale:?} {w}x{h}"));
                let card = g.old_server.expect(&at);
                // The messages start under it and end where they did.
                assert!(foot(card) < g.viewport.y && card.y > bare.y, "{at}");
                assert_eq!(foot(g.viewport), foot(bare), "{at}");
                assert_eq!((g.viewport.x, g.viewport.width), (bare.x, bare.width));
                assert!(card.x > bare.x && card.width < bare.width, "{at}");
                assert!(c.room().following(), "{at}");
                let close = button(&c).expect(&at);
                let (words, _) = c.old_server_words().unwrap();
                assert!(inside(card, close) && inside(card, words), "{at}");
                assert!(close.intersection(words).is_none(), "{at}");
                // Beside the words where there is room for both.
                assert_eq!(close.x > words.x + words.width as i32, card.width > 620);
            }
        }
    }
    language::sign_in(language::Locale::Pl);
}

#[test]
fn it_leaves_the_messages_enough_room() {
    // A window too low for both shows the messages alone, and the card once
    // it is taller.
    let mut c = told(420, 300, OLD, None);
    assert_eq!(c.geometry.old_server, None);
    assert_eq!(button(&c), None);
    assert_eq!(c.old_server_words(), None);
    c.resize(420, 720);
    assert!(button(&c).is_some() && c.geometry.viewport.height >= LEAST);
    // The search stands over it.
    let before = c.geometry.old_server.unwrap();
    c.activate(Control::Search);
    let after = c.geometry.old_server.unwrap();
    assert_eq!((after.y, after.height), (before.y + 42, before.height));
    // A finger's button is taller.
    let mut c = told(1280, 800, OLD, None);
    assert_eq!(button(&c).unwrap().height, 32);
    c.pointer_coarse(true);
    assert_eq!(button(&c).unwrap().height, 44);
}

#[test]
fn closed_it_stays_closed_until_the_server_changes() {
    let dir = std::env::temp_dir().join(format!("stellarr-old-server-{}", std::process::id()));
    let (one, two) = (dir.join("one.json"), dir.join("two.json"));
    let mut c = told(1280, 800, OLD, Some(&one));
    let bare = scene(1280, 800).geometry.viewport;
    let close = button(&c).unwrap();
    click(&mut c, close);
    assert_eq!((button(&c), c.geometry.viewport), (None, bare));
    assert!(c.room().following());
    // The connection is back, or the app was opened again.
    c.old_server_update(Age::Older(OLD), Some(one.clone()));
    assert_eq!(button(&c), None);
    assert_eq!(button(&told(1280, 800, OLD, Some(&one))), None);
    // Another old server has a notice of its own.
    assert!(button(&told(1280, 800, OLD, Some(&two))).is_some());
    // The server was updated, not far enough, and then to what is expected.
    let next = Some(Version(0, 6, 2));
    let mut c = told(1280, 800, next, Some(&one));
    assert!(c.old_server_words().unwrap().1.contains("0.6.2"));
    c.old_server_update(Age::Right, Some(one));
    assert_eq!((button(&c), c.geometry.viewport), (None, bare));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_new_server_shows_nothing() {
    let mut c = scene(1280, 800);
    let bare = c.geometry.viewport;
    c.old_server_update(Age::Right, None);
    assert_eq!((button(&c), c.geometry.viewport), (None, bare));
    // As after a switch from an old one: each session has a scene of its own.
    assert!(button(&told(1280, 800, OLD, None)).is_some());
    assert_eq!(button(&scene(1280, 800)), None);
}

#[test]
fn the_keyboard_reaches_it_after_the_header_and_goes_on_to_the_field() {
    let mut c = told(1280, 800, OLD, None);
    let mut reached = vec![];
    while c.focus.focused != Some(OldServerClose) {
        c.event(Event::Tab { reverse: false }, 0);
        assert!(reached.len() < 200, "out of reach: {reached:?}");
        reached.push(c.focus.focused);
    }
    assert!(!reached.contains(&Some(Input)));
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(button(&c), None);
    assert_eq!(c.focus.focused, Some(Input));
}

#[test]
fn it_waits_while_a_call_or_the_private_messages_have_the_room() {
    let mut c = scene(1280, 800);
    c.voice = Some(fixture());
    c.activate(Control::Voice(0));
    c.voice_update(Update::Connected(1));
    assert!(c.room_in_call());
    c.old_server_update(Age::Older(OLD), None);
    assert_eq!((button(&c), c.old_server_words()), (None, None));
    c.leave_call_view();
    assert!(!c.room_in_call() && button(&c).is_some());
    c.open_call_view();
    assert_eq!((button(&c), c.old_server_words()), (None, None));

    let mut c = told(1280, 800, OLD, None);
    c.social.open = true;
    assert_eq!(c.old_server_words(), None);
    c.social.open = false;
    assert!(c.old_server_words().is_some());
}

#[test]
fn a_reader_is_told_politely_and_finds_the_words_before_the_button() {
    for (locale, close) in [
        (language::Locale::Pl, "Zamknij"),
        (language::Locale::En, "Close"),
        (language::Locale::De, "Schließen"),
    ] {
        language::sign_in(locale);
        let c = told(1280, 800, OLD, None);
        let (_, words) = c.old_server_words().unwrap();
        for part in [title(), "0.6.1", "0.7.0"] {
            assert!(words.contains(part), "{words}");
        }
        let items = Snapshot::new(1., None, Some(&c)).items;
        let at = |found: &dyn Fn(&accesskit::Node) -> bool| {
            items
                .iter()
                .position(|i| found(&i.node))
                .expect("in the tree")
        };
        let read = at(&|n| n.role() == Role::Label && n.value() == Some(words.as_str()));
        let button = at(&|n| n.role() == Role::Button && n.label() == Some(close));
        assert_eq!(read + 1, button);
        let line = at(&|n| n.live() == Some(Live::Polite) && n.label() == Some(words.as_str()));
        assert_eq!(items[line].node.role(), Role::Status);
        // One that names no version is not given one.
        let (_, words) = told(1280, 800, None, None).old_server_words().unwrap();
        assert!(
            words.contains("0.7.0") && !words.contains("None"),
            "{words}"
        );
    }
    language::sign_in(language::Locale::Pl);
}
