//! What a person selects with the mouse, and what the clipboard gets. The
//! texts are the ones Chrome 159 gave for the same messages and the same
//! places on the web's page.
use super::*;
use stellarr_client::images::emoji::{Catalog, Icon};

mod keys;

const CODE: &str =
    "Kod:\n```rust\nfn main() {\n    let x = 1;\n\n    let y = 2;\n}\n```\npo kodzie";
const LAB: [(&str, &str); 11] = [
    ("Ola", "Alfa beta gamma, delta. Dopisek."),
    ("Ola", "Druga linia\nTrzecia linia\n\nPo pustej"),
    (
        "Maya",
        "Tu **grube _i pochyłe_** oraz ~~skreślone~~ i `kod w linii` koniec",
    ),
    (
        "Maya",
        "Link [na mapie](https://example.org/a) i https://example.org/b tutaj",
    ),
    ("Ola", "Przed ||ukryte **słowa**|| po"),
    ("Ola", "Emoji 😀👍🏽 i :pierscien: serwera, @stefan koniec"),
    ("Maya", CODE),
    (
        "Maya",
        "- pierwszy\n- drugi\n\n> cytat\n> dalej\n\n1. raz\n2. dwa",
    ),
    (
        "Ola",
        "Spacje   w   środku i na końcu   \n   wcięcie\u{a0}twarde",
    ),
    ("Maya", "😀😀"),
    ("Ola", "Ostatnia wiadomość"),
];

