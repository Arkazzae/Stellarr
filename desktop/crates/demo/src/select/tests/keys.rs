//! The arrows, Home and End with Shift, after what the mouse selected.
use super::*;
use stellarr_ui::input::System;

/// What is selected once `key` is pressed with Shift, by the rules of
/// `system`.
fn arrow(c: &mut ChatScene, system: System, key: Key) -> Option<String> {
    assert!(c.pick_extend_as(&Event::Extend(key), system), "{key:?}");
    copied(c)
}
/// What each of the keys in a row leaves selected.
fn arrows(c: &mut ChatScene, system: System, keys: &[(Key, Option<&str>)]) {
    for (n, (key, want)) in keys.iter().enumerate() {
        let got = arrow(c, system, *key);
        assert_eq!(got.as_deref(), *want, "{key:?}, {n} on {system:?}");
    }
}
fn far(far: Far) -> Key {
    Key::Far(far)
}

#[test]
fn an_arrow_goes_on_by_a_letter_and_over_the_ends_of_messages() {
    use Key::{Left, Right};
    let mut c = lab();
    dragged(&mut c, ((0, "beta", 0), (0, "beta", 2))).unwrap();
    // Through where it began it goes on the other way.
    arrows(
        &mut c,
        System::Linux,
        &[
            (Right, Some("bet")),
            (Left, Some("be")),
            (Left, Some("b")),
            (Left, None),
            (Left, Some(" ")),
            (Left, Some("a ")),
        ],
    );
    // The end that the mouse let go of moves, whichever it is.
    dragged(&mut c, ((0, "beta", 2), (0, "beta", 0))).unwrap();
    arrows(&mut c, System::Linux, &[(Right, Some("e"))]);
    dragged(&mut c, ((0, "Dopisek.", 0), (0, "Dopisek.", 8))).unwrap();
    arrows(
        &mut c,
        System::Linux,
        &[
            (Right, Some("Dopisek.\n")),
            (Right, Some("Dopisek.\nD")),
            (Left, Some("Dopisek.\n")),
            (Left, Some("Dopisek.")),
        ],
    );
    // An emoji and a covered spoiler are one letter each.
    dragged(&mut c, ((5, "Emoji", 0), (5, "Emoji", 5))).unwrap();
    arrows(
        &mut c,
        System::Linux,
        &[
            (Right, Some("Emoji ")),
            (Right, Some("Emoji 😀")),
            (Right, Some("Emoji 😀👍🏽")),
        ],
    );
    dragged(&mut c, ((4, "Przed", 0), (4, "ukryte", 0))).unwrap();
    arrows(
        &mut c,
        System::Linux,
        &[
            (Right, Some("Przed ")),
            (Right, Some("Przed  ")),
            (Right, Some("Przed  p")),
            (far(Far::WordLeft), Some("Przed  ")),
            (far(Far::WordLeft), Some("Przed ")),
        ],
    );
}

#[test]
fn an_arrow_goes_on_by_a_word_as_the_system_has_them() {
    let (left, right) = (far(Far::WordLeft), far(Far::WordRight));
    let mut c = lab();
    for (system, wants) in [
        (System::Linux, ["Alfa", "Alfa beta"]),
        (System::Mac, ["Alfa", "Alfa beta"]),
        (System::Windows, ["Alfa ", "Alfa beta "]),
    ] {
        dragged(&mut c, ((0, "Alfa", 0), (0, "Alfa", 2))).unwrap();
        arrows(&mut c, system, &wants.map(|want| (right, Some(want))));
    }
    for (system, want) in [
        (System::Linux, "Dopisek.\nDruga"),
        (System::Windows, "Dopisek.\n"),
    ] {
        dragged(&mut c, ((0, "Dopisek.", 0), (0, "Dopisek.", 8))).unwrap();
        arrows(&mut c, system, &[(right, Some(want))]);
    }
    dragged(&mut c, ((1, "Druga", 0), (1, "Druga", 2))).unwrap();
    let back = [
        (left, None),
        (left, Some(".\n")),
        (left, Some("Dopisek.\n")),
    ];
    arrows(&mut c, System::Linux, &back);
}

