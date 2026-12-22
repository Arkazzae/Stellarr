//! Blocks of code, long texts and links, as a reader uses them.
use super::listing::Plan;
use super::stops::Stop;
use super::tests::{paint, scene};
use super::*;
use crate::code::languages::Language;
use stellarr_ui::motion::Reduce;

fn lines(n: usize) -> String {
    let lines: Vec<_> = (1..=n).map(|n| format!("let a{n} = {n};")).collect();
    lines.join("\n")
}
fn fenced(source: &str) -> String {
    code::fenced("rs", source)
}
/// The first block's code and how it is laid out in the widest column.
fn plan(c: &ChatScene) -> Plan {
    let rich = c.room().messages[0].rich.as_ref().unwrap();
    let Block::Code {
        lang,
        source,
        listing,
    } = &rich.blocks[0]
    else {
        panic!()
    };
    let style = Type::default().within(c.geometry.w, c.geometry.h, false);
    listing.plan(lang, source, (0, 0), (560, style))
}
fn press(c: &mut ChatScene, button: Button) {
    c.follow_text(List::Front, 0, Hit::Button(0, button));
}
fn tall(c: &ChatScene) -> u32 {
    c.room().timeline.height(0)
}

/// `.att-code` of the web's page, measured in Chrome: how many lines, how
/// tall, and how tall once a long one is opened.
#[test]
fn a_block_of_code_is_as_tall_as_on_the_web() {
    let wide = format!("{}\n{}", lines(20), "x".repeat(200));
    for (window, source, folded, opened) in [
        ((1280, 900), lines(1), 84.14, None),
        ((1280, 900), lines(3), 124.42, None),
        ((1280, 900), lines(16), 386.25, None),
        ((1280, 900), "x".repeat(200), 92.14, None),
        ((1280, 900), lines(20), 426.39, None),
        ((1280, 900), lines(60), 426.39, Some(710.)),
        ((1280, 900), wide, 426.39, Some(534.95)),
        ((420, 900), lines(1), 85.59, None),
        ((420, 900), lines(16), 364.5, None),
        ((420, 900), lines(20), 408.59, None),
    ] {
        let mut c = scene(window.0, window.1, &[&fenced(&source)]);
        let near = |c: &ChatScene, want: f64| {
            let got = f64::from(plan(c).frame.height);
            assert!((got - want).abs() <= 0.5, "{got} for {want}");
        };
        near(&c, folded);
        if let Some(opened) = opened {
            press(&mut c, Button::More);
            near(&c, opened);
        }
    }
}

#[test]
fn an_opened_block_of_code_and_its_language_outlast_a_new_reading() {
    let source = lines(20);
    let mut c = scene(1280, 900, &[&fenced(&source)]);
    let folded = tall(&c);
    press(&mut c, Button::More);
    let opened = tall(&c);
    assert!(opened > folded);
    // The list has the block's own language lit, and Up picks another.
    press(&mut c, Button::Language);
    assert_eq!(c.asked_code(List::Front), Some((0, 0)));
    let asks = Stop::Code(0, Button::Language);
    assert_eq!(c.lit_language(List::Front, 0, asks), Some("Rust"));
    c.event(Event::Key(Key::Up), 0);
    c.event(Event::Key(Key::Enter), 0);
    assert_eq!(c.asked_code(List::Front), None);
    let name = |c: &ChatScene| {
        let row = &c.room().messages[0];
        row.word_name(Stop::Code(0, Button::Language)).unwrap()
    };
    let before = Language::all().position(|l| l == Language::Rust).unwrap() - 1;
    let picked = Language::all().nth(before).unwrap().label();
    assert!(name(&c).ends_with(picked));
    c.read_words_again(None, |_| true);
    assert_eq!(tall(&c), opened);
    assert!(name(&c).ends_with(picked));
    press(&mut c, Button::More);
    assert_eq!(tall(&c), folded);
    // The message keeps what it was sent with.
    press(&mut c, Button::Copy);
    assert_eq!(c.take_action(), Some(Action::Copy(source)));
}

