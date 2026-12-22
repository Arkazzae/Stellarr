use super::super::tests::{channel, press, rect, tap, thread};
use crate::social::EmojiField;
use crate::*;

const GRIN: &str = "😀";

fn body(c: &ChatScene) -> &str {
    &c.room().draft.body
}
/// The middle of the open grid, over its tiles.
fn middle(c: &ChatScene) -> (i32, i32) {
    let r = c.field_emoji_place().rect;
    (r.x + r.width as i32 / 2, r.y + r.height as i32 / 2)
}
fn tile(c: &ChatScene, value: &str) -> Option<Rect> {
    let tiles = c.emoji.tiles(c.field_emoji_place());
    tiles.into_iter().find(|t| t.0 == value).map(|t| t.1)
}
fn pick(c: &mut ChatScene, value: &str) {
    let at = tile(c, value).unwrap_or_else(|| panic!("{value} is out of sight"));
    press(c, at)
}

#[test]
fn a_notch_of_the_wheel_moves_the_grid_by_its_own_length() {
    // The wheel reaches the grid as many small steps, each a few pixels.
    crate::smooth_scrolling(true);
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    let (x, y) = middle(&c);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Wheel(100), 0);
    for now in (0..400).step_by(16) {
        c.smooth_tick(now);
    }
    let scrolled = c.emoji.scrolled();
    crate::smooth_scrolling(false);
    assert_eq!(scrolled, 100);
}

#[test]
fn a_pick_leaves_the_grid_open_and_the_keys_in_the_field() {
    let mut c = channel(1280, 800);
    c.event(Event::Text("Hej".into()), 0);
    tap(&mut c, Control::Emoji);
    // The search has the keys until something is picked.
    assert!(c.focus.focused.is_none() && !c.pastes_files());
    pick(&mut c, GRIN);
    assert_eq!(body(&c), "Hej 😀 ");
    assert!(c.emoji.is_open() && c.pastes_files());
    c.event(Event::Text("i".into()), 0);
    assert_eq!(body(&c), "Hej 😀 i");
    pick(&mut c, GRIN);
    assert_eq!(body(&c), "Hej 😀 i 😀 ");
    // Enter sends what the field holds, not another emoji.
    c.event(Event::Key(Key::Enter), 0);
    assert!(matches!(c.take_action(), Some(Action::Send(..))));
}

#[test]
fn a_word_being_composed_keeps_the_keys_and_the_grid() {
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    c.event(Event::Preedit("uśm".into()), 0);
    for key in [Key::Escape, Key::Enter, Key::Down] {
        c.event(Event::Key(key), 0);
        assert!(c.emoji.is_open() && body(&c).is_empty());
    }
    // It is in the search and nowhere else.
    assert!(c.preedit.is_empty());
    c.event(Event::Preedit(String::new()), 0);
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.emoji.is_open());
}

#[test]
fn a_repeated_pick_stays_under_the_pointer_as_the_recents_change() {
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    let (x, y) = middle(&c);
    c.event(Event::Move(x, y), 0);
    c.event(Event::Scroll(1000), 0);
    let place = c.field_emoji_place();
    let tiles = c.emoji.tiles(place);
    let low = |t: &&(_, Rect)| t.1.y > place.rect.y + 150;
    let (value, before) = *tiles.iter().find(low).unwrap();
    pick(&mut c, value);
    // The recents came in above it and pushed nothing down.
    assert_eq!(tile(&c, value), Some(before));
}

#[test]
fn escape_and_a_press_outside_close_the_grid() {
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.emoji.is_open());
    assert_eq!(c.focus.focused, Some(Control::Emoji));
    // The smiley opens it and closes it.
    tap(&mut c, Control::Emoji);
    assert!(c.emoji.is_open());
    tap(&mut c, Control::Emoji);
    assert!(!c.emoji.is_open());
    // A press beside it closes it and still does what it was for.
    tap(&mut c, Control::Emoji);
    tap(&mut c, Control::Channel(1));
    assert!(!c.emoji.is_open());
    assert_eq!(c.active, 1);
}

#[test]
fn the_grid_leaves_with_its_field() {
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    c.active = 1;
    c.event(Event::Leave, 0);
    assert!(!c.emoji.is_open(), "another channel");
    tap(&mut c, Control::Emoji);
    c.activate(Control::CodeMode);
    c.event(Event::Leave, 0);
    assert!(!c.emoji.is_open(), "code");
}

