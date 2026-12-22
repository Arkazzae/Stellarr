//! Code in the box of a channel and of a thread.
use super::tests::{channel, press, rect, tap, thread};
use crate::code::languages::Language;
use crate::*;
use Control::*;

fn write(c: &mut ChatScene, text: &str) {
    c.event(Event::Text(text.into()), 0);
}
fn key(c: &mut ChatScene, key: Key) {
    c.event(Event::Key(key), 0);
}
/// One letter after another, as a list is typed at.
fn spell(c: &mut ChatScene, word: &str) {
    for letter in word.chars() {
        write(c, &letter.to_string())
    }
}
fn tab(c: &mut ChatScene, reverse: bool) {
    c.event(Event::Tab { reverse }, 0);
}

#[test]
fn a_picked_language_goes_with_the_code_and_hands_it_the_keys() {
    let mut c = channel(1280, 800);
    write(&mut c, "print");
    tap(&mut c, CodeMode);
    assert_eq!(c.focus.focused, Some(Input), "one goes on writing");
    tap(&mut c, Control::Language);
    assert!(c.code_list_card().is_some());
    c.draw(&mut Surface::recorder(1280, 800));
    // Escape leaves the keyboard on the button, which opens it again.
    key(&mut c, Key::Escape);
    assert!(c.code_list_card().is_none());
    assert_eq!(c.focus.focused, Some(Control::Language));
    key(&mut c, Key::Down);
    spell(&mut c, "py");
    key(&mut c, Key::Enter);
    assert!(c.code_list_card().is_none());
    assert_eq!(c.room().draft.code.language, Some(Language::Python));
    // What is typed next is code and not the first letter of another one.
    assert_eq!(c.focus.focused, Some(Input));
    write(&mut c, "()");
    key(&mut c, Key::Submit);
    assert_eq!(
        c.take_action(),
        Some(Action::Send(0, "```python\nprint()\n```".into()))
    );
    // The next code is in the same language.
    c.finish_send(0, None);
    assert!(!c.room().draft.is_code());
    assert_eq!(c.room().draft.code.language, Some(Language::Python));
}

#[test]
fn code_left_to_itself_goes_as_what_it_looks_like() {
    let mut c = channel(1280, 800);
    tap(&mut c, CodeMode);
    write(&mut c, "{\"a\": [1, 2]}");
    key(&mut c, Key::Submit);
    assert_eq!(
        c.take_action(),
        Some(Action::Send(0, "```json\n{\"a\": [1, 2]}\n```".into()))
    );
}

/// `automaticCode`: more words than a message takes are code, with no way
/// back but fewer of them.
#[test]
fn more_words_than_a_message_takes_are_code() {
    let mut c = channel(1280, 800);
    write(&mut c, &"słowo ".repeat(4_000));
    assert!(c.room().draft.is_code());
    assert!(rect(&c, Control::Language).is_some());
    assert!(rect(&c, CodeOff).is_none());
    key(&mut c, Key::Submit);
    let Some(Action::Send(0, sent)) = c.take_action() else {
        panic!("nothing was sent")
    };
    assert!(sent.starts_with("```plaintext\nsłowo "));
    c.finish_send(0, Some("offline"));
    key(&mut c, Key::SelectAll);
    write(&mut c, "słowo");
    assert!(!c.room().draft.is_code());
    assert!(rect(&c, Control::Language).is_none() && rect(&c, Format).is_some());
    // Words that stand in a block of their own already are left alone.
    key(&mut c, Key::SelectAll);
    write(&mut c, &format!("```\n{}\n```", "słowo ".repeat(4_000)));
    assert!(!c.room().draft.is_code());
}

#[test]
fn the_head_comes_before_the_code_and_its_cross_ends_it() {
    for mut c in [channel(1280, 800), channel(390, 844)] {
        c.activate(CodeMode);
        c.focus.focused = Some(Input);
        write(&mut c, "a");
        key(&mut c, Key::Escape);
        tab(&mut c, true);
        assert_eq!(c.focus.focused, Some(CodeOff));
        tab(&mut c, true);
        assert_eq!(c.focus.focused, Some(Control::Language));
        tab(&mut c, false);
        key(&mut c, Key::Enter);
        assert!(!c.room().draft.is_code());
        assert_eq!(c.room().draft.body, "a");
        assert_eq!(c.focus.focused, Some(Input));
    }
}

/// A line of code never breaks: the field moves aside under the caret, and
/// grows by the bar that says so.
#[test]
fn a_long_line_of_code_is_scrolled_aside() {
    let mut c = channel(1280, 800);
    tap(&mut c, CodeMode);
    write(&mut c, "x");
    let (one, start) = (c.geometry.text, c.ime_position().unwrap().0);
    write(&mut c, &"x".repeat(400));
    let field = c.geometry.text;
    assert_eq!((field.x, field.width), (one.x, one.width));
    assert!(field.height > one.height && field.height < 2 * one.height);
    let caret = |c: &ChatScene| c.ime_position().unwrap().0;
    assert!((field.x..field.x + field.width as i32).contains(&caret(&c)));
    assert!(caret(&c) > start);
    let middle = (
        field.x + field.width as i32 / 2,
        field.y + field.height as i32 / 2,
    );
    c.event(Event::Move(middle.0, middle.1), 0);
    key(&mut c, Key::Home);
    let home = caret(&c);
    assert!(home < start);
    c.event(Event::Aside(40), 0);
    assert_eq!(caret(&c), home - 40, "the wheel leaves the caret behind");
    c.draw(&mut Surface::recorder(1280, 800));
}

#[test]
fn a_thread_writes_code_as_its_channel_does() {
    let mut c = thread(1280, 800);
    let laid = c.thread_box(c.thread_rect());
    let code = laid.slots.iter().find(|slot| slot.0 == CodeMode).unwrap();
    press(&mut c, code.1);
    write(&mut c, "fn a() {");
    key(&mut c, Key::Enter);
    tab(&mut c, false);
    write(&mut c, "b()\t// c");
    assert!(c.take_action().is_none());
    let (picker, _) = c.code_buttons().unwrap();
    press(&mut c, picker);
    spell(&mut c, "rust");
    key(&mut c, Key::Enter);
    c.draw(&mut Surface::recorder(1280, 800));
    key(&mut c, Key::Submit);
    assert_eq!(
        c.take_action(),
        Some(Action::Reply(
            0,
            "0".into(),
            "```rust\nfn a() {\n  b()\t// c\n```".into()
        ))
    );
    c.finish_send(0, Some("offline"));
    // The × leaves the words, and the channel's box was never code.
    let (_, close) = c.code_buttons().unwrap();
    press(&mut c, close.unwrap());
    let draft = c.thread_draft().unwrap();
    assert!(!draft.is_code() && draft.body.starts_with("fn a()"));
    assert!(!c.room().draft.is_code());
}

/// The plus over code adds a file; a slash there is only a slash.
#[test]
fn code_takes_files_and_no_commands() {
    let mut c = channel(1280, 800);
    tap(&mut c, CodeMode);
    write(&mut c, "/");
    assert!(!c.suggesting());
    tap(&mut c, Attach);
    assert!(!c.plus_open());
    assert_eq!(c.take_action(), Some(Action::Browse));
    let mut c = thread(1280, 800);
    c.toggle_code();
    let laid = c.thread_box(c.thread_rect());
    let plus = laid.slots.iter().find(|slot| slot.0 == Attach).unwrap();
    press(&mut c, plus.1);
    assert!(!c.plus_open());
    assert_eq!(c.take_action(), Some(Action::Browse));
}
