//! Finding a command from what was typed after the slash, as the web's
//! `lib/messages/composerCommands`: a command answers to its name in the
//! reader's language and to the English one, both compared without case and
//! without diacritics.
use crate::login::check;
use std::ops::Range;

/// How a command answers what was typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Match {
    /// The English name answered, not the reader's own.
    pub alias: bool,
    /// The part of that name to mark.
    pub mark: Range<usize>,
    /// Lower is better: a name that starts with the query, then one that
    /// holds it, then one whose letters follow it in order from the first,
    /// each time the reader's own name before the English one.
    pub rank: u8,
}

/// Folds letter by letter, so what is found in the folded text leads back
/// to the letters as they were written.
struct Folded {
    text: String,
    /// For each byte of `text`, the letter it came from.
    from: Vec<Range<usize>>,
}
fn fold(text: &str) -> Folded {
    let mut folded = Folded {
        text: String::new(),
        from: Vec::new(),
    };
    for (at, letter) in text.char_indices() {
        let end = at + letter.len_utf8();
        let plain = check::fold(&text[at..end]);
        folded.from.extend(plain.bytes().map(|_| at..end));
        folded.text += &plain;
    }
    folded
}

fn in_order(query: &str, text: &str) -> bool {
    let mut rest = text.chars();
    query.chars().all(|c| rest.any(|t| t == c))
}

/// How `name` answers a folded query: its tier and what to mark.
fn answer(query: &str, name: &str) -> Option<(u8, Range<usize>)> {
    let folded = fold(name);
    let mark = |from: usize, to: usize| {
        if from == to {
            0..0
        } else {
            folded.from[from].start..folded.from[to - 1].end
        }
    };
    if folded.text.starts_with(query) {
        return Some((0, mark(0, query.len())));
    }
    if let Some(i) = folded.text.find(query) {
        return Some((1, mark(i, i + query.len())));
    }
    // The letters in order from the first, as "za" finds "zbanuj". Only the
    // run that agrees from the start is marked.
    if folded.text.chars().next() == query.chars().next() && in_order(query, &folded.text) {
        let run = query.chars().zip(folded.text.chars());
        let common = run.take_while(|(q, t)| q == t);
        return Some((2, mark(0, common.map(|(q, _)| q.len_utf8()).sum())));
    }
    None
}

/// Whether, and how well, a command answers what was typed after the slash.
pub(super) fn matched(query: &str, name: &str, alias: &str) -> Option<Match> {
    let query = check::fold(query);
    let by_name = answer(&query, name);
    // An English reader's name is the alias itself.
    let by_alias = (check::fold(alias) != check::fold(name))
        .then(|| answer(&query, alias))
        .flatten();
    let (alias, (tier, mark)) = match (by_name, by_alias) {
        (Some(name), Some(alias)) if alias.0 < name.0 => (true, alias),
        (Some(name), _) => (false, name),
        (None, alias) => (true, alias?),
    };
    Some(Match {
        alias,
        mark,
        rank: tier * 2 + u8::from(alias),
    })
}

/// Whether the query is one of the names exactly.
pub(super) fn names(query: &str, name: &str, alias: &str) -> bool {
    let query = check::fold(query);
    query == check::fold(name) || query == check::fold(alias)
}

/// The command word under the caret and where it ends. Only a slash that
/// opens the draft starts one, and a caret beyond the first word is writing
/// the message, not the command.
pub(super) fn slash(text: &str, caret: usize) -> Option<(&str, usize)> {
    let word = text.strip_prefix('/')?;
    let end = 1 + word.find(char::is_whitespace).unwrap_or(word.len());
    (1..=end).contains(&caret).then(|| (&text[1..end], end))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked<'a>(query: &str, name: &'a str, alias: &'a str) -> Option<(&'a str, u8)> {
        let found = matched(query, name, alias)?;
        let text = if found.alias { alias } else { name };
        Some((&text[found.mark], found.rank))
    }

    #[test]
    fn diacritics_do_not_matter_and_the_name_is_marked_as_written() {
        assert_eq!(marked("glos", "głosówka", "voice"), Some(("głos", 0)));
        assert_eq!(marked("GŁOSÓ", "głosówka", "voice"), Some(("głosó", 0)));
        assert_eq!(
            marked("przypiete", "przypięte", "pinned"),
            Some(("przypięte", 0))
        );
        // The letters as macOS may write them, each mark on its own.
        assert_eq!(
            marked("gło\u{301}s", "głosówka", "voice"),
            Some(("głos", 0))
        );
    }
    #[test]
    fn a_command_answers_to_its_english_name_in_every_language() {
        assert_eq!(marked("pin", "przypięte", "pinned"), Some(("pin", 1)));
        assert_eq!(marked("kick", "entfernen", "kick"), Some(("kick", 1)));
    }
    #[test]
    fn a_start_goes_before_a_middle_and_that_before_letters_in_order() {
        assert_eq!(marked("za", "zaplanuj", "schedule"), Some(("za", 0)));
        assert_eq!(marked("banuj", "zbanuj", "ban"), Some(("banuj", 2)));
        // Only the "z" that agrees from the start is marked.
        assert_eq!(marked("za", "zbanuj", "ban"), Some(("z", 4)));
        // The English name that starts so beats the own one that holds it.
        assert_eq!(marked("ba", "zbanuj", "ban"), Some(("ba", 1)));
        assert_eq!(marked("xyz", "zbanuj", "ban"), None);
    }
    #[test]
    fn the_command_word_is_the_one_a_slash_opens_the_draft_with() {
        assert_eq!(slash("/gif", 4), Some(("gif", 4)));
        assert_eq!(slash("/gif kot", 2), Some(("gif", 4)));
        // A slash in a sentence, or a caret past the word, is writing.
        assert_eq!(slash("hej /gif", 8), None);
        assert_eq!(slash("/gif kot", 8), None);
        assert_eq!(slash("/gif", 0), None);
    }
}