#[test]
fn an_arrow_goes_on_by_a_line_and_keeps_its_place_along_it() {
    use Key::{Down, End, Home, Up};
    let mut c = lab();
    let ends = ((1, "Druga", 0), (1, "Druga", 3));
    dragged(&mut c, ends).unwrap();
    let on = |c: &mut ChatScene, key| arrow(c, System::Linux, key).unwrap_or_default();
    let second = on(&mut c, Down);
    assert!(second.starts_with("Druga linia\nT"), "{second:?}");
    assert_eq!(on(&mut c, Down), "Druga linia\nTrzecia linia\n");
    let last = on(&mut c, Down);
    assert!(last.starts_with("Druga linia\nTrzecia linia\n\nP"));
    // Past an empty line it is as far along as it was, both ways.
    assert_eq!(on(&mut c, Up), "Druga linia\nTrzecia linia\n");
    assert_eq!(on(&mut c, Up), second);
    assert_eq!(on(&mut c, Up), "Dru");
    // Into the message above, and past the first line to its start.
    let above = on(&mut c, Up);
    assert!(above.ends_with("gamma, delta. Dopisek.\n"), "{above:?}");
    assert_eq!(on(&mut c, Up), "Alfa beta gamma, delta. Dopisek.\n");
    dragged(&mut c, ends).unwrap();
    arrows(
        &mut c,
        System::Linux,
        &[
            (End, Some("Druga linia")),
            (End, Some("Druga linia")),
            (Home, None),
            (far(Far::Top), Some("Alfa beta gamma, delta. Dopisek.\n")),
        ],
    );
    let bottom = on(&mut c, far(Far::Bottom));
    assert!(bottom.starts_with("Druga linia\n") && bottom.ends_with("\nOstatnia wiadomość"));
}

#[test]
fn an_arrow_goes_over_every_line_that_wrapping_makes() {
    let text = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor";
    let mut c = chat(420, 700, &[("Ola", text), ("Ola", "Koniec")]);
    let words = c.pick_words(List::Front).unwrap();
    let wrapped = words.style.face().wrap(text, words.column);
    let lines: Vec<String> = wrapped.map(str::to_owned).collect();
    assert!(lines.len() > 1);
    let ends = ((0, "Lorem", 0), (0, "Lorem", 2));
    dragged(&mut c, ends).unwrap();
    let line = arrow(&mut c, System::Linux, Key::End);
    assert_eq!(line.as_deref(), Some(&*lines[0]));
    dragged(&mut c, ends).unwrap();
    let mut before = lines[0].len();
    for line in &lines[1..] {
        let now = arrow(&mut c, System::Linux, Key::Down).unwrap();
        assert!(now.len() > before && now.len() < before + 1 + line.len());
        before += 1 + line.len();
    }
    // A paragraph on is the next message, wherever in this one it is.
    dragged(&mut c, ends).unwrap();
    let on = arrow(&mut c, System::Linux, far(Far::ParagraphDown)).unwrap();
    assert!(on.starts_with(&format!("{text}\nK")), "{on:?}");
}

#[test]
fn a_page_key_goes_as_many_lines_on_as_a_page_of_the_view_holds() {
    use Key::{PageDown, PageUp};
    let texts: Vec<String> = (0..60).map(|i| format!("Linia {i}")).collect();
    let messages: Vec<_> = texts.iter().map(|text| ("Ola", &**text)).collect();
    let mut c = chat(900, 500, &messages);
    c.scroll_by(-10_000);
    // From one message, the last whose line is no more than a page below.
    let reach = |c: &ChatScene, from: usize| {
        let words = c.pick_words(List::Front).unwrap();
        let page = crate::smooth::page_step(words.view.height);
        let far = |i: &usize| i64::from(words.row_top(*i) - words.row_top(from)) <= page;
        (from..60).take_while(far).last().unwrap()
    };
    let through = |c: &mut ChatScene| copied(c).unwrap().lines().count() - 1;
    let ends = ((2, "Linia", 0), (2, "Linia", 5));
    dragged(&mut c, ends).unwrap();
    let (first, now) = (reach(&c, 2), c.picked.now);
    assert!(first > 3 && first < 30);
    // Alone it scrolls, with Shift it takes the lines and shows the last.
    c.event(Event::Key(PageDown), now);
    assert_eq!(copied(&mut c).as_deref(), Some("Linia"));
    c.hold_shift(true);
    c.event(Event::Key(PageDown), now);
    assert_eq!(2 + through(&mut c), first);
    c.event(Event::Key(PageDown), now);
    let second = reach(&c, first);
    assert_eq!(2 + through(&mut c), second);
    let words = c.pick_words(List::Front).unwrap();
    assert!(words.view.contains(words.left, words.row_top(second)));
    // As far along each line as it was, so back it ends where it began.
    c.event(Event::Key(PageUp), now);
    assert_eq!(2 + through(&mut c), first);
    c.event(Event::Key(PageUp), now);
    assert_eq!(copied(&mut c).as_deref(), Some("Linia"));
    // Past either end it takes the rest.
    c.event(Event::Key(PageUp), now);
    assert_eq!(copied(&mut c).as_deref(), Some("Linia 0\nLinia 1\n"));
    for _ in 0..30 {
        c.event(Event::Key(PageDown), now);
    }
    assert!(copied(&mut c).unwrap().ends_with("\nLinia 59"));
}

