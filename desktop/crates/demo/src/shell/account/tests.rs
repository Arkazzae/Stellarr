use super::*;
use crate::editor::Clicks;
use stellarr_client::Member;

fn me(presence: &str, status: &str) -> Member {
    Member {
        id: "ja".into(),
        display_name: "Ja".into(),
        presence: presence.into(),
        custom_status: (!status.is_empty()).then(|| status.into()),
        ..Default::default()
    }
}
fn scene(w: u32, h: u32) -> ChatScene {
    let mut c = ChatScene::connected(w, h, "Klub".into(), "Ja".into(), vec!["ogólny".into()]);
    c.shell.me_id = "ja".into();
    c.roster_members(&[me("online", "")]);
    c
}
fn click(c: &mut ChatScene, r: Rect) {
    let (x, y) = (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for e in [Event::Move(x, y), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
fn row(c: &ChatScene, control: Control) -> Rect {
    let mut list = vec![];
    c.account_controls(&mut list);
    list.into_iter().find(|(k, _)| *k == control).unwrap().1
}
fn part(c: &ChatScene, part: Part) -> Rect {
    c.account_layout().unwrap().rect(part).unwrap()
}
fn press(c: &mut ChatScene, p: Part) {
    let r = part(c, p);
    click(c, r)
}
fn text(c: &mut ChatScene, t: &str) {
    c.event(Event::Text(t.into()), 0);
}
fn key(c: &mut ChatScene, k: Key) {
    c.event(Event::Key(k), 0);
}
/// The scene with the panel out, on either rail, beside the room or in its
/// drawer.
fn open(w: u32, h: u32, dm: bool) -> ChatScene {
    let mut c = scene(w, h);
    if dm {
        c.open_social();
        c.take_action();
        c.social_result(stellarr_client::social::View::List(Default::default()));
    }
    if w < 768 {
        if dm {
            c.dm_drawer(true);
        } else {
            c.activate(Control::Menu);
        }
    }
    let r = row(&c, Control::AccountMenu);
    click(&mut c, r);
    assert!(c.account_open(), "{w} {dm}");
    c
}
fn places() -> impl Iterator<Item = ChatScene> {
    [(1280, 800), (768, 600), (360, 640)]
        .into_iter()
        .flat_map(|(w, h)| [open(w, h, false), open(w, h, true)])
}

#[test]
fn the_row_says_who_you_are_and_how_others_see_you() {
    let mut c = scene(1280, 800);
    assert_eq!(c.account_words(), ("Ja", choice_label(0)));
    c.roster_members(&[me("offline", "")]);
    assert_eq!(c.account_words().1, choice_label(3));
    c.roster_members(&[me("dnd", "W pracy")]);
    assert_eq!(c.account_words().1, "W pracy");
    // In a call it says that nobody hears you, whatever the status is.
    c.voice = Some(stellarr_client::voice::fixture());
    let v = c.voice.as_mut().unwrap();
    (v.connected, v.muted) = (true, true);
    assert_eq!(c.account_state(), (web!("shell.micOff"), true));
    c.voice.as_mut().unwrap().muted = false;
    assert_eq!(c.account_state(), ("W pracy", false));
}

#[test]
fn a_status_is_written_saved_and_cleared_on_both_rails() {
    for mut c in places() {
        press(&mut c, Part::Field);
        text(&mut c, "W pracy");
        assert_eq!(c.shell.account.act(), Some(Act::Save));
        key(&mut c, Key::Enter);
        assert_eq!(
            c.take_action(),
            Some(Action::CustomStatus("W pracy".into()))
        );
        c.roster_members(&[me("online", "W pracy")]);
        // The tick stands where the cross will be: a second press of a
        // double click clears nothing.
        let l = c.account_layout().unwrap();
        let (act, at) = l.act.unwrap();
        assert_eq!(act, Act::Saved);
        click(&mut c, at);
        assert_eq!(c.take_action(), None);
        assert_eq!(c.account_deadline(), Some(SAVED_MS));
        assert!(c.account_tick(SAVED_MS));
        press(&mut c, Part::Act);
        assert_eq!(c.take_action(), Some(Action::CustomStatus(String::new())));
        c.roster_members(&[me("online", "")]);
        assert!(c.account_open() && c.shell.account.line().is_empty());
        assert_eq!(c.shell.account.act(), None);
        // Nothing went into the room's field or the conversation's.
        assert!(c.room().draft.body.is_empty());
    }
}

#[test]
fn an_unsaved_line_waits_until_the_status_changes_elsewhere() {
    let mut c = open(1280, 800, false);
    press(&mut c, Part::Field);
    text(&mut c, "Zaraz wr");
    key(&mut c, Key::Escape);
    assert!(!c.account_open());
    assert_eq!(c.focus.focused, Some(Control::AccountMenu));
    // The members come again with the same status.
    c.roster_members(&[me("idle", "")]);
    key(&mut c, Key::Enter);
    assert_eq!(c.shell.account.line(), "Zaraz wr");
    c.roster_members(&[me("idle", "🎧 Skupienie")]);
    let p = &c.shell.account;
    assert_eq!(p.emoji.as_deref(), Some("🎧"));
    assert_eq!((p.words.body.as_str(), p.dirty()), ("Skupienie", false));
}

#[test]
fn an_emoji_has_a_place_of_its_own() {
    let known = |code: &str| code == "kot";
    for (status, emoji, words) in [
        ("🎧 Skupienie", Some("🎧"), "Skupienie"),
        ("👨‍👩‍👧 z nami", Some("👨‍👩‍👧"), "z nami"),
        ("🇵🇱", Some("🇵🇱"), ""),
        (":kot: śpi", Some(":kot:"), "śpi"),
        (":pies: śpi", None, ":pies: śpi"),
        ("12:30 wracam", None, "12:30 wracam"),
        ("", None, ""),
    ] {
        assert_eq!(split(status, known), (emoji, words));
    }
    let mut c = open(1280, 800, false);
    press(&mut c, Part::Field);
    text(&mut c, "Skupienie");
    key(&mut c, Key::Home);
    text(&mut c, "🎧");
    assert_eq!(c.shell.account.emoji.as_deref(), Some("🎧"));
    assert_eq!(c.shell.account.words.caret, 0);
    assert_eq!(c.shell.account.line(), "🎧 Skupienie");
    // Backspace at the words' start takes it off.
    key(&mut c, Key::Backspace);
    assert_eq!(c.shell.account.line(), "Skupienie");
    // The grid puts one there, and the same one picked again comes off.
    for want in ["😀 Skupienie", "Skupienie"] {
        press(&mut c, Part::Emoji);
        assert!(matches!(c.take_action(), Some(Action::Social(_))));
        assert!(c.shell.account.picker.is_open());
        text(&mut c, "uśmiech");
        key(&mut c, Key::Enter);
        assert_eq!(c.shell.account.line(), want);
        assert!(!c.shell.account.picker.is_open() && c.account_open());
    }
}

#[test]
fn a_status_ends_where_the_server_stops_reading() {
    let mut c = open(1280, 800, false);
    press(&mut c, Part::Field);
    text(&mut c, &"ą".repeat(99));
    assert!(c.account_layout().unwrap().count.is_none());
    text(&mut c, "\nb");
    let count = c.account_layout().unwrap().count.unwrap().0;
    assert_eq!(count, "101/128");
    text(&mut c, &"ż".repeat(60));
    assert_eq!(units(&c.shell.account.line()), 128);
    // Two units that would be one too many, and an emoji put before a full
    // line takes its room from the end.
    key(&mut c, Key::Backspace);
    text(&mut c, "😀");
    assert_eq!(units(&c.shell.account.line()), 127);
    let line = join(Some("😀"), &c.shell.account.words.body);
    assert_eq!(units(&line), 128);
    c.draw(&mut Surface::recorder(1280, 800));
}

#[test]
fn an_availability_is_chosen_and_the_panel_stays() {
    for mut c in places() {
        for (i, value) in CHOICES.into_iter().enumerate() {
            press(&mut c, Part::Pick(i as u8));
            assert_eq!(c.take_action(), Some(Action::Presence(value)));
            assert!(c.account_open());
        }
        c.roster_members(&[me("dnd", "")]);
        let on: Vec<_> = c.account_spoken().unwrap().1;
        let on = on.iter().filter(|s| s.on == Some(true)).map(|s| s.part);
        assert_eq!(on.collect::<Vec<_>>(), [Part::Pick(2)]);
    }
}

/// The panel stays open for the choice, so the pointer goes on over it.
#[test]
fn the_row_under_the_pointer_is_lit_in_the_next_frame_before_and_after_a_choice() {
    let rows = [0, 1, 2, 3, 2, 1, 0].map(Part::Pick);
    for mut c in places() {
        let mut s = Surface::recorder(c.geometry.w, c.geometry.h);
        let mut see = |c: &ChatScene| {
            s.reset();
            c.draw(&mut s);
            s.commands().to_vec()
        };
        for (i, presence) in CHOICES.into_iter().enumerate() {
            for row in [Part::Out].into_iter().chain(rows) {
                let (r, was) = (part(&c, row), see(&c));
                let to = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
                let asked = c.event(to, 0);
                assert_eq!(c.shell.account.hover, Some(row));
                assert!(asked && see(&c) != was, "{presence}: {row:?}");
            }
            press(&mut c, Part::Pick(i as u8));
            assert_eq!(c.take_action(), Some(Action::Presence(presence)));
            // The server tells everyone, and you among them.
            c.roster_members(&[me(presence, "")]);
        }
    }
}

#[test]
fn the_keyboard_goes_from_the_row_through_the_panel_to_the_gear() {
    for dm in [false, true] {
        let mut c = open(1280, 800, dm);
        c.set_rail_focus(Some(Control::AccountMenu));
        let picks = (0..4).map(Part::Pick);
        let stops: Vec<_> = [Part::Emoji, Part::Field]
            .into_iter()
            .chain(picks)
            .chain([Part::Out])
            .collect();
        for reverse in [false, true] {
            for i in 0..stops.len() {
                c.event(Event::Tab { reverse }, 0);
                let i = if reverse { stops.len() - 1 - i } else { i };
                assert_eq!(c.shell.account.focus, Some(stops[i]));
            }
            c.event(Event::Tab { reverse }, 0);
            assert_eq!(c.shell.account.focus, None);
            let end = if reverse {
                Control::AccountMenu
            } else {
                Control::Admin
            };
            assert_eq!(c.shell_focus(), Some(end), "{dm}");
        }
        assert!(c.account_focus(Part::Pick(1)));
        text(&mut c, " ");
        assert_eq!(c.take_action(), Some(Action::Presence("idle")));
        assert!(c.account_focus(Part::Out));
        key(&mut c, Key::Enter);
        assert_eq!(c.take_action(), Some(Action::Logout));
        assert!(!c.account_open());
    }
}

#[test]
fn a_press_beside_the_panel_closes_it_and_still_lands() {
    for mut c in places() {
        let dm = c.social.open;
        let r = row(&c, Control::AccountMenu);
        click(&mut c, r);
        assert!(!c.account_open(), "the row closes it");
        click(&mut c, r);
        assert!(c.account_open());
        let gear = row(&c, Control::Admin);
        click(&mut c, gear);
        assert!(!c.account_open() && c.appearance.open);
        // From the messages rail the settings lie over it, and closing them
        // brings it back.
        assert_eq!(c.social.open, dm);
        let (w, h) = (c.geometry.w, c.geometry.h);
        c.draw(&mut Surface::recorder(w, h));
        key(&mut c, Key::Escape);
        assert!(!c.appearance.open && c.social.open == dm);
    }
}

#[test]
fn status_in_the_field_opens_the_panel_on_the_choice_in_force() {
    for w in [360, 1280] {
        let mut c = scene(w, 700);
        c.roster_members(&[me("idle", "")]);
        c.reveal_account();
        assert!(c.account_open(), "{w}");
        assert_eq!(c.shell.account.focus, Some(Part::Pick(1)));
        assert_eq!(c.shell.drawer, w == 360);
    }
}

#[test]
fn a_long_line_breaks_after_its_spaces_and_the_caret_follows() {
    let face = Face::new(13, 400);
    let words = "raz dwa trzy cztery";
    let width = face.width("raz dwa trzy");
    let lines = lines(words, face, width);
    assert_eq!(lines, [0..13, 13..19]);
    let w = Written {
        text: words.into(),
        lines,
        caret: 0,
        composing: 0..0,
        face,
        line: 18,
    };
    let area = Rect::new(10, 10, width, 36);
    // Past the end of the first line is before the space it breaks after.
    let pressed = |at| Clicks::default().press(&w.under(area, at)).1;
    assert_eq!(pressed((500, 12)), 12);
    assert_eq!(pressed((0, 500)), 13);
    assert_eq!((w.at(12), w.at(13)), (0, 1));
    // A word longer than the line breaks inside.
    let long = super::lines("abcdefgh", face, face.width("abcd"));
    assert!(long.len() >= 2 && long.last().unwrap().end == 8);
}

#[test]
fn the_panel_fits_every_window() {
    for (w, h) in [(320, 300), (360, 720), (420, 300), (768, 410), (1280, 800)] {
        for (dm, coarse) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut c = open(w, h, dm);
            c.pointer_coarse(coarse);
            c.roster_members(&[me("offline", &"słowo ".repeat(21))]);
            let l = c.account_layout().unwrap();
            let end = l.panel.x + l.panel.width as i32;
            assert!(l.panel.y >= 0 && end <= w as i32, "{w}x{h}");
            // Scrolled down, signing out is in reach.
            c.event(Event::Move(l.panel.x + 20, l.panel.y + 60), 0);
            c.event(Event::Scroll(600), 0);
            let l = c.account_layout().unwrap();
            assert_eq!(l.out.intersection(l.panel), Some(l.out));
            c.draw(&mut Surface::recorder(w, h));
            c.shell.account.scroll = 0;
            c.open_account_grid();
            let l = c.account_layout().unwrap();
            let grid = c.account_grid(&l).unwrap();
            let room = Rect::new(0, 0, w, h);
            assert_eq!(grid.intersection(room), Some(grid), "{w}x{h}");
            c.draw(&mut Surface::recorder(w, h));
        }
    }
}

#[test]
fn a_screen_reader_has_the_row_and_the_panel() {
    use crate::accessibility::{Snapshot, Target};
    for mut c in places() {
        c.roster_members(&[me("online", "W pracy")]);
        let tree = Snapshot::new(1., None, Some(&c));
        let handle = tree
            .items
            .iter()
            .find(|i| i.node.label() == Some("Ja") && i.node.is_expanded() == Some(true))
            .expect("the row");
        assert_eq!(handle.node.description(), Some("W pracy"));
        let parts = tree
            .items
            .iter()
            .filter(|i| matches!(i.target(), Target::Account(_)));
        assert_eq!(parts.count(), 8);
        let field = tree
            .items
            .iter()
            .find(|i| *i.target() == Target::Account(Part::Field))
            .unwrap();
        assert!(field.focus(None, Some(&mut c)));
        assert_eq!(c.shell.account.focus, Some(Part::Field));
    }
}
