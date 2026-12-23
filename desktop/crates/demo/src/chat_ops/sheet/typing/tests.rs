use super::super::tests::{ADMIN, act, click, opened};
use super::*;

/// The settings with the pointer `x` px into the field's words and `y` px
/// under the top of its box.
fn at(s: &mut ChatScene, field: &Hit, x: i32, y: i32) {
    let (words, _) = s.sheet_entry(field).expect("the field");
    let (r, _) = s.sheet_frame().rect(field).expect("the field");
    s.event(Event::Move(words.x + x, r.y + y), 0);
}
fn draft(s: &ChatScene, i: usize) -> (&str, usize, &str) {
    let d = s.sheet.field(i).expect("a draft");
    (&d.body, d.caret, &d.body[d.selection()])
}
const NAME: Hit = Hit::Field(0);
const ABOUT: Hit = Hit::Field(1);

#[test]
fn words_in_the_settings_are_picked_with_the_pointer_and_copied() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    let face = form::field_face(false);
    let upto = |text: &str| face.width(text) as i32;
    at(&mut s, &NAME, upto("Ogn"), 20);
    s.event(Event::Down, 0);
    assert_eq!(draft(&s, 0), ("Ognisko", 3, ""));
    at(&mut s, &NAME, upto("Ognis"), 20);
    assert_eq!(draft(&s, 0).2, "is");
    // Let go beside the field, it is held no more.
    s.event(Event::Move(5, 5), 0);
    let picked = draft(&s, 0).2.to_owned();
    s.event(Event::Up, 0);
    at(&mut s, &NAME, upto("Ognisk"), 20);
    assert_eq!(draft(&s, 0).2, picked);
    // The keys pick on from there, and copy or cut it.
    s.event(Event::Key(Key::Home), 0);
    s.event(Event::Extend(Key::Right), 0);
    s.event(Event::Extend(Key::Right), 0);
    s.event(Event::Key(Key::Copy), 0);
    assert!(matches!(s.take_action(), Some(Action::Copy(t)) if t == "Og"));
    assert!(!s.sheet.dirty());
    s.event(Event::Key(Key::Cut), 0);
    assert!(matches!(s.take_action(), Some(Action::Copy(t)) if t == "Og"));
    assert_eq!(draft(&s, 0), ("nisko", 0, ""));
    assert!(s.sheet.dirty());
    // A press on nothing takes the keyboard from the field.
    let body = s.sheet_frame().body;
    s.event(Event::Move(body.x + 2, body.y + 2), 0);
    s.event(Event::Down, 0);
    s.event(Event::Up, 0);
    s.event(Event::Text("x".into()), 0);
    assert_eq!(draft(&s, 0).0, "nisko");
}

#[test]
fn a_second_press_takes_a_word_and_a_third_the_line() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    let press = |s: &mut ChatScene| {
        s.event(Event::Down, 0);
        let picked = [0, 1].map(|i| draft(s, i).2.to_owned());
        s.event(Event::Up, 0);
        picked
    };
    for (field, words) in [(NAME, "Nasz klub"), (ABOUT, "Nasz klub\nw piątki")] {
        click(&mut s, field.clone());
        s.event(Event::Key(Key::SelectAll), 0);
        s.event(Event::Text(words.into()), 0);
        s.event(Event::Key(Key::Home), 0);
        s.event(Event::Key(Key::Up), 0);
        let i = usize::from(field == ABOUT);
        at(&mut s, &field, 2, 20);
        assert_eq!(press(&mut s)[i], "");
        assert_eq!(press(&mut s)[i], "Nasz");
        let line = words.split_inclusive('\n').next().unwrap();
        assert_eq!(press(&mut s)[i], line);
    }
    // Held, the second one picks on by words.
    s.event(Event::Move(5, 5), 0);
    at(&mut s, &NAME, 2, 20);
    press(&mut s);
    s.event(Event::Down, 0);
    let past = form::field_face(false).width("Nasz k") as i32;
    at(&mut s, &NAME, past, 20);
    s.event(Event::Up, 0);
    assert_eq!(draft(&s, 0).2, "Nasz klub");
}

#[test]
fn a_long_description_scrolls_in_its_own_box() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, ABOUT);
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("1\n2\n3\n4\n5\n6".into()), 0);
    let (end, pane) = (s.sheet.down, s.sheet.scroll);
    assert!(end > 0);
    // Up goes a line up, not up the pane, and the box follows it.
    for _ in 0..5 {
        s.event(Event::Key(Key::Up), 0);
    }
    assert_eq!(draft(&s, 1).1, 1);
    assert!(s.sheet.down < end && s.sheet.scroll == pane);
    // The wheel turns the box to its end before it turns the pane.
    at(&mut s, &ABOUT, 40, 44);
    s.event(Event::Scroll(500), 0);
    assert!(s.sheet.down >= end && s.sheet.scroll == pane);
    s.event(Event::Scroll(40), 0);
    assert_eq!(s.sheet.scroll, (pane + 40).min(s.sheet_frame().max));
    // Its scrollbar is dragged up again.
    let bar = s.sheet_field_bar(&s.sheet_frame()).expect("a scrollbar");
    let thumb = bar.thumb();
    s.event(Event::Move(thumb.x + 4, thumb.y + 4), 0);
    s.event(Event::Down, 0);
    s.event(Event::Move(thumb.x + 4, 0), 0);
    s.event(Event::Up, 0);
    assert_eq!(s.sheet.down, 0);
    // Another pane begins at its top.
    s.sheet.down = 9;
    s.sheet.form.reset();
    click(&mut s, Hit::Nav(Pane::Members));
    assert_eq!((s.sheet.pane, s.sheet.down), (Pane::Members, 0));
}

