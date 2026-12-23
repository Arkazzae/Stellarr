// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/engine.rs (see the crate's
// README.md) and changed: one part of a text at a time, always from a list of
// words, never the word for what is unknown; the parts of the model are at
// hand instead of looked up by name; and what the app does not use is gone.

//! The model at work, a transformer: the encoder reads a sentence, and the
//! decoder says the translation a word at a time, the likeliest each time.

use crate::ops::{dot, dot_in_fours, exp, normalize, sigmoid, softmax};
use crate::weights::{Attention, Forward, Norm, Weights};

pub struct Engine {
    weights: Weights,
    /// How fast each wave turns that says where in the sentence a word is.
    turns: Vec<f32>,
    end: u32,
    unknown: u32,
}

impl Engine {
    pub fn new(weights: Weights, end: u32, unknown: u32) -> Engine {
        let half = weights.size / 2;
        let step = 10_000f64.ln() as f32 / (half as f32 - 1.0);
        Engine {
            turns: (0..half).map(|n| exp(n as f32 * -step)).collect(),
            weights,
            end,
            unknown,
        }
    }

    /// The translation of these words, which end with the end, out of the
    /// candidates. `widest` is how many words the longest sentence has of
    /// those the web's engine would take together with this one: it stops at
    /// twice as many, and rounds by them.
    pub fn translate(&self, source: &[u32], candidates: &[u32], widest: usize) -> Vec<u32> {
        let bytes = &self.weights.bytes;
        let read = self.encode(source, widest);
        // Every word looks back at the sentence; what it looks at stays.
        let layers = self.weights.decoder.iter();
        let context: Vec<_> = layers
            .map(|layer| {
                let attention = &layer.attention;
                (
                    attention.keys.run(bytes, &read),
                    attention.values.run(bytes, &read),
                )
            })
            .collect();
        let mut states = vec![vec![0.0; self.weights.size]; context.len()];
        let mut said: Vec<u32> = Vec::new();
        while said.len() < 2 * widest {
            let last = said.last().copied();
            let top = self.step(last, said.len(), &context, &mut states, widest);
            let word = self.likeliest(&top, candidates);
            if word == self.end {
                break;
            }
            said.push(word);
        }
        said
    }

    /// What stands for a word at this place. Before the first word there is
    /// none, and only the place.
    fn embed(&self, word: Option<u32>, place: usize, row: &mut [f32]) {
        let words = &self.weights.words;
        if let Some(word) = word {
            let size = (self.weights.size as f32).sqrt();
            let cells = words.cells(&self.weights.bytes, word);
            for (number, cell) in row.iter_mut().zip(cells) {
                *number = size * (f32::from(cell.cast_signed()) * words.worth);
            }
        }
        let (sines, cosines) = row.split_at_mut(self.turns.len());
        for ((sine, cosine), turn) in sines.iter_mut().zip(cosines).zip(&self.turns) {
            // As with `exp`, the systems agree on these once rounded.
            let angle = f64::from(place as f32 * turn);
            *sine += angle.sin() as f32;
            *cosine += angle.cos() as f32;
        }
    }

    /// The sentence as the encoder reads it, a row for each word.
    fn encode(&self, source: &[u32], widest: usize) -> Vec<f32> {
        let bytes = &self.weights.bytes;
        let size = self.weights.size;
        let mut x = vec![0.0; source.len() * size];
        for ((place, &word), row) in source.iter().enumerate().zip(x.chunks_exact_mut(size)) {
            self.embed(Some(word), place, row);
        }
        for layer in &self.weights.encoder {
            let attention = &layer.attention;
            let keys = attention.keys.run(bytes, &x);
            let values = attention.values.run(bytes, &x);
            x = self.attend(attention, &x, &keys, &values, [widest; 2]);
            x = self.forward(&layer.forward, &x);
        }
        x
    }

