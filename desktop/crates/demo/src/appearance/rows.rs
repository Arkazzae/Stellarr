//! The rows of a settings group, placed as the browser places them: every
//! line takes its line-height, a fraction of a pixel and all, and what is
//! painted stands on the nearest whole one. Rounding each row on its own
//! would drift a pixel further from the web with every few rows.
use super::pane::{Decor, Pane, Target};
use super::*;
use stellarr_ui::text::{Face, LineBox};

/// Whole pixels in the 64ths the browser lays out in.
pub(crate) const fn px(n: i32) -> i32 {
    n * 64
}
pub(crate) const fn snap(n: i32) -> i32 {
    (n + 32) >> 6
}

/// Where a control stands: the whole pixels of its box, and how far under
/// their top it begins, in 64ths of one. A button's icon and its label each
/// take the pixel nearest to their own place.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Seat {
    pub at: Rect,
    pub rest: i32,
}
impl Seat {
    /// A box whose top is `y`, in 64ths of a pixel.
    pub fn new(x: i32, y: i32, (w, h): (u32, u32)) -> Self {
        Self {
            at: Rect::new(x, snap(y), w, h),
            rest: y - px(snap(y)),
        }
    }
}
impl From<Rect> for Seat {
    fn from(at: Rect) -> Self {
        Self { at, rest: 0 }
    }
}

/// How words are set: a face, its CSS `line-height` in hundredths and a
/// colour. A `max-width` in `ch` holds the web's longer sentences in.
#[derive(Clone, Copy)]
pub(crate) struct Words {
    face: Face,
    leading: u32,
    color: Color,
    ch: u32,
    indent: u32,
    whole: bool,
}
/// `b` of `.sec-copy`, and the 12 px sentence under it.
pub(crate) const TITLE: Words = Words::new(14, 550, 160, INK);
pub(crate) const SMALL: Words = Words::new(12, 400, 145, DIM).whole();
/// `b` of `.acc-security-copy`, and the 13 px sentence under it.
pub(crate) const NAME: Words = Words::new(14, 600, 160, INK);
pub(crate) const DETAIL: Words = Words::new(13, 400, 145, DIM).within(62);
/// `.acc-security-empty`: what stands in a list with nothing in it.
pub(crate) const EMPTY: Words = Words::new(13, 400, 160, BODY);
/// `.frm-lab`, and the sentences under its name.
pub(crate) const LABEL: Words = Words::new(14, 500, 160, INK).whole();
pub(crate) const SENTENCE: Words = Words::new(13, 400, 145, DIM).whole();
/// `.sec-note`, `.sec-answer` and what else explains at 13/1.5.
pub(crate) const NOTE: Words = Words::new(13, 400, 150, DIM);

