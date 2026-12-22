//! How a field sets what is written in it, and where that puts its lines.
use super::*;
use stellarr_client::chat_ops::appearance::Theme;
use stellarr_ui::text::{Face, LineBox};

/// The face, the lines and the padding of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hand {
    pub face: Face,
    /// The face's size in whole pixels, a half rounded up: the browser rounds
    /// its ascent so.
    own: u32,
    /// A line in hundredths of a pixel.
    line: u32,
    /// What the field leaves over its first line and under its last.
    pad: u32,
    /// The field holds one line, which moves under the caret.
    pub one: bool,
    /// Written as source in this language.
    pub code: Option<&'static str>,
}
/// Rows a message field grows to.
const ROWS: u32 = 8;

impl Hand {
    /// A field of several lines in a settings page.
    pub const PLAIN: Self = Self {
        face: Face::new(15, 400),
        own: 15,
        line: 2200,
        pad: 0,
        one: false,
        code: None,
    };
    /// A field of one line.
    pub const ONE: Self = Self {
        one: true,
        ..Self::PLAIN
    };
    /// `.mp-send input`: smaller words, and at 16 px on a phone or under a
    /// finger.
    pub const fn card(touch: bool) -> Self {
        let own = if touch { 16 } else { 13 };
        Self {
            face: Face::new(own, 400),
            own,
            ..Self::ONE
        }
    }
    /// `.msg-edit-field`: a message being rewritten, at one size whatever the
    /// density, and at 16 px under a finger.
    pub const fn rewriting(touch: bool) -> Self {
        let (own, line) = if touch { (16, 2560) } else { (15, 2400) };
        Self {
            face: Face::new(own, 400),
            own,
            line,
            ..Self::PLAIN
        }
    }
    /// `.composer textarea`: what is typed is set like what was sent, and at
    /// 16 px or more where a phone's browser would zoom in on less. `tight`
    /// is a place whose messages stand close whatever the density.
    pub fn message(theme: &Theme, compact: bool, tight: bool) -> Self {
        let (face, own, size) = match (theme.size, compact) {
            (1.., _) => (Face::new(16, 400).and_a_half(), 17, 1650),
            (_, true) => (Face::new(16, 400), 16, 1600),
            (0, _) => (Face::new(15, 400), 15, 1500),
            _ => (Face::new(13, 400).and_a_half(), 14, 1350),
        };
        let leading = if theme.compact || tight { 145 } else { 160 };
        Self {
            face,
            own,
            line: size * leading / 100,
            pad: 6,
            ..Self::PLAIN
        }
    }
    /// The same words as source.
    pub fn source(self, language: Option<&'static str>) -> Self {
        match language {
            Some(_) => Self {
                code: language,
                pad: self.pad,
                ..Self::PLAIN
            },
            None => self,
        }
    }
    /// The same for a command's name, which stands out as it is typed.
    pub(super) fn strong(self) -> Self {
        let face = match self.own {
            14 => Face::new(13, 550).and_a_half(),
            // The largest has no cut at 550.
            17 => Face::new(16, 600).and_a_half(),
            size => Face::new(size, 550),
        };
        Self { face, ..self }
    }
    pub(super) fn pad(self) -> i32 {
        self.pad as i32
    }
    /// The top of line `i`, from the top of the first.
    pub fn top(self, i: usize) -> i32 {
        ((i as u64 * u64::from(self.line) + 50) / 100) as i32
    }
    /// What `lines` take with the padding round them.
    pub fn tall(self, lines: usize) -> u32 {
        self.top(lines.max(1)) as u32 + 2 * self.pad
    }
    /// How high a message field of `lines` stands in a window `window` high
    /// (`useAutosizedField`): eight rows, or a third of the window. What is
    /// over `most` scrolls sooner, but a line always shows.
    pub fn grown(self, lines: usize, window: u32, most: u32) -> u32 {
        let rows = (ROWS * self.line).div_ceil(100).min(192);
        let one = self.tall(1);
        self.tall(lines)
            .min(rows)
            .min((window * 33 / 100).max(one))
            .min(most.max(one))
    }
    /// The line `i` of a field whose first line begins at `y`.
    pub(super) fn line_box(self, y: i32, i: usize) -> LineBox {
        let below = (i as u32 * self.line) as i32;
        self.face.line_below(self.line, y, below)
    }
    /// The first pixel and the height of the caret, and of what an input
    /// method underlines, in line `i`.
    pub(super) fn caret(self, y: i32, i: usize, scale: f32) -> (i32, u32) {
        (self.line_box(y, i).top(self.own, scale), self.own + 4)
    }
    pub(crate) fn measure(self, text: &str) -> u32 {
        if self.code.is_some() {
            mono::width(text, self.own)
        } else {
            self.face.width(text)
        }
    }
    pub(super) fn index(self, text: &str, x: u32) -> usize {
        if self.code.is_some() {
            mono::caret_at(text, self.own, x)
        } else {
            self.face.caret_at(text, x)
        }
    }
    /// How far into `text` the caret before `at` stands.
    pub(crate) fn reach(self, text: &str, at: usize) -> i32 {
        (if self.code.is_some() {
            mono::width(&text[..at], self.own)
        } else if bidi::directional(text) {
            bidi::caret_x(text, self.face.size(), at)
        } else {
            self.face.caret_x(text, at)
        }) as i32
    }
    /// The size `bidi` measures at.
    pub(super) fn size(self) -> u32 {
        self.face.size()
    }

