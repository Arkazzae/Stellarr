//! Sentences set in two weights: the lines of the audit log, and the notes and
//! lists that settings explain things with.
use super::frame::{Frame, Paint};
use super::piece::{Drawn, Piece, Said};
use super::*;
use crate::controls::State;
use stellarr_ui::text::{Face, centred_in};

/// The face of a sentence and that of the words that stand out in it.
#[derive(Clone, Copy)]
pub(super) struct Faces {
    pub plain: Face,
    pub bold: Face,
}
impl Faces {
    pub fn of(self, bold: bool) -> Face {
        if bold { self.bold } else { self.plain }
    }
}
/// Words in one face, from `x` in 1/64 px.
#[derive(Debug, PartialEq)]
pub(super) struct Run {
    pub x: u64,
    pub text: String,
    pub bold: bool,
}
/// Breaks a sentence into lines at most `room` wide, at its spaces, or inside
/// a word that is wider than a line by itself.
pub(super) fn wrapped(spans: &[(String, bool)], faces: Faces, room: u32) -> Vec<Vec<Run>> {
    let limit = u64::from(room.max(1)) * 64;
    let mut words: Vec<Vec<(&str, bool)>> = vec![vec![]];
    for (text, bold) in spans {
        for (i, word) in text.split([' ', '\n', '\t']).enumerate() {
            if i > 0 {
                words.push(vec![]);
            }
            if !word.is_empty() {
                words.last_mut().expect("a word").push((word, *bold));
            }
        }
    }
    let mut lines: Vec<Vec<Run>> = vec![vec![]];
    let mut pen = 0;
    for word in words.into_iter().filter(|w| !w.is_empty()) {
        let wide: u64 = word
            .iter()
            .map(|(t, bold)| faces.of(*bold).run_advance(t))
            .sum();
        let mut gap = if pen == 0 {
            0
        } else {
            faces.plain.run_advance(" ")
        };
        if pen > 0 && pen + gap + wide > limit {
            lines.push(vec![]);
            (pen, gap) = (0, 0);
        }
        for (text, bold) in word {
            let face = faces.of(bold);
            for (i, piece) in face.wrap(text, room.max(1)).enumerate() {
                if i > 0 {
                    lines.push(vec![]);
                    pen = 0;
                }
                let line = lines.last_mut().expect("a line");
                match line.last_mut().filter(|run| run.bold == bold) {
                    // One run keeps the spacing between its words.
                    Some(run) => {
                        if gap > 0 {
                            run.text.push(' ');
                        }
                        run.text.push_str(piece);
                        pen = run.x + face.run_advance(&run.text);
                    }
                    None => {
                        let x = pen + gap;
                        pen = x + face.run_advance(piece);
                        line.push(Run {
                            x,
                            text: piece.into(),
                            bold,
                        });
                    }
                }
                gap = 0;
            }
        }
    }
    lines
}

/// `.set-note`: 13 px at 1.5.
const NOTE: Faces = Faces {
    plain: Face::regular(13),
    bold: Face::new(13, 600),
};
/// A line's pitch in tenths of a pixel.
const PITCH: i32 = 195;

/// Notes and lists that stand in a card.
#[derive(Default)]
pub(super) struct Prose {
    lines: Vec<Line>,
    last: bool,
}
struct Line {
    spans: Vec<(String, bool)>,
    /// How far in it starts and what is left over it, in pixels.
    indent: i32,
    over: i32,
}
impl Prose {
    /// Nothing of the card comes after it.
    pub fn last(self) -> Self {
        Self { last: true, ..self }
    }
    pub fn note(mut self, text: impl Into<String>) -> Self {
        let over = if self.lines.is_empty() { 0 } else { 10 };
        self.push(vec![(text.into(), false)], 0, over);
        self
    }
    pub fn push(&mut self, spans: Vec<(String, bool)>, indent: i32, over: i32) {
        self.lines.push(Line {
            spans,
            indent,
            over,
        });
    }
}
/// Its lines laid out: where each starts, the second in tenths of a pixel.
struct Set(Vec<(i32, i32, Vec<Run>)>);
impl Piece for Prose {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        // The card's 20 px less the 4 a note stands higher by.
        let mut y = (at.y + 16) * 10;
        let mut set = vec![];
        for line in self.lines {
            y += line.over * 10;
            let room = (at.width as i32 - line.indent).max(1) as u32;
            for runs in wrapped(&line.spans, NOTE, room) {
                set.push((at.x + line.indent, y, runs));
                y += PITCH;
            }
        }
        let under = if self.last { 34 } else { 14 };
        let high = ((y + 5) / 10 - at.y + under) as u32;
        let r = Rect::new(at.x, at.y, at.width, high);
        f.paint.push(Paint::Own(r, Box::new(Set(set))));
        high
    }
    fn begins(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let spans = self.lines.iter().flat_map(|l| &l.spans);
        spans.map(|s| s.0.as_str()).collect::<Vec<_>>().join(" ")
    }
}
impl Drawn for Set {
    fn draw(&self, _: &ChatScene, s: &mut Surface, _: Rect, _: State) {
        let lead = centred_in(13, 13 * 150, 20);
        for (x, y, runs) in &self.0 {
            for run in runs {
                let x = (i64::from(*x) << 6) + run.x as i64;
                let face = NOTE.of(run.bold);
                face.draw_run(s, x, (y + 5) / 10 + lead, &run.text, DIM);
            }
        }
    }
    fn said(&self) -> Said {
        let runs = self.0.iter().flat_map(|(_, _, runs)| runs);
        let words: Vec<_> = runs.map(|run| run.text.as_str()).collect();
        Said {
            detail: words.join(" "),
            ..Said::default()
        }
    }
}
