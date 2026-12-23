// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/spm.rs (see the crate's
// README.md) and changed: a damaged file is refused instead of read as far
// as it goes, a text says which part of it its words cover, characters the
// model spells byte by byte are put together again, and what the app does not
// use is gone. It follows SentencePiece (Apache-2.0, Google Inc.).

//! The vocabulary, `vocab.*.spm`: SentencePiece's unigram model, a protobuf.
//! It cuts a text into pieces of words, which are the numbers a model reads,
//! and puts the numbers a model answers with together again.

use std::collections::HashMap;

use crate::Unusable;

/// What a space is written as within a piece.
const SPACE: char = '\u{2581}';

/// A piece no text matches costs this much more than the rarest real one.
const UNKNOWN_COSTS: f32 = 10.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Word,
    /// Stands for no text: the end of a sentence, or what is unknown.
    Mark,
    /// One byte of a character that has no piece, written `<0xNN>`.
    Byte(u8),
}

struct Piece {
    text: Box<str>,
    score: f32,
    kind: Kind,
}

pub struct Vocabulary {
    pieces: Vec<Piece>,
    /// The pieces a text is cut into, by their text.
    words: HashMap<Box<str>, u32>,
    bytes: Vec<u32>,
    longest: usize,
    unknown_score: f32,
    /// The number that ends a sentence.
    pub end: u32,
    pub unknown: u32,
    normalizer: Normalizer,
}

/// A text as numbers, without the one that ends it.
#[derive(Debug, PartialEq)]
pub struct Encoded {
    pub ids: Vec<u32>,
    /// Where in the text its first word begins and its last one ends. What
    /// lies outside is space.
    pub from: usize,
    pub to: usize,
}

impl Vocabulary {
    pub fn read(file: &[u8]) -> Result<Vocabulary, Unusable> {
        let mut normalizer = &[][..];
        let mut read = Vec::new();
        let mut fields = Fields(file);
        while let Some((field, value)) = fields.field()? {
            match (field, value) {
                (1, Value::Bytes(piece)) => read.push(read_piece(piece)?),
                (3, Value::Bytes(message)) => normalizer = message,
                _ => {}
            }
        }

        let ordinary = read.iter().filter(|(_, _, kind)| *kind == 1);
        let scores = ordinary.map(|(_, score, _)| *score);
        let highest = scores.clone().fold(f32::MIN, f32::max);
        let lowest = scores.fold(f32::MAX, f32::min);
        let mut vocabulary = Vocabulary {
            pieces: Vec::new(),
            words: HashMap::new(),
            bytes: vec![u32::MAX; 256],
            longest: 0,
            unknown_score: lowest - UNKNOWN_COSTS,
            end: u32::MAX,
            unknown: u32::MAX,
            normalizer: Normalizer::read(normalizer)?,
        };
        for (id, (text, score, kind)) in (0..).zip(read) {
            let mut piece = Piece {
                text: text.into(),
                score,
                kind: Kind::Mark,
            };
            match kind {
                1 | 4 => {
                    piece.kind = Kind::Word;
                    // One the model's makers set apart is always taken whole.
                    if kind == 4 {
                        piece.score = text.len() as f32 * highest - 0.1;
                    }
                    vocabulary.longest = vocabulary.longest.max(text.len());
                    vocabulary.words.insert(text.into(), id);
                }
                2 => vocabulary.unknown = id,
                3 if text == "</s>" => vocabulary.end = id,
                6 => {
                    let byte = text.strip_prefix("<0x").and_then(|t| t.strip_suffix('>'));
                    let byte = byte.and_then(|digits| u8::from_str_radix(digits, 16).ok());
                    let byte = byte.ok_or(Unusable("the vocabulary has a wrong piece"))?;
                    piece.kind = Kind::Byte(byte);
                    vocabulary.bytes[usize::from(byte)] = id;
                }
                _ => {}
            }
            vocabulary.pieces.push(piece);
        }
        let marks = [vocabulary.end, vocabulary.unknown];
        if marks
            .iter()
            .chain(&vocabulary.bytes)
            .any(|&id| id == u32::MAX)
        {
            return Err(Unusable("the vocabulary lacks a piece"));
        }
        Ok(vocabulary)
    }

    /// How many pieces there are.
    pub fn size(&self) -> usize {
        self.pieces.len()
    }

    /// The text as the model reads it, or nothing when there is nothing in it
    /// to read.
    pub fn encode(&self, text: &str) -> Option<Encoded> {
        let (text, from, to) = self.normalizer.normalize(text)?;
        let ids = self.cut(&text);
        (!ids.is_empty()).then_some(Encoded { ids, from, to })
    }

