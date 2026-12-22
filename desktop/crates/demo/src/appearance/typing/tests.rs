//! With a letter as the push-to-talk key, `typing` is what keeps it a letter.
use super::super::tests::{open, scene};
use super::*;
use crate::appearance::{looks, voice};

/// Brings a control of the pane into view and presses it.
fn press(c: &mut ChatScene, target: Target) -> Rect {
    let l = c.settings_layout();
    let item = l.items.iter().find(|i| i.target == target);
    c.appearance.scroll = l.bring(item.expect("on the pane").rect);
    let l = c.settings_layout();
    let r = l.items.iter().find(|i| i.target == target).unwrap().rect;
    let middle = Event::Move(r.x + r.width as i32 / 2, r.y + r.height as i32 / 2);
    for e in [middle, Event::Down, Event::Up] {
        c.event(e, 0);
    }
    r
}
fn compose(c: &mut ChatScene, words: &str) {
    c.event(Event::Preedit(words.into()), 0);
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
/// It takes typing, and an input method's window goes to `r`.
fn writes_in(c: &ChatScene, r: Rect) {
    let (x, y) = c.ime_position().expect("a place for its window");
    assert!(r.contains(x, y), "{x}, {y} is not in {r:?}");
    assert!(c.typing());
}
/// Nothing takes typing, so a letter may be the key that talks.
fn talks(c: &ChatScene) {
    assert!(c.ime_position().is_none() && !c.typing());
}

#[test]
fn a_letter_talks_until_a_field_of_the_profile_is_written_in() {
    let mut c = scene(1280, 800);
    open(&mut c, Some(Page::Account));
    talks(&c);
    let r = press(&mut c, Target::Field(0));
    writes_in(&c, r);
    key(&mut c, Key::End);
    c.event(Event::Text("v".into()), 0);
    let name = |c: &ChatScene| c.appearance.profile.fields[0].body.clone();
    assert_eq!(name(&c), "Piotrv");
    // The window moves along with what is composed. That is not in the name
    // yet, and the keys are the method's.
    let (before, _) = c.ime_position().unwrap();
    compose(&mut c, "にほ");
    assert!(c.ime_position().unwrap().0 > before);
    key(&mut c, Key::Backspace);
    key(&mut c, Key::Escape);
    assert_eq!(name(&c), "Piotrv");
    compose(&mut c, "");
    c.event(Event::Text("日本".into()), 0);
    assert_eq!(name(&c), "Piotrv日本");

    let r = press(&mut c, Target::Field(2));
    writes_in(&c, r);
    // The bio shows as the card will, and then has its field again.
    press(&mut c, Target::Format(4));
    talks(&c);
    press(&mut c, Target::Format(4));
    // The emoji are searched as they are typed.
    press(&mut c, Target::Format(3));
    assert!(c.appearance.profile.emoji && c.typing());
    assert!(c.ime_position().is_some());
}

#[test]
fn the_themes_fields_and_dialogs_take_letters() {
    use looks::Knob;
    let mut c = scene(1280, 800);
    c.receive_theme(Some(Theme {
        own: true,
        custom: Some(Custom::fork(3).into()),
        ..Default::default()
    }));
    c.looks_action(Knob::Board);
    talks(&c);
    for knob in [Knob::Name, Knob::Code(2)] {
        let r = press(&mut c, Target::Looks(knob));
        writes_in(&c, r);
        compose(&mut c, "に");
        c.draw(&mut Surface::recorder(1280, 800));
        compose(&mut c, "");
    }
    press(&mut c, Target::Looks(Knob::Density(false)));
    talks(&c);

    // The colour card's code is six letters and digits, not words.
    c.looks_action(Knob::Chip(2));
    talks(&c);
    c.event(Event::Tab { reverse: true }, 0);
    assert!(c.typing() && c.ime_position().is_none());
    key(&mut c, Key::Escape);

    c.looks_action(Knob::Css);
    let window = Rect::new(0, 0, 1280, 800);
    writes_in(&c, window);
    let before = c.ime_position();
    compose(&mut c, "にほ");
    assert_ne!(c.ime_position(), before);
    c.draw(&mut Surface::recorder(1280, 800));
    compose(&mut c, "");
    assert_eq!(c.ime_position(), before);
    c.event(Event::Tab { reverse: false }, 0);
    talks(&c);
    key(&mut c, Key::Escape);

    // The file comes first in the dialog, then the address.
    c.looks_action(Knob::Bring);
    talks(&c);
    for _ in 0..8 {
        if !c.typing() {
            c.event(Event::Tab { reverse: false }, 0);
        }
    }
    writes_in(&c, window);
    compose(&mut c, "にほ");
    c.draw(&mut Surface::recorder(1280, 800));
}

#[test]
fn sliders_and_lists_keep_their_keys() {
    use voice::Knob;
    let mut c = scene(1280, 800);
    open(&mut c, Some(Page::Voice));
    let mut on = |knob| {
        c.appearance.focus = Some(Target::Voice(knob));
        assert!(c.ime_position().is_none());
        c.typing()
    };
    assert!(on(Knob::Quality) && on(Knob::JoinSound));
    assert!(!on(Knob::Talk(true)) && !on(Knob::Defaults));
}

#[test]
fn words_of_the_profile_are_picked_with_the_pointer() {
    let mut c = scene(1280, 800);
    open(&mut c, Some(Page::Account));
    let r = press(&mut c, Target::Field(0));
    let y = r.y + r.height as i32 / 2;
    c.event(Event::Move(r.x + 2, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(r.x + r.width as i32 - 2, y), 0);
    c.event(Event::Up, 0);
    // Let go, it is held no more.
    c.event(Event::Move(r.x + 2, y), 0);
    key(&mut c, Key::Copy);
    assert_eq!(c.take_action(), Some(Action::Copy("Piotr".into())));
}

#[test]
fn a_second_press_takes_a_word_in_every_field() {
    use looks::Knob;
    /// Writes in the field with the keyboard, and copies what two presses on
    /// its last letter take.
    fn last(c: &mut ChatScene, words: &str) -> Option<Action> {
        key(c, Key::SelectAll);
        c.event(Event::Text(words.into()), 0);
        let (x, y) = c.ime_position().expect("the caret");
        c.event(Event::Move(x - 3, y - 6), 0);
        for e in [Event::Down, Event::Up, Event::Down, Event::Up] {
            c.event(e, 0);
        }
        key(c, Key::Copy);
        c.take_action()
    }
    let copied = |text: &str| Some(Action::Copy(text.into()));
    let mut c = scene(1280, 800);
    open(&mut c, Some(Page::Account));
    press(&mut c, Target::Field(0));
    assert_eq!(last(&mut c, "Piotr Nowak"), copied("Nowak"));

    let mut c = scene(1280, 800);
    c.receive_theme(Some(Theme {
        own: true,
        custom: Some(Custom::fork(3).into()),
        ..Default::default()
    }));
    c.looks_action(Knob::Board);
    press(&mut c, Target::Looks(Knob::Name));
    assert_eq!(last(&mut c, "Zimowa noc"), copied("noc"));
    c.looks_action(Knob::Css);
    assert_eq!(last(&mut c, ":root {\n  --accent"), copied("accent"));
}
