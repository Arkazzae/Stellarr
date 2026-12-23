//! What the web's `PollSheet.module.css` and `EventSheet.module.css` say in
//! the same words: the card over the room with its title, labels, fields and
//! the two buttons at its foot. A sheet is a [`Column`] of what stands on it,
//! which [`laid`] puts on a card: over the middle of the window, or along a
//! phone's foot, scrolling where the window is too short for it.
use super::*;
use crate::controls::{Button, Look, Place, State, select_height};
use crate::suggestions::{Typed, people::scroll_mark};
use stellarr_ui::text::Face;

const TITLE: Face = Face::new(20, 700);
const SMALL: Face = Face::new(13, 400);
const LABEL: Face = Face::new(13, 600);
/// How much of a field is used, and that it may stay empty.
const COUNT: Face = Face::new(12, 500).tabular();
const OPTIONAL: Face = Face::new(13, 450);
pub(super) const TEXT: Face = Face::new(14, 400);
pub(super) const PROBLEM: Face = Face::new(12, 400).and_a_half();
/// Lines of text, in hundredths of a pixel: the page's 1.6 but for the
/// title.
const TITLE_LINE: u32 = 2500;
pub(super) const SMALL_LINE: u32 = 2080;
const COUNT_LINE: u32 = 1920;
pub(super) const PROBLEM_LINE: u32 = 2000;

/// `.input`, in hundredths of a pixel, and its corners.
pub(super) const INPUT: u32 = 4200;
pub(super) const ROUND: u32 = 10;
/// [`select_height`] in hundredths of a pixel, as a column adds it up.
pub(super) const fn select_tall(phone: bool) -> u32 {
    (select_height(phone, 64) * 100 / 64) as u32
}
const BUTTON: u32 = 3600;
/// The page's scroll bar.
const BAR: u32 = 8;

/// Hundredths of a pixel, rounded.
pub(super) fn px(hundredths: u32) -> i32 {
    ((hundredths + 50) / 100) as i32
}
pub(super) fn grown(r: Rect, by: u32) -> Rect {
    Rect::new(
        r.x - by as i32,
        r.y - by as i32,
        r.width + 2 * by,
        r.height + 2 * by,
    )
}

/// How long `text` is to an HTML field's `maxlength`.
pub(super) fn units(text: &str) -> usize {
    text.encode_utf16().count()
}
/// Types `text` over the selection, as much of it as `limit` leaves room
/// for.
pub(super) fn put(d: &mut Draft, text: &str, limit: usize) {
    let kept = units(&d.body) - units(&d.body[d.selection()]);
    let mut room = limit.saturating_sub(kept);
    let end = text.char_indices().find(|(_, c)| {
        let fits = c.len_utf16() <= room;
        room = room.saturating_sub(c.len_utf16());
        !fits
    });
    d.insert(&text[..end.map_or(text.len(), |(i, _)| i)]);
}
/// One line of what was typed or pasted.
pub(super) fn one_line(text: &str) -> String {
    text.replace("\r\n", " ").replace(['\n', '\r', '\t'], " ")
}

/// A line of text on a sheet.
pub(super) struct Words {
    x: i32,
    /// Where its line begins under the sheet's top, in hundredths of a
    /// pixel.
    y: u32,
    face: Face,
    line: u32,
    ink: Color,
    pub text: String,
}
/// Paints them on a sheet that begins at (`left`, `top`).
pub(super) fn paint_words(s: &mut Surface, words: &[Words], (left, top): (i32, i32)) {
    for w in words {
        let line = w.face.line_below(w.line, top, w.y as i32);
        w.face.draw(s, left + w.x, line, &w.text, w.ink);
    }
}

