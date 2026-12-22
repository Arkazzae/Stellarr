//! A draft written as code, as the web's `useComposerDraft.ts` has it:
//! turned on by hand or by more words than a message of words takes, in a
//! language picked from the list or, left alone, in the one it looks like.
use super::languages::Language;
use super::tokens::{Kind, tokens};
use super::*;
use crate::inline::{outside_fences, reach};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use stellarr_ui::text::mono;

/// The most a message of words holds, in UTF-16 units: `MESSAGE_MAX_LENGTH`.
pub(super) const WORDS: usize = 20_000;
/// The most a block of code holds, its fence included:
/// `CODE_MESSAGE_MAX_LENGTH`.
pub(crate) const MOST: usize = 100_000;
/// What a field takes of code. A block too long to send can still be written
/// and cut, and its head says by how much.
pub(crate) const TAKEN: usize = 300_000;
/// Code of more lines is written without numbers and colours.
const NUMBERED: usize = 5_000;
/// The guess reads all of a draft. In one of more bytes it trails the typing
/// by a frame, as the web's `useDeferredValue` lets it.
const TRAILS: usize = 8_000;

/// `manualCode` and `codeLanguage`. A draft keeps its language when it is
/// sent, for the next one.
#[derive(Default)]
pub(crate) struct AsCode {
    pub on: bool,
    /// None is "Automatic".
    pub language: Option<Language>,
    read: Mutex<Option<Arc<Read>>>,
    #[allow(clippy::type_complexity)]
    colours: Mutex<Option<(Arc<Read>, Language, Arc<Colours>)>>,
}
/// The coloured parts of a draft, in order.
pub(crate) type Colours = Vec<(Kind, Range<usize>)>;
impl AsCode {
    pub const fn new() -> Self {
        Self {
            on: false,
            language: None,
            read: Mutex::new(None),
            colours: Mutex::new(None),
        }
    }
    /// The same choice for other words.
    pub fn again(&self, on: bool) -> Self {
        Self {
            on,
            language: self.language,
            ..Self::new()
        }
    }
}

/// What the words of a draft come to as code, read once for the same words.
pub(crate) struct Read {
    body: String,
    /// Its lines without their ends.
    pub lines: Vec<Range<usize>>,
    /// How far the longest line goes in letters of 64 px, in 1/64 px.
    widest: OnceLock<i64>,
    looks: OnceLock<Language>,
    /// What a long draft looked like before its last change.
    before: Option<Language>,
    outgrown: OnceLock<bool>,
}
impl Read {
    fn new(body: &str, before: Option<Language>) -> Self {
        let mut from = 0;
        let lines = body.split('\n').map(|line| {
            let start = from;
            from += line.len() + 1;
            start..start + line.len()
        });
        Self {
            lines: lines.collect(),
            body: body.into(),
            widest: OnceLock::new(),
            looks: OnceLock::new(),
            before: before.filter(|_| body.len() > TRAILS),
            outgrown: OnceLock::new(),
        }
    }
    /// What the words look like now.
    fn guess(&self) -> Language {
        *self.looks.get_or_init(|| Language::guess(&self.body))
    }
    /// What they looked like when they were last guessed at, if they were.
    fn guessed(&self) -> Option<Language> {
        self.looks.get().copied().or(self.before)
    }
    /// Guesses anew where a guess trails. True where it is another language.
    fn catch_up(&self) -> bool {
        self.before != Some(self.guess())
    }
    /// How far the longest line goes in letters of `size`, in 1/64 px.
    pub fn widest(&self, size: u32) -> i64 {
        // Every letter takes whole cells, whose width is rounded at each
        // size.
        let cell = |size| i64::from(mono::run_advance("0", size) as u32);
        let widest = self.widest.get_or_init(|| {
            let lines = self.lines.iter();
            let ends = lines.map(|line| reach(&self.body[line.clone()], 64));
            ends.max().unwrap_or(0)
        });
        widest / cell(64) * cell(size)
    }
    /// Whether the lines have numbers and colours.
    pub fn numbered(&self) -> bool {
        self.lines.len() <= NUMBERED && (self.body.len() <= MOST || units(&self.body) <= MOST)
    }
    /// What stands left of the code for its numbers, in 1/64 px: `--gutter`.
    pub fn gutter(&self, size: u32) -> i64 {
        if !self.numbered() {
            return 0;
        }
        let cell = i64::from(mono::run_advance("0", size) as u32);
        let digits = self.lines.len().to_string().len() as i64;
        (4 * cell).max(digits * cell + 14 * cell / 10)
    }
}
pub(super) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