impl Words {
    pub const fn new(size: u32, weight: u16, leading: u32, color: Color) -> Self {
        Self {
            face: Face::new(size, weight),
            leading,
            color,
            ch: 0,
            indent: 0,
            whole: false,
        }
    }
    pub const fn tint(self, color: Color) -> Self {
        Self { color, ..self }
    }
    pub const fn within(self, ch: u32) -> Self {
        Self { ch, ..self }
    }
    /// `letter-spacing`, in thousandths of the size.
    pub const fn tight(self, by: i16) -> Self {
        Self {
            face: self.face.tracking(by),
            ..self
        }
    }
    /// Leaves room for a mark that stands before the words.
    pub const fn after(self, indent: u32) -> Self {
        Self { indent, ..self }
    }
    /// Leaves whole a word wider than the room, which then runs over it: on
    /// the web only text with an `overflow-wrap` is cut inside one.
    pub const fn whole(self) -> Self {
        Self {
            whole: true,
            ..self
        }
    }
    /// Cuts such a word where the room ends, as in a `p` or a `li`.
    pub const fn cut(self) -> Self {
        Self {
            whole: false,
            ..self
        }
    }
    pub fn face(self) -> Face {
        self.face
    }
    pub fn color(self) -> Color {
        self.color
    }
    /// One line's height in 64ths, cut to a whole one as in the browser.
    pub const fn line(self) -> i32 {
        (self.face.size() * self.leading * 64 / 100) as i32
    }
    /// Where a line that begins at `y`, a place in 64ths, is drawn.
    pub fn at(self, y: i32) -> LineBox {
        let line = self.face.size() * self.leading;
        let whole = LineBox::below(self.face.size(), line, snap(y), 0);
        whole.lowered(y - px(snap(y)))
    }
    fn width(self, room: u32) -> u32 {
        let room = room.saturating_sub(self.indent);
        match self.ch {
            0 => room,
            n => room.min((self.face.run_advance("0") * u64::from(n) / 64) as u32),
        }
    }
    /// How wide a box is that keeps `text` on one line.
    pub fn fit(self, text: &str) -> u32 {
        self.face.fit(text)
    }
    /// How far into `room` a line of `text` in its middle begins.
    pub fn amid(self, text: &str, room: u32) -> i32 {
        snap((px(room as i32) - self.face.run_advance(text) as i32).max(0) / 2)
    }
    pub fn tall(self, text: &str, room: u32) -> i32 {
        self.line() * self.broken(text, room).count().max(1) as i32
    }
    /// The words line by line from `y`, a place in 64ths, down.
    pub fn lines(self, text: &str, y: i32, room: u32) -> impl Iterator<Item = (LineBox, &str)> {
        let line = self.line();
        self.broken(text, room)
            .enumerate()
            .map(move |(i, words)| (self.at(y + line * i as i32), words))
    }
    fn broken(self, text: &str, room: u32) -> impl Iterator<Item = &str> {
        let room = self.width(room);
        let whole = self.whole.then(|| self.face.wrap_words(text, room));
        let cut = (!self.whole).then(|| self.face.wrap(text, room));
        whole.into_iter().flatten().chain(cut.into_iter().flatten())
    }
}

/// What stands in a row: its lines, and how they and its button stand.
struct Shape {
    /// Above and below, between two lines, and before the button.
    pad: i32,
    gap: i32,
    aside: u32,
    /// Whether the button stands in the middle of the row or at its top.
    middle: bool,
    /// Whether it goes under the words instead, once the window is narrow.
    drops: bool,
}

/// What parts the two columns of [`Rows::beside`].
const ASIDE: i32 = 28;

/// The rows of the group that is open, from the top down.
pub(crate) struct Rows<'a> {
    p: &'a mut Pane,
    window: u32,
    x: i32,
    w: u32,
    /// In 64ths of a pixel.
    y: i32,
}
impl<'a> Rows<'a> {
    pub(super) fn new(p: &'a mut Pane, window: u32) -> Self {
        // The border is part of the box; the padding is 20 px, or 16 px on
        // a phone.
        let pad = if window < 768 { 17 } else { 21 };
        Self {
            x: p.x + pad,
            w: p.width.saturating_sub(2 * pad as u32),
            y: p.fine(),
            window,
            p,
        }
    }
    /// A phone's stylesheet, `max-width: 767px`.
    pub fn phone(&self) -> bool {
        self.window < 768
    }
    /// Whether fields are typed in at 16 px, on a phone and for a finger.
    pub fn large(&self) -> bool {
        self.phone() || self.p.touch
    }
    /// See [`Pane::tall`].
    pub fn tall(&self, button: u32) -> u32 {
        self.p.tall(button)
    }
    /// The narrow rows, `max-width: 760px`.
    pub fn stacks(&self) -> bool {
        self.window <= 760
    }
    pub fn x(&self) -> i32 {
        self.x
    }
    pub fn w(&self) -> u32 {
        self.w
    }
    pub fn y(&self) -> i32 {
        snap(self.y)
    }
    /// The inside of the box from line to line: its left end and its width.
    pub fn inside(&self) -> (i32, u32) {
        (self.p.x + 1, self.p.width.saturating_sub(2))
    }
    pub fn skip(&mut self, by: i32) {
        self.y += px(by);
    }
    /// Goes on from `y`, a place in 64ths.
    pub fn resume(&mut self, y: i32) {
        self.y = y;
    }
    pub fn fine(&self) -> i32 {
        self.y
    }
    /// What a line of one pixel takes, in 64ths.
    pub fn hair(&self) -> i32 {
        self.p.edge
    }
    /// Words on the sheet itself, between its groups.
    pub fn loose(&mut self, text: &str, how: Words) {
        self.words(self.p.x, self.p.width, text, how)
    }
    /// Ends the pane where the last of its rows does.
    pub(super) fn done(self) {
        self.p.set_fine(self.y);
    }