#[test]
fn a_description_is_dragged_taller_by_its_corner() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    click(&mut s, ABOUT);
    s.sheet.focus = None;
    let field = |s: &ChatScene| s.sheet_frame().rect(&ABOUT).unwrap().0;
    let first = field(&s);
    let foot = first.y + first.height as i32;
    let corner = (first.x + first.width as i32 - 4, foot - 4);
    let drag = |s: &mut ChatScene, by: i32| {
        s.event(Event::Move(corner.0, corner.1 + by), 0);
        field(s).height as i32
    };
    assert_eq!(drag(&mut s, 0), form::AREA);
    assert_eq!(s.cursor(), Cursor::ResizeHeight);
    s.event(Event::Down, 0);
    // What is under it moves down with it, and it gets no lower than it was.
    let most = s.sheet_frame().max;
    assert_eq!(drag(&mut s, 60), form::AREA + 60);
    assert_eq!(s.sheet_frame().max, most + 60);
    assert_eq!(drag(&mut s, -60), form::AREA);
    assert_eq!(drag(&mut s, 20), form::AREA + 20);
    s.event(Event::Up, 0);
    assert_eq!(drag(&mut s, 90), form::AREA + 20);
    assert!(s.sheet.focus.is_none());
    s.draw(&mut Surface::recorder(1280, 800));
    // The bar beside a long text ends over the corner.
    click(&mut s, ABOUT);
    s.event(Event::Text("1\n2\n3\n4\n5\n6\n7\n8".into()), 0);
    let bar = s.sheet_field_bar(&s.sheet_frame()).expect("a scrollbar");
    let track = bar.track();
    let r = field(&s);
    let end = r.y + r.height as i32;
    assert_eq!(end - (track.y + track.height as i32), 1 + 8);
    s.event(Event::Move(track.x + 2, end - 10), 0);
    assert_ne!(s.cursor(), Cursor::ResizeHeight);
    s.event(Event::Move(track.x + 2, end - 4), 0);
    assert_eq!(s.cursor(), Cursor::ResizeHeight);
    // The pane that comes back has it at its own height.
    s.sheet.form.reset();
    click(&mut s, Hit::Nav(Pane::Members));
    click(&mut s, Hit::Nav(Pane::Overview));
    assert_eq!(field(&s).height as i32, form::AREA);
}

#[test]
fn tab_picks_a_line_and_leaves_a_textareas_caret() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    while s.sheet.focus != Some(NAME) {
        s.event(Event::Tab { reverse: false }, 0);
    }
    assert_eq!(draft(&s, 0).2, "Ognisko");
    while s.sheet.focus != Some(ABOUT) {
        s.event(Event::Tab { reverse: false }, 0);
    }
    assert_eq!(draft(&s, 1).2, "");
}

#[test]
fn what_is_typed_is_taken_back_and_put_there_again() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    // Nothing has the keyboard.
    s.event(Event::Key(Key::Undo), 0);
    click(&mut s, NAME);
    s.event(Event::Key(Key::SelectAll), 0);
    s.event(Event::Text("Ż".into()), 0);
    s.event(Event::Text("ar".into()), 0);
    s.event(Event::Key(Key::Cut), 0);
    assert_eq!(draft(&s, 0).0, "Żar");
    s.event(Event::Key(Key::Undo), 0);
    s.event(Event::Key(Key::Undo), 0);
    assert_eq!(draft(&s, 0), ("Ognisko", 7, "Ognisko"));
    assert!(!s.sheet.dirty());
    s.event(Event::Key(Key::Redo), 0);
    assert_eq!(draft(&s, 0).0, "Ż");
    assert!(s.sheet.dirty());
}

#[test]
fn space_presses_the_focused_control() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Bans);
    let unban = act(&s, |a| matches!(a, Act::Unban(..)));
    s.sheet.focus = Some(unban);
    s.event(Event::Text(" ".into()), 0);
    assert!(s.take_action().is_some() || s.sheet.confirm.is_some());
}

#[test]
fn an_input_method_composes_in_the_focused_field() {
    let mut s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
    // A key that talks still does while nothing is typed in.
    assert!(s.ime_position().is_none() && !s.typing());
    click(&mut s, NAME);
    s.event(Event::Key(Key::End), 0);
    let (r, _) = s.sheet_frame().rect(&NAME).unwrap();
    let (x, y) = s.ime_position().expect("a place for its window");
    assert!(s.typing() && r.contains(x, y));
    s.event(Event::Preedit("にほ".into()), 0);
    // It moves along with what is composed, which is not in the name yet, and
    // the keys are the method's.
    assert!(s.ime_position().unwrap().0 > x);
    s.event(Event::Key(Key::Backspace), 0);
    s.event(Event::Key(Key::Left), 0);
    assert_eq!(draft(&s, 0).0, "Ognisko");
    s.event(Event::Preedit(String::new()), 0);
    s.event(Event::Text("日本".into()), 0);
    assert_eq!(draft(&s, 0).0, "Ognisko日本");
}