/// What stands on a sheet from top to bottom: its words, and the parts that
/// take the pointer or the keyboard.
pub(super) struct Column<P> {
    pub wide: u32,
    /// How far it goes, in hundredths of a pixel.
    pub y: u32,
    /// How far something that hangs over the rest reaches, in pixels.
    pub reach: i32,
    pub words: Vec<Words>,
    pub parts: Vec<(P, Rect)>,
    /// How far under its whole pixel a part begins, in hundredths of one.
    rests: Vec<(P, i32)>,
}
impl<P: Copy + PartialEq> Column<P> {
    /// An empty one. A card in the middle of the window may stand between
    /// two pixels: `lead` is how far past one, in hundredths of it, so that
    /// all on it rounds where the browser rounds it.
    pub fn new(wide: u32, lead: u32) -> Self {
        Self {
            wide,
            y: lead,
            reach: 0,
            words: vec![],
            parts: vec![],
            rests: vec![],
        }
    }
    /// The sheet's title and the line under it.
    pub fn head(&mut self, title: &str, sub: &str) {
        self.text((0, self.wide), title, TITLE, TITLE_LINE, INK);
        self.y += 400;
        self.text((0, self.wide), sub, SMALL, SMALL_LINE, DIM);
    }
    /// Wrapped text `x` px in, as wide as `room`; the column goes on under
    /// it.
    pub fn text(&mut self, (x, room): (i32, u32), text: &str, face: Face, line: u32, ink: Color) {
        for words in face.wrap(text, room.max(1)) {
            self.words.push(Words {
                x,
                y: self.y,
                face,
                line,
                ink,
                text: words.to_owned(),
            });
            self.y += line;
        }
    }
    /// The label over a field, in the gap the web leaves over and under it.
    pub fn label(&mut self, name: &str) {
        self.y += 1600;
        self.text((0, self.wide), name, LABEL, SMALL_LINE, BODY);
        self.y += 600;
    }
    /// [`Column::label`] with `note` at the right end: how much of the field
    /// is used, or that it may stay empty.
    pub fn label_with(&mut self, name: &str, note: &str, counts: bool) {
        self.label(name);
        // They stand on one baseline.
        let (face, line, drop) = if counts {
            (COUNT, COUNT_LINE, 117)
        } else {
            (OPTIONAL, SMALL_LINE, 0)
        };
        self.words.push(Words {
            x: self.wide as i32 - face.width(note) as i32,
            y: self.y - 600 - SMALL_LINE + drop,
            face,
            line,
            ink: DIM,
            text: note.to_owned(),
        });
    }
    /// A part from `x` on, `tall` hundredths of a pixel high and level with
    /// the column's end, which stays where it is. It is painted from pixel to
    /// pixel, so it may take one more further down.
    pub fn part(&mut self, part: P, x: i32, wide: u32, tall: u32) -> Rect {
        let y = px(self.y);
        let r = Rect::new(x, y, wide, (px(self.y + tall) - y) as u32);
        self.parts.push((part, r));
        self.rests.push((part, self.y as i32 - 100 * y));
        r
    }
    /// A part as wide as the sheet, and the column goes on under it.
    pub fn field(&mut self, part: P, tall: u32) {
        self.part(part, 0, self.wide, tall);
        self.y += tall;
    }
    /// What the server or the sheet will not take, `over` px under the
    /// column.
    pub fn problem(&mut self, over: u32, text: &str) {
        self.y += 100 * over;
        self.text((0, self.wide), text, PROBLEM, PROBLEM_LINE, RED);
    }
    /// The way out and the button that sends, at the right end.
    pub fn foot(&mut self, no: (P, &str), yes: (P, &str)) {
        self.y += 2200;
        let wide = |look, name| Place::Room.width(&Button::new(look, name));
        let (left, right) = (wide(Look::Plain, no.1), wide(Look::Primary, yes.1));
        let x = self.wide as i32 - right as i32;
        self.part(no.0, x - 8 - left as i32, left, BUTTON);
        self.part(yes.0, x, right, BUTTON);
        self.y += BUTTON;
    }
}

/// A sheet on its card, everything where it stands in the window.
pub(super) struct Paper<P> {
    pub card: Rect,
    /// The card inside its line: what is on it shows only here.
    pub view: Rect,
    /// Where the column begins, scrolled.
    pub left: i32,
    pub top: i32,
    /// How far it scrolls, and how far it is.
    pub limit: u32,
    pub scroll: u32,
    pub phone: bool,
    words: Vec<Words>,
    /// From top to bottom, in the order of Tab.
    pub parts: Vec<(P, Rect)>,
    rests: Vec<(P, i32)>,
}