#[test]
fn what_lies_under_the_grid_is_not_pointed_at() {
    let mut c = channel(1280, 800);
    tap(&mut c, Control::Emoji);
    let (x, y) = middle(&c);
    c.event(Event::Move(x, y), 0);
    assert_eq!(c.hit(), None);
    // Neither does its wheel reach the messages, at the list's end too.
    let at = c.room().timeline.offset();
    c.event(Event::Scroll(-400), 0);
    assert_eq!(c.room().timeline.offset(), at);
}

#[test]
fn the_grid_stands_on_its_field_or_as_a_sheet() {
    for (w, h) in [(1280, 800), (1000, 700)] {
        let mut c = channel(w, h);
        tap(&mut c, Control::Emoji);
        let (place, field) = (c.field_emoji_place(), c.geometry.field);
        let r = place.rect;
        assert_eq!((r.width, r.height), (392, 438), "{w}");
        assert_eq!(r.x + r.width as i32, field.x + field.width as i32, "{w}");
        assert_eq!(r.y + r.height as i32, field.y, "{w}");
        assert_eq!(place.columns(), 9, "{w}");
    }
    // A sheet over the field, and lower while its search has the keys.
    let mut c = channel(400, 800);
    tap(&mut c, Control::Emoji);
    let r = c.field_emoji_place().rect;
    assert_eq!((r.x, r.width, r.y + r.height as i32), (12, 376, 788));
    pick(&mut c, GRIN);
    let r = c.field_emoji_place().rect;
    assert_eq!(r.y + r.height as i32, 712);
    // A press beside the sheet only closes it.
    tap(&mut c, Control::Attach);
    assert!(!c.emoji.is_open() && !c.plus_open());
    tap(&mut c, Control::Attach);
    assert!(c.plus_open());
}

#[test]
fn a_thread_picks_into_its_own_field() {
    let mut c = thread(1280, 800);
    let smiley = |c: &ChatScene| {
        let laid = c.thread_box(c.thread_rect());
        let mut slots = laid.slots.iter();
        slots.find(|s| s.0 == Control::Emoji).unwrap().1
    };
    let at = smiley(&c);
    press(&mut c, at);
    assert!(c.emoji.is_open());
    pick(&mut c, GRIN);
    pick(&mut c, GRIN);
    c.event(Event::Text("ok".into()), 0);
    assert_eq!(body(&c), "");
    assert_eq!(c.thread_draft().unwrap().body, "😀 😀 ok");
    c.event(Event::Key(Key::Escape), 0);
    assert!(!c.emoji.is_open() && c.panel.reading());
    let at = smiley(&c);
    press(&mut c, at);
    assert!(c.emoji.is_open());
    // The channel's smiley is beside this grid: it opens its own.
    let own = rect(&c, Control::Emoji);
    if let Some(own) = own {
        press(&mut c, own);
        let channel = |f: &EmojiField| matches!(f, EmojiField::Room(p) if p.thread.is_none());
        assert!(c.emoji.field().is_none_or(channel));
    }
}

#[test]
fn a_category_glides_there_and_then_the_window_rests() {
    use stellarr_ui::motion::Reduce;
    let mut c = channel(1280, 800);
    // The caret in the grid's search blinks on its own.
    c.steady_caret();
    let mut s = Surface::new(1280, 800);
    s.frame(1000, Reduce::Off);
    c.draw(&mut s);
    tap(&mut c, Control::Emoji);
    // It comes in, and rests.
    s.frame(1020, Reduce::Off);
    c.draw(&mut s);
    assert!(s.next_frame().is_some());
    s.frame(1400, Reduce::Off);
    c.draw(&mut s);
    assert_eq!(s.next_frame(), None);
    let still = s.pixels().to_vec();
    // The last category but one, some thousands of pixels down.
    let r = c.field_emoji_place().rect;
    press(&mut c, Rect::new(r.x + 5, r.y + 52 + 4 + 7 * 32, 30, 30));
    assert!(c.emoji.scrolled() > 1000);
    c.event(Event::Leave, 0);
    s.frame(1410, Reduce::Off);
    c.draw(&mut s);
    // A list this long takes over half a second.
    s.frame(1800, Reduce::Off);
    c.draw(&mut s);
    assert!(s.next_frame().is_some());
    assert!(s.pixels() != still);
    s.frame(3000, Reduce::Off);
    c.draw(&mut s);
    assert_eq!(s.next_frame(), None);
}
