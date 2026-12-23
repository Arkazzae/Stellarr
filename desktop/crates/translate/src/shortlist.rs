// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/shortlist.rs (see the
// crate's README.md) and changed: a damaged file is refused, the numbers take
// half the memory, and the words of several sentences are chosen from together.

//! The words a sentence may become, `lex.*.s2t.bin`: for each word of the
//! text those it was translated with most often, and the most frequent words
//! of all. The model chooses from these alone, which is quicker, and the web's
//! engine does too, so without it some words would come out otherwise.
//!
//! ```text
//! magic, checksum, most frequent words, most words for one: u64 each
//! count of places: u64 | count of words: u64
//! places: u64 each, where the words for each word begin, and the end
//! words: u32 each
//! ```

use crate::Unusable;

const MAGIC: u64 = 0xf11a_48d5_0134_17f5;

/// The arithmetic the web's engine shares takes this many words at a time, so
/// it adds words to the list until there are.
const TOGETHER: usize = 8;

pub struct Shortlist {
    /// The words 0 to this one are always there.
    frequent: usize,
    places: Vec<u32>,
    words: Vec<u16>,
}

impl Shortlist {
    /// Reads the file for a vocabulary of `size` words.
    pub fn read(file: &[u8], size: usize) -> Result<Shortlist, Unusable> {
        let damaged = Unusable("the list of words is damaged");
        let (head, rest) = file.split_first_chunk::<48>().ok_or(damaged)?;
        let mut head = head
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&n| u64::from_le_bytes(n));
        let mut number = || head.next().and_then(|n| usize::try_from(n).ok());
        let [magic, _, frequent, _, places, words] = [(); 6].map(|()| number());
        let (Some(frequent), Some(places), Some(words)) = (frequent, places, words) else {
            return Err(damaged);
        };
        let length = places.checked_mul(8).ok_or(damaged)?;
        let (places, rest) = rest.split_at_checked(length).ok_or(damaged)?;
        if magic != usize::try_from(MAGIC).ok()
            || frequent > size
            || places.len() / 8 != size + 1
            || Some(rest.len()) != words.checked_mul(4)
        {
            return Err(damaged);
        }

        let places = places.as_chunks::<8>().0.iter();
        let places = places.map(|&place| u32::try_from(u64::from_le_bytes(place)).ok());
        let places: Vec<u32> = places.collect::<Option<_>>().ok_or(damaged)?;
        let words = rest.as_chunks::<4>().0.iter();
        let words = words.map(|&word| u16::try_from(u32::from_le_bytes(word)).ok());
        let words: Vec<u16> = words.collect::<Option<_>>().ok_or(damaged)?;
        if !places.is_sorted()
            || places.last().is_none_or(|&end| end as usize != words.len())
            || words.iter().any(|&word| usize::from(word) >= size)
        {
            return Err(damaged);
        }
        Ok(Shortlist {
            frequent,
            places,
            words,
        })
    }

    /// The words the sentences of these words may become, in order.
    pub fn choose<'a>(&self, sentences: impl Iterator<Item = &'a [u32]>) -> Vec<u32> {
        let size = self.places.len() - 1;
        let mut chosen = vec![false; size];
        chosen[..self.frequent].fill(true);
        for word in sentences.flatten().map(|&word| word as usize) {
            // Names and numbers stay as they are: a word may be its own
            // translation, as both languages share the vocabulary.
            chosen[word] = true;
            let theirs = self.places[word] as usize..self.places[word + 1] as usize;
            for &word in &self.words[theirs] {
                chosen[usize::from(word)] = true;
            }
        }
        let mut count = chosen.iter().filter(|&&chosen| chosen).count();
        for chosen in &mut chosen[self.frequent..] {
            if count.is_multiple_of(TOGETHER) {
                break;
            }
            if !*chosen {
                *chosen = true;
                count += 1;
            }
        }
        (0..)
            .zip(chosen)
            .filter_map(|(word, chosen)| chosen.then_some(word))
            .collect()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A list's file for a vocabulary of `size` words: two frequent ones, and
    /// for each word those given.
    pub fn file(size: usize, theirs: &[(usize, &[u32])]) -> Vec<u8> {
        let mut places = Vec::new();
        let mut words = Vec::new();
        for word in 0..=size {
            places.push(words.len() as u64);
            for (of, theirs) in theirs {
                if *of == word {
                    words.extend_from_slice(theirs);
                }
            }
        }
        let head = [MAGIC, 0, 2, 50, places.len() as u64, words.len() as u64];
        let numbers = head.iter().chain(&places).flat_map(|n| n.to_le_bytes());
        numbers
            .chain(words.iter().flat_map(|n| n.to_le_bytes()))
            .collect()
    }

    #[test]
    fn chooses_frequent_words_the_texts_own_and_their_translations() {
        let list = Shortlist::read(&file(40, &[(7, &[20, 30]), (9, &[21])]), 40).unwrap();
        let one = [[7, 0].as_slice()];
        // 0 and 1 are frequent, 7 is the text's; 2 to 4 make them eight.
        assert_eq!(list.choose(one.into_iter()), [0, 1, 2, 3, 4, 7, 20, 30]);
        let two = [[7, 0].as_slice(), &[9, 0]];
        assert_eq!(list.choose(two.into_iter()), [0, 1, 2, 7, 9, 20, 21, 30]);
    }

    #[test]
    fn a_damaged_list_is_refused_and_never_stops_the_app() {
        let whole = file(12, &[(3, &[4, 5]), (6, &[7])]);
        assert!(Shortlist::read(&whole, 12).is_ok());
        assert!(Shortlist::read(&whole, 11).is_err());
        for length in 0..whole.len() {
            assert!(Shortlist::read(&whole[..length], 12).is_err(), "{length}");
        }
        for at in 0..whole.len() {
            for value in [1, 0x7f, 0xff] {
                let mut damaged = whole.clone();
                damaged[at] = value;
                if let Ok(list) = Shortlist::read(&damaged, 12) {
                    list.choose([[3, 6, 11].as_slice()].into_iter());
                }
            }
        }
    }
}
