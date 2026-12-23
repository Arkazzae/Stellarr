use super::*;
use crate::editor::Clicks;

fn typing(body: &str, area: Option<Area>) -> Entry<u8> {
    let draft = Draft {
        body: body.into(),
        caret: body.len(),
        ..Draft::default()
    };
    Entry {
        area,
        ..Entry::new(0, Some(&draft), "Nazwa", Face::regular(14))
    }
}
/// Lines of 21 px in a box with `pad` over and under them.
fn area(pad: i32) -> Option<Area> {
    Some(Area {
        pitch: 2100,
        pad,
        down: 0,
        corner: false,
    })
}

#[test]
fn a_press_puts_the_caret_where_it_lands() {
    let r = Rect::new(100, 20, 120, 40);
    let e = typing("Kanał o grach", None);
    assert_eq!(e.at(r, false, 90, 30), 0);
    assert_eq!(e.at(r, false, 219, 30), e.body.len());
    let half = Face::regular(14).width("Kanał") as i32;
    assert_eq!(&e.body[..e.at(r, false, 100 + half, 30)], "Kanał");
    // Text wider than the field is pushed left while the caret is at its
    // end, and a press counts from there.
    let long = typing(&"słowo ".repeat(12), None);
    let last = long.body.len();
    assert!(long.at(r, true, 218, 30) > last - 3);
    assert!(long.at(r, false, 218, 30) < last / 2);
    // Capitals are only how it looks.
    let caption = Entry {
        upper: true,
        ..typing("gry łącznie", None)
    };
    assert_eq!(caption.at(r, false, 500, 30), caption.body.len());
}
/// What a double click there takes.
fn twice(e: &Entry<u8>, r: Rect, at: (i32, i32)) -> &str {
    let mut clicks = Clicks::default();
    clicks.hear(&Event::Move(at.0, at.1), 0);
    for _ in 0..2 {
        clicks.hear(&Event::Down, 0);
    }
    let (from, to) = clicks.press(&e.under(r, false, at));
    &e.body[from..to]
}
#[test]
fn a_double_click_takes_the_word_of_the_letter_it_is_on() {
    let r = Rect::new(100, 20, 120, 40);
    let face = Face::regular(14);
    // The caret would go after the word's last letter.
    let on = |text: &str| (100 + face.width(text) as i32 - 1, 30);
    assert_eq!(twice(&typing("gra w grze", None), r, on("gra")), "gra");
    let caption = Entry {
        upper: true,
        ..typing("gra w grze", None)
    };
    assert_eq!(twice(&caption, r, on("GRA")), "gra");
    // Beside a line that goes on in the next it is the line's last word, and
    // not the space it breaks at.
    let room = face.width("raz dwa") + 2;
    let r = Rect::new(100, 20, room, 84);
    let area = typing("raz dwa trzy", area(0));
    assert_eq!(twice(&area, r, (99 + room as i32, 25)), "dwa");
    assert_eq!(twice(&area, r, (102, 50)), "trzy");
    // Dots tell nothing of the words behind them.
    let draft = Draft::kept("dwa słowa");
    let dots = Entry::masked(0, &draft, face);
    assert_eq!(twice(&dots, r, (102, 30)), dots.body);
    let all = unmasked(&draft, (0, dots.body.len()));
    assert_eq!(all, (0, draft.body.len()));
}
#[test]
fn a_textarea_breaks_after_spaces_and_where_it_was_told_to() {
    let room = Face::regular(14).width("trzy cztery") - 1;
    let e = typing("raz   dwa trzy   cztery\n\n  pięć  ", area(0));
    let lines = e.lines(room);
    let said: Vec<_> = lines.iter().map(|l| &e.body[l.clone()]).collect();
    assert_eq!(said.concat(), e.body.replace('\n', ""));
    // The spaces a line ends in hang over its end; the ones a paragraph
    // begins or ends in stand where they were typed.
    assert!(
        said.contains(&"trzy   ") && said.contains(&"cztery"),
        "{said:?}"
    );
    assert_eq!(said[said.len() - 2..], ["", "  pięć  "]);
    // A word longer than the line is cut, and a stray return ends too.
    let long = typing(&"Ż".repeat(40), area(0));
    assert!(long.lines(room).len() > 2);
    assert_eq!(typing("a\rb", area(0)).lines(room).len(), 3);
}
/// What stands before the caret once `key` has moved it.
fn after(e: &Entry<u8>, r: Rect, key: Key) -> &str {
    &e.body[..e.along(r, key)]
}
#[test]
fn a_caret_goes_by_the_lines_of_a_textarea() {
    let r = Rect::new(0, 0, Face::regular(14).width("trzy cztery") - 1, 200);
    let mut e = typing("trzy cztery\npięć", area(10));
    assert_eq!(after(&e, r, Key::Home), "trzy cztery\n");
    e.caret = after(&e, r, Key::Up).len();
    assert_eq!(e.caret_line(&e.lines(r.width)), 1);
    e.caret = after(&e, r, Key::Up).len();
    assert!(e.caret <= "trzy".len());
    // The end of a line that goes on is before its space: after it the caret
    // stands on the next one.
    assert_eq!(after(&e, r, Key::End), "trzy");
    assert_eq!(after(&e, r, Key::Up), "");
    e.caret = e.body.len();
    assert_eq!(after(&e, r, Key::Down), e.body);
    // A press past a line's end stays on it, and one under the last line
    // lands on that.
    assert_eq!(e.at(r, true, 500, 15), "trzy".len());
    assert_eq!(e.at(r, true, 500, 190), e.body.len());
}
#[test]
fn a_textarea_scrolls_only_as_far_as_its_caret_needs() {
    // Three lines and a bit fit.
    let r = Rect::new(0, 0, 200, 86);
    let mut e = typing("1\n2\n3\n4\n5\n6", area(11));
    let scrolled = |e: &mut Entry<u8>, down| {
        e.area.as_mut().unwrap().down = down;
        e.reveal(r)
    };
    let end = scrolled(&mut e, 0);
    assert!(end > 0 && scrolled(&mut e, end) == end);
    // The line over the caret's is in sight already.
    e.caret = "1\n2\n3\n4\n5".len();
    assert_eq!(scrolled(&mut e, end), end);
    e.caret = 0;
    assert!(scrolled(&mut e, end) < 21);
    // A press counts from what is scrolled away.
    scrolled(&mut e, 42);
    assert_eq!(&e.body[..e.at(r, true, 0, 12)], "1\n2\n");
    // The wheel stops at both ends, and there leaves the turn to the pane.
    assert_eq!(e.rolled(r, 1000), Some(6 * 21 + 22 - 86));
    assert_eq!(e.rolled(r, -1000), Some(0));
    scrolled(&mut e, 0);
    assert_eq!(e.rolled(r, -10), None);
    // Its scrollbar is there while there is something to scroll, and the
    // words make room for it.
    assert!(e.bar(r).is_some());
    let short = typing("1\n2\n3", area(11));
    assert!(short.bar(r).is_none() && short.rolled(r, 10).is_none());
}
#[test]
fn a_long_view_scrolls_to_the_stop_reached() {
    let stop = |y| Stop {
        at: Rect::new(10, y, 50, 30),
        hit: y,
        off: false,
        group: "",
        scrolls: true,
        list: None,
        said: Said::button("x"),
    };
    let card = Card {
        at: Rect::new(0, 0, 200, 200),
        full: false,
        radius: 16,
        ground: ROOM,
        line: LINE,
        pieces: vec![],
        stops: vec![stop(20), stop(190), stop(400)],
        view: Rect::new(0, 40, 200, 100),
        wheel: Rect::new(0, 40, 200, 100),
        max: 300,
        title: String::new(),
        detail: String::new(),
        picture: Rect::default(),
    };
    // Above it, below it, and further than it goes.
    assert_eq!(card.reveal(&card.stops[0], 50), 26);
    assert_eq!(card.reveal(&card.stops[1], 50), 134);
    assert_eq!(card.reveal(&card.stops[2], 50), 300);
    // One taller than the view shows its top and stays there.
    let tall = Stop {
        at: Rect::new(10, 60, 50, 150),
        ..stop(0)
    };
    assert_eq!(card.reveal(&tall, 50), 66);
    let there = Stop {
        at: Rect::new(10, 44, 50, 150),
        ..stop(0)
    };
    assert_eq!(card.reveal(&there, 66), 66);
    // What is out of sight takes no press.
    assert!(card.stop(20, 25).is_none());
    assert!(card.stop(20, 195).is_none());
}
#[test]
fn dashes_go_round_the_box_and_leave_gaps() {
    let mut s = Surface::new(60, 40);
    dashed(&mut s, Rect::new(5, 5, 50, 30), 10, Color::rgb(255, 0, 0));
    let red = |x: usize, y: usize| s.pixels()[(y * 60 + x) * 4] > 128;
    let top: Vec<_> = (15..45).map(|x| red(x, 5)).collect();
    assert!(top.iter().any(|on| *on) && top.iter().any(|on| !on));
    let bottom = (15..45).filter(|&x| red(x, 34)).count();
    assert_eq!(bottom, top.iter().filter(|on| **on).count());
    // Nothing inside, and each corner has some of its arc.
    assert!((8..52).all(|x| !red(x, 20)));
    for (x0, y0) in [(5, 5), (45, 5), (5, 25), (45, 25)] {
        let arc = (0..10).flat_map(|y| (0..10).map(move |x| (x0 + x, y0 + y)));
        assert!(arc.filter(|&(x, y)| red(x, y)).count() > 2, "{x0} {y0}");
    }
}
#[test]
fn a_short_dialog_is_as_tall_as_what_it_holds_and_scrolls_in_a_short_window() {
    let lay = |(w, h): (u32, u32), tall: u32, answers: bool, scroll: i32| {
        let fit = Fit::on(Screen::of(w, h), 448, 64);
        let deed = |label: &str| Deed::new(Place::Foot, Look::Plain, label);
        let foot = [(1, deed("Nie")), (2, deed("Tak"))];
        let short = Short {
            title: "Tytuł",
            detail: "Zdanie",
            close: (0, false),
            foot: foot.into_iter().filter(|_| answers).collect(),
            scroll,
        };
        fit.short(short, |p| {
            let r = Rect::new(p.x, p.top(), p.w, tall);
            p.stop(r, 3, false, Said::button("Treść"));
            p.skip(tall)
        })
    };
    let at = |card: &Card<u8>, hit: u8| card.find(&hit).unwrap().at;
    // The edge, 24 px, lines of 25 and 20.3 with 6 between them, 20 px, the
    // body and the answers' 90: 287.3 px from 306.35, on whole ones.
    let card = lay((1440, 900), 100, true, 0);
    assert_eq!(card.at, Rect::new(496, 306, 448, 288));
    assert_eq!(card.max, 0);
    assert_eq!(at(&card, 3), Rect::new(521, 403, 398, 100));
    assert_eq!(at(&card, 1), Rect::new(521, 527, 193, 42));
    assert_eq!(at(&card, 2), Rect::new(726, 527, 193, 42));
    // Without answers the body keeps their air to the edge.
    let card = lay((1440, 900), 100, false, 0);
    assert_eq!(foot(card.at) - foot(at(&card, 3)), 25);
    // A phone's fills the window, its answers at the foot.
    let card = lay((390, 844), 100, true, 0);
    assert_eq!(card.at, Rect::new(0, 0, 390, 844));
    assert_eq!(at(&card, 2), Rect::new(201, 784, 173, 44));
    // Scrolled to its end, the body stands over the answers.
    let card = lay((1440, 300), 400, true, 1000);
    assert_eq!(card.at.height, 236);
    assert!(card.max > 0 && card.stops[1].scrolls);
    assert_eq!(foot(at(&card, 3)) + 8, foot(card.view));
    assert!(foot(card.view) < at(&card, 1).y);
}
/// As Chrome shares 430 and 388 px between "Anuluj" and "Utwórz".
#[test]
fn the_buttons_of_a_foot_share_what_their_borders_leave() {
    let two = [Look::Plain, Look::Primary];
    assert_eq!(shares(430, 10, &two), [(0, 211), (221, 209)]);
    assert_eq!(shares(388, 12, &two), [(0, 189), (201, 187)]);
    // Parts of a pixel go where the edges between them round to.
    let three = [Look::Plain; 3];
    assert_eq!(shares(100, 0, &three), [(0, 33), (33, 34), (67, 33)]);
    assert_eq!(shares(300, 12, &[Look::Destroy]), [(0, 300)]);
}

#[test]
fn what_is_composed_stands_at_the_caret_until_it_is_typed() {
    let r = Rect::new(100, 20, 300, 40);
    let mut e = typing("raz trzy", None);
    e.caret = 4;
    e.picked = 0..4;
    let plain = e.caret_foot(r);
    let e = e.composing("dwa ");
    assert_eq!((e.body.as_str(), e.caret), ("raz dwa trzy", 8));
    assert!(e.composed == (4..8) && e.picked.is_empty());
    let (x, y) = e.caret_foot(r);
    assert!(x > plain.0 && y == plain.1 && r.contains(x, y));
    // In a textarea the place goes down with the caret's line.
    let mut e = typing("raz\ndwa", area(11));
    let last = e.caret_foot(r).1;
    e.caret = 0;
    assert_eq!(last - e.caret_foot(r).1, 21);
}