    /// `.sc`: a heading on the sheet over one box of rows.
    pub fn group(&mut self, heading: &'static str, rows: impl FnOnce(&mut Self)) {
        self.p.set_fine(self.y);
        self.p.heading(heading);
        self.y = self.p.fine();
        self.boxed(rows)
    }
    /// The box alone, whose first row names it.
    pub fn boxed(&mut self, rows: impl FnOnce(&mut Self)) {
        self.p.set_fine(self.y);
        self.p.open();
        self.y += self.hair();
        rows(self);
        self.y += self.hair();
        self.p.set_fine(self.y);
        self.p.close();
        self.y = self.p.fine();
    }
    /// What follows stands `by` under the box that was just closed.
    pub fn near(&mut self, by: i32) {
        self.p.near(by);
        self.y = self.p.fine();
    }
    /// The line between two rows.
    pub fn rule(&mut self) {
        self.edge(self.x, self.w);
    }
    /// A line from one side of the box to the other.
    pub fn line_across(&mut self) {
        self.edge(self.p.x + 1, self.p.width.saturating_sub(2));
    }
    fn edge(&mut self, x: i32, w: u32) {
        self.p
            .decor
            .push(Decor::Rule(Rect::new(x, snap(self.y), w, 1)));
        self.y += self.hair();
    }
    /// Words `room` wide at `x`, from here down.
    pub fn words(&mut self, x: i32, room: u32, text: &str, how: Words) {
        self.y = self.set(x, self.y, room, text, how);
    }
    /// Words `room` wide at `x`, from `y` in 64ths; gives where they end.
    pub fn set(&mut self, x: i32, y: i32, room: u32, text: &str, how: Words) -> i32 {
        let end = x + room as i32 + 1;
        let x = x + how.indent as i32;
        for (at, line) in how.lines(text, y, room) {
            let over = if how.whole { how.fit(line) as i32 } else { 0 };
            self.p.decor.push(Decor::Text(
                x,
                at,
                end.max(x + over),
                line.to_owned().into(),
                how.face,
                how.color,
            ));
        }
        y + how.tall(text, room)
    }
    /// Words across the row.
    pub fn say(&mut self, text: &str, how: Words) {
        self.words(self.x, self.w, text, how)
    }

