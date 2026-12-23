//! Which of the two languages a message is written in, as the web tells it
//! (`lib/chatTranslation/detectLanguage.ts`, which says how each kind of
//! evidence came to its weight). Three kinds are weighed: how often its
//! letters stand together so in either language, the listed words of these
//! and of the languages most easily taken for them, and the letters only one
//! of them has. The lists are the web's own, in `tables/`.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::Language;

/// Enough of a long message to decide on, in UTF-16 units.
const MOST: usize = 2_000;
/// With less even a reader hesitates.
const LETTERS: usize = 8;
const WORDS: usize = 2;

const TRIGRAM_WEIGHT: f64 = 2.0;
const WORD_WEIGHT: f64 = 0.6;
const POLISH_LETTER_WEIGHT: f64 = 0.5;
const CONTRACTION_WEIGHT: f64 = 1.5;
/// Closer than this, it reads as much like one as like the other.
const MARGIN: f64 = 0.4;
/// The mean log-likelihood at which it reads no more like the language than
/// like any other.
const FIT_THRESHOLD: f64 = -7.6;
const FIT_WEIGHT: f64 = 1.5;
const FOREIGN_LETTERS_TO_REJECT: usize = 2;
/// What a short message has to have of a language to be taken for it: a
/// letter only that language has, or a word of its list and no third one's.
const SIGN: f64 = 0.5;

const POLISH_LETTERS: &str = "ąćęłńśźż";
/// Letters that neither language writes of its own.
const FOREIGN_LETTERS: &str = "àáâãäåāăèéêëěėēìíîïīıòôõöőøùúûüůűūýÿçčďđğľĺňřšşșťțžßæœñ¿¡";

/// The language of `text`, or none when it is in another one or there is too
/// little of it to tell.
pub fn detect(text: &str) -> Option<Language> {
    let evidence = Evidence::of(text)?;
    if evidence.letters < LETTERS || evidence.words < WORDS {
        return None;
    }
    evidence.decide()
}

/// The same, with a message too short for [detect] decided on what little
/// there is: words of the language's list, or letters only it has.
pub fn guess(text: &str) -> Option<Language> {
    let evidence = Evidence::of(text)?;
    if evidence.letters < LETTERS || evidence.words < WORDS {
        return evidence.hint();
    }
    evidence.decide()
}

/* ------------------------------------------------------------- stripping */

/// `text` without its code spans, as the web's `` /(`+)[^`]*\1/g `` finds
/// them. A run that never closes is left alone.
fn without_code(text: &str) -> String {
    let bytes = text.as_bytes();
    let ticks = |at: usize| bytes[at..].iter().take_while(|&&b| b == b'`').count();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(found) = text[at..].find('`') {
        let from = at + found;
        let run = ticks(from);
        out.push_str(&text[at..from]);
        let inside = from + run;
        let close = text[inside..].find('`').map(|end| inside + end);
        at = match close {
            Some(close) if ticks(close) >= run => close + run,
            // Two halves of one run close each other around nothing.
            _ if run > 1 => from + run / 2 * 2,
            _ => {
                out.push('`');
                from + 1
            }
        };
        if at > from + 1 {
            out.push(' ');
        }
    }
    out.push_str(&text[at..]);
    out
}

/// Whether a piece between spaces is no word of a language: an address, a
/// path, a mention, an emoji's code, a file's name, or anything with a digit.
fn no_word(piece: &str) -> bool {
    if piece.contains(|c: char| matches!(c, '@' | '/') || c.is_numeric()) {
        return true;
    }
    if piece
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("www."))
    {
        return true;
    }
    let dotted = piece.match_indices('.').any(|(at, _)| {
        piece[..at].ends_with(char::is_alphabetic)
            && piece[at + 1..].starts_with(char::is_alphabetic)
    });
    let coded = || {
        let name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
        let mut parts = piece.split(':').skip(1).peekable();
        std::iter::from_fn(|| {
            let part = parts.next()?;
            Some(parts.peek().is_some() && (2..=64).contains(&part.len()) && part.chars().all(name))
        })
        .any(|code| code)
    };
    dotted || coded()
}