    /// The pieces of the highest score together (Viterbi's way). A character
    /// that has none becomes the pieces of its bytes.
    fn cut(&self, text: &str) -> Vec<u32> {
        // For every place in the text the best piece that ends there: the
        // score up to it, where it begins and its number.
        let mut best: Vec<Option<(f32, usize, u32)>> = vec![None; text.len() + 1];
        let better = |best: &mut Option<(f32, usize, u32)>, new: (f32, usize, u32)| {
            if best.is_none_or(|(score, ..)| new.0 > score) {
                *best = Some(new);
            }
        };
        for (start, first) in text.char_indices() {
            let score = best[start].map_or(0.0, |(score, ..)| score);
            let mut alone = false;
            for (offset, last) in text[start..].char_indices() {
                let end = start + offset + last.len_utf8();
                if end - start > self.longest {
                    break;
                }
                if let Some(&id) = self.words.get(&text[start..end]) {
                    let piece = self.pieces[id as usize].score;
                    better(&mut best[end], (score + piece, start, id));
                    alone |= offset == 0;
                }
            }
            if !alone {
                let end = start + first.len_utf8();
                let new = (score + self.unknown_score, start, self.unknown);
                better(&mut best[end], new);
            }
        }
        let mut ids = Vec::new();
        let mut end = text.len();
        while let Some((_, start, id)) = best[end] {
            if id == self.unknown {
                let bytes = text.as_bytes()[start..end].iter().rev();
                ids.extend(bytes.map(|&byte| self.bytes[usize::from(byte)]));
            } else {
                ids.push(id);
            }
            end = start;
        }
        ids.reverse();
        ids
    }

    /// The text these numbers stand for.
    pub fn decode(&self, ids: &[u32]) -> String {
        let mut text = String::new();
        let mut bytes = Vec::new();
        for &id in ids {
            let Some(piece) = self.pieces.get(id as usize) else {
                continue;
            };
            if let Kind::Byte(byte) = piece.kind {
                bytes.push(byte);
                continue;
            }
            spell(&mut text, &mut bytes);
            if piece.kind == Kind::Word {
                let mut word = &*piece.text;
                if text.is_empty() {
                    word = word.strip_prefix(SPACE).unwrap_or(word);
                }
                text.extend(word.chars().map(|c| if c == SPACE { ' ' } else { c }));
            }
        }
        spell(&mut text, &mut bytes);
        text
    }
}

/// Puts the characters these bytes spell behind the text, and U+FFFD for
/// every byte that is part of none.
fn spell(text: &mut String, bytes: &mut Vec<u8>) {
    let mut rest = &bytes[..];
    while let Err(error) = std::str::from_utf8(rest) {
        let (good, bad) = rest.split_at(error.valid_up_to());
        text.push_str(&String::from_utf8_lossy(good));
        text.push(char::REPLACEMENT_CHARACTER);
        rest = &bad[1..];
    }
    text.push_str(&String::from_utf8_lossy(rest));
    bytes.clear();
}

/// SentencePiece's rewriting of a text before it is cut: a table of
/// characters that become others, and spaces, which are written out, never
/// two in a row and none at the end.
struct Normalizer {
    /// The table: a trie of the characters, darts-clone's double array,
    trie: Vec<u32>,
    /// and what they become, each ended by a NUL. The trie holds places here.
    becomes: Vec<u8>,
}

impl Normalizer {
    fn read(message: &[u8]) -> Result<Normalizer, Unusable> {
        let damaged = Unusable("the vocabulary has a wrong table");
        let mut table = &[][..];
        let mut fields = Fields(message);
        while let Some((field, value)) = fields.field()? {
            match (field, value) {
                (2, Value::Bytes(bytes)) => table = bytes,
                // What to do with spaces. The web's models have all of it on.
                (3..=5, Value::Number(on)) if on != 1 => return Err(damaged),
                _ => {}
            }
        }
        let (size, table) = table.split_first_chunk::<4>().ok_or(damaged)?;
        let size = u32::from_le_bytes(*size) as usize;
        let (trie, becomes) = table.split_at_checked(size).ok_or(damaged)?;
        let trie = trie.as_chunks::<4>().0;
        Ok(Normalizer {
            trie: trie.iter().map(|&unit| u32::from_le_bytes(unit)).collect(),
            becomes: becomes.to_vec(),
        })
    }

