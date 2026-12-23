//! A message as the parts it is translated in, and those together again: all
//! of it as the web does, whose engine splits a text with the browser's
//! `Intl.Segmenter`. That follows Unicode's rules for sentences (UAX #29), as
//! the crate used here does.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::spm::Vocabulary;

/// The most words of a part, without the end. A longer sentence is cut. The
/// web's engine means to do the same, but its build for browsers never reads
/// the limit, and the model leaves out how so long a sentence goes on.
const LONGEST: usize = 127;

/// The most words of a batch, each part counted as long as its longest.
const BATCH: usize = 1024;

/// What is translated in one go: a sentence, or a piece of a long one.
#[derive(Debug, PartialEq)]
pub struct Part {
    /// Its words' numbers and the one that ends it.
    pub words: Vec<u32>,
    /// Where it begins and ends in the text.
    from: usize,
    to: usize,
}

pub fn parts(text: &str, vocabulary: &Vocabulary) -> Vec<Part> {
    let mut parts = Vec::new();
    for (start, sentence) in text.split_sentence_bound_indices() {
        let Some(encoded) = vocabulary.encode(sentence) else {
            continue;
        };
        let (mut from, to) = (start + encoded.from, start + encoded.to);
        for words in encoded.ids.chunks(LONGEST) {
            let mut words = words.to_vec();
            words.push(vocabulary.end);
            parts.push(Part { words, from, to });
            // There is no text between the pieces of one sentence.
            from = to;
        }
    }
    parts
}

/// Which parts the web's engine takes together, the shortest first. They
/// share the list of words they may become, so this decides a little of what
/// comes out.
pub fn batches(parts: &[Part]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by_key(|&part| parts[part].words.len());
    let mut batches: Vec<Vec<usize>> = Vec::new();
    for part in order {
        let length = parts[part].words.len();
        match batches.last_mut() {
            Some(batch) if (batch.len() + 1) * length <= BATCH => batch.push(part),
            _ => batches.push(vec![part]),
        }
    }
    batches
}

/// The translated parts, with what stood between them in the text.
pub fn join(text: &str, parts: &[Part], translated: &[String]) -> String {
    let mut joined = String::new();
    let mut at = 0;
    for (part, translated) in parts.iter().zip(translated) {
        let gap = &text[at..part.from];
        if gap.is_empty() && !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(gap);
        joined.push_str(translated);
        at = part.to;
    }
    if !parts.is_empty() {
        joined.push_str(&text[at..]);
    }
    joined
}

/// Where the translation says the text's only sentence a second time. The
/// models do with a short reply: "Dzięki!" comes back as "Thanks! Thanks!".
/// A text that repeats itself is two sentences and keeps its repeat.
pub fn repeat(text: &str, translation: &str) -> Option<Range<usize>> {
    let mut sentences = translation.split_sentence_bounds();
    let (first, second) = (sentences.next()?, sentences.next()?);
    let twice = sentences.next().is_none()
        && text.split_sentence_bounds().count() == 1
        && first.trim() == second.trim()
        && !second.trim().is_empty();
    // Whatever space the translation starts and ends with stays.
    twice.then(|| first.trim_end().len()..first.len() + second.trim_end().len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spm::tests::file;

    fn vocabulary() -> Vocabulary {
        let words = [("\u{2581}a", -1.0), ("b", -1.0), (".", -1.0), ("!", -1.0)];
        Vocabulary::read(&file(&words)).unwrap()
    }

    #[test]
    fn a_text_is_split_at_its_sentences_and_joined_with_its_own_space() {
        let text = "  ab!  ab. ab ";
        let parts = parts(text, &vocabulary());
        let of = |part: &Part| &text[part.from..part.to];
        assert_eq!(parts.iter().map(of).collect::<Vec<_>>(), ["ab!", "ab. ab"]);
        assert_eq!(parts[0].words, [258, 259, 261, 0]);
        let translated = ["One!", "Two."].map(String::from);
        assert_eq!(join(text, &parts, &translated), "  One!  Two. ");
        assert_eq!(join("\u{200b}", &[], &[]), "");
    }

    #[test]
    fn a_long_sentence_is_cut_and_its_pieces_joined_with_a_space() {
        let text = "a".to_owned() + &"b".repeat(130);
        let parts = parts(&text, &vocabulary());
        let lengths: Vec<_> = parts.iter().map(|part| part.words.len()).collect();
        assert_eq!(lengths, [128, 5]);
        let translated = ["One", "two"].map(String::from);
        assert_eq!(join(&text, &parts, &translated), "One two");
    }

    #[test]
    fn a_batch_holds_as_many_words_as_the_webs() {
        let part = |length| Part {
            words: vec![1; length],
            from: 0,
            to: 0,
        };
        let parts = [part(100), part(3), part(128)];
        assert_eq!(batches(&parts), [[1, 0, 2]]);
        let parts: Vec<_> = (0..10).map(|_| part(128)).collect();
        assert_eq!(batches(&parts), [vec![0, 1, 2, 3, 4, 5, 6, 7], vec![8, 9]]);
        assert!(batches(&[]).is_empty());
    }

    #[test]
    fn a_reply_said_twice_is_said_once() {
        let once = |text: &str, translation: &str| {
            let mut translation = translation.to_owned();
            if let Some(repeat) = repeat(text, &translation) {
                translation.replace_range(repeat, "");
            }
            translation
        };
        assert_eq!(once("Dzięki!", "Thanks! Thanks!"), "Thanks!");
        assert_eq!(once(" No.\n", " Nie. Nie.\n"), " Nie.\n");
        assert_eq!(once("No. No.", "Nie. Nie."), "Nie. Nie.");
        assert_eq!(once("Tak!", "Yes! Yep!"), "Yes! Yep!");
        assert_eq!(once("Tak!", "Yes!"), "Yes!");
        assert_eq!(once("Tak!", ""), "");
    }
}
