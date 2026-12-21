use super::*;

fn at(pointer: Option<(i32, i32)>) -> Anchor {
    Anchor {
        field: Rect::new(400, 100, 26, 26),
        window: (1000, 700),
        pointer,
    }
}
fn press(c: &mut Colour, p: (i32, i32)) -> Tint {
    c.event(&Event::Down, &at(Some(p)))
}

#[test]
fn a_code_comes_back_as_it_was() {
    for code in [
        "#000000", "#ffffff", "#808080", "#8b7cf6", "#e5484d", "#1db954", "#010203", "#fe00ff",
        "#c0a001",
    ] {
        assert_eq!(Colour::open(code).hex(), code);
    }
    // Not a code: it starts from the accent.
    assert_eq!(Colour::open("blue").hex(), "#8b7cf6");
}

#[test]
fn a_drag_goes_on_past_the_edge_and_a_grey_keeps_its_hue() {
    let mut c = Colour::open("#1db954");
    let square = at(None).laid().square;
    let middle = (square.x + 100, square.y + 70);
    assert_eq!(press(&mut c, middle), Tint::Changed);
    let green = c.hex();
    let end = square.x + square.width as i32;
    c.event(&Event::Move(square.x - 90, square.y - 90), &at(None));
    assert_eq!(c.hex(), "#ffffff");
    c.event(&Event::Move(end + 90, square.y - 90), &at(None));
    let pure = c.color();
    assert!(
        pure.g == 255 && pure.r == 0,
        "the green it was dragged from"
    );
    c.event(&Event::Move(middle.0, middle.1), &at(None));
    assert_eq!(c.hex(), green);
    assert_eq!(c.event(&Event::Up, &at(None)), Tint::Used);
    let outside = Event::Move(square.x - 90, square.y);
    assert_eq!(c.event(&outside, &at(None)), Tint::Ignored);
    assert_eq!(c.hex(), green);
}

#[test]
fn a_typed_code_counts_once_it_is_whole() {
    let mut c = Colour::open("#1db954");
    let code = at(None).laid().code;
    press(&mut c, (code.x + 5, code.y + 5));
    let mut send = |e: Event| (c.event(&e, &at(None)), c.hex());
    send(Event::Key(Key::SelectAll));
    let half = send(Event::Text("e54xyz".into()));
    assert_eq!(half, (Tint::Used, "#1db954".into()));
    let whole = send(Event::Text("84d".into()));
    assert_eq!(whole, (Tint::Changed, "#e5484d".into()));
    assert_eq!(send(Event::Key(Key::Enter)).0, Tint::Closed);
}

#[test]
fn the_card_stays_inside_the_window() {
    for (x, y) in [(0, 0), (990, 0), (0, 680), (990, 680)] {
        let anchor = Anchor {
            field: Rect::new(x, y, 26, 26),
            ..at(None)
        };
        let card = anchor.laid().card;
        assert!(card.x >= 0 && card.x + card.width as i32 <= 1000);
        assert!(card.y >= 0 && foot(card) <= 700);
        assert!(card.intersection(anchor.field).is_none());
    }
}
