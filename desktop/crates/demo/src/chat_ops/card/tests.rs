use super::*;

fn typing(body: &str, area: Option<u32>) -> Entry<u8> {
    Entry {
        hit: 0,
        body: body.into(),
        caret: body.len(),
        picked: 0..0,
        hint: "Nazwa".into(),
        face: Face::regular(14),
        hint_face: Face::regular(14),
        upper: false,
        area,
    }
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
#[test]
fn a_textarea_breaks_where_it_was_told_to_and_keeps_the_caret_in_sight() {
    let r = Rect::new(0, 0, 90, 42);
    let mut e = typing("raz dwa trzy cztery\n\npięć", Some(2100));
    let lines = e.lines(r.width);
    assert!(lines.len() >= 4, "{lines:?}");
    assert_eq!(&e.body[lines.last().unwrap().clone()], "pięć");
    // Two lines fit: the last two while it has the keyboard, the first two
    // while it has not.
    assert_eq!(e.at(r, true, 80, 30), e.body.len());
    assert_eq!(e.at(r, false, 0, 5), 0);
    e.caret = 0;
    assert_eq!(e.at(r, true, 0, 5), 0);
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
        let full = w < 768;
        let fit = Fit {
            full,
            window: Rect::new(0, 0, w, h),
            wide: if full { w } else { 448 },
            spare: 64,
        };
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
    // body and the answers' 90.
    let card = lay((1440, 900), 100, true, 0);
    assert_eq!(card.at, Rect::new(496, 307, 448, 287));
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
