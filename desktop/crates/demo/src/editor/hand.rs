//! How a field sets what is written in it, and where that puts its lines.
use super::*;
use crate::inline::{bits, px, reach};
use stellarr_client::chat_ops::appearance::Theme;
use stellarr_ui::text::{Face, LineBox, breaks};

/// The face, the lines and the padding of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hand {
    pub face: Face,
    /// The face's size in whole pixels, a half rounded up: the browser rounds
    /// its ascent so.
    pub(super) own: u32,
    /// A line in hundredths of a pixel.
    line: u32,
    /// What the field leaves over its first line and under its last.
    pad: u32,
    /// What it leaves on either side of its words, in a dialog, where its bar
    /// stands past them and ends over the grip in the corner.
    pub(super) side: u32,
    /// The field holds one line, which moves under the caret.
    pub one: bool,
    /// Written as code: how far right of the field's edge its letters begin,
    /// in 1/64 px, which is less than one.
    pub code: Option<i64>,
}
/// Rows a message field grows to.
const ROWS: u32 = 8;
/// What a field of code grows to: `CODE_MAX_HEIGHT`.
const CODE_TALL: u32 = 250;
/// What the head over the code takes of a third of the window.
const HEAD: u32 = 40;

impl Hand {
    /// A field of several lines.
    pub const PLAIN: Self = Self {
        face: Face::new(15, 400),
        own: 15,
        line: 2200,
        pad: 0,
        side: 0,
        one: false,
        code: None,
    };
    /// A field of one line.
    pub const ONE: Self = Self {
        one: true,
        ..Self::PLAIN
    };
    /// `.set-input`, and `large` on a phone or under a finger.
    pub const fn setting(large: bool) -> Self {
        let (own, line) = if large { (16, 2560) } else { (14, 2240) };
        Self {
            face: Face::new(own, 400),
            own,
            line,
            ..Self::ONE
        }
    }
    /// `.pf-bio-editor textarea`, and `large` where the others are.
    pub const fn bio(large: bool) -> Self {
        let (own, line) = if large { (16, 2480) } else { (14, 2170) };
        Self {
            face: Face::new(own, 400),
            own,
            line,
            ..Self::PLAIN
        }
    }
    /// A dialog's field of several lines at 14 px, each `line` high, with the
    /// padding inside its box: `side` px and, over and under them, `pad`.
    pub const fn area(line: u32, side: u32, pad: u32) -> Self {
        Self {
            face: Face::new(14, 400),
            own: 14,
            line,
            pad,
            side,
            ..Self::PLAIN
        }
    }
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
    /// How `draft` is written where words are in this hand: `.field` of the
    /// code editor once it is code, whose placeholder keeps the page's face.
    pub fn source(self, draft: &Draft, compact: bool) -> Self {
        if !draft.is_code() {
            return self;
        }
        let own = if compact { 16 } else { 13 };
        Self {
            face: Face::new(14, 400),
            own,
            line: 160 * own,
            code: Some(draft.read().gutter(own) % 64),
            ..Self::PLAIN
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
    /// Which of `lines` are in view in `port` px once `scroll` are past.
    pub(super) fn shown(self, scroll: i32, port: u32, lines: usize) -> Range<usize> {
        let line = |y: i32| (100 * i64::from(y.max(0)) / i64::from(self.line)) as usize;
        let from = line(scroll - self.pad()).min(lines);
        let to = line(scroll - self.pad() + port as i32) + 1;
        from..to.clamp(from, lines)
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
    /// How high a field of code stands: its lines, and the bar under them
    /// where one is too long for `width`, up to a third of the window with
    /// the head over them.
    pub fn grown_code(self, draft: &Draft, width: u32, window: u32, most: u32) -> u32 {
        let read = draft.read();
        let bar = if self.widest(&read) > width { BAR } else { 0 };
        let one = self.tall(1);
        (self.tall(read.lines.len()) + bar)
            .min(CODE_TALL)
            .min((window * 33 / 100).saturating_sub(HEAD).max(one))
            .min(most.max(one))
    }
    /// The whole pixels that the numbers beside code take before its field.
    pub fn gutter(self, draft: &Draft) -> i32 {
        (draft.read().gutter(self.own) / 64) as i32
    }
    /// How wide the longest line of code is.
    pub(super) fn widest(self, read: &Read) -> u32 {
        let ahead = self.code.unwrap_or_default();
        // The caret after the last letter has a pixel of its own.
        px(ahead + read.widest(self.own)) as u32 + 1
    }
    /// The line `i` of a field whose first line begins at `y`.
    pub(super) fn line_box(self, y: i32, i: usize) -> LineBox {
        let below = (i as u32 * self.line) as i32;
        self.face.line_below(self.line, y, below)
    }
    /// The first pixel and the height of the caret, and of what an input
    /// method underlines, in line `i`.
    pub(super) fn caret(self, y: i32, i: usize, scale: f32) -> (i32, u32) {
        let line = self.line_box(y, i);
        if self.code.is_some() {
            return mono::caret(line, self.own, scale);
        }
        (line.top(self.own, scale), self.own + 4)
    }
    pub(crate) fn measure(self, text: &str) -> u32 {
        if self.code.is_some() {
            mono::width(text, self.own)
        } else {
            self.face.width(text)
        }
    }
    pub(super) fn index(self, text: &str, x: u32) -> usize {
        let Some(ahead) = self.code else {
            return self.face.caret_at(text, x);
        };
        let x = 64 * i64::from(x) - ahead;
        for bit in bits(text, self.own) {
            if x >= bit.x + bit.width {
                continue;
            }
            let words = &text[bit.range.clone()];
            let into = (x - bit.x).max(0);
            return bit.range.start
                + match words {
                    "\t" if 2 * into < bit.width => 0,
                    "\t" => 1,
                    _ => mono::caret_at(words, self.own, (into / 64) as u32),
                };
        }
        text.len()
    }
    /// How far into `text`, a line from its start, the caret before `at`
    /// stands.
    pub(crate) fn reach(self, text: &str, at: usize) -> i32 {
        if let Some(ahead) = self.code {
            return px(ahead + reach(&text[..at], self.own));
        }
        (if bidi::directional(text) {
            bidi::caret_x(text, self.face.size(), at)
        } else {
            self.face.caret_x(text, at)
        }) as i32
    }
    /// [Self::reach] of the caret itself, see [Face::caret_left].
    pub(super) fn stands(self, text: &str, at: usize) -> i32 {
        match self.code {
            // The field's own edge is on a whole pixel first.
            Some(ahead) => px(ahead) + (reach(&text[..at], self.own) >> 6) as i32,
            None if bidi::directional(text) => self.reach(text, at),
            None => self.face.caret_left(text, at) as i32,
        }
    }
    /// The size `bidi` measures at.
    pub(super) fn size(self) -> u32 {
        self.face.size()
    }

    /// Breaks one paragraph of `text`, whose first byte is `offset`, into
    /// lines at most `width` wide. They break at the last place that fits
    /// where the browser lets a line end, as in a textarea, whose spaces may
    /// hang past the edge. Longer words break between letters.
    pub(super) fn wrap(self, text: &str, offset: usize, width: u32, out: &mut Vec<Range<usize>>) {
        let mut start = 0;
        if bidi::directional(text) {
            while start < text.len() {
                let end = start + bidi::fitting_prefix(&text[start..], self.size(), width);
                out.push(offset + start..offset + end);
                start = end;
            }
            return;
        }
        let limit = i64::from(width) * 64;
        let mut pen = 0;
        let mut places = breaks(text).peekable();
        let mut last = None;
        for (i, letter, step) in self.face.steps(text) {
            while places.next_if(|&at| at < i).is_some() {}
            if places.next_if_eq(&i).is_some() {
                last = Some((i, pen));
            }
            let blank = letter.chars().all(char::is_whitespace);
            if i > start && !blank && pen + step > limit {
                if let Some((at, before)) = last.take() {
                    out.push(offset + start..offset + at);
                    start = at;
                    pen -= before;
                }
                if i > start && pen + step > limit {
                    out.push(offset + start..offset + i);
                    start = i;
                    pen = 0;
                }
            }
            pen += step;
        }
        out.push(offset + start..offset + text.len());
    }
    /// The lines of what stands in an empty field, broken as its words are.
    pub(crate) fn hinted(self, hint: &str, width: u32) -> Vec<Range<usize>> {
        let mut lines = Vec::new();
        self.wrap(hint, 0, width, &mut lines);
        lines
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

    /// The caret of code is as many whole pixels in as its letters take, from
    /// the pixel the field begins on. With letters 7.83 wide and a field that
    /// begins at 0.31, the web's is 7 in after "a" and 39 after "abcde".
    #[test]
    fn the_caret_of_code_counts_from_the_fields_pixel() {
        let code = |ahead| Hand {
            own: 13,
            code: Some(ahead),
            ..Hand::PLAIN
        };
        for at in 0..=5 {
            let letters = mono::caret_left("abcde", 13, at) as i32;
            assert_eq!(code(20).stands("abcde", at), letters);
            assert_eq!(code(40).stands("abcde", at), 1 + letters);
        }
    }

    /// The name of a channel, in the field's own words or typed, may part
    /// at its hyphens.
    #[test]
    fn a_line_may_end_after_a_hyphen() {
        let h = hand(0, false, false);
        let text = "Napisz w #nocne-wypady";
        let width = h.measure("Napisz w #nocne-") + 4;
        let lines = h.hinted(text, width).into_iter().map(|line| &text[line]);
        assert_eq!(lines.collect::<Vec<_>>(), ["Napisz w #nocne-", "wypady"]);
    }

    #[test]
    fn words_break_where_they_no_longer_fit() {
        let h = hand(0, false, false);
        let text = "Zażółć gęślą jaźń i jeszcze trochę dalej";
        let fits = |words: &str, width| h.face.fit(words) <= width;
        for width in [60, 100, 180] {
            let mut lines = vec![];
            h.wrap(text, 0, width, &mut lines);
            assert_eq!(lines.last().unwrap().end, text.len());
            for (i, line) in lines.iter().enumerate() {
                let words = &text[line.clone()];
                assert!(fits(words.trim_end(), width), "{words}");
                if let Some(next) = lines.get(i + 1) {
                    let word = text[next.clone()].split(' ').next().unwrap();
                    assert!(!fits(&format!("{words}{word}"), width));
                }
            }
        }
    }
}
