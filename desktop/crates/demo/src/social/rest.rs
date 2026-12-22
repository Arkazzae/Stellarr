//! Where the keyboard is once a room opens. As on the web, that is what was
//! pressed, or nothing, and never the field: a letter typed then is no text,
//! so a talk key of a single letter talks.
use super::composer::{dm_plain, dm_press};
use super::tests::{chat, page, state};
use super::*;
use crate::shell::Call;
use stellarr_client::social::Encryption;

fn scene(w: u32) -> ChatScene {
    let names = vec!["ogólny".into(), "podróże".into()];
    let mut c = ChatScene::connected(w, 800, "Klub".into(), "Ada".into(), names);
    c.me_id("ada".into());
    c.voice = Some(stellarr_client::voice::fixture());
    c
}
fn press(c: &mut ChatScene, wanted: Control) {
    let list = c.controls();
    let (_, r) = list.iter().find(|(b, _)| *b == wanted).expect("on screen");
    for e in [Event::Move(r.x + 20, r.y + 8), Event::Down, Event::Up] {
        c.event(e, 0);
    }
}
/// Nothing is written by a letter, and a talk key has it.
#[track_caller]
fn at_rest(c: &mut ChatScene) {
    assert!(!c.typing(), "{:?}", c.focus.focused);
    for e in [Event::Text("v".into()), Event::Preedit("v".into())] {
        c.event(e, 0);
    }
    let private = &c.social.field.body;
    assert!(c.room().draft.body.is_empty() && private.is_empty());
    assert!(c.preedit.is_empty());
}
/// A press in the field is what gives it the keyboard.
#[track_caller]
fn takes_a_press(c: &mut ChatScene) {
    press(c, Control::Input);
    assert!(c.typing());
    c.event(Event::Text("Hej".into()), 0);
    assert_eq!(c.room().draft.body, "Hej");
}

#[test]
fn a_channel_opens_without_its_caret() {
    for w in [1280, 700] {
        let mut c = scene(w);
        at_rest(&mut c);
        takes_a_press(&mut c);
        if w < 768 {
            press(&mut c, Control::Menu)
        }
        press(&mut c, Control::Channel(1));
        assert_eq!(c.active, 1);
        // The pressed row keeps it, unless its drawer took the row along.
        let row = (w >= 768).then_some(Control::Channel(1));
        assert_eq!(c.focus.focused, row, "{w}");
        assert!(!c.block_talk());
        at_rest(&mut c);
        takes_a_press(&mut c);
        // Led there by a notification or a found message, it has nowhere to be.
        c.go_to_channel(0);
        assert_eq!((c.active, c.focus.focused), (0, None));
        assert!(!c.typing());
        // Nor does the channel on screen lose its field to one.
        c.focus.focused = Some(Control::Input);
        c.go_to_channel(0);
        assert!(c.typing());
    }
}

#[test]
fn a_reply_still_gives_the_field_its_caret() {
    let mut c = ChatScene::new(1280, 800, 12);
    assert!(!c.typing());
    // The arrow for the last message is the field's own key.
    let edits = |c: &ChatScene| c.room().messages.iter().any(|m| m.edit.is_some());
    c.event(Event::Key(Key::Up), 0);
    assert!(!edits(&c));
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.typing());
    c.activate(Control::Reply(3));
    assert!(c.typing());
}

#[test]
fn the_way_back_from_settings_and_friends_ends_on_what_was_pressed() {
    let mut c = scene(1280);
    press(&mut c, Control::Admin);
    assert!(c.appearance.open);
    c.close_settings();
    assert_eq!(c.focus.focused, Some(Control::Admin));
    at_rest(&mut c);
    c.servers(vec!["Klub".into()], 0);
    press(&mut c, Control::Social);
    assert!(c.social.open);
    at_rest(&mut c);
    c.social_result(View::List(state()));
    dm_press(&mut c, Button::Server(0));
    assert!(!c.social.open);
    assert_eq!(c.focus.focused, Some(Control::Server(0)));
    at_rest(&mut c);
    takes_a_press(&mut c);
}

