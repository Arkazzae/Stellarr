// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/weights.rs (see the crate's
// README.md) and changed: every part of a model is looked up, checked and
// prepared once, when it is read, and only the kind of model the web has is
// read.

//! The parts of a model as the engine uses them. The rounded tables stay in
//! the file's bytes, where a weight's columns already lie one after another,
//! so a model takes little more memory than its file.
//!
//! A weight's input is rounded to a byte as well, 127 higher so that it is
//! never negative; what that adds to every sum is taken off with the bias.

use std::ops::Range;

use crate::Unusable;
use crate::model::Model;
use crate::sums::{self, Columns};

/// The numbers a sum takes at once at most (see sums.rs).
const TOGETHER: usize = 32;

pub struct Weights {
    pub bytes: Vec<u8>,
    /// How many numbers stand for a word.
    pub size: usize,
    /// How many parts those are attended to in.
    pub heads: usize,
    pub words: Words,
    pub encoder: Vec<Encoder>,
    pub decoder: Vec<Decoder>,
}

pub struct Encoder {
    pub attention: Attention,
    pub forward: Forward,
}

pub struct Decoder {
    /// What the state may become, and how much of it stays.
    pub candidate: Affine,
    pub gate: Affine,
    pub norm: Norm,
    pub attention: Attention,
    pub forward: Forward,
}

pub struct Attention {
    pub queries: Affine,
    pub keys: Affine,
    pub values: Affine,
    pub output: Affine,
    pub norm: Norm,
}

pub struct Forward {
    pub widen: Affine,
    pub narrow: Affine,
    pub norm: Norm,
}

pub struct Norm {
    pub scale: Vec<f32>,
    pub bias: Vec<f32>,
}

/// A weight and its bias: turns `inputs` numbers into `outputs`.
pub struct Affine {
    cells: Range<usize>,
    inputs: usize,
    outputs: usize,
    /// What the input is multiplied by before it is rounded.
    scale: f32,
    /// What one of a sum is worth.
    unit: f32,
    bias: Vec<f32>,
}

/// The table of words: what stands for each in the model, and at the end the
/// weight that says how likely each is.
pub struct Words {
    cells: Range<usize>,
    size: usize,
    /// What one of a cell is worth.
    pub worth: f32,
    /// These as an `Affine`'s.
    scale: f32,
    pub unit: f32,
    pub bias: Vec<f32>,
}

impl Weights {
    /// Reads a model for a vocabulary of `count` words.
    pub fn read(file: Vec<u8>, count: usize) -> Result<Weights, Unusable> {
        let model = Model::read(file)?;
        let size = model.setting("dim-emb")?;
        let inner = model.setting("transformer-dim-ffn")?;
        let heads = model.setting("transformer-heads")?;
        let fits = |size: usize, together| size > 0 && size.is_multiple_of(together);
        if !fits(size, TOGETHER)
            || !fits(inner, TOGETHER)
            || !fits(size, heads.saturating_mul(8))
            || !fits(count, 8)
        {
            return Err(Unusable("the model has another size"));
        }
        let mut encoder = Vec::new();
        for layer in 1..=model.setting("enc-depth")? {
            let name = format!("encoder_l{layer}");
            encoder.push(Encoder {
                attention: Attention::read(&model, &format!("{name}_self"), size)?,
                forward: Forward::read(&model, &name, size, inner)?,
            });
        }
        let mut decoder = Vec::new();
        for layer in 1..=model.setting("dec-depth")? {
            let name = format!("decoder_l{layer}");
            let square = [size, size];
            decoder.push(Decoder {
                candidate: Affine::read(&model, &format!("{name}_rnn_W"), square, None)?,
                gate: Affine::read(
                    &model,
                    &format!("{name}_rnn_Wf"),
                    square,
                    Some(&format!("{name}_rnn_bf")),
                )?,
                norm: Norm::read(&model, &format!("{name}_rnn_ffn"), size)?,
                attention: Attention::read(&model, &format!("{name}_context"), size)?,
                forward: Forward::read(&model, &name, size, inner)?,
            });
        }
        Ok(Weights {
            size,
            heads,
            words: Words::read(&model, count, size)?,
            encoder,
            decoder,
            bytes: model.into_bytes(),
        })
    }
}