/// Messages by who wrote them, each with its place in the list as its id.
fn send(c: &mut ChatScene, first: usize, messages: &[(&str, &str)]) {
    let ids: Vec<_> = (first..)
        .take(messages.len())
        .map(|i| format!("m{i}"))
        .collect();
    let list = messages
        .iter()
        .zip(&ids)
        .map(|((name, content), id)| Message {
            raw: None,
            id,
            name,
            created_at: "2026-07-14T16:30:00Z",
            content,
            edited: false,
            own: false,
            reply: None,
            likes: 0,
            liked: false,
            author_id: name,
        });
    c.snapshot(0, list, false);
}
fn chat(w: u32, h: u32, messages: &[(&str, &str)]) -> ChatScene {
    let rooms = vec!["ogólny".into(), "nocne-wypady".into()];
    let mut c = ChatScene::connected(w, h, "Klub Nocny".into(), "Ja".into(), rooms);
    c.emoji_images(Catalog::from([(
        "pierscien".into(),
        std::sync::Arc::new(Icon::new(48, 48, vec![255; 48 * 48 * 4])),
    )]));
    send(&mut c, 0, messages);
    c
}
fn lab() -> ChatScene {
    chat(1280, 1600, &LAB)
}
/// Where the pointer has to be for the place before character `k` of
/// `text` in message `i`: over the letters there.
fn at(c: &ChatScene, i: usize, text: &str, k: usize) -> (i32, i32) {
    place(c, List::Front, i, text, k)
}
pub(crate) fn place(c: &ChatScene, list: List, i: usize, text: &str, k: usize) -> (i32, i32) {
    let under = [Under::Letters, Under::Covered];
    point(c, list, (i, text, k), &under)
}
/// The left edge of a covered spoiler.
fn covered(c: &ChatScene, i: usize, text: &str) -> (i32, i32) {
    point(c, List::Front, (i, text, 0), &[Under::Covered])
}
fn point(
    c: &ChatScene,
    list: List,
    (i, text, k): (usize, &str, usize),
    under: &[Under],
) -> (i32, i32) {
    let page = c.pick_page(list).unwrap();
    // The place, and where its words lie.
    let (want, r) = match &page {
        Page::List(words) => {
            let (row, top) = (&words.rows[i], words.row_top(i));
            let height = row.body_height(words.column, (words.size)(row, words.style));
            let r = Rect::new(words.left, top + 4, words.column, height - 4);
            (letter(row, text, k), r)
        }
        Page::Card(card) => (letter(&card.words, text, k), card.view),
    };
    for y in (r.y..r.y + r.height as i32).step_by(4) {
        for x in r.x..r.x + r.width as i32 {
            let (j, found) = page.find((x, y)).unwrap();
            let shown = page.view().contains(x, y) && under.contains(&found.under);
            if shown && (j, found.at) == (i, want) {
                return (x, y);
            }
        }
    }
    panic!("nothing on screen is at {text:?} + {k} of message {i}");
}
/// The place before character `k` of `text` in `words`.
fn letter(words: &impl Worded, text: &str, k: usize) -> At {
    let found = words
        .blocks()
        .enumerate()
        .find_map(|(n, shown)| Some((n, shown.find(text)?)));
    let (block, byte) = found.unwrap_or_else(|| panic!("no {text:?} there"));
    let more = text.char_indices().nth(k).map_or(text.len(), |(b, _)| b);
    At::new(block, byte + more)
}
fn press(c: &mut ChatScene, (x, y): (i32, i32), now: u64) {
    c.event(Event::Move(x, y), now);
    c.event(Event::Down, now);
}
fn release(c: &mut ChatScene, (x, y): (i32, i32), now: u64) {
    c.event(Event::Move(x, y), now);
    c.event(Event::Up, now);
}
pub(crate) fn drag(c: &mut ChatScene, from: (i32, i32), to: (i32, i32)) {
    // A press on what is selected would carry it off.
    c.picked.selection = None;
    // Far enough apart that no two drags make a double click.
    let now = c.picked.now + 1000;
    press(c, from, now);
    release(c, to, now);
}
pub(crate) fn clicks(c: &mut ChatScene, at: (i32, i32), n: u32) {
    let now = c.picked.now + 1000;
    for _ in 0..n {
        press(c, at, now);
        release(c, at, now);
    }
}
/// What the copy key puts on the clipboard.
pub(crate) fn copied(c: &mut ChatScene) -> Option<String> {
    c.take_action();
    c.event(Event::Key(Key::Copy), c.picked.now);
    match c.take_action() {
        Some(Action::Copy(text)) => Some(text),
        None => None,
        other => panic!("{other:?}"),
    }
}
type Ends<'a> = ((usize, &'a str, usize), (usize, &'a str, usize));
fn dragged(c: &mut ChatScene, ((i, a, k), (j, b, l)): Ends) -> Option<String> {
    let (from, to) = (at(c, i, a, k), at(c, j, b, l));
    drag(c, from, to);
    copied(c)
}

#[test]
fn a_drag_copies_what_chrome_copies() {
    let mut c = lab();
    let one = "gamma, delta. Dopisek.\nDruga linia\nTrzecia";
    let cases: &[(Ends, &str)] = &[
        (((0, "Alfa", 2), (0, "gamma", 3)), "fa beta gam"),
        (((0, "gamma", 3), (0, "Alfa", 2)), "fa beta gam"),
        (
            ((1, "Druga", 2), (1, "Po pustej", 4)),
            "uga linia\nTrzecia linia\n\nPo p",
        ),
        (
            ((2, "Tu", 0), (2, "koniec", 6)),
            "Tu grube i pochyłe oraz skreślone i kod w linii koniec",
        ),
        (((2, "grube", 2), (2, "skre", 3)), "ube i pochyłe oraz skr"),
        (
            ((3, "Link", 0), (3, "tutaj", 5)),
            "Link na mapie i https://example.org/b tutaj",
        ),
        (((4, "Przed", 0), (4, "po", 2)), "Przed  po"),
        (((4, "Przed", 0), (4, "ukryte", 0)), "Przed "),
        (
            ((5, "Emoji", 0), (5, "koniec", 6)),
            "Emoji 😀👍🏽 i :pierscien: serwera, @stefan koniec",
        ),
        (((6, "}", 0), (6, "po kodzie", 2)), "}\npo"),
        (
            ((7, "- pierwszy", 0), (7, "2. dwa", 6)),
            "- pierwszy\n- drugi\n\n> cytat\n> dalej\n\n1. raz\n2. dwa",
        ),
        (
            ((8, "Spacje", 0), (8, "twarde", 6)),
            "Spacje   w   środku i na końcu   \n   wcięcie twarde",
        ),
        (((0, "gamma", 0), (1, "Trzecia", 7)), one),
        (((1, "Trzecia", 7), (0, "gamma", 0)), one),
        (
            ((1, "Po pustej", 0), (2, "grube", 5)),
            "Po pustej\nTu grube",
        ),
        (((4, "Przed", 2), (5, "Emoji", 5)), "zed  po\nEmoji"),
        (((9, "😀", 0), (10, "Ostatnia", 8)), "😀😀\nOstatnia"),
    ];
    for (ends, text) in cases {
        assert_eq!(dragged(&mut c, *ends).as_deref(), Some(*text), "{ends:?}");
    }
    // Chrome loses the blank line; code without it is other code.
    let code = "Kod:\nfn main() {\n    let x = 1;\n\n    let y = 2;\n}\npo kodzie";
    let ends = ((6, "Kod:", 0), (6, "po kodzie", 9));
    assert_eq!(dragged(&mut c, ends).as_deref(), Some(code));
    // A spoiler once uncovered is words like any others.
    let spoiler = covered(&c, 4, "ukryte");
    clicks(&mut c, spoiler, 1);
    let ends = ((4, "Przed", 0), (4, "słowa", 3));
    assert_eq!(dragged(&mut c, ends).as_deref(), Some("Przed ukryte sło"));
}

#[test]
fn a_drag_between_messages_ends_at_the_start_of_the_lower_one() {
    let mut c = lab();
    let words = c.pick_words(List::Front).unwrap();
    let over = (words.left + 60, words.row_top(1) - 1);
    let author = (words.left + 20, words.row_top(2) - 20);
    let from = at(&c, 0, "gamma", 0);
    drag(&mut c, from, over);
    let text = "gamma, delta. Dopisek.\n";
    assert_eq!(copied(&mut c).as_deref(), Some(text));
    let from = at(&c, 1, "Trzecia", 4);
    drag(&mut c, from, author);
    let text = "cia linia\n\nPo pustej\n";
    assert_eq!(copied(&mut c).as_deref(), Some(text));
    // Left of a line is its start.
    let y = at(&c, 1, "Trzecia", 0).1;
    drag(&mut c, from, (from.0 - 200, y));
    assert_eq!(copied(&mut c).as_deref(), Some("Trze"));
}

#[test]
fn double_and_triple_clicks_take_chromes_words_and_lines() {
    let mut c = lab();
    for ((i, text, k), n, want) in [
        ((0, "gamma", 2), 2, "gamma"),
        ((0, " beta", 0), 2, " "),
        ((0, ", delta", 0), 2, ","),
        ((2, "grube", 2), 2, "grube"),
        ((6, "main", 2), 2, "main"),
        ((1, "Druga", 2), 3, "Druga linia\n"),
        ((1, "Trzecia", 2), 3, "Trzecia linia\n"),
        ((1, "Po pustej", 2), 3, "Po pustej"),
        ((4, "Przed", 2), 3, "Przed  po"),
        ((6, "let x", 2), 3, "    let x = 1;\n"),
        ((6, "}", 0), 3, "}\n"),
        ((7, "- pierwszy", 4), 3, "- pierwszy\n"),
    ] {
        let point = at(&c, i, text, k);
        clicks(&mut c, point, n);
        assert_eq!(copied(&mut c).as_deref(), Some(want), "{text} {n}");
    }
    // Past a line's end there is its break.
    let (x, y) = at(&c, 1, "Druga linia", 11);
    clicks(&mut c, (x + 60, y), 2);
    assert_eq!(copied(&mut c).as_deref(), Some("\n"));
    let (x, y) = at(&c, 10, "Ostatnia wiadomość", 17);
    clicks(&mut c, (x + 60, y), 2);
    assert_eq!(copied(&mut c).as_deref(), Some("wiadomość"));
    // Carried on, a double click goes by words and a triple one by lines.
    for ((i, a, k), (j, b, l), n, want) in [
        ((0, "beta", 2), (0, "delta", 2), 2, "beta gamma, delta"),
        ((0, "gamma", 2), (0, "Alfa", 2), 2, "Alfa beta gamma"),
        (
            (0, "delta", 2),
            (1, "Druga linia", 8),
            2,
            "delta. Dopisek.\nDruga linia",
        ),
        (
            (1, "Druga", 2),
            (1, "Trzecia", 3),
            3,
            "Druga linia\nTrzecia linia\n",
        ),
    ] {
        let (from, to) = (at(&c, i, a, k), at(&c, j, b, l));
        clicks(&mut c, from, n - 1);
        let now = c.picked.now;
        press(&mut c, from, now);
        release(&mut c, to, now);
        assert_eq!(copied(&mut c).as_deref(), Some(want), "{a} {b}");
    }
}

#[test]
fn a_word_ends_where_chrome_ends_it() {
    let line = "don't 3.14 example.org foo_bar a:b 10:30 1,234.5 @stefan #kanał e-mail";
    let mut c = chat(
        1280,
        600,
        &[
            ("Ola", line),
            ("Ola", "C++ „cudzy” a   b it’s l'été a/b x·y $5 7% 8zł"),
            ("Ola", "pół**gruby**ogon i li[nk](https://example.org)ek"),
        ],
    );
    for (i, text, k, want) in [
        (0, "don't", 0, "don't"),
        (0, "don't", 4, "don't"),
        (0, "3.14", 0, "3.14"),
        (0, "example.org", 0, "example"),
        (0, "example.org", 7, "."),
        (0, "example.org", 8, "org"),
        (0, "foo_bar", 0, "foo_bar"),
        (0, "a:b", 0, "a"),
        (0, "10:30", 0, "10"),
        (0, "1,234.5", 0, "1,234.5"),
        (0, "@stefan", 0, "@"),
        (0, "@stefan", 2, "stefan"),
        (0, "#kanał", 0, "#"),
        (0, "#kanał", 2, "kanał"),
        (0, "e-mail", 0, "e"),
        (1, "C++", 0, "C"),
        (1, "C++", 1, "+"),
        (1, "„cudzy”", 0, "„"),
        (1, "„cudzy”", 2, "cudzy"),
        (1, "a   b", 2, "   "),
        (1, "it’s", 1, "it’s"),
        (1, "l'été", 0, "l'été"),
        (1, "a/b", 0, "a"),
        (1, "x·y", 0, "x·y"),
        (1, "$5", 1, "5"),
        (1, "7%", 0, "7"),
        (1, "8zł", 0, "8zł"),
        (2, "pół", 1, "półgrubyogon"),
        (2, "gruby", 1, "półgrubyogon"),
        (2, "ek", 1, "linkek"),
    ] {
        let point = at(&c, i, text, k);
        clicks(&mut c, point, 2);
        assert_eq!(copied(&mut c).as_deref(), Some(want), "{text} + {k}");
    }
}

#[test]
fn shift_carries_a_selection_on_from_where_it_began() {
    let mut c = lab();
    let start = at(&c, 0, "Alfa", 2);
    clicks(&mut c, start, 1);
    assert_eq!(copied(&mut c), None);
    c.hold_shift(true);
    for ((i, text, k), want) in [
        ((0, "gamma", 3), "fa beta gam"),
        ((0, "Alfa", 1), "l"),
        ((1, "Druga", 2), "fa beta gamma, delta. Dopisek.\nDr"),
    ] {
        let point = at(&c, i, text, k);
        clicks(&mut c, point, 1);
        assert_eq!(copied(&mut c).as_deref(), Some(want));
    }
}

#[test]
fn ctrl_a_outside_the_field_takes_every_message() {
    let messages = [
        ("Ola", "Alfa"),
        ("Maya", "**Beta**\ngamma"),
        ("Ola", "delta"),
    ];
    let mut c = chat(1280, 600, &messages);
    let word = at(&c, 1, "Beta", 1);
    clicks(&mut c, word, 1);
    c.event(Event::Key(Key::SelectAll), c.picked.now);
    assert_eq!(copied(&mut c).as_deref(), Some("Alfa\nBeta\ngamma\ndelta"));
    // In the field the keys are the field's.
    let text = c.geometry.text;
    clicks(&mut c, (text.x + 5, text.y + 5), 1);
    c.event(Event::Key(Key::SelectAll), c.picked.now);
    assert_eq!(copied(&mut c), None);
}

#[test]
fn a_press_that_selects_opens_nothing() {
    let mut c = lab();
    let spoiler = covered(&c, 4, "ukryte");
    let revealed = |c: &ChatScene| {
        let words = c.pick_words(List::Front).unwrap();
        words.hit(4, spoiler).is_none()
    };
    // Over a link, out of a link, and over a covered spoiler.
    let (link, after) = (at(&c, 3, "mapie", 1), at(&c, 3, "tutaj", 3));
    drag(&mut c, link, after);
    assert!(c.take_action().is_none());
    assert_eq!(
        copied(&mut c).as_deref(),
        Some("apie i https://example.org/b tut")
    );
    drag(&mut c, after, link);
    assert!(c.take_action().is_none());
    let before = at(&c, 4, "Przed", 1);
    drag(&mut c, before, spoiler);
    drag(&mut c, spoiler, before);
    assert!(!revealed(&c));
    // Nothing is selected from a covered spoiler.
    assert_eq!(copied(&mut c), None);
    // A hand that slips a little still presses.
    drag(&mut c, link, (link.0 + 3, link.1));
    let opened = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(c.take_action(), Some(opened));
    clicks(&mut c, spoiler, 1);
    assert!(revealed(&c));
}

#[test]
fn a_finger_opens_and_selects_nothing() {
    let mut c = lab();
    let ends = ((0, "beta", 0), (0, "gamma", 3));
    assert!(dragged(&mut c, ends).is_some());
    let (word, link) = (at(&c, 1, "Druga", 2), at(&c, 3, "mapie", 1));
    c.pointed_by_finger(true);
    clicks(&mut c, word, 2);
    assert_eq!(copied(&mut c), None);
    clicks(&mut c, link, 1);
    let opened = Action::OpenWeb("https://example.org/a".into());
    assert_eq!(c.take_action(), Some(opened));
}

#[test]
fn a_selection_stays_on_its_words_until_they_change() {
    let mut c = chat(900, 400, &LAB);
    c.scroll_by(-10_000);
    let text = "beta gam";
    let ends = ((0, "beta", 0), (0, "gamma", 3));
    assert_eq!(dragged(&mut c, ends).as_deref(), Some(text));
    // It scrolls out of sight and back, more comes in, older pages too.
    c.scroll_by(600);
    assert_eq!(copied(&mut c).as_deref(), Some(text));
    let mut grown = LAB.to_vec();
    grown.push(("Maya", "Nowa"));
    send(&mut c, 0, &grown);
    c.tick(c.picked.now);
    assert_eq!(copied(&mut c).as_deref(), Some(text));
    // A plain click ends it, on words or not on the line's letters.
    c.scroll_by(-10_000);
    let point = at(&c, 1, "Druga", 2);
    clicks(&mut c, point, 1);
    assert_eq!(copied(&mut c), None);
    // Other words in its message end it for good.
    assert_eq!(dragged(&mut c, ends).as_deref(), Some(text));
    let mut other = grown.clone();
    other[0].1 = "Alfa beta gamma i coś";
    send(&mut c, 0, &other);
    c.tick(c.picked.now);
    send(&mut c, 0, &grown);
    assert_eq!(copied(&mut c), None);
    // So does its message going.
    assert_eq!(dragged(&mut c, ends).as_deref(), Some(text));
    send(&mut c, 1, &grown[1..]);
    c.tick(c.picked.now);
    assert_eq!(copied(&mut c), None);
}

#[test]
fn older_messages_leave_the_selection_on_its_words() {
    let mut c = chat(900, 800, &[]);
    send(&mut c, 7, &LAB[7..]);
    let ends = ((0, "drugi", 0), (1, "Spacje", 6));
    let text = dragged(&mut c, ends).unwrap();
    assert!(
        text.starts_with("drugi\n") && text.ends_with("\nSpacje"),
        "{text}"
    );
    send(&mut c, 0, &LAB);
    c.tick(c.picked.now);
    assert_eq!(copied(&mut c), Some(text));
}

#[test]
fn leaving_the_room_or_a_press_in_the_field_ends_a_selection() {
    let mut c = lab();
    let ends = ((0, "beta", 0), (0, "gamma", 3));
    assert!(dragged(&mut c, ends).is_some());
    let text = c.geometry.text;
    clicks(&mut c, (text.x + 5, text.y + 5), 1);
    assert_eq!(copied(&mut c), None);
    assert!(dragged(&mut c, ends).is_some());
    c.active = 1;
    c.tick(c.picked.now);
    c.active = 0;
    assert_eq!(copied(&mut c), None);
}

#[test]
fn a_pointer_held_past_the_edge_scrolls_and_selects_on() {
    let mut c = chat(900, 400, &LAB);
    c.scroll_by(-10_000);
    let view = c.front().view;
    let from = at(&c, 0, "Alfa", 0);
    press(&mut c, from, 0);
    c.event(Event::Move(from.0 + 4, view.y + view.height as i32 + 20), 0);
    let mut now = 0;
    while c.tick(now) && now < 60_000 {
        now += 16;
    }
    assert!(now < 60_000, "it stops at the end of the list");
    let timeline = &c.room().timeline;
    assert_eq!(timeline.offset(), timeline.max_offset());
    c.event(Event::Up, now);
    let text = copied(&mut c).unwrap();
    assert!(
        text.starts_with("Alfa beta") && text.ends_with("wiadomość"),
        "{text}"
    );
    // Let go, it rests.
    assert!(!c.pick_tick(now + 16));
}

#[test]
fn past_a_wrapped_line_the_next_one_begins() {
    let text = "Lorem ipsum dolor sit amet consectetur adipiscing elit sed do eiusmod tempor";
    let mut c = chat(420, 700, &[("Ola", text)]);
    let words = c.pick_words(List::Front).unwrap();
    let mut lines = words.style.face().wrap(text, words.column);
    let (line, next) = (lines.next().unwrap(), lines.next().unwrap());
    let y = words.row_top(0) + 5;
    let (left, right) = (words.left, words.left + words.column as i32 - 1);
    clicks(&mut c, (right, y), 2);
    assert_eq!(copied(&mut c).as_deref(), next.split(' ').next());
    // The space it was broken at goes with the line.
    drag(&mut c, (left, y), (right, y));
    assert_eq!(copied(&mut c), Some(format!("{line} ")));
}

#[test]
fn a_place_is_where_its_letter_is_drawn() {
    // Letters of several widths over wrapped lines, measured on their own.
    let text = "Wilki i ślimaki 😀 idą przez mgłę, a sowa liczy: raz, dwa, trzy, cztery, pięć.";
    let c = chat(420, 700, &[("Ola", text)]);
    let words = c.pick_words(List::Front).unwrap();
    let (face, top) = (words.style.face(), words.row_top(0));
    let lines: Vec<_> = face.wrap(text, words.column).collect();
    assert!(lines.len() > 1);
    for (n, line) in lines.iter().enumerate() {
        let start = line.as_ptr() as usize - text.as_ptr() as usize;
        let y = top + words.style.lines(n as u32) as i32 + 5;
        for (byte, _) in unicode_segmentation::UnicodeSegmentation::grapheme_indices(*line, true) {
            let x = words.left + face.caret_x(line, byte) as i32;
            let (_, found) = words.find((x, y)).unwrap();
            assert_eq!(found.at, At::new(0, start + byte), "{:?}", &line[byte..]);
        }
        let right = words.left + face.width(line) as i32 - 1;
        let end = words.find((right, y)).unwrap().1;
        assert_eq!(end.at.byte, start + line.len());
    }
}

#[test]
fn selected_letters_are_white_on_chromes_blue() {
    for light in [false, true] {
        let mut c = lab();
        c.system_scheme(light);
        let ends = ((6, "Kod:", 0), (6, "po kodzie", 9));
        let mut plain = Surface::new(1280, 1600);
        c.draw(&mut plain);
        dragged(&mut c, ends).unwrap();
        c.event(Event::Leave, c.picked.now);
        let mut picked = Surface::new(1280, 1600);
        c.draw(&mut picked);
        let words = c.pick_words(List::Front).unwrap();
        let (x, y) = (words.left as u32, words.row_top(6) as u32);
        let pixel = |s: &Surface, x: u32, y: u32| -> [u8; 3] {
            let from = 4 * (y * 1280 + x) as usize;
            s.pixels()[from..from + 3].try_into().unwrap()
        };
        // The whole height of the line, over whatever is below.
        let line = words.style.lines(1);
        let last = y + line - 1;
        for y in [y, last] {
            let [r, g, b] = pixel(&plain, x, y);
            let over = |below: u8, ink: u32| (u32::from(below) + 4 * ink + 2) / 5;
            let [pr, pg, pb] = pixel(&picked, x, y);
            let near = |a: u8, b: u32| u32::from(a).abs_diff(b) <= 1;
            assert!(near(pr, over(r, 0)) && near(pg, over(g, 65)) && near(pb, over(b, 197)));
        }
        let mut row = (0..60).map(|dx| pixel(&picked, x + dx, y + line / 2));
        assert!(row.any(|p| p.iter().all(|&ink| ink > 235)));
    }
}

#[test]
fn a_band_has_no_seams_where_the_style_changes() {
    let mut c = lab();
    let mut plain = Surface::new(1280, 1600);
    c.draw(&mut plain);
    let ends = ((2, "Tu", 0), (3, "tutaj", 5));
    let (over, under) = (at(&c, 2, "koniec", 5), at(&c, 3, "tutaj", 4));
    dragged(&mut c, ends).unwrap();
    c.event(Event::Leave, c.picked.now);
    let mut picked = Surface::new(1280, 1600);
    c.draw(&mut picked);
    let words = c.pick_words(List::Front).unwrap();
    // The top of a line, where no letter reaches. The room round code's
    // letters, 6 px at either end, stays as it is in Chrome too.
    for (i, right, bare) in [(2, over.0, 12), (3, under.0, 0)] {
        let y = words.row_top(i) as usize;
        let blue = |s: &Surface, x: usize| s.pixels()[4 * (y * 1280 + x) + 2];
        let seams = (words.left..right).filter(|&x| {
            let x = x as usize;
            blue(&picked, x) < blue(&plain, x) + 80
        });
        assert_eq!(seams.count(), bare, "message {i}");
    }
}

/// Replies to the room's first message, read in the thread beside it.
fn thread(c: &mut ChatScene, replies: &[(&str, &str)]) {
    use stellarr_client::chat_ops::{Op, ResultView};
    c.open_thread(0, "m0".into(), false);
    let Some(Action::Lookup(0, token, Some(Op::Thread(root)))) = c.take_action() else {
        panic!()
    };
    let replies = replies.iter().enumerate().map(|(i, (name, content))| {
        let mut m = stellarr_client::Message {
            id: if i == 0 {
                root.clone()
            } else {
                format!("r{i}")
            },
            content: content.to_string(),
            created_at: format!("2026-07-14T17:3{i}:00Z"),
            ..Default::default()
        };
        m.author.display_name = name.to_string();
        m.author.id = name.to_string();
        m
    });
    let rows = replies.collect();
    c.lookup_result(0, token, ResultView::Thread(root.clone(), rows));
}

#[test]
fn a_thread_selects_like_its_channel() {
    let replies = [
        ("Ola", "Kto idzie dziś?"),
        ("Maya", "Ja, [tędy](https://example.org/a) i ||po cichu||"),
        ("Ola", "Do zobaczenia"),
    ];
    let mut c = chat(1440, 900, &LAB);
    thread(&mut c, &replies);
    let spot = |c: &ChatScene, i, text, k| place(c, List::Thread, i, text, k);
    // Over the first message, a link and a covered spoiler: the thread
    // stays, nothing opens and nothing is uncovered.
    for ((i, a, k), (j, b, l), want) in [
        ((0, "Kto", 1), (0, "dziś", 4), "to idzie dziś"),
        ((0, "idzie", 0), (1, "tędy", 2), "idzie dziś?\nJa, tę"),
        ((1, "tędy", 3), (2, "zobaczenia", 3), "y i \nDo zob"),
        ((1, "Ja", 0), (1, "po cichu", 0), "Ja, tędy i "),
    ] {
        let (from, to) = (spot(&c, i, a, k), spot(&c, j, b, l));
        drag(&mut c, from, to);
        assert!(c.take_action().is_none() && !c.tools.is_open(), "{a} {b}");
        assert!(c.panel.open && c.flash(0).is_none(), "{a} {b}");
        assert_eq!(copied(&mut c).as_deref(), Some(want));
    }
    // One selection for the whole window, and it goes with the thread.
    let ends = ((10, "Ostatnia", 0), (10, "Ostatnia", 8));
    assert_eq!(dragged(&mut c, ends).as_deref(), Some("Ostatnia"));
    let word = spot(&c, 0, "idzie", 2);
    clicks(&mut c, word, 2);
    assert_eq!(copied(&mut c).as_deref(), Some("idzie"));
    c.close_channel_panel();
    c.advance(c.picked.now + 1);
    assert_eq!(copied(&mut c), None);
}