#[test]
fn a_calls_room_and_its_buttons_leave_the_field_alone() {
    let mut c = scene(1280);
    press(&mut c, Control::Voice(0));
    assert!(c.stage_shown());
    press(&mut c, Control::Channel(0));
    assert!(!c.stage_shown());
    assert_eq!(c.focus.focused, Some(Control::Channel(0)));
    at_rest(&mut c);
    for button in [Call::Mic, Call::Sound].map(Control::Call) {
        c.focus.focused = Some(button);
        c.call_press(button);
        assert_eq!(c.focus.focused, Some(button));
        assert!(!c.typing());
    }
    // Nor does a shortcut take the caret from it.
    press(&mut c, Control::Input);
    c.event(Event::Key(Key::VoiceCommand(0)), 0);
    assert!(c.typing());
    // The button that hangs up goes with the call.
    c.focus.focused = Some(Control::Hangup);
    c.activate(Control::Hangup);
    assert_eq!(c.focus.focused, None);
}

#[test]
fn a_server_opens_with_the_keyboard_on_its_tile() {
    for (w, there) in [(1280, true), (700, false)] {
        let mut old = scene(w);
        old.focus.focused = Some(Control::Server(1));
        let mut c = scene(w);
        c.servers(vec!["Klub".into(), "Góry".into()], 1);
        c.keep_server_focus(&old);
        assert_eq!(c.focus.focused == Some(Control::Server(1)), there);
        at_rest(&mut c);
    }
}

#[test]
fn a_private_conversation_opens_without_its_caret() {
    let row = |id: &str| Button::Run(Op::Read(id.into(), None));
    let plain = |id: &str| {
        let mut open = state().conversations.remove(0);
        open.id = id.into();
        open.encryption = Some(Encryption {
            state: "off".into(),
            requested_by_id: None,
            enabled_at: None,
            current_epoch_id: None,
        });
        open
    };
    let lists = || State {
        conversations: vec![plain("dm"), plain("b")],
        ..state()
    };
    let mut c = chat();
    c.open_social();
    c.take_action();
    c.social_result(View::List(lists()));
    dm_press(&mut c, row("dm"));
    c.take_action();
    c.social_result(View::Conversation(lists(), "dm".into(), page(false)));
    assert!(!c.dm_pastes());
    at_rest(&mut c);
    // Enter sends nothing from there either, and files still drop in.
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.take_action(), None);
    c.event(Event::Drop("/tmp/plan.pdf".into()), 0);
    assert!(!c.social.files.is_empty() && !c.typing());
    dm_press(&mut c, Button::Input);
    c.event(Event::Text("Hej".into()), 0);
    assert_eq!(c.social.field.body, "Hej");
    // News of the open one leaves the caret; its row, pressed again, has it.
    c.social_result(View::Conversation(lists(), "dm".into(), page(false)));
    assert!(c.typing());
    dm_press(&mut c, row("dm"));
    assert!(!c.typing());
    // By keyboard, the row is still where it was pressed.
    c.event(Event::Tab { reverse: false }, 0);
    c.social.home.focus = Some(row("b"));
    c.event(Event::Key(Key::Enter), 0);
    c.take_action();
    c.social_result(View::Conversation(lists(), "b".into(), page(false)));
    assert!(c.social.home.focus == Some(row("b")) && !c.typing());
}

#[test]
fn a_press_beside_the_field_takes_its_caret_in_private_too() {
    let format = || Button::Write(Control::Format);
    let mut c = dm_plain(1280, 800);
    assert!(c.typing());
    dm_press(&mut c, format());
    assert!(c.social.format && !c.typing());
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.social.format && c.social.home.focus == Some(format()));
    // A style is for the words, so the caret is among them.
    dm_press(&mut c, format());
    dm_press(&mut c, Button::Write(Control::Style(Key::Bold)));
    assert!(c.typing());
    // The messages take it as any other place.
    let area = c.social_area();
    let place = Event::Move(area.x + 4, area.bottom - 4);
    for e in [place, Event::Down, Event::Up] {
        c.event(e, 0);
    }
    assert!(!c.typing());
}