impl Attention {
    fn read(model: &Model, name: &str, size: usize) -> Result<Attention, Unusable> {
        let affine = |of: &str| {
            let bias = format!("{name}_b{of}");
            Affine::read(model, &format!("{name}_W{of}"), [size, size], Some(&bias))
        };
        Ok(Attention {
            queries: affine("q")?,
            keys: affine("k")?,
            values: affine("v")?,
            output: affine("o")?,
            norm: Norm::read(model, &format!("{name}_Wo"), size)?,
        })
    }
}

impl Forward {
    fn read(model: &Model, layer: &str, size: usize, inner: usize) -> Result<Forward, Unusable> {
        let affine = |number: u8, shape| {
            let bias = format!("{layer}_ffn_b{number}");
            Affine::read(model, &format!("{layer}_ffn_W{number}"), shape, Some(&bias))
        };
        Ok(Forward {
            widen: affine(1, [size, inner])?,
            narrow: affine(2, [inner, size])?,
            norm: Norm::read(model, &format!("{layer}_ffn_ffn"), size)?,
        })
    }
}

impl Norm {
    fn read(model: &Model, name: &str, size: usize) -> Result<Norm, Unusable> {
        Ok(Norm {
            scale: model.floats(&format!("{name}_ln_scale"), size)?,
            bias: model.floats(&format!("{name}_ln_bias"), size)?,
        })
    }
}

impl Affine {
    fn read(
        model: &Model,
        name: &str,
        shape: [usize; 2],
        bias: Option<&str>,
    ) -> Result<Affine, Unusable> {
        let table = model.table(name, shape)?;
        let scale = model.scale(&format!("{name}_QuantMultA"))?;
        let [inputs, outputs] = shape;
        let bias = match bias {
            Some(bias) => model.floats(bias, outputs)?,
            None => vec![0.0; outputs],
        };
        let columns = model.bytes()[table.cells.clone()].chunks_exact(inputs);
        Ok(Affine {
            bias: raised(bias, columns, scale, table.scale),
            cells: table.cells,
            inputs,
            outputs,
            scale,
            unit: 1.0 / (scale * table.scale),
        })
    }

    /// The rows of `x`, `inputs` numbers each, times the weight.
    pub fn run(&self, bytes: &[u8], x: &[f32]) -> Vec<f32> {
        let rows = rounded(x, self.scale);
        let mut sums = vec![0; x.len() / self.inputs * self.outputs];
        let columns = Columns {
            cells: &bytes[self.cells.clone()],
            length: self.inputs,
            chosen: None,
        };
        sums::sums(&rows, &columns, &mut sums);
        let mut out = vec![0.0; sums.len()];
        let rows = out.chunks_exact_mut(self.outputs);
        for (out, sums) in rows.zip(sums.chunks_exact(self.outputs)) {
            for ((out, &sum), &bias) in out.iter_mut().zip(sums).zip(&self.bias) {
                *out = sum as f32 * self.unit + bias;
            }
        }
        out
    }
}

impl Words {
    fn read(model: &Model, count: usize, size: usize) -> Result<Words, Unusable> {
        let table = model.table("Wemb", [count, size])?;
        let cells = &model.bytes()[table.cells.clone()];
        let worth = 1.0 / table.scale;
        // The web's engine turns the cells into numbers and rounds those anew,
        // so that the largest is 127. In a model where it already is, that
        // gives the same cells, and only the scale is worked out again.
        let largest = cells
            .iter()
            .map(|&cell| cell.cast_signed().unsigned_abs())
            .max();
        if largest != Some(127) {
            return Err(Unusable("the model's words have another scale"));
        }
        let again = 127.0 / (127.0 * worth);
        let input = model.table("Wemb_QuantMultA", [1, 1])?;
        let cell = model.bytes()[input.cells.start].cast_signed();
        let scale = f32::from(cell) * (1.0 / input.scale);
        if !scale.is_normal() || scale < 0.0 {
            return Err(Unusable("the model has a wrong scale"));
        }
        let bias = model.floats("decoder_ff_logit_out_b", count)?;
        Ok(Words {
            bias: raised(bias, cells.chunks_exact(size), scale, again),
            cells: table.cells,
            size,
            worth,
            scale,
            unit: 1.0 / (scale * again),
        })
    }