    /// A control of the pane at `r`.
    pub(super) fn control(&mut self, r: impl Into<Seat>, target: Target, label: &'static str) {
        self.p.item(r, target, label);
    }
    pub(super) fn decor(&mut self, d: Decor) {
        self.p.decor.push(d);
    }
    /// `.frm-row` with something at its end, `end` its width in pixels and
    /// its height in 64ths. On a phone that is `under` the words, at the
    /// right, when it would leave them too little room. Gives its place.
    pub fn form(
        &mut self,
        copy: &[(&str, Words)],
        end: Option<(u32, i32)>,
        under: bool,
    ) -> Option<Seat> {
        let under = under && self.phone();
        // `gap: 14px 28px`, and 10 once the form is one column.
        let (down, aside) = if self.stacks() { (10, 10) } else { (14, 28) };
        let taken = end.filter(|_| !under).map_or(0, |(w, _)| w + aside);
        let room = self.w.saturating_sub(taken);
        self.skip(16);
        let top = self.y;
        let gaps = px(4) * (copy.len() as i32 - 1).max(0);
        let words = copy.iter().map(|(t, how)| how.tall(t, room)).sum::<i32>() + gaps;
        let place = |y: i32, w: u32, h: i32| {
            let x = self.x + self.w as i32 - w as i32;
            Seat::new(x, y, (w, snap(h) as u32))
        };
        let (at, start, tall) = match end {
            None => (None, top, words),
            Some((w, h)) if under => {
                let y = top + words + px(down);
                (Some(place(y, w, h)), top, words + px(down) + h)
            }
            Some((w, h)) => {
                let tall = words.max(h);
                let middle = |h: i32| top + (tall - h) / 2;
                (Some(place(middle(h), w, h)), middle(words), tall)
            }
        };
        let mut y = start;
        for (text, how) in copy {
            y = self.set(self.x, y, room, text, *how) + px(4);
        }
        self.y = top + tall;
        self.skip(16);
        at
    }
    /// Where the control of [`Rows::beside`] stands: the wider of two columns
    /// or, in a narrow window, the whole row. Its left end and its width.
    pub fn aside(&self) -> (i32, u32) {
        if self.stacks() {
            return (self.x, self.w);
        }
        let x = snap(px(self.x + ASIDE) + self.column());
        (x, (self.x + self.w as i32 - x).max(0) as u32)
    }
    /// The words' column in 64ths: `minmax(0,1fr) minmax(0,1.25fr)`.
    fn column(&self) -> i32 {
        px((self.w as i32 - ASIDE).max(0)) * 4 / 9
    }
    /// `.frm-row` with a control `tall`, in 64ths, beside its words, or
    /// under them in a narrow window. Gives the control's top in 64ths.
    pub fn beside(&mut self, copy: &[(&str, Words)], tall: i32) -> i32 {
        self.skip(16);
        let (top, stacks) = (self.y, self.stacks());
        let (room, mut y) = if stacks {
            (self.w, top)
        } else {
            ((self.column() >> 6) as u32, top + px(9))
        };
        for (i, (text, how)) in copy.iter().enumerate() {
            if i > 0 {
                y += px(4)
            }
            y = self.set(self.x, y, room, text, *how);
        }
        let at = if stacks { y + px(10) } else { top };
        self.y = y.max(at + tall);
        self.skip(16);
        at
    }
    /// `.frm-row` with a switch, and why its last change did not take.
    pub(super) fn switch(
        &mut self,
        target: Target,
        title: &'static str,
        detail: &str,
        failed: Option<&'static str>,
    ) {
        let mut copy = vec![(title, LABEL), (detail, SENTENCE)];
        copy.extend(failed.map(|e| (e, SENTENCE.tint(RED))));
        let track = crate::controls::SWITCH;
        if let Some(Seat { at: r, .. }) =
            self.form(&copy, Some((track.0, px(track.1 as i32))), false)
        {
            // It takes presses 9 px above and below the track.
            let r = Rect::new(r.x, r.y - 9, r.width, r.height + 18);
            self.control(r, target, title)
        }
    }