#[test]
fn the_copy_button_says_so_for_a_while() {
    let mut c = scene(1280, 900, &[&fenced("a")]);
    press(&mut c, Button::Copy);
    let row = &c.room().messages[0];
    let name = || row.word_name(Stop::Code(0, Button::Copy)).unwrap();
    let mut s = Surface::recorder(800, 200);
    for (now, says) in [
        (1000, web!("attachment.codeCopied")),
        (2599, web!("attachment.codeCopied")),
        (2600, web!("attachment.copyCode")),
    ] {
        s.reset();
        s.frame(now, Reduce::Off);
        paint(row, &mut s, 560, Type::default());
        assert_eq!(name(), says, "at {now}");
    }
}

#[test]
fn code_scrolls_under_the_pointer_as_far_as_it_goes() {
    let source = format!("{}\n{}", lines(40), "x".repeat(200));
    let mut c = scene(1280, 900, &[&fenced(&source), "Dalej"]);
    let words = c.pick_words(List::Front).unwrap();
    let at = (words.left + 60, words.row_top(0) + 100);
    c.event(Event::Move(at.0, at.1), 0);
    let room = c.room().timeline.offset();
    let far = |c: &ChatScene| {
        let plan = plan(c);
        (plan.start(), plan.row(0).0)
    };
    let first = far(&c);
    assert!(c.event(Event::Aside(50), 0));
    assert!(c.event(Event::Scroll(30), 0));
    assert_eq!(far(&c), (first.0 - 50 * 64, first.1 - 30));
    c.event(Event::Scroll(100_000), 0);
    assert_eq!(c.room().timeline.offset(), room);
    let end = far(&c);
    c.event(Event::Aside(-100_000), 0);
    assert_eq!(far(&c), (first.0, end.1));
}

const SIX: &str = "raz\ndwa\ntrzy\ncztery\npięć\nsześć";
/// Forty lines of code, the last one long, over enough messages to scroll,
/// from their top.
fn long_room() -> ChatScene {
    let source = format!("{}\n{}", lines(40), "x".repeat(200));
    let code = fenced(&source);
    let mut c = scene(1280, 900, &[&code, SIX, SIX, SIX, SIX]);
    c.scroll_by(i64::MIN);
    c
}

#[test]
fn a_scroll_stays_where_it_began_until_it_rests() {
    let mut c = long_room();
    let words = c.pick_words(List::Front).unwrap();
    let (x, y) = (words.left + 60, words.row_top(0) + 100);
    let place = |c: &ChatScene| (plan(c).way(false).0, c.room().timeline.offset());
    c.event(Event::Move(x, y), 0);
    // In code past its end, and in the messages after a rest.
    c.event(Event::Scroll(100_000), 0);
    let end = plan(&c).way(false).1;
    assert_eq!(place(&c), (end, 0));
    c.event(Event::Scroll(10), 60);
    assert_eq!(place(&c), (end, 0));
    c.event(Event::Scroll(10), 200);
    assert_eq!(place(&c), (end, 10));
    // In the messages although there is code under the pointer.
    c.event(Event::Scroll(-4), 260);
    assert_eq!(place(&c), (end, 6));
    c.event(Event::Scroll(-4), 400);
    assert_eq!(place(&c), (end - 4, 6));
    // A wheel's next notch may take longer, unless the pointer goes away.
    c.event(Event::Wheel(4), 1000);
    c.event(Event::Wheel(4), 1400);
    assert_eq!(place(&c), (end, 6));
    c.event(Event::Move(x + 20, y), 1400);
    c.event(Event::Wheel(4), 1500);
    assert_eq!(place(&c), (end, 10));
}

