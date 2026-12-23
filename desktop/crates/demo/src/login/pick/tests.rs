use super::super::tests::{click, signing_in, way};
use super::*;
use crate::editor::word_at;
use stellarr_ui::motion::Reduce;

const ORIGIN: &str = "https://czat.example.test";

/// The first page with an address typed in its field.
fn addressed(w: u32, origin: &str) -> Login {
    let mut login = Login::new(w, 800, String::new());
    login.event(Event::Text(origin.into()));
    login
}
/// The pointer goes to the left edge of the letter at byte `at` of `f`.
fn over(login: &mut Login, f: Field, at: usize) {
    let r = login.rect(Id::Field(f)).unwrap();
    let shown = login.shown_value(f);
    let input = login.input(f, &shown, "");
    let inner = input.inner(r);
    let past = input.script.caret_x(&shown.0, login.shown_at(f, at)) as i32;
    let x = inner.x - input.shift(inner.width) + past;
    login.event(Event::Move(x, inner.y + 4));
}
/// Presses, soon after the press before.
fn press(login: &mut Login) {
    down(login);
    login.event(Event::Up);
}
fn down(login: &mut Login) {
    login.began = Instant::now();
    login.event(Event::Down);
}
fn picked(login: &Login, f: Field) -> &str {
    let d = login.draft(f);
    &d.body[d.selection()]
}
/// What a copy or a cut takes away.
fn taken(login: &mut Login, key: Key) -> Option<String> {
    match login.event(Event::Key(key))? {
        LoginAction::Clip(text) => Some(text.reveal().to_owned()),
        _ => panic!("not a copy"),
    }
}

#[test]
fn a_drag_selects_both_ways_and_typing_takes_its_place() {
    let f = Field::Origin;
    let mut login = addressed(1280, ORIGIN);
    over(&mut login, f, 8);
    login.event(Event::Down);
    over(&mut login, f, 12);
    assert_eq!(picked(&login, f), "czat");
    over(&mut login, f, 3);
    assert_eq!(picked(&login, f), "ps://");
    // Over a button the drag is still the field's, and presses nothing.
    let r = login.rect(Id::Submit).unwrap();
    login.event(Event::Move(r.x + 4, r.y + 4));
    assert_eq!(login.cursor(), Cursor::Text);
    assert!(login.event(Event::Up).is_none() && !login.busy);
    assert_eq!(login.cursor(), Cursor::Pointer);
    // Let go, the pointer selects nothing more.
    let before = login.draft(f).selection();
    over(&mut login, f, 20);
    assert_eq!(login.draft(f).selection(), before);
    over(&mut login, f, 12);
    login.event(Event::Down);
    over(&mut login, f, 8);
    login.event(Event::Up);
    login.event(Event::Text("rozmowy".into()));
    assert_eq!(login.value(f), "https://rozmowy.example.test");
}

#[test]
fn a_second_press_takes_a_word_and_a_third_the_field() {
    let f = Field::Origin;
    let mut login = addressed(1280, ORIGIN);
    // On the right half of the last letter of "czat".
    over(&mut login, f, 12);
    let (x, y) = login.pointer;
    login.event(Event::Move(x - 1, y));
    press(&mut login);
    assert_eq!(picked(&login, f), "");
    down(&mut login);
    assert_eq!(picked(&login, f), "czat");
    // Held, it goes on by words, and never lets go of the first.
    over(&mut login, f, 15);
    assert_eq!(picked(&login, f), "czat.example");
    over(&mut login, f, 2);
    assert_eq!(picked(&login, f), "https://czat");
    login.event(Event::Up);
    login.event(Event::Move(x - 1, y));
    press(&mut login);
    assert_eq!(picked(&login, f), ORIGIN);
    // Later, or elsewhere, a press is the first again.
    login.began -= Duration::from_millis(502);
    login.event(Event::Down);
    login.event(Event::Up);
    assert_eq!(picked(&login, f), "");
    over(&mut login, f, 20);
    press(&mut login);
    assert_eq!(picked(&login, f), "");
}