    /// One word further: what the decoder makes of the last word, the states
    /// its layers keep and the sentence.
    fn step(
        &self,
        last: Option<u32>,
        place: usize,
        context: &[(Vec<f32>, Vec<f32>)],
        states: &mut [Vec<f32>],
        widest: usize,
    ) -> Vec<f32> {
        let bytes = &self.weights.bytes;
        let mut x = vec![0.0; self.weights.size];
        self.embed(last, place, &mut x);
        let layers = self.weights.decoder.iter().zip(context).zip(states);
        for ((layer, (keys, values)), state) in layers {
            let candidate = layer.candidate.run(bytes, &x);
            let gate = layer.gate.run(bytes, &x);
            for ((state, candidate), gate) in state.iter_mut().zip(candidate).zip(gate) {
                let stays = sigmoid(gate);
                *state = stays * *state + (1.0 - stays) * candidate;
            }
            let output = state.iter().map(|state| state.max(0.0)).collect();
            x = add(output, &x, &layer.norm);
            x = self.attend(&layer.attention, &x, keys, values, [1, widest]);
            x = self.forward(&layer.forward, &x);
        }
        x
    }

    /// Each row of `x` with what it finds in the rows of the values, by how
    /// well it matches those of the keys. The web's engine takes as many rows
    /// of `x` and of the keys at once as `rows` says, in fours, and adds up
    /// in another order what is left over.
    fn attend(
        &self,
        attention: &Attention,
        x: &[f32],
        keys: &[f32],
        values: &[f32],
        rows: [usize; 2],
    ) -> Vec<f32> {
        let size = self.weights.size;
        let part = size / self.weights.heads;
        let scale = 1.0 / (part as f32).sqrt();
        let queries = attention.queries.run(&self.weights.bytes, x);
        let mut found = vec![0.0; queries.len()];
        let mut shares = vec![0.0; keys.len() / size];
        let [queries_in_fours, keys_in_fours] = rows.map(|rows| rows - rows % 4);
        let rows_found = queries.chunks_exact(size).zip(found.chunks_exact_mut(size));
        for (row, (query, found)) in rows_found.enumerate() {
            for from in (0..size).step_by(part) {
                let part = from..from + part;
                let keys = keys.chunks_exact(size).enumerate();
                for (share, (at, key)) in shares.iter_mut().zip(keys) {
                    let (query, key) = (&query[part.clone()], &key[part.clone()]);
                    let left_over = row < queries_in_fours && at >= keys_in_fours;
                    let sum = if left_over {
                        dot_in_fours(query, key)
                    } else {
                        dot(query, key)
                    };
                    *share = sum * scale;
                }
                softmax(&mut shares, rows[1] == keys_in_fours);
                for (share, value) in shares.iter().zip(values.chunks_exact(size)) {
                    let found = found[part.clone()].iter_mut();
                    for (found, value) in found.zip(&value[part.clone()]) {
                        *found += share * value;
                    }
                }
            }
        }
        add(
            attention.output.run(&self.weights.bytes, &found),
            x,
            &attention.norm,
        )
    }

    fn forward(&self, forward: &Forward, x: &[f32]) -> Vec<f32> {
        let mut wide = forward.widen.run(&self.weights.bytes, x);
        for number in &mut wide {
            *number = number.max(0.0);
        }
        let narrow = forward.narrow.run(&self.weights.bytes, &wide);
        add(narrow, x, &forward.norm)
    }

    /// The candidate that is likeliest to come next, of equals the first.
    fn likeliest(&self, top: &[f32], candidates: &[u32]) -> u32 {
        let words = &self.weights.words;
        let sums = words.sums(&self.weights.bytes, top, candidates);
        let mut best = (f32::NEG_INFINITY, self.end);
        for (&word, sum) in candidates.iter().zip(sums) {
            let likely = sum as f32 * words.unit + words.bias[word as usize];
            if likely > best.0 && word != self.unknown {
                best = (likely, word);
            }
        }
        best.1
    }
}

/// What a layer made, with what it was given.
fn add(mut made: Vec<f32>, given: &[f32], norm: &Norm) -> Vec<f32> {
    normalize(&mut made, given, &norm.scale, &norm.bias);
    made
}