/// What of `text` is language, in lower case and with its marks of
/// formatting taken out.
fn stripped(text: &str) -> String {
    let mut units = 0;
    let end = text.char_indices().find_map(|(at, c)| {
        units += c.len_utf16();
        (units > MOST).then_some(at)
    });
    let text = text[..end.unwrap_or(text.len())].replace(['’', '‘', 'ʼ'], "'");
    // A link's words are language and its address is not.
    let text = without_code(&text).replace("](", "] (");
    let words: Vec<_> = text
        .split_whitespace()
        .filter(|piece| !no_word(piece))
        .collect();
    words
        .join(" ")
        .replace(['\\', '*', '_', '~', '|', '[', ']'], " ")
        .to_lowercase()
}

/// The letters with marks and the plain ones they stand for.
static PLAIN: LazyLock<HashMap<char, char>> = LazyLock::new(|| {
    let lines = include_str!("tables/letters.txt").lines();
    let pairs = lines.filter_map(|line| line.split_once(' '));
    pairs
        .flat_map(|(plain, marked)| marked.chars().zip(plain.chars().cycle()))
        .collect()
});

/// `text` without the marks on its letters.
fn folded(text: &str) -> String {
    let mark = |c: &char| !('\u{300}'..='\u{36f}').contains(c);
    text.chars()
        .filter(mark)
        .map(|c| match c {
            'ł' => 'l',
            c if c.is_ascii() => c,
            c => PLAIN.get(&c).copied().unwrap_or(c),
        })
        .collect()
}

/// The words of a folded text: letters, and apostrophes between them.
fn words(folded: &str) -> impl Iterator<Item = &str> {
    folded
        .split(|c: char| !c.is_ascii_lowercase() && c != '\'')
        // Two apostrophes in a row, or one at an end, belong to no word.
        .flat_map(|run| run.split("''"))
        .map(|run| run.trim_matches('\''))
        .filter(|word| !word.is_empty())
}

fn is_latin(c: char) -> bool {
    matches!(c,
        'A'..='Z' | 'a'..='z' | 'ª' | 'º' | 'À'..='Ö' | 'Ø'..='ö' | 'ø'..='\u{2b8}'
        | '\u{2e0}'..='\u{2e4}' | '\u{1d00}'..='\u{1d25}' | '\u{1e00}'..='\u{1eff}'
        | '\u{2c60}'..='\u{2c7f}' | '\u{a722}'..='\u{a787}' | '\u{fb00}'..='\u{fb06}'
        | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}')
}

/// `don't`, `I'll`, `it's`, `we're`, `I've`, `he'd`, `I'm`.
fn is_contraction(word: &str) -> bool {
    matches!(
        word.split_once('\''),
        Some((_, "t" | "ll" | "s" | "re" | "ve" | "d" | "m"))
    )
}
/// `l'appli`, `j'ai`, `qu'il`, `dell'app`, `c'era`.
fn is_elision(word: &str) -> bool {
    let start = word.split_once('\'').map(|(start, _)| start);
    matches!(
        start,
        Some(
            "l" | "d"
                | "j"
                | "n"
                | "s"
                | "m"
                | "t"
                | "c"
                | "qu"
                | "lorsqu"
                | "puisqu"
                | "jusqu"
                | "dell"
                | "nell"
                | "all"
                | "dall"
                | "sull"
                | "un"
        )
    )
}

/* ---------------------------------------------------------------- tables */

/// Languages by their place in the list; Polish and English come first.
const PL: usize = 0;
const EN: usize = 1;
const LANGUAGES: usize = 15;

/// Each listed word, with a bit for each language that has it.
static LISTED: LazyLock<HashMap<&str, u16>> = LazyLock::new(|| {
    let mut listed = HashMap::new();
    for (language, line) in include_str!("tables/words.txt").lines().enumerate() {
        for word in line.split(' ').skip(1) {
            *listed.entry(word).or_default() |= 1 << language;
        }
    }
    listed
});

/// How likely three letters are to stand together, by their logarithm.
struct Profile {
    likely: HashMap<[u8; 3], f64>,
    /// For three that the profile lacks: rarer than any it has.
    unseen: f64,
}

