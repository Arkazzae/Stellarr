//! Several programs' sound made one, 20 ms at a time.
use std::collections::{BTreeMap, VecDeque};

pub const CHANNELS: usize = 2;
/// 20 ms at 48 kHz, the left and the right in turn.
pub const FRAME: usize = CHANNELS * 960;
/// What a program's sound waits for before it is heard, so that a piece that
/// comes a little late leaves no hole.
const AHEAD: usize = 2 * FRAME;
/// The most of it that waits; what is older goes.
const MOST: usize = 5 * FRAME;

#[derive(Default)]
struct Voice {
    samples: VecDeque<f32>,
    /// It has gathered enough and is heard.
    runs: bool,
}
#[derive(Default)]
pub struct Mix(BTreeMap<u32, Voice>);

impl Mix {
    pub fn give(&mut self, from: u32, samples: impl Iterator<Item = f32>) {
        let voice = self.0.entry(from).or_default();
        voice.samples.extend(samples);
        // Whole pairs go, so that the sides never change places.
        let late = voice.samples.len().saturating_sub(MOST);
        voice.samples.drain(..late.next_multiple_of(CHANNELS));
        voice.runs |= voice.samples.len() >= AHEAD;
    }
    pub fn end(&mut self, from: u32) {
        self.0.remove(&from);
    }
    /// The next 20 ms, or none while nothing plays.
    pub fn next(&mut self) -> Option<Vec<f32>> {
        let mut frame: Option<Vec<f32>> = None;
        for voice in self.0.values_mut().filter(|v| v.runs) {
            let there = voice.samples.len().min(FRAME);
            voice.runs = there == FRAME;
            let frame = frame.get_or_insert_with(|| vec![0.; FRAME]);
            for (sum, x) in frame.iter_mut().zip(voice.samples.drain(..there)) {
                *sum += x;
            }
        }
        if let Some(frame) = &mut frame {
            for x in frame {
                *x = x.clamp(-1., 1.);
            }
        }
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(level: f32) -> impl Iterator<Item = f32> {
        std::iter::repeat_n(level, FRAME)
    }

    #[test]
    fn programs_are_heard_together_and_no_louder_than_can_be() {
        let mut mix = Mix::default();
        assert!(mix.next().is_none());
        mix.give(1, piece(0.25));
        assert!(mix.next().is_none(), "it gathers some first");
        mix.give(1, piece(0.25));
        for _ in 0..2 {
            mix.give(2, piece(0.5));
        }
        assert_eq!(mix.next().unwrap(), [0.75; FRAME]);
        for _ in 0..2 {
            mix.give(3, piece(0.75));
        }
        assert_eq!(mix.next().unwrap(), [1.; FRAME]);
    }
    #[test]
    fn one_that_ends_or_falls_behind_leaves_the_others_be() {
        let mut mix = Mix::default();
        for _ in 0..9 {
            mix.give(1, piece(0.5));
        }
        mix.give(2, piece(0.25).chain(piece(0.25)));
        mix.end(2);
        // Only the newest 100 ms waited.
        for _ in 0..5 {
            assert_eq!(mix.next().unwrap(), [0.5; FRAME]);
        }
        assert_eq!(mix.next().unwrap(), [0.; FRAME]);
        assert!(mix.next().is_none());
    }
}