/// Puts the sheet `write` lays out for a width on its card, scrolled by at
/// most `scroll`.
pub(super) fn laid<P: Copy + PartialEq>(
    (w, h): (u32, u32),
    scroll: u32,
    write: impl Fn(&mut Column<P>),
) -> Paper<P> {
    let phone = w <= 767;
    let (width, most) = if phone {
        (w, h.saturating_sub(12))
    } else {
        (w.saturating_sub(48).min(480), h.saturating_sub(48).min(760))
    };
    // The padding inside a line of 1 px.
    let (side, over, under) = if phone { (17, 21, 17) } else { (25, 25, 25) };
    let room = width.saturating_sub(2 * side).max(1);
    let lay = |room, lead| {
        let mut column = Column::new(room, lead);
        write(&mut column);
        column
    };
    // The card's height in hundredths of a pixel, and all of the sheet's.
    let sizes = |column: &Column<P>| {
        let tall = column.y + 100 * (over + under);
        let whole = tall.max(100 * (over + column.reach as u32 + 1));
        (tall.min(100 * most), whole)
    };
    let mut column = lay(room, 0);
    let (mut height, mut whole) = sizes(&column);
    if whole > height {
        column = lay(room.saturating_sub(BAR).max(1), 0);
        (height, whole) = sizes(&column);
    }
    let left = (w - width) as i32 / 2;
    let above = (100 * h - height) / if phone { 1 } else { 2 };
    if above % 100 > 0 {
        column = lay(column.wide, above % 100)
    }
    let (above, card) = (above / 100, {
        let y = px(above);
        Rect::new(left, y, width, (px(above + height) - y) as u32)
    });
    let limit = px(whole - height) as u32;
    let scroll = scroll.min(limit);
    let (x, y) = (left + side as i32, (above + over) as i32 - scroll as i32);
    let mut paper = Paper {
        card,
        view: Rect::new(
            card.x + 1,
            card.y + 1,
            card.width.saturating_sub(2),
            card.height.saturating_sub(2),
        ),
        left: x,
        top: y,
        limit,
        scroll,
        phone,
        words: column.words,
        parts: column.parts,
        rests: column.rests,
    };
    for (_, r) in &mut paper.parts {
        (r.x, r.y) = (r.x + x, r.y + y);
    }
    paper
}

impl<P: Copy + PartialEq> Paper<P> {
    pub fn rect(&self, part: P) -> Option<Rect> {
        self.parts.iter().find(|(p, _)| *p == part).map(|(_, r)| *r)
    }
    /// How far under its whole pixel a part begins, in 64ths of one: the
    /// words on it round from there.
    pub fn rest(&self, part: P) -> i32 {
        let found = self.rests.iter().find(|(p, _)| *p == part);
        found.map_or(0, |(_, rest)| rest * 16 / 25)
    }
    /// The part under a point of the card, the last laid one first.
    pub fn at(&self, (x, y): (i32, i32)) -> Option<P> {
        let mut parts = self.parts.iter().rev();
        let hit = parts.find(|(_, r)| r.contains(x, y));
        hit.filter(|_| self.view.contains(x, y)).map(|(p, _)| *p)
    }
    /// How far the sheet scrolls so that `r`, which was laid at this
    /// scroll, is in sight.
    pub fn follow(&self, r: Rect) -> u32 {
        let (top, end) = (self.view.y + 8, self.view.y + self.view.height as i32 - 8);
        let over = r.y - top;
        let under = r.y + r.height as i32 - end;
        let by = if over < 0 { over } else { under.clamp(0, over) };
        self.scroll.saturating_add_signed(by).min(self.limit)
    }
    /// How far it is after `by` more pixels.
    pub fn scrolled(&self, by: i64) -> u32 {
        (i64::from(self.scroll).saturating_add(by)).clamp(0, i64::from(self.limit)) as u32
    }
}

/// What an [`Area`] or a line of text looks like.
#[derive(Clone, Copy)]
pub(super) struct Well {
    /// It has the keyboard, however it got it.
    pub lit: bool,
    pub refused: bool,
}

impl ChatScene {
    /// The card itself, the words on it and the mark of how far it is
    /// scrolled; `parts` paints what else is on it.
    pub(super) fn paint_paper<P: Copy + PartialEq>(
        &self,
        s: &mut Surface,
        paper: &Paper<P>,
        parts: impl FnOnce(&mut Surface),
    ) {
        self.paint_sheet_card(s, paper.card, paper.phone);
        s.with_clip(paper.view, |s| {
            paint_words(s, &paper.words, (paper.left, paper.top));
            parts(s);
        });
        let high = (paper.view.height + paper.limit) as i32;
        scroll_mark(s, paper.view, high, paper.scroll as i32);
    }
    /// `.card` of a sheet, on the window's foot on a phone and square there.
    pub(super) fn paint_sheet_card(&self, s: &mut Surface, r: Rect, phone: bool) {
        let tones = &self.appearance.tones;
        if phone {
            s.shadow(r, 18, 34, 90, tones.elev_modal);
            let tall = Rect::new(r.x, r.y, r.width, r.height + 18);
            s.with_clip(r, |s| {
                s.rounded(tall, 18, ROOM);
                s.border(tall, 18, 1, tones.line_subtle);
                let foot = r.y + r.height as i32 - 1;
                s.border_end(Rect::new(r.x, foot, r.width, 1), tones.line_subtle);
            });
        } else {
            s.shadow(r, 16, 34, 90, tones.elev_modal);
            s.rounded(r, 16, ROOM);
            s.border(r, 16, 1, tones.line_subtle);
        }
    }
    /// `.input`: the box of a field.
    pub(super) fn paint_well(&self, s: &mut Surface, r: Rect, well: Well) {
        let tones = &self.appearance.tones;
        if well.lit {
            s.border(grown(r, 3), ROUND + 3, 3, tones.accent_soft);
        }
        let line = match well {
            Well { refused: true, .. } => tones.danger_edge,
            Well { lit: true, .. } => BRAND,
            _ => tones.line_subtle,
        };
        s.rounded(r, ROUND, FIELD);
        s.border(r, ROUND, 1, line);
    }
    /// One of the two buttons at the foot, `rest` 64ths of a pixel under its
    /// whole one.
    pub(super) fn paint_sheet_foot(
        &self,
        s: &mut Surface,
        (r, rest): (Rect, i32),
        name: &str,
        primary: bool,
        state: State,
    ) {
        let look = if primary { Look::Primary } else { Look::Plain };
        let button = Button {
            rest,
            ..Button::new(look, name)
        };
        self.kit(Place::Room, ROOM).button(s, r, &button, state);
    }
}