/// Of Polish and of English.
static PROFILES: LazyLock<[Profile; 2]> = LazyLock::new(|| {
    let mut profiles = [PL, EN].map(|_| Profile {
        likely: HashMap::new(),
        unseen: 0.0,
    });
    let (mut at, mut total) = (PL, 1.0);
    for line in include_str!("tables/trigrams.txt").lines() {
        let Some((head, rest)) = line.split_once(' ') else {
            continue;
        };
        // A language and how many were counted, or a level and its letters.
        let Ok(level) = head.parse::<i32>() else {
            at = if head == "pl" { PL } else { EN };
            total = rest.parse().unwrap_or(1.0);
            continue;
        };
        let value = (2f64.powi(level) * 1.5 / total).ln();
        let profile = &mut profiles[at];
        profile.unseen = profile.unseen.min(value - 4f64.ln());
        let (grams, _) = rest.as_bytes().as_chunks::<3>();
        let spaced = grams
            .iter()
            .map(|gram| gram.map(|b| if b == b'_' { b' ' } else { b }));
        profile.likely.extend(spaced.map(|gram| (gram, value)));
    }
    profiles
});

/// The mean log-likelihood of the letters of `words` in Polish and English.
fn fit(words: &[&str]) -> [f64; 2] {
    let mut sums = [0.0; 2];
    let mut grams = 0.0;
    for word in words {
        let mut padded = vec![b' '];
        padded.extend(word.bytes().filter(|&b| b != b'\''));
        padded.push(b' ');
        for gram in padded.windows(3) {
            grams += 1.0;
            for (sum, profile) in sums.iter_mut().zip(&*PROFILES) {
                let likely = <&[u8; 3]>::try_from(gram).ok();
                let likely = likely.and_then(|gram| profile.likely.get(gram));
                *sum += likely.copied().unwrap_or(profile.unseen);
            }
        }
    }
    sums.map(|sum| sum / grams)
}

/* -------------------------------------------------------------- evidence */

struct Evidence {
    /// How many Latin letters and words there are.
    letters: usize,
    words: usize,
    polish_letters: usize,
    foreign_letters: usize,
    /// The listed words of each language. One that several list counts for
    /// each a part.
    hits: [f64; LANGUAGES],
    contractions: usize,
    elisions: usize,
    fit: [f64; 2],
}