    /// Breaks one paragraph of `text`, whose first byte is `offset`, into
    /// lines at most `width` wide. Prose breaks after the last space that
    /// fits, as in a textarea, whose spaces may hang past the edge. Longer
    /// words, and source, break between letters.
    pub(super) fn wrap(self, text: &str, offset: usize, width: u32, out: &mut Vec<Range<usize>>) {
        let mut start = 0;
        if self.code.is_none() && bidi::directional(text) {
            while start < text.len() {
                let end = start + bidi::fitting_prefix(&text[start..], self.size(), width);
                out.push(offset + start..offset + end);
                start = end;
            }
            return;
        }
        let limit = i64::from(width) * 64 + 32;
        let mut pen = 0;
        let mut space = None;
        let mut put = |i: usize, letter: &str, step: i64| {
            let blank = self.code.is_none() && letter.chars().all(char::is_whitespace);
            if i > start && !blank && pen + step >= limit {
                if let Some((at, before)) = space.take() {
                    out.push(offset + start..offset + at);
                    start = at;
                    pen -= before;
                }
                if i > start && pen + step >= limit {
                    out.push(offset + start..offset + i);
                    start = i;
                    pen = 0;
                }
            }
            pen += step;
            if blank {
                space = Some((i + letter.len(), pen));
            }
        };
        if self.code.is_some() {
            for (i, letter) in text.grapheme_indices(true) {
                put(i, letter, i64::from(mono::width(letter, self.own)) * 64)
            }
        } else {
            for (i, letter, step) in self.face.steps(text) {
                put(i, letter, step)
            }
        }
        out.push(offset + start..offset + text.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hand(size: i8, compact: bool, phone: bool) -> Hand {
        let theme = Theme {
            size,
            compact,
            ..Theme::default()
        };
        Hand::message(&theme, phone, false)
    }

    /// `scrollHeight` of the web's field at the three sizes and the two
    /// densities, and its cap of eight rows, 192 px or a third of the window.
    #[test]
    fn a_message_field_grows_by_the_webs_lines() {
        let tall = |h: Hand| [1, 2, 5].map(|n| h.tall(n));
        assert_eq!(tall(hand(0, false, false)), [36, 60, 132]);
        assert_eq!(tall(hand(-1, false, false)), [34, 55, 120]);
        assert_eq!(tall(hand(1, false, false)), [38, 65, 144]);
        assert_eq!(tall(hand(0, true, false)), [34, 56, 121]);
        assert_eq!(tall(hand(0, false, true)), [38, 63, 140]);
        let h = hand(0, false, false);
        assert_eq!(h.grown(30, 900, u32::MAX), 192);
        assert_eq!(hand(-1, false, false).grown(30, 900, u32::MAX), 173);
        assert_eq!(h.grown(30, 480, u32::MAX), 158);
        assert_eq!(h.grown(30, 90, 0), 36, "a line always shows");
    }

    #[test]
    fn words_break_where_they_no_longer_fit() {
        let h = hand(0, false, false);
        let text = "Zażółć gęślą jaźń i jeszcze trochę dalej";
        for width in [60, 100, 180] {
            let mut lines = vec![];
            h.wrap(text, 0, width, &mut lines);
            assert_eq!(lines.last().unwrap().end, text.len());
            for (i, line) in lines.iter().enumerate() {
                let words = &text[line.clone()];
                assert!(h.measure(words.trim_end()) <= width, "{words}");
                if let Some(next) = lines.get(i + 1) {
                    let word = text[next.clone()].split(' ').next().unwrap();
                    assert!(h.measure(&format!("{words}{word}")) > width);
                }
            }
        }
    }
}