    /// `.sec-row`: what it is and what to do about it, side by side at
    /// every width. Gives the place of a small button `action` wide.
    pub fn row(&mut self, copy: &[(&str, Words)], action: Option<u32>) -> Option<Seat> {
        let shape = Shape {
            pad: 14,
            gap: 2,
            aside: 16,
            middle: true,
            drops: false,
        };
        self.place(shape, copy, action)
    }
    /// `.acc-security-item`: the button beside the first line, or under the
    /// words in a narrow window.
    pub fn item(&mut self, copy: &[(&str, Words)], action: Option<u32>) -> Option<Seat> {
        let shape = Shape {
            pad: 16,
            gap: 3,
            aside: 20,
            middle: false,
            drops: true,
        };
        self.place(shape, copy, action)
    }
    fn place(&mut self, s: Shape, copy: &[(&str, Words)], action: Option<u32>) -> Option<Seat> {
        let high = self.tall(32);
        let under = s.drops && self.stacks();
        let aside = action.filter(|_| !under).map_or(0, |w| w + s.aside);
        let room = self.w.saturating_sub(aside);
        self.skip(s.pad);
        let top = self.y;
        let gaps = px(s.gap) * (copy.len() as i32 - 1).max(0);
        let words: i32 = copy.iter().map(|(t, how)| how.tall(t, room)).sum();
        let words = words + gaps;
        let tall = if action.is_some() && !under {
            words.max(px(high as i32))
        } else {
            words
        };
        let mut y = top + if s.middle { (tall - words) / 2 } else { 0 };
        for (text, how) in copy {
            y = self.set(self.x, y, room, text, *how) + px(s.gap);
        }
        self.y = top + tall;
        let button = action.map(|w| {
            if under {
                self.skip(12);
                let r = Seat::new(self.x, self.y, (w, high));
                self.skip(high as i32);
                return r;
            }
            let lower = if s.middle { tall - px(high as i32) } else { 0 };
            let x = self.x + self.w as i32 - w as i32;
            Seat::new(x, top + lower / 2, (w, high))
        });
        self.skip(s.pad);
        button
    }
    /// `.acc-blocked`: a face 32 px wide before the two lines. In a narrow
    /// window the face and the words stand in the middle, one under the
    /// other, and the button at the left under them. Gives the face's place
    /// and the button's.
    pub fn person(&mut self, name: &str, handle: &str, action: u32) -> (Rect, Seat) {
        const FACE: u32 = 32;
        const GAP: u32 = 12;
        let high = self.tall(32);
        self.skip(16);
        let top = self.y;
        let copy = [(name, NAME), (handle, DETAIL)];
        let tall = |room| -> i32 { copy.iter().map(|(t, how)| how.tall(t, room)).sum::<i32>() };
        let stacks = self.stacks();
        let (room, aside) = if stacks {
            let each = |(t, how): &(&str, Words)| (how.fit(t).min(self.w), how.amid(t, self.w));
            let widest = copy.iter().map(each).max_by_key(|w| w.0);
            widest.unwrap_or_default()
        } else {
            let room = self.w.saturating_sub(FACE + action + 2 * GAP);
            (room, (FACE + GAP) as i32)
        };
        let words = tall(room) + px(3);
        let (face, y, button) = if stacks {
            let y = top + px((FACE + GAP) as i32);
            let foot = y + words + px(GAP as i32);
            self.y = foot + px(high as i32);
            (
                Rect::new(self.x + (self.w - FACE) as i32 / 2, snap(top), FACE, FACE),
                y,
                Seat::new(self.x, foot, (action, high)),
            )
        } else {
            let tall = words.max(px(FACE.max(high) as i32));
            self.y = top + tall;
            let mid = |h: i32| top + (tall - h) / 2;
            let right = self.x + self.w as i32 - action as i32;
            (
                Rect::new(self.x, snap(mid(px(FACE as i32))), FACE, FACE),
                mid(words),
                Seat::new(right, mid(px(high as i32)), (action, high)),
            )
        };
        let mut y = y;
        for (text, how) in copy {
            y = self.set(self.x + aside, y, room, text, how) + px(3);
        }
        self.skip(16);
        (face, button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SENTENCE: &str = "Zmiana hasła wymaga podania obecnego hasła.";

    /// The height of what `draw` adds, in hundredths of a pixel.
    fn tall(window: u32, column: u32, draw: impl FnOnce(&mut Rows)) -> i32 {
        let mut p = Pane::new(0, 0, column);
        let mut rows = Rows::new(&mut p, window);
        let from = rows.fine();
        draw(&mut rows);
        (rows.fine() - from) * 100 / 64
    }

    /// The heights Chrome gives the web's rows at 1440 px, 700 px and
    /// 390 px, to a hundredth.
    #[test]
    fn rows_are_as_tall_as_in_the_browser() {
        let near = |got: i32, want: i32| assert!((got - want).abs() <= 4, "{got} for {want}");
        let password = [("Hasło", TITLE), (SENTENCE, SMALL)];
        near(tall(1440, 778, |r| _ = r.row(&password, Some(98))), 6978);
        near(tall(390, 350, |r| _ = r.row(&password, Some(98))), 8717);
        let value = Words::new(14, 400, 160, INK);
        let email = [
            ("Adres e-mail", TITLE),
            ("stefan@example.test", value),
            (
                "Na ten adres wyślemy jednorazowy link do zmiany hasła.",
                SMALL,
            ),
        ];
        near(tall(1440, 778, |r| _ = r.row(&email, Some(103))), 9417);
        let session = [("Linux", NAME), ("To urządzenie, 127.0.0.1", DETAIL)];
        near(tall(1440, 778, |r| _ = r.item(&session, None)), 7623);
        near(tall(1440, 778, |r| _ = r.item(&session, Some(73))), 7623);
        near(tall(700, 660, |r| _ = r.item(&session, Some(73))), 12023);
        let person = |r: &mut Rows| _ = r.person("Filip Kaczmarek", "@filip", 79);
        near(tall(1440, 778, person), 7623);
        near(tall(700, 660, person), 16423);
        // `.frm-row` with a switch, and with a word under it on a phone.
        let detail = "Zablokowane w ustawieniach przeglądarki lub systemu. Zezwól tam Stellarr na powiadomienia.";
        let row = [
            ("Powiadomienia systemowe", LABEL),
            (detail, super::SENTENCE),
        ];
        let word = Some((98, px(104) / 5));
        near(tall(1440, 778, |r| _ = r.form(&row, word, true)), 7723);
        near(tall(390, 350, |r| _ = r.form(&row, word, true)), 12688);
    }

    #[test]
    fn a_button_goes_under_the_words_from_760_px_down() {
        let session = [("Linux", NAME), ("To urządzenie, 127.0.0.1", DETAIL)];
        let at = |window: u32| {
            let mut p = Pane::new(16, 0, 660);
            let mut rows = Rows::new(&mut p, window);
            let r = rows.item(&session, Some(73)).unwrap().at;
            (r.x, r.y)
        };
        // 761 px and wider: at the right end of the row, level with its top.
        assert_eq!(at(761), (16 + 660 - 17 - 73, 16));
        assert_eq!(at(760), (16 + 17, 72));
        // A row of the security pane never drops its button.
        let mut p = Pane::new(16, 0, 350);
        let mut rows = Rows::new(&mut p, 390);
        let r = rows.row(&[("Hasło", TITLE), (SENTENCE, SMALL)], Some(98));
        assert_eq!(r.map(|r| r.at.x), Some(16 + 350 - 17 - 98));
    }

    #[test]
    fn a_forms_control_stands_at_the_right_end() {
        let row = [("Nazwa", LABEL), ("Zdanie.", super::SENTENCE)];
        let at = |window: u32, under: bool| {
            let mut p = Pane::new(0, 0, 350);
            let mut rows = Rows::new(&mut p, window);
            rows.form(&row, Some((44, px(26))), under).unwrap().at
        };
        let pad = |window| if window < 768 { 17 } else { 21 };
        for (window, under) in [(1440, true), (768, true), (767, false), (390, false)] {
            // In the middle of the words: 45.23 px of them.
            assert_eq!(at(window, under), Rect::new(306 - pad(window), 26, 44, 26));
        }
        // Under them, 14 px down, and 10 px once the form is one column.
        assert_eq!(at(767, true).y, 75);
        assert_eq!(at(760, true).y, 71);
        assert_eq!(at(390, true).x, 306 - 17);
    }

    #[test]
    fn a_row_makes_room_for_a_fingers_button() {
        let at = |touch: bool, window: u32| {
            let mut p = Pane::new(0, 0, 600);
            p.touch = touch;
            let mut rows = Rows::new(&mut p, window);
            let row = rows.row(&[("Nazwa", NAME)], Some(90)).unwrap();
            let row_ends = rows.y();
            let under = rows.item(&[("Nazwa", NAME)], Some(90)).unwrap();
            let (_, person) = rows.person("Ada", "@ada", 90);
            let high = row.at.height;
            assert!(high == under.at.height && high == person.at.height);
            (high, row_ends)
        };
        for window in [1280, 760] {
            assert_eq!(at(false, window), (32, 60));
            assert_eq!(at(true, window), (44, 72));
        }
    }

    /// The buttons of three sessions, which Chrome has at 246.17, 323.41 and
    /// 400.64 px.
    #[test]
    fn a_button_knows_where_between_two_pixels_it_stands() {
        let mut p = Pane::new(373, 0, 778);
        p.set_fine(px(121) + 35);
        let mut rows = Rows::new(&mut p, 1280);
        let session = [("Linux", NAME), ("To urządzenie, 127.0.0.1", DETAIL)];
        let mut seats = vec![];
        rows.group("Aktywne sesje", |rows| {
            for i in 0..4 {
                if i > 0 {
                    rows.rule();
                }
                seats.extend(rows.item(&session, (i > 0).then_some(73)));
            }
        });
        let tops: Vec<_> = seats.iter().map(|s| (s.at.y, s.rest)).collect();
        assert_eq!(tops, [(246, 11), (323, 26), (401, -23)]);
    }

    /// At 150 % a line is one device pixel thick, two thirds of one of ours,
    /// and what is under it stands that much higher.
    #[test]
    fn lines_take_as_much_of_a_pane_as_they_are_thick() {
        let end = |scale: f32| {
            let mut p = Pane::new(0, 0, 778);
            p.edge = stellarr_ui::paint::border_tall(scale);
            let mut rows = Rows::new(&mut p, 1280);
            rows.group("Aktywne sesje", |rows| {
                rows.skip(40);
                rows.rule();
                rows.skip(40);
            });
            rows.fine()
        };
        let lines = |scale: f32| end(scale) - end(1.) + 3 * 64;
        let taken = [1., 1.25, 1.5, 1.75, 2., 2.5].map(lines);
        assert_eq!(taken, [64, 51, 43, 37, 64, 51].map(|line| 3 * line));
    }

    #[test]
    fn a_long_sentence_keeps_to_62_characters_of_width() {
        // 528.73 px in Chrome at 13 px.
        assert_eq!(DETAIL.width(2000), 528);
        assert_eq!(DETAIL.width(300), 300);
    }

    /// 89.43 px in Chrome.
    #[test]
    fn words_do_not_fit_a_room_part_of_a_pixel_too_narrow() {
        let text = "Kanał tekstowy";
        assert_eq!(DETAIL.fit(text), 90);
        assert_eq!(DETAIL.tall(text, 90), DETAIL.line());
        assert_eq!(DETAIL.tall(text, 89), 2 * DETAIL.line());
        assert_eq!(DETAIL.lines(text, 0, 89).count(), 2);
    }

    /// `.frm-lab` and the `small` of `.sec-copy` have no `overflow-wrap`.
    /// `.sec-copy b` has one, and so has all in a `p`.
    #[test]
    fn only_what_the_web_cuts_is_cut_inside_a_word() {
        let (text, room) = ("Ihrer Betriebssystemeinstellung", 90);
        for how in [LABEL, super::SENTENCE, SMALL] {
            let lines: Vec<_> = how.lines(text, 0, room).map(|l| l.1).collect();
            assert_eq!(lines, ["Ihrer", "Betriebssystemeinstellung"]);
            assert!(how.cut().lines(text, 0, room).count() > 2);
        }
        assert!(TITLE.lines(text, 0, room).count() > 2);
    }
}
