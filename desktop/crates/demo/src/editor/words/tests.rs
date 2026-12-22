use super::*;
use crate::editor::{Draft, Hand};
use System::{Linux, Mac, Windows};
use stellarr_ui::{
    input::{Far, Key},
    paint::Rect,
};

/// `text` with the bar at the caret, as Chrome's own tests write it.
fn split(text: &str) -> (String, usize) {
    let at = text.find('|').expect("a caret");
    (text.replace('|', ""), at)
}
fn marked(mut text: String, at: usize) -> String {
    text.insert(at, '|');
    text
}
fn on(text: &str, system: System) -> String {
    let (text, at) = split(text);
    let to = after(&text, at, system);
    marked(text, to)
}
fn back(text: &str) -> String {
    let (text, at) = split(text);
    let to = before(&text, at);
    marked(text, to)
}
/// All the stops from the start of `text` to its end.
fn stops(text: &str, system: System) -> String {
    let (mut at, mut all) = (0, vec![]);
    while at < text.len() {
        at = after(text, at, system);
        all.push(at);
    }
    let mut marked = text.to_owned();
    all.into_iter().rev().for_each(|at| marked.insert(at, '|'));
    marked
}
/// The same from its end to its start.
fn stops_back(text: &str) -> String {
    let (mut at, mut marked) = (text.len(), text.to_owned());
    while at > 0 {
        at = before(text, at);
        marked.insert(at, '|');
    }
    marked
}

// What these say is what `visible_units_word_test.cc` says.
#[test]
fn a_stop_after_is_a_words_end_and_on_windows_the_next_ones_start() {
    for system in [Linux, Mac] {
        assert_eq!(stops("(1) abc def", system), "(|1|)| abc| def|");
        assert_eq!(on("(1) a|bc def", system), "(1) abc| def");
        assert_eq!(on("abc |😂😂 def", system), "abc 😂😂| def");
    }
    assert_eq!(stops("(1) abc def", Windows), "(|1|) |abc |def|");
    assert_eq!(on("(1) a|bc def", Windows), "(1) abc |def");
    assert_eq!(on("abc |😂 def", Windows), "abc 😂 |def");
}

#[test]
fn a_stop_before_is_a_words_start_everywhere() {
    assert_eq!(stops_back("(1) abc def"), "|(|1|) |abc |def");
    assert_eq!(back("abc d|ef"), "abc |def");
    assert_eq!(back("abc ((())) |def"), "abc |((())) def");
    assert_eq!(back("abc |32.3 def"), "|abc 32.3 def");
}

#[test]
fn marks_in_a_row_are_one_stop() {
    assert_eq!(stops("abc...def", Linux), "abc|...|def|");
    assert_eq!(on("abc.|..def", Linux), "abc...|def");
    assert_eq!(stops("abc ((())) def", Linux), "abc| ((()))| def|");
    assert_eq!(stops("abc 32.3 def", Linux), "abc| 32.3| def|");
    // A colon and a point part words, but not the digits round a point.
    assert_eq!(stops("a:b.c", Linux), "a|:|b|.|c|");
    // Letters with a mark in them are one word, and so are those joined by _.
    assert_eq!(stops("don't snake_case", Linux), "don't| snake_case|");
    assert_eq!(stops("Zażółć gęślą", Linux), "Zażółć| gęślą|");
}

#[test]
fn the_end_of_a_line_is_a_stop() {
    assert_eq!(stops("abc\ndef", Linux), "abc|\n|def|");
    assert_eq!(stops_back("abc\ndef"), "|abc|\n|def");
    // Marks after spaces are a stop on Windows, before a line's end too.
    assert_eq!(on("|    {\n", Windows), "    |{\n");
    assert_eq!(on("    |{\n", Windows), "    {|\n");
    assert_eq!(on("foo|\n    {\n", Windows), "foo\n    |{\n");
    assert_eq!(on("|\n   .", Windows), "\n   |.");
    assert_eq!(on("|\n.", Windows), "\n|.");
    assert_eq!(stops("{\nhello\n}", Windows), "{|\n|hello|\n|}|");
    assert_eq!(stops("foo{ { bar} }", Windows), "foo|{ |{ |bar|} |}|");
}

#[test]
fn nothing_lies_past_the_ends() {
    for system in [Linux, Windows] {
        assert_eq!((after("", 0, system), after("ab", 2, system)), (0, 2));
    }
    assert_eq!((before("", 0), before("  ", 2)), (0, 0));
    // Spaces at the end are not skipped with the word before them.
    assert_eq!(on("|abc   ", Windows), "abc|   ");
    assert_eq!(on("abc|   ", Windows), "abc   |");
}

/// A field of these words, whose lines all fit it.
fn keyed(d: &mut Draft, far: Far, extend: bool) -> (usize, Range<usize>) {
    let r = Rect::new(0, 0, 900, 400);
    d.key_at(r, Hand::PLAIN, Key::Far(far), extend);
    (d.caret, d.selection())
}

#[test]
fn a_field_goes_by_words_paragraphs_and_to_the_ends_of_its_text() {
    let mut d = Draft::kept("Ada pisze\n\ndo Emila, i Mai");
    let mut go = |far, extend| keyed(&mut d, far, extend);
    assert_eq!(go(Far::WordLeft, false), (23, 23..23));
    assert_eq!(go(Far::WordLeft, true), (21, 21..23));
    // An empty line is a paragraph too.
    assert_eq!(go(Far::ParagraphUp, false).0, 10);
    assert_eq!(go(Far::ParagraphUp, false).0, 0);
    assert_eq!(go(Far::ParagraphDown, false).0, 10);
    assert_eq!(go(Far::Bottom, true), (26, 10..26));
    assert_eq!(go(Far::Top, false).0, 0);
    let word = if System::HERE == Windows { 4 } else { 3 };
    assert_eq!(go(Far::WordRight, true), (word, 0..word));
}

#[test]
fn a_field_erases_words_and_lines_and_each_comes_back_by_itself() {
    let mut d = Draft::kept("Ada pisze\ndo Emila, i Mai");
    d.remember();
    let undo = |d: &mut Draft| {
        d.key_at(Rect::default(), Hand::PLAIN, Key::Undo, false);
    };
    keyed(&mut d, Far::EraseWord, false);
    assert_eq!(d.body, "Ada pisze\ndo Emila, i ");
    keyed(&mut d, Far::EraseWord, false);
    assert_eq!(d.body, "Ada pisze\ndo Emila, ");
    undo(&mut d);
    assert_eq!(d.body, "Ada pisze\ndo Emila, i ");
    undo(&mut d);
    // What is selected goes alone.
    d.pick((22, 25));
    keyed(&mut d, Far::EraseWord, false);
    assert_eq!(d.body, "Ada pisze\ndo Emila, i ");
    keyed(&mut d, Far::EraseLine, false);
    assert_eq!(d.body, "Ada pisze\n");
    // From the line's own start its break does.
    keyed(&mut d, Far::EraseLine, false);
    assert_eq!(d.body, "Ada pisze");
    d.jump(0, false);
    keyed(&mut d, Far::DeleteWord, false);
    let left = if System::HERE == Windows {
        "pisze"
    } else {
        " pisze"
    };
    assert_eq!(d.body, left);
}
