//! Where the words of a text part, as Chrome has them: for a double click, and
//! for the stops of the arrows, Backspace and Delete with Ctrl
//! (`position_units_word.cc`). There marks in a row are one stop, emoji among
//! them, and spaces are none.
use std::ops::Range;
use stellarr_ui::input::System;
use unicode_properties::{
    GeneralCategory as Kind, GeneralCategoryGroup as Group, UnicodeGeneralCategory,
};
use unicode_segmentation::UnicodeSegmentation;

/// The places where words part, from the text's start to its end: Unicode's,
/// but a colon parts them, and so does a point unless it stands between
/// digits.
fn seams(text: &str) -> Vec<usize> {
    let digit = |c: Option<char>| c.is_some_and(char::is_numeric);
    let mut all: Vec<usize> = text.split_word_bound_indices().map(|(i, _)| i).collect();
    for (i, mark) in text.match_indices([':', '.']) {
        let after = i + mark.len();
        let number = digit(text[..i].chars().next_back()) && digit(text[after..].chars().next());
        if mark == ":" || !number {
            all.extend([i, after]);
        }
    }
    all.push(text.len());
    all.sort_unstable();
    all.dedup();
    all
}

/// The bytes of `text` a double click on the letter at byte `at` takes. Past
/// the last letter it takes the last word.
pub(crate) fn word_at(text: &str, at: usize) -> Range<usize> {
    let seams = seams(text);
    let end = seams.iter().copied().find(|&i| i > at);
    let end = end.unwrap_or(text.len());
    let start = seams.into_iter().rfind(|&i| i <= at && i < end);
    start.unwrap_or(0)..end
}

/// Two units of UTF-16, of which Chrome looks at one and takes it for a mark.
fn pair(c: char) -> bool {
    c > '\u{ffff}'
}
fn letter(c: char) -> bool {
    let kind = c.general_category();
    !pair(c) && (c.general_category_group() == Group::Letter || kind == Kind::DecimalNumber)
}
fn mark(c: char) -> bool {
    let group = c.general_category_group();
    pair(c) || matches!(group, Group::Punctuation | Group::Symbol)
}
fn space(c: char) -> bool {
    matches!(c, ' ' | '\u{a0}' | '\n' | '\t')
}
/// What a stop is made of. The end of a line is one by itself.
fn solid(c: char) -> bool {
    let hidden = c.general_category_group() == Group::Other;
    pair(c) || matches!(c, '\n' | '\r') || !space(c) && !hidden
}

/// The stop before byte `at`: where a word, marks in a row or the end of a
/// line begins.
pub(crate) fn before(text: &str, at: usize) -> usize {
    let mut run = None;
    for i in seams(text).into_iter().rev().filter(|&i| i < at) {
        let here = text[i..].chars().next();
        if here.is_some_and(mark) {
            if text[..i].chars().next_back().is_some_and(letter) {
                return i;
            }
            run = Some(i);
        } else if run.is_some() || here.is_some_and(solid) {
            return run.unwrap_or(i);
        }
    }
    0
}

/// The stop after byte `at`: where a word, marks in a row or the end of a
/// line ends, and on Windows where the next one begins.
pub(crate) fn after(text: &str, at: usize, system: System) -> usize {
    let on = system == System::Windows;
    // The spaces after a stop, but for those that end the text.
    let past = |i: usize| {
        let next = |c: char| c == '\n' || !c.is_whitespace();
        let more = text[i..].find(next).filter(|_| on);
        i + more.unwrap_or(0)
    };
    let mut run = None;
    for i in seams(text).into_iter().filter(|&i| i > at) {
        let Some(here) = text[i..].chars().next() else {
            return run.map_or(i, past);
        };
        let last = text[..i].chars().next_back().unwrap_or(' ');
        if here == '\n' {
            return past(run.unwrap_or(i));
        }
        if mark(here) {
            if letter(last) {
                return past(i);
            }
            if on && space(last) {
                run = run.or(Some(i));
            }
        } else if run.is_some() || solid(last) || on && space(last) && solid(here) {
            return past(run.unwrap_or(i));
        }
    }
    text.len()
}

#[cfg(test)]
mod tests;