    /// The longest beginning of the text the table has: what it becomes, and
    /// its length.
    fn longest(&self, text: &str) -> Option<(&[u8], usize)> {
        let offset = |unit: u32| (unit >> 10 << ((unit & 0x200) >> 6)) as usize;
        let mut at = offset(*self.trie.first()?);
        let mut longest = None;
        for (length, byte) in (1..).zip(text.bytes()) {
            at ^= usize::from(byte);
            let Some(&unit) = self.trie.get(at) else {
                break;
            };
            if unit & 0x8000_00ff != u32::from(byte) {
                break;
            }
            at ^= offset(unit);
            if unit & 0x100 != 0
                && let Some(&leaf) = self.trie.get(at)
                && let Some(becomes) = self.becomes.get((leaf & 0x7fff_ffff) as usize..)
                && text.is_char_boundary(length)
            {
                let becomes = becomes.split(|&byte| byte == 0).next();
                longest = Some((becomes.unwrap_or_default(), length));
            }
        }
        longest
    }

    /// What the text begins with, rewritten, and how much of the text that is.
    fn first<'a>(&'a self, text: &'a str) -> (&'a [u8], usize) {
        self.longest(text).unwrap_or_else(|| {
            let length = text.chars().next().map_or(0, char::len_utf8);
            (&text.as_bytes()[..length], length)
        })
    }

    /// The text rewritten, and where in it that begins and ends. Nothing when
    /// the text is only space.
    fn normalize(&self, text: &str) -> Option<(String, usize, usize)> {
        let mut at = 0;
        while at < text.len() {
            let (first, length) = self.first(&text[at..]);
            if first != b" " {
                break;
            }
            at += length;
        }
        if at == text.len() {
            return None;
        }

        let mut space = [0; 3];
        let space = SPACE.encode_utf8(&mut space).as_bytes();
        let from = at;
        // Every text begins with a space. Beside each byte stands the place
        // in the text it comes from.
        let mut new = space.to_vec();
        let mut origins = vec![at; new.len()];
        let mut after_space = true;
        while at < text.len() {
            let (mut first, length) = self.first(&text[at..]);
            while after_space && let Some(rest) = first.strip_prefix(b" ") {
                first = rest;
            }
            for byte in first {
                match byte {
                    b' ' => new.extend_from_slice(space),
                    byte => new.push(*byte),
                }
            }
            origins.resize(new.len(), at);
            if let Some(last) = first.last() {
                after_space = *last == b' ';
            }
            at += length;
        }
        while new.ends_with(space) {
            new.truncate(new.len() - space.len());
            at = origins[new.len()];
        }
        let new = String::from_utf8_lossy(&new).into_owned();
        Some((new, from, at))
    }
}

/// A piece's text, score and kind, a number of SentencePiece's.
fn read_piece(message: &[u8]) -> Result<(&str, f32, u64), Unusable> {
    let (mut text, mut score, mut kind) = ("", 0.0, 1);
    let mut fields = Fields(message);
    while let Some((field, value)) = fields.field()? {
        match (field, value) {
            (1, Value::Bytes(bytes)) => {
                text = std::str::from_utf8(bytes)
                    .map_err(|_| Unusable("the vocabulary has a wrong piece"))?;
            }
            (2, Value::Four(bytes)) => score = f32::from_le_bytes(bytes),
            (3, Value::Number(number)) => kind = number,
            _ => {}
        }
    }
    Ok((text, score, kind))
}

/// What is left of a protobuf message.
struct Fields<'a>(&'a [u8]);

enum Value<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    Four([u8; 4]),
    Eight,
}

impl<'a> Fields<'a> {
    /// The next field's number and value, until the message ends.
    fn field(&mut self) -> Result<Option<(u64, Value<'a>)>, Unusable> {
        if self.0.is_empty() {
            return Ok(None);
        }
        self.value()
            .map(Some)
            .ok_or(Unusable("the vocabulary is damaged"))
    }

    fn value(&mut self) -> Option<(u64, Value<'a>)> {
        let tag = self.number()?;
        let value = match tag & 7 {
            0 => Value::Number(self.number()?),
            1 => {
                self.take(8)?;
                Value::Eight
            }
            2 => {
                let length = usize::try_from(self.number()?).ok()?;
                Value::Bytes(self.take(length)?)
            }
            5 => Value::Four(self.take(4)?.try_into().ok()?),
            _ => return None,
        };
        Some((tag >> 3, value))
    }

    fn number(&mut self) -> Option<u64> {
        let mut number = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.take(1)?[0];
            number |= u64::from(byte & 0x7f) << shift;
            if byte < 0x80 {
                return Some(number);
            }
        }
        None
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn number(mut value: u64) -> Vec<u8> {
        let mut bytes = Vec::new();
        while value >= 0x80 {
            bytes.push(value as u8 | 0x80);
            value >>= 7;
        }
        bytes.push(value as u8);
        bytes
    }