#[test]
fn the_list_scrolls_to_the_end_that_moves() {
    let mut c = chat(900, 400, &LAB);
    c.scroll_by(-10_000);
    dragged(&mut c, ((0, "Alfa", 0), (0, "Alfa", 2))).unwrap();
    let seen = |c: &ChatScene, i: usize| {
        let words = c.pick_words(List::Front).unwrap();
        let (top, view) = (words.row_top(i), words.view);
        let line = words.style.lines(1) as i32;
        top >= view.y && top + line <= view.y + view.height as i32
    };
    assert!(!seen(&c, 10));
    c.event(Event::Extend(far(Far::Bottom)), c.picked.now);
    assert!(seen(&c, 10) && !seen(&c, 0));
    c.event(Event::Extend(far(Far::Top)), c.picked.now);
    assert!(seen(&c, 0));
}

#[test]
fn on_macos_the_first_arrow_says_which_end_moves() {
    use Key::{Left, Right};
    let mut c = lab();
    let word = at(&c, 0, "gamma", 2);
    clicks(&mut c, word, 2);
    let keys = [
        (Left, Some(" gamma")),
        (Right, Some("gamma")),
        (Right, Some("amma")),
    ];
    arrows(&mut c, System::Mac, &keys);
    clicks(&mut c, word, 2);
    arrows(&mut c, System::Linux, &[(Left, Some("gamm"))]);
}

#[test]
fn a_field_that_is_written_in_takes_the_arrows_and_ends_the_selection() {
    let mut c = lab();
    let ends = ((0, "beta", 0), (0, "beta", 2));
    dragged(&mut c, ends).unwrap();
    let now = c.picked.now;
    c.event(Event::Extend(far(Far::WordRight)), now);
    assert!(copied(&mut c).unwrap().starts_with("beta"));
    c.focus.focused = Some(Control::Input);
    c.event(Event::Text("Hej".into()), now);
    assert_eq!(copied(&mut c), None);
    c.event(Event::Extend(Key::Left), now);
    assert_eq!(copied(&mut c).as_deref(), Some("j"));
    // Without anything selected they are nobody's.
    let word = at(&c, 0, "gamma", 2);
    clicks(&mut c, word, 1);
    c.event(Event::Extend(Key::Left), c.picked.now);
    assert_eq!(copied(&mut c), None);
}

#[test]
fn a_thread_s_words_take_the_arrows_until_its_field_is_written_in() {
    let mut c = chat(1440, 900, &LAB);
    thread(&mut c, &[("Ola", "Kto idzie dziś?"), ("Maya", "Ja")]);
    let spot = |c: &ChatScene, k| place(c, List::Thread, 0, "Kto", k);
    let (from, to) = (spot(&c, 0), spot(&c, 2));
    drag(&mut c, from, to);
    let now = c.picked.now;
    c.event(Event::Extend(Key::Right), now);
    assert_eq!(copied(&mut c).as_deref(), Some("Kto"));
    c.event(Event::Text("Hej".into()), now);
    assert_eq!(c.thread_draft().unwrap().body, "Hej");
    assert_eq!(copied(&mut c), None);
    c.event(Event::Extend(Key::Left), now);
    assert_eq!(copied(&mut c).as_deref(), Some("j"));
}
