use super::super::tests::{
    VOICE, click, deliver, entry, launched, library, named, picker_target, scene, shot,
};
use super::*;

/// The picker of your own activities with `library` in it.
fn own(w: u32, library: Library) -> ChatScene {
    let mut c = scene(w);
    c.open_activities(PERSONAL.into(), String::new());
    c.take_action();
    deliver(&mut c, View::Catalogue(PERSONAL.into(), library));
    c
}
fn many() -> Library {
    let mut list = library(None);
    let name = |i| format!("Aktywność {i}");
    let made = (0..24).map(|i| entry(&name(i), &name(i), "Opis.", &["games"], false));
    list.activities = made.collect();
    list
}

#[test]
fn a_list_the_server_no_longer_stands_behind_is_only_read() {
    let mut c = own(1280, library(None));
    let down = View::Unlisted(PERSONAL.into(), 503, "Serwer nie odpowiada.");
    deliver(&mut c, down);
    c.tick(1000);
    shot(&c, "picker-stale");
    let layout = c.picker_layout();
    let card = layout.content.cards[0].rect;
    assert!(picker_target(&c, Target::Card(0)).is_none());
    click(&mut c, card);
    assert!(launched(&mut c).is_none());
    assert!(named(&c, "Serwer nie odpowiada. Błąd 503."));
    // Asked again by hand, and the answer brings the cards back.
    let retry = picker_target(&c, Target::Retry).unwrap();
    click(&mut c, retry);
    let asked = c.take_action();
    assert!(matches!(
        asked,
        Some(Action::Chat(_, Op::Activity(Request::List(_))))
    ));
    deliver(&mut c, View::Catalogue(PERSONAL.into(), library(None)));
    assert!(picker_target(&c, Target::Card(0)).is_some());
    // Without a connection nothing is asked, until it is back.
    c.reconnecting(true);
    c.tick(2000);
    assert!(c.poll_activity(60_000).is_none());
    assert!(picker_target(&c, Target::Card(0)).is_none());
    assert!(picker_target(&c, Target::Retry).is_none());
    c.reconnecting(false);
    assert!(c.poll_activity(60_001).is_some());
    assert!(c.poll_activity(60_002).is_none());
}

/// `repeat(auto-fill, minmax(220px, 1fr))`: three cards in 802 px less two
/// gaps of 16 are 256.67 px wide, and each edge is on its own nearest pixel.
#[test]
fn three_cards_share_the_row_to_a_fraction_of_a_pixel() {
    let mut three = library(None);
    three.activities.truncate(3);
    let l = own(1280, three).picker_layout();
    assert!(l.bar.is_none());
    let x = l.heading.0;
    let row = l.content.cards.iter().map(|c| c.rect);
    let edges: Vec<_> = row.map(|r| (r.x - x, r.x + r.width as i32 - x)).collect();
    assert_eq!(edges, [(0, 257), (273, 529), (545, 802)]);
    // The chips stand at the foot of their card. Those of the tallest one
    // keep what the cover and the lines over them add up to.
    let spare = l.content.cards.iter().map(|c| {
        let words = c.description.len() as i32 * 1820;
        c.pills[0].1.y - (c.head.y + 3570 + 800 + words + 1200)
    });
    assert_eq!(spare.min(), Some(0));
}

#[test]
fn a_press_in_the_search_puts_the_caret_there_and_a_drag_selects() {
    let mut c = own(1280, many());
    c.event(Event::Text("Aktywność druga".into()), 0);
    let at = |c: &ChatScene, byte: usize| {
        let l = c.picker_layout();
        let p = c.activity.picker.as_deref().unwrap();
        let line = p.line(l.search.unwrap(), l.small);
        let x = line.start + line.face.caret_x(&line.words, byte) as i32;
        (x, line.y + 8)
    };
    let picked = |c: &ChatScene| {
        let p = c.activity.picker.as_deref().unwrap();
        (p.query.selection(), p.query.caret)
    };
    let (x, y) = at(&c, "Akt".len());
    c.event(Event::Move(x, y), 1000);
    c.event(Event::Down, 1000);
    assert_eq!(picked(&c), (3..3, 3));
    // Held on past the end it takes the rest, wherever it is let go.
    c.event(Event::Move(x + 2000, y + 300), 1100);
    c.event(Event::Up, 1100);
    let all = "Aktywność druga".len();
    assert_eq!(picked(&c), (3..all, all));
    assert!(c.activity.picker.is_some());
    // Twice is a word.
    let (x, y) = at(&c, all - 2);
    c.event(Event::Move(x, y), 3000);
    for now in [3000, 3100] {
        c.event(Event::Down, now);
        c.event(Event::Up, now);
    }
    assert_eq!(picked(&c), ("Aktywność ".len()..all, all));
}