/// A line of text being typed in a field, in the web's 14 px.
pub(super) fn typed<'a>(draft: &'a Draft, ime: &'a str) -> Typed<'a> {
    Typed {
        draft,
        ime,
        face: TEXT,
    }
}
/// The inside of the box `r` of a field whose text begins `left` px in.
pub(super) fn inside(r: Rect, left: u32, right: u32) -> Rect {
    Rect::new(
        r.x + left as i32,
        r.y + 1,
        r.width.saturating_sub(left + right),
        r.height.saturating_sub(2),
    )
}
/// A key that moves or changes what is in a field; None is not one. What it
/// copied or cut comes back.
pub(super) fn edit(d: &mut Draft, e: &Event) -> Option<Option<String>> {
    let (key, extend) = match e {
        Event::Key(key) => (*key, false),
        Event::Extend(key) => (*key, true),
        _ => return None,
    };
    if !matches!(
        key,
        Key::Left
            | Key::Right
            | Key::Home
            | Key::End
            | Key::Backspace
            | Key::Delete
            | Key::SelectAll
            | Key::Copy
            | Key::Cut
            | Key::Far(_)
    ) {
        return None;
    }
    Some(d.key_at(Rect::default(), Hand::ONE, key, extend))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_field_takes_what_its_limit_leaves_room_for() {
        let mut d = Draft::kept("ab");
        put(&mut d, "cdef", 5);
        assert_eq!(d.body, "abcde");
        put(&mut d, "x", 5);
        assert_eq!(d.body, "abcde");
        // What is marked makes room.
        d.anchor = Some(3);
        put(&mut d, "x🙂", 5);
        assert_eq!(d.body, "abcx");
        // The web counts UTF-16: one such picture is two.
        assert_eq!(units("🙂"), 2);
        assert_eq!(one_line("a\r\nb\tc"), "a b c");
    }
    #[test]
    fn a_sheet_stands_in_the_middle_or_on_a_phones_foot() {
        let write = |c: &mut Column<u8>| {
            c.head("Nowa", "Tu");
            c.label_with("Pytanie", "0 / 300", true);
            c.field(1, INPUT);
            c.foot((2, "Anuluj"), (3, "Wyślij"));
        };
        let wide = laid((1280, 800), 0, write);
        // 25 + 25 + 4 + 20.8 + 16 + 20.8 + 6 + 42 + 22 + 36 + 25.
        // From 278.7 to 521.3.
        assert_eq!(wide.card, Rect::new(400, 279, 480, 242));
        let field = wide.rect(1).unwrap();
        assert_eq!((field.x, field.width, field.height), (425, 430, 42));
        assert_eq!(field.y, 278 + 25 + 93);
        assert_eq!(wide.at((field.x + 3, field.y + 3)), Some(1));
        assert_eq!(wide.limit, 0);
        let phone = laid((390, 700), 0, write);
        assert_eq!(phone.card, Rect::new(0, 700 - 231, 390, 231));
        assert_eq!(phone.rect(1).unwrap().width, 390 - 34);
        // Too short a window scrolls, and the bar takes its room.
        let short = laid((1280, 200), 500, write);
        assert_eq!((short.card.height, short.limit), (152, 91));
        assert_eq!(short.scroll, 91);
        assert_eq!(short.rect(1).unwrap().width, 422);
        let top = laid((1280, 200), 0, write);
        assert_eq!(top.follow(top.rect(1).unwrap()), 17);
        assert_eq!(top.follow(top.rect(3).unwrap()), 75);
    }
}