#[test]
fn keys_scroll_the_code_that_has_the_keyboard() {
    use crate::smooth::{LINE_STEP, page_step, smooth_scrolling};
    let mut c = long_room();
    c.focus.focused = Some(Control::Words(0, Stop::View(0)));
    let place = |c: &ChatScene| {
        let laid = plan(c);
        let at = |across| i64::from(laid.way(across).0);
        (at(true), at(false), c.room().timeline.offset() as i64)
    };
    let key = |c: &mut ChatScene, key| {
        c.event(Event::Key(key), 0);
        place(c)
    };
    let page = page_step(plan(&c).view.height);
    let end = i64::from(plan(&c).way(false).1);
    assert_eq!(key(&mut c, Key::Right), (LINE_STEP, 0, 0));
    assert_eq!(key(&mut c, Key::Left), (0, 0, 0));
    assert_eq!(key(&mut c, Key::Down), (0, LINE_STEP, 0));
    c.event(Event::Text(" ".into()), 0);
    assert_eq!(place(&c), (0, end.min(LINE_STEP + page), 0));
    // Where the code ends the messages go on, there and back.
    assert_eq!(key(&mut c, Key::End), (0, end, 0));
    assert_eq!(key(&mut c, Key::Down), (0, end, LINE_STEP));
    assert_eq!(key(&mut c, Key::Home), (0, 0, LINE_STEP));
    assert_eq!(key(&mut c, Key::Home), (0, 0, 0));

    smooth_scrolling(true);
    assert_eq!(key(&mut c, Key::Right), (0, 0, 0));
    assert!(c.smooth_tick(75));
    assert!((1..LINE_STEP).contains(&place(&c).0));
    assert!(!c.smooth_tick(150));
    assert_eq!(place(&c), (LINE_STEP, 0, 0));
    smooth_scrolling(false);
}

/// A thumb is carried by the button that took it, also from outside the
/// code, and a press beside it turns a page.
#[test]
fn the_scrollbars_of_code_are_dragged() {
    let source = format!("{}\n{}", lines(40), "x".repeat(200));
    let mut c = scene(1280, 900, &[&fenced(&source)]);
    let at = |c: &ChatScene, across| plan(c).bar(across).unwrap().at;
    let words = c.pick_words(List::Front).unwrap();
    let (left, top) = (words.left, words.row_top(0));
    let foot = plan(&c).bar(true).unwrap();
    // Its right is the bar's down.
    let (x, y) = (left + foot.thumb().y + 5, top + foot.thumb().x + 4);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Down, 0);
    c.event(Event::Move(x + 30, y + 300), 0);
    assert_eq!(at(&c, true), foot.under(foot.thumb().y + 30));
    assert!(at(&c, true) > 0);
    c.event(Event::Up, 0);
    c.event(Event::Move(x + 90, y), 0);
    assert_eq!(at(&c, true), foot.under(foot.thumb().y + 30));

    let side = plan(&c).bar(false).unwrap();
    let (track, long) = (side.track(), side.thumb().height as i32);
    c.event(Event::Move(left + track.x + 4, top + track.y + long + 9), 0);
    c.event(Event::Down, 0);
    c.event(Event::Up, 0);
    assert_eq!(at(&c, false), side.paged(track.y + long + 9));
    c.event(Event::Key(Key::Copy), 0);
    assert_eq!(c.take_action(), None, "the presses selected nothing");
}

#[test]
fn a_place_in_code_is_found_where_it_is_scrolled_to() {
    let c = scene(1280, 900, &[&fenced("\tab\ncd")]);
    let laid = plan(&c);
    let style = c.appearance.style;
    let row = &c.room().messages[0];
    let cell = stellarr_ui::text::mono::run_advance("0", 13) as i64;
    // The tab is two cells wide, and is taken whole.
    let x = |halves: i64| listing::px(laid.start() + halves * cell / 2) + 1;
    for (line, halves, byte) in [(0, 1, 0), (0, 3, 1), (0, 4, 1), (0, 6, 2), (1, 2, 5)] {
        let y = laid.row(line).0 + 5;
        let found = row.place_at(560, style, (x(halves), y)).unwrap();
        assert_eq!(found.at.byte, byte, "{halves} half cells into {line}");
    }
    let wide = format!("{}end", "x".repeat(200));
    let mut c = scene(1280, 900, &[&fenced(&wide)]);
    let words = c.pick_words(List::Front).unwrap();
    let at = (words.left + 60, words.row_top(0) + 60);
    c.event(Event::Move(at.0, at.1), 0);
    c.event(Event::Aside(100_000), 0);
    let laid = plan(&c);
    let last = laid.view.x + laid.view.width as i32 - 1;
    let row = &c.room().messages[0];
    let found = row.place_at(560, style, (last, laid.row(0).0 + 5));
    assert_eq!(found.unwrap().at.byte, wide.len());
}