#[test]
fn an_empty_list_leads_to_the_owner_and_the_owner_to_the_panel() {
    let mut none = library(None);
    none.activities.clear();
    for w in [1280, 320] {
        let mut c = own(w, none.clone());
        shot(&c, &format!("picker-empty-{w}"));
        assert!(picker_target(&c, Target::Cockpit).is_none());
        let write = picker_target(&c, Target::Write).unwrap();
        click(&mut c, write);
        assert!(c.activity.picker.is_none());
        let action = c.take_action();
        assert!(matches!(action, Some(Action::Social(SocialOp::Open(id))) if id == "owner"));
    }
    none.viewer_is_owner = true;
    let mut c = own(1280, none);
    assert!(picker_target(&c, Target::Write).is_none());
    let panel = picker_target(&c, Target::Cockpit).unwrap();
    click(&mut c, panel);
    assert!(matches!(c.take_action(), Some(Action::OpenWeb(path)) if path == COCKPIT));
}

#[test]
fn a_finger_has_larger_buttons_in_the_picker() {
    let tall = |c: &ChatScene, t| picker_target(c, t).unwrap().height;
    let mut c = own(1280, library(None));
    c.pointer_coarse(true);
    let down = View::Unlisted(PERSONAL.into(), 503, "Serwer nie odpowiada.");
    deliver(&mut c, down);
    assert_eq!(tall(&c, Target::Retry), 44);
    let mut none = library(None);
    none.activities.clear();
    let mut c = own(1280, none);
    let before = c.picker_layout().content.empty.unwrap();
    c.pointer_coarse(true);
    assert_eq!(tall(&c, Target::Write), 44);
    // The owner's row grows round it, and the list with the row.
    let now = c.picker_layout().content.empty.unwrap();
    let (row, write) = now.owner.unwrap();
    assert_eq!((row.height, write.y - row.y), (60, 8));
    assert_eq!(now.rect.height, before.rect.height + 4);
    shot(&c, "picker-empty-touch");
}

#[test]
fn the_cards_scroll_bar_is_carried_and_turns_a_page() {
    let mut c = own(1280, many());
    let bar = |c: &ChatScene| c.picker_layout().bar.unwrap();
    let scroll = |c: &ChatScene| c.activity.picker.as_deref().unwrap().scroll;
    let start = bar(&c);
    let x = start.thumb.x + 4;
    let foot = start.track.y + start.track.height as i32;
    for e in [
        Event::Move(x, start.thumb.y + 5),
        Event::Down,
        Event::Move(x - 300, foot + 50),
    ] {
        c.event(e, 0);
    }
    // Carried to its end, wherever the pointer went beside it.
    assert_eq!(scroll(&c), start.most);
    c.event(Event::Up, 0);
    c.event(Event::Move(x, start.track.y + 2), 0);
    assert_eq!(scroll(&c), start.most);
    // A press over the thumb goes one page up and picks no card.
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    let page = scroll(&c);
    assert!(page > 0 && page < start.most);
    assert!(launched(&mut c).is_none());
    assert!(bar(&c).thumb.y < start.track.y + (start.track.height - start.thumb.height) as i32);
}

#[test]
fn on_a_phone_the_cross_stands_under_the_categories() {
    let mut c = scene(320);
    c.open_activities(VOICE.into(), "Głośny".into());
    c.take_action();
    deliver(&mut c, View::Catalogue(VOICE.into(), library(None)));
    let l = c.picker_layout();
    assert_eq!(l.close.y, l.nav.y + l.nav.height as i32 + 1 + 12);
    assert_eq!((l.close.width, l.close.height), (44, 44));
    let middle = (l.close.x + 22, l.close.y + 22);
    assert_eq!(l.hit(middle), Some(Target::Close));
    click(&mut c, l.close);
    assert!(c.activity.picker.is_none());
}
