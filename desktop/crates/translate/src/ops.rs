// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
//
// Taken from fxtranslate 0.5.1 by Greg Tatum, src/ops.rs (see the crate's
// README.md) and changed: only what the engine here uses is left, and it adds
// up and rounds as the web's engine does, on every computer.

//! The arithmetic of the layers that are not in bytes. Fractions added up in
//! another order differ in the last place, and when two words are as good to
//! the model that is enough for the other one. So the order is that of the
//! web's engine, here and in what calls it: `tests/web.rs` notices another.

/// Keeps the division in `normalize` from being one by nothing.
const SMALLEST: f32 = 1e-6;

/// The sum of the products, added up one after another. Eight sums side by
/// side would be little faster and change some 3 messages of 100.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// The same in four sums. The lengths are a multiple of four.
pub fn dot_in_fours(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0; 4];
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) {
        for (sum, (a, b)) in sums.iter_mut().zip(a.iter().zip(b)) {
            *sum += a * b;
        }
    }
    (sums[0] + sums[1]) + (sums[2] + sums[3])
}

/// Adds what a layer was given to what it made of that, and brings each row
/// to the mean 0 and the deviation 1, then to the model's own.
pub fn normalize(rows: &mut [f32], given: &[f32], scale: &[f32], bias: &[f32]) {
    let size = scale.len();
    for (row, given) in rows.chunks_exact_mut(size).zip(given.chunks_exact(size)) {
        for (number, given) in row.iter_mut().zip(given) {
            *number += given;
        }
        let mean = row.iter().sum::<f32>() / size as f32;
        for number in row.iter_mut() {
            *number -= mean;
        }
        let deviation = (dot(row, row) / size as f32 + SMALLEST).sqrt();
        for ((number, scale), bias) in row.iter_mut().zip(scale).zip(bias) {
            *number = scale * (*number / deviation) + bias;
        }
    }
}

/// Makes shares of these numbers that add up to 1. The web's engine takes
/// them in fours or one by one, which comes to other last places.
pub fn softmax(numbers: &mut [f32], fours: bool) {
    let largest = numbers.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sums = [0.0; 4];
    for (at, number) in numbers.iter_mut().enumerate() {
        let below = *number - largest;
        *number = if fours {
            exp_in_fours(below)
        } else {
            exp(below)
        };
        sums[if fours { at % 4 } else { 0 }] += *number;
    }
    let sum: f32 = sums.iter().sum();
    for number in numbers {
        *number /= sum;
    }
}

pub fn sigmoid(x: f32) -> f32 {
    let power = exp_in_fours(x);
    power / (1.0 + power)
}

/// The systems' own `exp` differ in the last place. Rounded from twice as
/// many places they agree.
pub fn exp(x: f32) -> f32 {
    f64::from(x).exp() as f32
}

/// `exp` as the web's engine works it out for four numbers at once: 2 to a
/// whole power, times a polynomial for the rest. It is `exp_ps` of
/// sse_mathfun.h, Copyright (C) 2007 Julien Pommier, written anew in Rust; the
/// notice is in packaging/TRANSLATE.txt.
fn exp_in_fours(x: f32) -> f32 {
    const MOST: f32 = 88.376_26;
    let x = x.clamp(-MOST, MOST);
    let power = x * std::f32::consts::LOG2_E + 0.5;
    let whole = power as i32 as f32;
    let whole = if whole > power { whole - 1.0 } else { whole };
    // The logarithm of 2 in two parts, the first of which has few digits.
    let rest = x - whole * 0.693_359_4 - whole * -0.000_212_194_44;
    let mut sum = 0.000_198_756_91;
    for next in [
        0.001_398_199_9,
        0.008_333_452,
        0.041_665_796,
        0.166_666_66,
        0.5,
    ] {
        sum = sum * rest + next;
    }
    let sum = sum * (rest * rest) + rest + 1.0;
    sum * f32::from_bits(((whole as i32 + 127) << 23).cast_unsigned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_normalized_with_what_the_layer_was_given() {
        let mut rows = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0].repeat(2);
        let given = [[0.0; 8], [1.0; 8]].concat();
        let scale = [1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 2.0];
        let bias = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 10.0, 0.0];
        normalize(&mut rows, &given, &scale, &bias);
        // The mean is 4.5 and the deviation the root of 5.25.
        for row in rows.as_chunks::<8>().0 {
            for (number, expected) in row.iter().zip([-1.52753, -1.09109, -0.65465]) {
                assert!((number - expected).abs() < 1e-4, "{number}");
            }
            assert!((row[6] - 11.09109).abs() < 1e-4);
            assert!((row[7] - 3.05505).abs() < 1e-4);
        }
    }

    #[test]
    fn shares_add_up_and_grow_with_the_number() {
        for fours in [false, true] {
            let mut numbers = [1000.0, 1001.0, 900.0, 800.0, 1000.0];
            softmax(&mut numbers, fours);
            assert!((numbers[0] - 0.211_942).abs() < 1e-5);
            assert!((numbers[1] - 0.576_117).abs() < 1e-5);
            assert!(numbers[2] < 1e-30 && numbers[3] < 1e-30);
            assert_eq!(numbers[4], numbers[0]);
        }
        assert_eq!(sigmoid(0.0), 0.5);
        assert!((sigmoid(1.0) - 0.731_059).abs() < 1e-5);
        assert!((sigmoid(-1.0) - 0.268_941).abs() < 1e-5);
        assert_eq!(sigmoid(200.0), 1.0);
        assert_eq!(sigmoid(-200.0), 0.0);
    }

    #[test]
    fn both_ways_come_to_nearly_the_same_power() {
        for n in -870..=870 {
            let x = n as f32 / 10.0;
            let (one, fours) = (exp(x), exp_in_fours(x));
            assert!((one - fours).abs() <= one * 3e-7, "{x}: {one} {fours}");
        }
        assert_eq!(exp_in_fours(0.0), 1.0);
    }

    #[test]
    fn a_dot_product_takes_in_every_number() {
        let a: Vec<f32> = (0..24).map(|n| n as f32).collect();
        assert_eq!(dot(&a, &a), 4324.0);
        assert_eq!(dot_in_fours(&a, &a), 4324.0);
    }
}