#[test]
fn a_press_with_shift_goes_on_from_the_caret_or_what_is_selected() {
    let f = Field::Origin;
    let mut login = addressed(1280, ORIGIN);
    let to = |login: &mut Login, at, shift| {
        over(login, f, at);
        login.hold_shift(shift);
        press(login);
        picked(login, f).to_owned()
    };
    assert_eq!(to(&mut login, 8, false), "");
    assert_eq!(to(&mut login, 12, true), "czat");
    assert_eq!(to(&mut login, 20, true), "czat.example");
    // Past where it began it goes the other way.
    assert_eq!(to(&mut login, 3, true), "ps://");
    // A word taken whole stays whole.
    to(&mut login, 14, false);
    press(&mut login);
    assert_eq!(picked(&login, f), "example");
    assert_eq!(to(&mut login, 9, true), "czat.example");
    // In a field that had no keyboard there is nothing to go on from.
    login.focus.focused = None;
    assert_eq!(to(&mut login, 12, true), "");
    // Dots go letter by letter, and tell nothing of what they stand for.
    let mut login = Login::new(1280, 800, "https://example.test".into());
    let f = Field::Password;
    click(&mut login, Id::Field(f));
    login.event(Event::Text("żółty kotek".into()));
    over(&mut login, f, "żółty".len());
    login.hold_shift(true);
    press(&mut login);
    assert_eq!(picked(&login, f), " kotek");
    assert_eq!(taken(&mut login, Key::Copy), None);
}

#[test]
fn words_part_as_in_chrome() {
    let at = |text: &'static str, at| &text[word_at(text, at)];
    assert_eq!(at("192.168.1.5:3000", 4), "192.168.1.5");
    assert_eq!(at("192.168.1.5:3000", 12), "3000");
    assert_eq!(at("192.168.1.5:3000", 11), ":");
    assert_eq!(at("ada.nowak@example.test", 0), "ada");
    // Past the end, the last one.
    assert_eq!(at("Ada Żółć", "Ada Żółć".len()), "Żółć");
    assert_eq!(at("", 0), "");
}

#[test]
fn shift_selects_and_what_is_selected_is_copied_cut_and_replaced() {
    let f = Field::Identifier;
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.event(Event::Text("ada@example.test".into()));
    login.event(Event::Extend(Key::Left));
    login.event(Event::Extend(Key::Left));
    assert_eq!(taken(&mut login, Key::Copy).as_deref(), Some("st"));
    assert_eq!(login.value(f), "ada@example.test");
    assert_eq!(taken(&mut login, Key::Cut).as_deref(), Some("st"));
    assert_eq!(login.value(f), "ada@example.te");
    // With nothing selected there is nothing to copy.
    assert_eq!(taken(&mut login, Key::Copy), None);
    login.event(Event::Extend(Key::Home));
    assert_eq!(picked(&login, f), "ada@example.te");
    // Shift and Enter write no line here.
    login.event(Event::Text("\n".into()));
    assert_eq!(picked(&login, f), "ada@example.te");
    login.event(Event::Text("ola".into()));
    assert_eq!(login.value(f), "ola");
    login.event(Event::Key(Key::SelectAll));
    login.event(Event::Key(Key::Backspace));
    assert_eq!(login.value(f), "");
}

#[test]
fn a_secret_is_selected_and_replaced_but_never_copied() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    let f = Field::Password;
    click(&mut login, Id::Field(f));
    login.event(Event::Text("żółty kotek".into()));
    let kept = |login: &mut Login, f| {
        assert!(!picked(login, f).is_empty());
        for key in [Key::Copy, Key::Cut] {
            assert_eq!(taken(login, key), None);
        }
        assert!(!picked(login, f).is_empty());
    };
    // Its dots do not tell where a word ends.
    over(&mut login, f, 2);
    press(&mut login);
    press(&mut login);
    assert_eq!(picked(&login, f), "żółty kotek");
    kept(&mut login, f);
    login.event(Event::Key(Key::End));
    login.event(Event::Extend(Key::Far(Far::WordLeft)));
    assert_eq!(picked(&login, f), "żółty kotek");
    // Shown it does, and is a secret all the same.
    login.shown = true;
    login.event(Event::Key(Key::End));
    login.event(Event::Extend(Key::Far(Far::WordLeft)));
    assert_eq!(picked(&login, f), "kotek");
    let word = "żółty ".len();
    over(&mut login, f, word);
    press(&mut login);
    press(&mut login);
    assert_eq!(picked(&login, f), "kotek");
    kept(&mut login, f);
    login.event(Event::Text("pies".into()));
    assert_eq!(login.value(f), "żółty pies");
    // A recovery code, which shows as it is typed.
    let mut login = signing_in(1280, 800);
    login.challenge(vec![way(WayKind::Recovery, "")]);
    click(&mut login, Id::Field(Field::Code));
    login.event(Event::Text("abcd-1234".into()));
    login.event(Event::Key(Key::SelectAll));
    kept(&mut login, Field::Code);
}

