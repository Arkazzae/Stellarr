use super::*;

const WORDS: &str = "Ada pisze\ndo mnie";

fn under(at: usize) -> Under<'static> {
    Under::new(WORDS, 0, at, false)
}
fn picked((from, to): (usize, usize)) -> &'static str {
    &WORDS[from.min(to)..from.max(to)]
}

#[test]
fn presses_close_in_time_and_place_take_a_word_and_then_the_line() {
    let mut clicks = Clicks::default();
    let mut press = |place, now, at| {
        clicks.hear(&Event::Down, Some(place), now);
        picked(clicks.press(&under(at)))
    };
    assert_eq!(press((50, 9), 0, 5), "");
    assert_eq!(press((52, 8), 500, 5), "pisze");
    // A line goes with its break.
    assert_eq!(press((52, 8), 900, 5), "Ada pisze\n");
    assert_eq!(press((52, 8), 1300, 14), "do mnie");
    // Later, or elsewhere, a press is the first again.
    assert_eq!(press((52, 8), 1801, 5), "");
    assert_eq!(press((55, 8), 1900, 5), "");
}

#[test]
fn a_held_press_goes_on_by_what_it_took() {
    let mut clicks = Clicks::default();
    let mut press = || {
        clicks.hear(&Event::Down, Some((50, 9)), 0);
        clicks.press(&under(5))
    };
    press();
    assert_eq!(press(), (4, 9));
    // On to a word after it, and back over it to one before.
    assert_eq!(clicks.drag(&under(14)), (4, WORDS.len()));
    assert_eq!(clicks.drag(&under(1)), (9, 0));
    assert_eq!(clicks.drag(&under(6)), (4, 9));
}