/// `.msg-long-text`: 12.8 em, 3 px and 21.2 px of the button.
#[test]
fn a_long_text_folds_and_stays_as_the_reader_left_it() {
    let text = |n: usize| vec!["Kolejny wiersz"; n].join("\n");
    let long = format!("{}\n[mapa](https://mapy.example)", text(20));
    for (body, all) in [(text(9), 9), (long, 21)] {
        let mut c = scene(1280, 900, &[&body]);
        let style = c.appearance.style;
        let height = |c: &ChatScene| c.room().messages[0].body_height(600, style);
        let stops = |c: &ChatScene| {
            let stops = c.row_words(0).into_iter().map(|(stop, _)| stop);
            stops.collect::<Vec<_>>()
        };
        assert_eq!(height(&c), 192 + 3 + 21);
        // What is folded away takes no keyboard.
        assert_eq!(stops(&c), [Stop::Fold(0)]);
        let folded = tall(&c);
        c.press_words(0, Stop::Fold(0));
        assert_eq!(height(&c), style.lines(all) + 3 + 21);
        assert!(tall(&c) > folded);
        assert_eq!(stops(&c).len(), if all == 9 { 1 } else { 2 });
        c.read_words_again(None, |_| true);
        assert_eq!(height(&c), style.lines(all) + 3 + 21);
        c.press_words(0, Stop::Fold(0));
        assert_eq!(tall(&c), folded);
    }
    let c = scene(1280, 900, &[&text(8)]);
    let row = &c.room().messages[0];
    let style = c.appearance.style;
    assert_eq!(row.body_height(600, style), style.lines(8));
    assert_eq!(c.row_words(0), []);
}

/// Whether there is anything to unfold comes from the height the row was
/// measured at, so a frame lays no short message out only to learn it.
#[test]
fn a_row_too_short_for_folded_words_is_not_laid_out_again() {
    let long = vec!["Kolejny wiersz"; 20].join("\n");
    let mut c = scene(1280, 900, &[&long]);
    assert_eq!(c.row_words(0).len(), 1);
    // Looked at, the words would still have their button.
    c.rooms[0].timeline.set_height(0, Tall::px(60));
    assert_eq!(c.row_words(0), []);
}

#[test]
fn a_link_opens_at_once_unless_its_words_name_another_place() {
    let to = "https://example.org/mapa";
    let mut c = scene(1280, 900, &["Cześć"]);
    for shown in [
        "mapa",
        to,
        "example.org",
        "www.example.org/mapa",
        "Node 2.0",
        "np. tu",
    ] {
        c.follow_link(to.into(), shown);
        assert_eq!(c.take_action(), Some(Action::OpenWeb(to.into())), "{shown}");
        assert!(!c.tools.is_open());
    }
    for shown in [
        "https://example.org",
        "HTTPS://bank.example",
        "bank.example",
        "bank.example/mapa",
    ] {
        c.follow_link(to.into(), shown);
        assert_eq!(c.take_action(), None, "{shown}");
        assert!(c.tools.is_open(), "{shown}");
        c.event(Event::Key(Key::Escape), 0);
    }
    // An invite to this very server stays in the app.
    c.signed_in_to("https://czat.example");
    c.follow_link("https://czat.example/invite/abc123".into(), "tu");
    assert!(c.sheet.open && !c.tools.is_open());
}