impl Evidence {
    /// None when most of it is in another script, or it has no words.
    fn of(text: &str) -> Option<Self> {
        let stripped = stripped(text);
        let all = stripped.chars().filter(|c| c.is_alphabetic()).count();
        let letters = stripped.chars().filter(|&c| is_latin(c)).count();
        let folded = folded(&stripped);
        let words: Vec<_> = words(&folded).collect();
        if letters * 2 < all || words.is_empty() {
            return None;
        }
        let mut hits = [0.0; LANGUAGES];
        let (mut contractions, mut elisions) = (0, 0);
        for word in &words {
            if is_contraction(word) {
                contractions += 1;
            } else if is_elision(word) {
                elisions += 1;
            }
            let languages = LISTED.get(word).copied().unwrap_or_default();
            for (language, hits) in hits.iter_mut().enumerate() {
                if languages & (1 << language) != 0 {
                    *hits += 1.0 / f64::from(languages.count_ones());
                }
            }
        }
        let count = |letters: &str| stripped.chars().filter(|&c| letters.contains(c)).count();
        Some(Self {
            letters,
            words: words.len(),
            polish_letters: count(POLISH_LETTERS),
            foreign_letters: count(FOREIGN_LETTERS),
            hits,
            contractions,
            elisions,
            fit: fit(&words),
        })
    }
    /// What only `language` has: its listed words and its own letters or
    /// contractions.
    fn sign_of(&self, language: Language) -> f64 {
        match language {
            Language::Polish => self.hits[PL] + self.polish_letters as f64 * POLISH_LETTER_WEIGHT,
            Language::English => self.hits[EN] + self.contractions as f64,
        }
    }
    /// The one of the two it reads more like.
    fn candidate(&self) -> Option<Language> {
        let polish_over_english = (self.fit[PL] - self.fit[EN]) * TRIGRAM_WEIGHT
            + (self.hits[PL] - self.hits[EN]) * WORD_WEIGHT
            + self.polish_letters as f64 * POLISH_LETTER_WEIGHT
            - self.contractions as f64 * CONTRACTION_WEIGHT;
        if polish_over_english.abs() < MARGIN {
            None
        } else if polish_over_english > 0.0 {
            Some(Language::Polish)
        } else {
            Some(Language::English)
        }
    }
    /// The best case for any language that is neither: a Czech message can
    /// beat English easily and still not be Polish.
    fn against(&self) -> f64 {
        let other = self.hits[2..].iter().copied().fold(0.0, f64::max);
        other + (self.elisions + self.foreign_letters) as f64
    }
    fn decide(&self) -> Option<Language> {
        let candidate = self.candidate()?;
        if self.foreign_letters >= FOREIGN_LETTERS_TO_REJECT
            && self.foreign_letters > self.polish_letters
        {
            return None;
        }
        let fit = match candidate {
            Language::Polish => self.fit[PL],
            Language::English => self.fit[EN],
        };
        let own = self.sign_of(candidate) + (fit - FIT_THRESHOLD) * FIT_WEIGHT;
        (own >= self.against()).then_some(candidate)
    }
    /// The same of a message too short for its letters to tell much.
    fn hint(&self) -> Option<Language> {
        let candidate = self.candidate()?;
        let own = self.sign_of(candidate);
        (own >= SIGN && own > self.against()).then_some(candidate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Language::{English, Polish};

    #[test]
    fn the_tables_are_whole() {
        assert_eq!(include_str!("tables/words.txt").lines().count(), LANGUAGES);
        assert!(include_str!("tables/words.txt").starts_with("pl "));
        assert_eq!(LISTED["nie"] & 0b11, 0b01);
        assert_eq!(LISTED["the"], 0b10);
        assert!(LISTED["to"].count_ones() > 4);
        for profile in &*PROFILES {
            assert!(profile.likely.len() > 400, "{}", profile.likely.len());
            assert!(profile.unseen < -8.0);
        }
        assert_eq!(
            folded("zażółć gęślą jaźń, e\u{301}"),
            "zazolc gesla jazn, e"
        );
    }

    #[test]
    fn what_is_no_language_goes_first() {
        for (text, left) in [
            ("**Cześć** `kod tu` _tam_", "cześć tam"),
            ("``a ` b`` c", "a ` c"),
            ("```a`` b```", ""),
            ("a ``` b", "a ` b"),
            ("a ` b", "a ` b"),
            ("[tutaj](https://example.org/a) i już", "tutaj i już"),
            (":tada: ok: 18:30 www.example.org plik.txt a@b", "ok:"),
        ] {
            let words: Vec<_> = stripped(text)
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            assert_eq!(words.join(" "), left, "{text}");
        }
        let long = stripped(&"słowo ".repeat(1_000));
        assert_eq!(long.split(' ').count(), 334);
        let found: Vec<_> = words("a'b ''c'' d'e'f g''h '").collect();
        assert_eq!(found, ["a'b", "c", "d'e'f", "g", "h"]);
    }

    /// What `detectLanguage.test.ts` and its neighbour hold the web to is
    /// in `tests/messages/other.txt`; here is what the app adds.
    #[test]
    fn a_short_message_is_guessed_by_its_words_alone() {
        for (text, language) in [
            ("dzięki!", Some(Polish)),
            ("nie wiem", Some(Polish)),
            ("chodź", Some(Polish)),
            ("siema", Some(Polish)),
            ("thanks!", Some(English)),
            ("don't", Some(English)),
            ("yeah", Some(English)),
            // Polish for "well then", and English words.
            ("no to", None),
            ("merci", None),
            ("danke", None),
            ("hola", None),
            ("hahaha", None),
            ("👍", None),
            ("Привет", None),
            ("", None),
        ] {
            assert_eq!(detect(text), None, "{text}");
            assert_eq!(guess(text), language, "{text}");
        }
        // A longer one is told apart as ever.
        for text in ["Nevím, co se stalo se serverem.", "Szia, hogy vagy?"] {
            assert_eq!(guess(text), None, "{text}");
        }
        assert_eq!(guess("widzimy się jutro"), Some(Polish));
    }

    /// Anybody may have typed it.
    #[test]
    fn no_text_takes_long() {
        let begun = std::time::Instant::now();
        for (piece, times) in [
            ("@", 2_000),
            ("a@", 1_000),
            ("\\@", 1_000),
            ("`", 2_000),
            ("``a", 700),
            ("`a``", 700),
            ("](x", 700),
            ("a:", 1_000),
            (":aa", 1_000),
            ("ą", 2_000),
            ("a'", 1_000),
            ("a.", 1_000),
            ("x", 50_000),
        ] {
            detect(&piece.repeat(times));
        }
        assert!(begun.elapsed().as_millis() < 1_000, "{:?}", begun.elapsed());
    }
}