    fn message(field: u64, content: &[u8]) -> Vec<u8> {
        [
            number(field << 3 | 2),
            number(content.len() as u64),
            content.to_vec(),
        ]
        .concat()
    }

    fn piece(text: &str, score: f32, kind: u64) -> Vec<u8> {
        let text = message(1, text.as_bytes());
        let score = [vec![2 << 3 | 5], score.to_le_bytes().to_vec()].concat();
        message(1, &[text, score, vec![3 << 3], number(kind)].concat())
    }

    /// A vocabulary's file with these words behind the marks and the bytes, so
    /// that the first word has the number 258.
    pub fn file(words: &[(&str, f32)]) -> Vec<u8> {
        let mut file = [piece("</s>", 0.0, 3), piece("<unk>", 0.0, 2)].concat();
        for byte in 0..=255 {
            file.extend(piece(&format!("<0x{byte:02X}>"), 0.0, 6));
        }
        for (word, score) in words {
            file.extend(piece(word, *score, 1));
        }
        // A table that rewrites nothing.
        file.extend(message(3, &message(2, &[0; 4])));
        file
    }

    const WORDS: &[(&str, f32)] = &[
        ("\u{2581}", -3.0),
        ("\u{2581}kot", -2.0),
        ("\u{2581}ko", -1.0),
        ("t", -1.5),
        ("y", -2.0),
        (".", -1.0),
    ];

    #[test]
    fn a_text_is_cut_where_the_scores_are_highest() {
        let vocabulary = Vocabulary::read(&file(WORDS)).unwrap();
        assert_eq!(vocabulary.size(), 264);
        // "▁kot" is one piece for 2.0, "▁ko" and "t" two for 2.5.
        let encoded = vocabulary.encode("  koty  koty. ").unwrap();
        assert_eq!(encoded.ids, [259, 262, 259, 262, 263]);
        assert_eq!((encoded.from, encoded.to), (2, 13));
        assert_eq!(vocabulary.decode(&encoded.ids), "koty koty.");
        assert_eq!(vocabulary.encode("   "), None);
        assert_eq!(vocabulary.encode(""), None);
    }

    #[test]
    fn a_character_without_a_piece_goes_by_its_bytes() {
        let vocabulary = Vocabulary::read(&file(WORDS)).unwrap();
        let encoded = vocabulary.encode("kot🐈t").unwrap();
        assert_eq!(
            encoded.ids,
            [259, 0xf0 + 2, 0x9f + 2, 0x90 + 2, 0x88 + 2, 261]
        );
        assert_eq!((encoded.from, encoded.to), (0, 8));
        assert_eq!(vocabulary.decode(&encoded.ids), "kot🐈t");
        // Half a character, a mark and a number that is no piece.
        let broken = [259, 0xf0 + 2, 0x9f + 2, 0, 261, 9999];
        assert_eq!(vocabulary.decode(&broken), "kot\u{fffd}\u{fffd}t");
    }

    /// The table that makes "b" of "a", as darts-clone lays it out: the root,
    /// the letter at `offset ^ 'a'` and its leaf, the place in what follows.
    #[test]
    fn the_table_rewrites_characters() {
        let mut trie = vec![0u32; 1024];
        let unit =
            |offset: u32, label: u32, leaf: bool| offset << 10 | u32::from(leaf) << 8 | label;
        trie[0] = unit(512, 0, false);
        trie[512 ^ 0x61] = unit(256, 0x61, true);
        trie[512 ^ 0x61 ^ 256] = 0x8000_0000 | 2;
        let mut table = (trie.len() as u32 * 4).to_le_bytes().to_vec();
        table.extend(trie.iter().flat_map(|unit| unit.to_le_bytes()));
        table.extend(b"x\0b\0");
        let normalizer = Normalizer::read(&message(2, &table)).unwrap();
        let (text, from, to) = normalizer.normalize(" aca ").unwrap();
        assert_eq!(text, "\u{2581}bcb");
        assert_eq!((from, to), (1, 4));
    }

    #[test]
    fn a_damaged_vocabulary_is_refused_and_never_stops_the_app() {
        let whole = file(WORDS);
        for length in 0..whole.len() {
            assert!(Vocabulary::read(&whole[..length]).is_err(), "{length}");
        }
        for at in 0..whole.len() {
            for value in [0, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                if let Ok(vocabulary) = Vocabulary::read(&damaged)
                    && let Some(encoded) = vocabulary.encode("koty 🐈.")
                {
                    vocabulary.decode(&encoded.ids);
                }
            }
        }
    }
}
