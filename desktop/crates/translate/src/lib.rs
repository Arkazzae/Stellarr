//! Translates messages between Polish and English on this computer: nothing
//! of them is sent anywhere. The web does the same with Bergamot, Mozilla's
//! build of the Marian translator, and this reads the same models by the same
//! rules. A message nearly always comes out to the letter as in the browser.
//!
//! The crate knows nothing of the app: it is given a model's three files and
//! a text. README.md says which of its files are taken from where.

#![deny(unsafe_code)]

mod detect;
mod engine;
mod files;
mod model;
mod ops;
mod sentences;
mod shortlist;
mod spm;
mod sums;
mod weights;

use std::fmt;

pub use detect::{detect, guess};
use engine::Engine;
pub use files::{File, Pair};
use shortlist::Shortlist;
use spm::Vocabulary;
use weights::Weights;

/// One of the two languages messages are translated between.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Polish,
    English,
}

impl Language {
    pub fn other(self) -> Self {
        match self {
            Self::Polish => Self::English,
            Self::English => Self::Polish,
        }
    }
}

/// Why a model cannot be used. The files are pinned by their hash, so this is
/// for the log and not for a person.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unusable(pub &'static str);

impl fmt::Display for Unusable {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Unusable {}

/// One model: it translates from one language into another.
pub struct Translator {
    vocabulary: Vocabulary,
    shortlist: Shortlist,
    engine: Engine,
}

impl Translator {
    /// Reads a model's files: `model.*.intgemm.alphas.bin`, which stays in
    /// memory as it is, `lex.*.s2t.bin` and `vocab.*.spm`.
    pub fn new(
        model: Vec<u8>,
        shortlist: &[u8],
        vocabulary: &[u8],
    ) -> Result<Translator, Unusable> {
        let vocabulary = Vocabulary::read(vocabulary)?;
        let weights = Weights::read(model, vocabulary.size())?;
        Ok(Translator {
            shortlist: Shortlist::read(shortlist, vocabulary.size())?,
            engine: Engine::new(weights, vocabulary.end, vocabulary.unknown),
            vocabulary,
        })
    }

    /// The text in the other language. It takes a while, the longer the text,
    /// so not on a thread that draws.
    pub fn translate(&self, text: &str) -> String {
        if text.trim().is_empty() {
            return text.to_owned();
        }
        let parts = sentences::parts(text, &self.vocabulary);
        let mut translated = vec![String::new(); parts.len()];
        for batch in sentences::batches(&parts) {
            let words = |&part: &usize| &parts[part].words[..];
            let candidates = self.shortlist.choose(batch.iter().map(words));
            let widest = batch
                .iter()
                .map(|part| words(part).len())
                .max()
                .unwrap_or(0);
            for part in &batch {
                let ids = self.engine.translate(words(part), &candidates, widest);
                translated[*part] = self.vocabulary.decode(&ids);
            }
        }
        let mut joined = sentences::join(text, &parts, &translated);
        if let Some(repeat) = sentences::repeat(text, &joined) {
            joined.replace_range(repeat, "");
        }
        joined
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &[(&str, f32)] = &[
        ("\u{2581}", -3.0),
        ("\u{2581}kot", -1.0),
        ("\u{2581}pies", -1.0),
        ("y", -2.0),
        (".", -1.0),
        ("!", -1.0),
    ];

    fn made_up() -> Translator {
        let vocabulary = spm::tests::file(WORDS);
        let shortlist = shortlist::tests::file(264, &[(259, &[260, 261]), (260, &[259])]);
        Translator::new(weights::tests::file(264), &shortlist, &vocabulary).unwrap()
    }

    /// The weights are made up, so what comes out means nothing; the test
    /// against the web's own translations is in tests/web.rs.
    #[test]
    fn a_text_goes_all_the_way_through() {
        let translator = made_up();
        for text in [
            "kot",
            " koty. psy!\npies 🐈 ",
            "x",
            &"kot pies. ".repeat(400),
        ] {
            let translation = translator.translate(text);
            assert_eq!(translation, translator.translate(text));
        }
        for blank in ["", "  \n"] {
            assert_eq!(translator.translate(blank), blank);
        }
    }

    #[test]
    fn files_that_do_not_belong_together_are_refused() {
        let vocabulary = spm::tests::file(WORDS);
        let shortlist = shortlist::tests::file(264, &[]);
        let other = shortlist::tests::file(272, &[]);
        let fit = |words, shortlist: &[u8], vocabulary: &[u8]| {
            Translator::new(weights::tests::file(words), shortlist, vocabulary).is_ok()
        };
        assert!(fit(264, &shortlist, &vocabulary));
        assert!(!fit(272, &shortlist, &vocabulary));
        assert!(!fit(264, &other, &vocabulary));
        assert!(!fit(264, &shortlist, &spm::tests::file(&[])));
    }
}