impl Draft {
    /// Words brought back as they were kept: as code in the language with
    /// this id, or in the one it looks like where the id says nothing.
    pub(crate) fn put_back(text: &str, code: Option<&str>) -> Self {
        let mut draft = Self::kept(text);
        draft.code.on = code.is_some();
        draft.code.language = code.and_then(Language::named);
        draft
    }
    /// What [Draft::put_back] takes: the language of a draft made code by
    /// hand, or "" where that is "Automatic".
    pub(crate) fn kept_code(&self) -> Option<&'static str> {
        let id = || self.code.language.map_or("", Language::id);
        (self.code.on && !self.body.is_empty()).then(id)
    }
    /// Whether it is written and sent as code.
    pub(crate) fn is_code(&self) -> bool {
        self.code.on || self.outgrown()
    }
    /// More than a message of words takes, so it goes as code whether it was
    /// asked for or not: `automaticCode`.
    pub(crate) fn outgrown(&self) -> bool {
        // As many bytes as units at least.
        if self.body.len() <= WORDS {
            return false;
        }
        let read = self.read();
        *read.outgrown.get_or_init(|| {
            let words = self.body.trim();
            units(words) > WORDS && outside_fences(words) > WORDS
        })
    }
    pub(crate) fn read(&self) -> Arc<Read> {
        let mut kept = self
            .code
            .read
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        match &*kept {
            Some(read) if read.body == self.body => read.clone(),
            _ => {
                let before = kept.as_ref().and_then(|read| read.guessed());
                let read = Arc::new(Read::new(&self.body, before));
                *kept = Some(read.clone());
                read
            }
        }
    }
    /// What "Automatic" is now; None while there is nothing to go by.
    pub(crate) fn looks_like(&self) -> Option<Language> {
        if self.body.trim().is_empty() {
            return None;
        }
        let read = self.read();
        Some(read.guessed().unwrap_or_else(|| read.guess()))
    }
    /// Its words where their language is still the one from before a change.
    fn trailing(&self) -> Option<Arc<Read>> {
        let read = self.code.language.is_none().then(|| self.read())?;
        (read.before.is_some() && read.looks.get().is_none()).then_some(read)
    }
    /// The language it is coloured in.
    pub(crate) fn language(&self) -> Language {
        let looks = || self.looks_like().unwrap_or(Language::Plain);
        self.code.language.unwrap_or_else(looks)
    }
    pub(crate) fn colours(&self) -> Arc<Colours> {
        let (read, language) = (self.read(), self.language());
        let mut kept = self
            .code
            .colours
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((of, was, colours)) = &*kept
            && Arc::ptr_eq(of, &read)
            && *was == language
        {
            return colours.clone();
        }
        let colours = Arc::new(tokens(&self.body, language));
        *kept = Some((read, language, colours.clone()));
        colours
    }
    /// What it sends: its words, or a block of its code with the language in
    /// the fence, so that everybody reads the colours its author saw. The
    /// guess for it never trails.
    pub(crate) fn content(&self) -> String {
        if self.is_code() && !self.body.trim().is_empty() {
            let language = self.code.language.unwrap_or_else(|| self.read().guess());
            fenced(language.id(), &self.body)
        } else {
            self.body.trim().to_owned()
        }
    }
    /// Why `content`, what this draft sends, does not go: no message holds
    /// as much.
    pub(crate) fn refused(content: &str) -> Option<&'static str> {
        (units(content) > MOST).then(|| {
            // `composer.codeTooLong` with the number in it.
            tr!(
                "Blok kodu może mieć maksymalnie 100\u{a0}000 znaków.",
                "A code block can contain at most 100,000 characters.",
                "Ein Codeblock kann höchstens 100.000 Zeichen enthalten."
            )
        })
    }
    /// How much longer the block may still be; below nothing, how much too
    /// long it is.
    pub(crate) fn code_room(&self) -> i64 {
        let fence = fenced(self.language().id(), &self.body);
        MOST as i64 - units(&fence) as i64
    }
}

/// A guess that waits for a frame of its own: for which words, and when.
#[derive(Default)]
pub(crate) struct Trailing(Option<(Arc<Read>, u64)>);

impl ChatScene {
    /// Guesses the language of the long draft in the box on the frame after
    /// the one that shows what was typed. True where it is another one.
    pub(crate) fn guess_tick(&mut self, now: u64) -> bool {
        let trailing = self.boxed_code().and_then(Draft::trailing);
        let waits = self.shell.guess.0.take();
        let Some(read) = trailing else {
            return false;
        };
        let at = match waits {
            Some((of, at)) if Arc::ptr_eq(&of, &read) => at,
            _ => now + 1,
        };
        if at <= now {
            return read.catch_up();
        }
        self.shell.guess.0 = Some((read, at));
        false
    }
    pub(crate) fn guess_deadline(&self) -> Option<u64> {
        self.shell.guess.0.as_ref().map(|&(_, at)| at)
    }
}