    pub fn cells<'a>(&self, bytes: &'a [u8], word: u32) -> &'a [u8] {
        &bytes[self.cells.clone()][word as usize * self.size..][..self.size]
    }

    /// For each of these words the sum that says how likely it is after `x`,
    /// still to be brought to scale with `unit` and its bias.
    pub fn sums(&self, bytes: &[u8], x: &[f32], words: &[u32]) -> Vec<i32> {
        let mut sums = vec![0; words.len()];
        let columns = Columns {
            cells: &bytes[self.cells.clone()],
            length: self.size,
            chosen: Some(words),
        };
        sums::sums(&rounded(x, self.scale), &columns, &mut sums);
        sums
    }
}

/// The bias less what the input adds to each sum by being 127 higher.
fn raised<'a>(
    mut bias: Vec<f32>,
    columns: impl Iterator<Item = &'a [u8]>,
    input: f32,
    weight: f32,
) -> Vec<f32> {
    let less = -((127.0 / input) * (127.0 / weight)) / 127.0;
    for (bias, column) in bias.iter_mut().zip(columns) {
        let sum: i32 = column
            .iter()
            .map(|&cell| i32::from(cell.cast_signed()))
            .sum();
        *bias += sum as f32 * less;
    }
    bias
}

/// The numbers brought to scale and rounded, a half to the even one, from
/// -127 to 127, and 127 higher.
fn rounded(numbers: &[f32], scale: f32) -> Vec<u8> {
    // To so large a number only whole ones can be added, and the lowest byte
    // of the result is the one added. Rounding by its name would be a call
    // for each number on older processors.
    const LARGE: f32 = 12_582_912.0;
    let round = |&number: &f32| {
        let whole = (number * scale).clamp(-127.0, 127.0) + LARGE;
        whole.to_bits().wrapping_add(127) as u8
    };
    numbers.iter().map(round).collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::model::tests::file as model;

    const SIZE: i32 = 32;
    const INNER: i32 = 64;

    fn floats(numbers: impl Iterator<Item = f32>) -> Vec<u8> {
        numbers.flat_map(f32::to_le_bytes).collect()
    }

    /// The file of a small model with made-up weights, a layer on each side.
    pub fn file(words: i32) -> Vec<u8> {
        let mut parts: Vec<(String, u64, [i32; 2], Vec<u8>)> = Vec::new();
        let mut seed = 1u32;
        let mut random = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        };
        // From -100 to 100, so that no sum of two is cut off, and one 127, as
        // the largest of a real table is.
        let mut cells = |[inputs, outputs]: [i32; 2], scale: f32| {
            let cells = (1..inputs * outputs).map(|_| (random() % 201).wrapping_sub(100));
            let cells: Vec<u8> = cells.chain([127]).collect();
            [cells, scale.to_le_bytes().to_vec()].concat()
        };
        let mut weight = |name: &str, shape: [i32; 2]| {
            parts.push((name.to_owned(), 0x4101, shape, cells(shape, 200.0)));
            let scale = floats([20.0].into_iter());
            parts.push((format!("{name}_QuantMultA"), 0x404, [1, 1], scale));
        };
        for name in ["encoder_l1_self", "decoder_l1_context"] {
            for of in ["q", "k", "v", "o"] {
                weight(&format!("{name}_W{of}"), [SIZE, SIZE]);
            }
        }
        for name in ["encoder_l1", "decoder_l1"] {
            weight(&format!("{name}_ffn_W1"), [SIZE, INNER]);
            weight(&format!("{name}_ffn_W2"), [INNER, SIZE]);
        }
        weight("decoder_l1_rnn_W", [SIZE, SIZE]);
        weight("decoder_l1_rnn_Wf", [SIZE, SIZE]);
        let table = cells([words, SIZE], 100.0);
        parts.push(("Wemb".into(), 0x4101, [words, SIZE], table));
        let scale = [vec![127], 1000.0f32.to_le_bytes().to_vec()].concat();
        parts.push(("Wemb_QuantMultA".into(), 0x4101, [1, 1], scale));

        let mut numbers = |name: &str, count: i32, number: f32| {
            let data = floats((0..count).map(|_| number));
            parts.push((name.to_owned(), 0x404, [1, count], data));
        };
        numbers("decoder_ff_logit_out_b", words, 0.1);
        for name in ["encoder_l1_self", "decoder_l1_context"] {
            for of in ["q", "k", "v", "o"] {
                numbers(&format!("{name}_b{of}"), SIZE, 0.2);
            }
        }
        for name in ["encoder_l1", "decoder_l1"] {
            numbers(&format!("{name}_ffn_b1"), INNER, 0.3);
            numbers(&format!("{name}_ffn_b2"), SIZE, 0.4);
        }
        numbers("decoder_l1_rnn_bf", SIZE, 0.5);
        for name in [
            "encoder_l1_self_Wo",
            "encoder_l1_ffn_ffn",
            "decoder_l1_rnn_ffn",
            "decoder_l1_context_Wo",
            "decoder_l1_ffn_ffn",
        ] {
            numbers(&format!("{name}_ln_scale"), SIZE, 1.0);
            numbers(&format!("{name}_ln_bias"), SIZE, 0.0);
        }
        let description = format!(
            "dim-emb: {SIZE}\ntransformer-dim-ffn: {INNER}\ntransformer-heads: 2\n\
             enc-depth: 1\ndec-depth: 1\n"
        );
        let length = [description.len() as i32, 1];
        parts.push((
            "special:model.yml".into(),
            0x101,
            length,
            description.into(),
        ));
        let parts: Vec<_> = parts
            .iter()
            .map(|(name, kind, shape, data)| (&**name, *kind, &shape[..], data.clone()))
            .collect();
        model(&parts)
    }

    #[test]
    fn numbers_are_rounded_to_the_nearest_and_a_half_to_the_even() {
        let numbers = [
            0.0, 0.5, 1.5, -0.5, -1.5, 1.2, -1.2, 126.6, 127.4, 900.0, -900.0,
        ];
        let expected = [0, 0, 2, 0, -2, 1, -1, 127, 127, 127, -127];
        let raised = expected.map(|number| (number + 127) as u8);
        assert_eq!(rounded(&numbers, 1.0), raised);
        assert_eq!(rounded(&[0.25], 6.0), [129]);
    }

    /// A weight does what the rounded numbers in it say, however much its
    /// input was raised.
    #[test]
    fn a_weight_multiplies() {
        let weights = Weights::read(file(264), 264).unwrap();
        let affine = &weights.encoder[0].forward.widen;
        let (inputs, outputs) = (affine.inputs, affine.outputs);
        let x: Vec<f32> = (0..2 * SIZE).map(|n| (n % 7) as f32 / 20.0 - 0.1).collect();
        let out = affine.run(&weights.bytes, &x);
        assert_eq!(out.len(), 2 * INNER as usize);
        let rows = out.chunks_exact(outputs).zip(x.chunks_exact(inputs));
        let cells = &weights.bytes[affine.cells.clone()];
        for (out, x) in rows {
            for (out, column) in out.iter().zip(cells.chunks_exact(inputs)) {
                let cells = column.iter();
                let cells = cells.map(|&cell| f32::from(cell.cast_signed()) / 200.0);
                let sum: f32 = cells.zip(x).map(|(cell, x)| cell * x).sum();
                assert!((out - sum - 0.3).abs() < 1e-4, "{out} {sum}");
            }
        }
    }

    #[test]
    fn a_model_of_another_form_is_refused() {
        let whole = file(264);
        assert!(Weights::read(whole.clone(), 264).is_ok());
        assert!(Weights::read(whole.clone(), 256).is_err());
        let change = |from: &str, to: &str| {
            let at = whole
                .windows(from.len())
                .position(|part| part == from.as_bytes());
            let mut changed = whole.clone();
            changed[at.unwrap()..][..to.len()].copy_from_slice(to.as_bytes());
            Weights::read(changed, 264).is_err()
        };
        assert!(change("dim-emb: 32", "dim-emb: 33"));
        assert!(change("dim-emb: 32", "dim-emb: 64"));
        assert!(change("heads: 2", "heads: 0"));
        assert!(change("heads: 2", "heads: 5"));
        assert!(change("enc-depth: 1", "enc-depth: 2"));
        assert!(change("decoder_l1_rnn_W\0", "decoder_l1_rnn_X\0"));
    }
}