#[test]
fn the_cells_are_replaced_and_their_caret_stays_at_the_end() {
    let f = Field::Code;
    let mut login = signing_in(1280, 800);
    login.challenge(vec![way(WayKind::App, "Telefon")]);
    click(&mut login, Id::Field(f));
    login.event(Event::Text("12".into()));
    login.event(Event::Key(Key::Home));
    login.event(Event::Text("3".into()));
    assert_eq!(login.value(f), "123");
    login.event(Event::Extend(Key::Left));
    login.event(Event::Text("9".into()));
    assert_eq!(login.value(f), "129");
    login.event(Event::Key(Key::SelectAll));
    for key in [Key::Copy, Key::Cut] {
        assert_eq!(taken(&mut login, key), None);
    }
    // A pasted code takes the place of the wrong one, and is sent.
    assert!(matches!(
        login.event(Event::Text("482 913".into())),
        Some(LoginAction::Verify(0, code)) if code == "482913"
    ));
}

#[test]
fn a_long_value_stays_under_the_press_and_a_drag_scrolls_it() {
    let f = Field::Origin;
    let mut login = addressed(420, &format!("https://{}.test", "bardzo-".repeat(12)));
    let end = login.value(f).len();
    let slid = login.slid;
    assert!(slid > 0);
    over(&mut login, f, end - 9);
    login.event(Event::Down);
    assert_eq!((login.draft(f).caret, login.slid), (end - 9, slid));
    // Past the edge each move takes in some more.
    let r = login.rect(Id::Field(f)).unwrap();
    let mut before = end - 9;
    while before > 0 {
        login.event(Event::Move(r.x - 20, r.y + 9));
        assert!(login.draft(f).caret < before);
        before = login.draft(f).caret;
    }
    assert_eq!((picked(&login, f).len(), login.slid), (end - 9, 0));
    login.event(Event::Up);
    // Without the keyboard a field shows its start, which a press is on.
    login.event(Event::Key(Key::End));
    assert_eq!(login.slid, slid);
    login.focus.focused = None;
    over(&mut login, f, 5);
    press(&mut login);
    assert_eq!((login.draft(f).caret, login.slid), (5, 0));
}

#[test]
fn a_press_held_past_the_end_scrolls_and_selects_on() {
    let f = Field::Origin;
    let mut login = addressed(420, &format!("https://{}.test", "bardzo-".repeat(12)));
    let (end, most) = (login.value(f).len(), login.slid);
    let hold = |login: &mut Login| {
        let mut frames = 0;
        while login.drag_on() {
            login.began -= Duration::from_millis(50);
            frames += 1;
            assert!(frames < 1000);
        }
        frames
    };
    over(&mut login, f, end - 9);
    login.event(Event::Down);
    assert_eq!(hold(&mut login), 0);
    let r = login.rect(Id::Field(f)).unwrap();
    login.event(Event::Move(r.x, r.y + 9));
    assert!(login.slid > 0);
    assert!(hold(&mut login) > 5);
    assert_eq!((picked(&login, f).len(), login.slid), (end - 9, 0));
    // The other way it takes in the rest.
    login.event(Event::Move(r.x + r.width as i32, r.y + 9));
    assert!(hold(&mut login) > 5);
    assert_eq!((picked(&login, f).len(), login.slid), (9, most));
    // Let go, it rests.
    login.event(Event::Move(r.x, r.y + 9));
    login.event(Event::Up);
    assert_eq!(hold(&mut login), 0);
}

#[test]
fn a_copied_suggestion_goes_on_following_the_name() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.go(Page::Register);
    click(&mut login, Id::Field(Field::Display));
    login.event(Event::Text("Ada".into()));
    click(&mut login, Id::Field(Field::Username));
    login.event(Event::Key(Key::SelectAll));
    assert_eq!(taken(&mut login, Key::Copy).as_deref(), Some("ada"));
    click(&mut login, Id::Field(Field::Display));
    login.event(Event::Key(Key::End));
    login.event(Event::Text("m".into()));
    assert_eq!(login.value(Field::Username), "adam");
}

#[test]
fn tab_selects_the_field_it_comes_to() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.event(Event::Text("ada".into()));
    login.event(Event::Tab { reverse: false });
    login.event(Event::Tab { reverse: true });
    login.event(Event::Text("ola".into()));
    assert_eq!(login.value(Field::Identifier), "ola");
}

#[test]
fn the_caret_rests_after_ten_seconds_and_goes_while_something_is_selected() {
    let mut login = Login::new(1280, 800, "https://example.test".into());
    login.event(Event::Text("ada".into()));
    let mut s = Surface::new(1280, 800);
    let mut frame = |login: &Login, at| {
        s.frame(at, Reduce::Off);
        login.draw(&mut s, &DeviceTheme::default());
        s.next_frame()
    };
    frame(&login, 1000);
    assert!(frame(&login, 10_900).is_some());
    assert_eq!(frame(&login, 11_000), None);
    login.event(Event::Key(Key::SelectAll));
    assert_eq!(frame(&login, 12_000), None);
    login.event(Event::Key(Key::End));
    assert!(frame(&login, 13_000).is_some());
}
