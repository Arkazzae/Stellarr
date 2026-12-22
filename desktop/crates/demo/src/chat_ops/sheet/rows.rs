//! The rows of the lists of people, bans and links, the web's `.sec-row`:
//! who or what at the start, its name over a line of detail, and what can
//! be done with it at the end.
use super::form::{self, boxed, field_face, field_height};
use super::frame::{Frame, Paint};
use super::panes::{Block, Button};
use super::piece::{Drawn, Piece, Said, flow};
use super::typing::words_in;
use super::*;
use crate::appearance::rows::{self as set, EMPTY, SMALL, TITLE, px, snap};
use crate::chat_ops::card::Entry;
use crate::controls::{Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, LineBox, mono};

/// What stands at a row's end.
pub(super) enum End {
    /// `.ss-tag`.
    Tag(String),
    Role(Role),
    Button(Button),
    /// Room kept for a control other rows have.
    Space(u32),
}
/// `.ss-role-pill`: a role, which with a menu opens it.
pub(super) struct Role {
    pub name: String,
    pub color: Option<Color>,
    /// The act that opens its menu and its name for a reader.
    pub menu: Option<(Act, String)>,
    /// A change is on its way, and the menu waits for it.
    pub off: bool,
}
#[derive(Default)]
pub(super) struct Row {
    /// Whose face it starts with, and whether they are drained of colour as
    /// someone who is not here.
    pub face: Option<(String, bool)>,
    pub title: String,
    /// The title is a code, in the monospaced face.
    pub code: bool,
    /// The slot of a field that stands in place of the name, and its own
    /// name for a reader. The detail then says what is wrong in it.
    pub field: Option<(usize, String)>,
    pub detail: String,
    pub ends: Vec<End>,
    /// On a phone what stands at the end goes under the name, this far in,
    /// and on as many lines as it takes.
    pub fold: Option<u32>,
}

pub(super) const NAME: Face = Face::new(14, 550);
pub(super) const DETAIL: Face = Face::regular(12);
/// The line of a name that is a code, and what is between either and the
/// detail under it.
const CODE: set::Words = set::Words::new(13, 550, 160, INK);
const BETWEEN: i32 = px(2);
/// `.ss-none` and `.ss-log-end`.
pub(super) const FAINT: set::Words = set::Words::new(13, 400, 160, DIM);
const TAG: Face = Face::new(11, 650);
/// A pill's name.
const LABEL: Face = Face::new(13, 550);
/// `.sec-row`: 16 px between its parts, 14 over and under them.
const GAP: i32 = 16;
const PAD: i32 = 14;

impl End {
    fn size(&self, f: &Frame) -> (u32, u32) {
        match self {
            Self::Tag(text) => (16 + TAG.width(text), 20),
            Self::Role(role) => (pill_width(&role.name, role.menu.is_some()), 28),
            Self::Button(b) => f.button(b),
            Self::Space(w) => (*w, 0),
        }
    }
    /// Puts it `size` large at `x`, from `y` in 64ths of a pixel.
    fn place(self, f: &mut Frame, x: i32, y: i32, size: (u32, u32)) {
        let r = Rect::new(x, snap(y), size.0, size.1);
        let rest = y - px(r.y);
        match self {
            Self::Tag(text) => f.paint.push(Paint::Own(r, Box::new(Tag(text, rest)))),
            Self::Role(role) => {
                if let Some((act, _)) = &role.menu {
                    f.targets.push((r, Hit::Act(act.clone()), true));
                }
                f.paint.push(Paint::Own(r, Box::new(Pill(role, rest))));
            }
            Self::Button(mut b) => {
                b.rest = rest;
                f.targets.push((r, Hit::Act(b.act.clone()), true));
                f.paint.push(Paint::Button(r, b));
            }
            Self::Space(_) => {}
        }
    }
}

/// A row's face, name and detail, laid out.
struct Body {
    face: Option<(String, bool)>,
    title: String,
    code: bool,
    detail: (String, Color),
    /// How tall the field in the name's place is, in 64ths of a pixel.
    field: Option<i32>,
    /// Where the words are, their top in 64ths of a pixel, and that of the
    /// face beside them.
    copy: (i32, i32, u32),
    head: i32,
}
impl Row {
    /// How tall the name is, in 64ths of a pixel.
    fn title_height(&self, f: &Frame, w: u32) -> i32 {
        if self.field.is_some() {
            field_height(f.large())
        } else if self.code {
            CODE.line() * mono::wrap(&self.title, 13, w).count() as i32
        } else {
            TITLE.tall(&self.title, w)
        }
    }
}
impl Piece for Row {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        const SIDE: u32 = 32;
        let aside = if self.face.is_some() {
            SIDE + GAP as u32
        } else {
            0
        };
        let sizes: Vec<_> = self.ends.iter().map(|end| end.size(f)).collect();
        let beside: u32 = sizes.iter().map(|s| s.0 + GAP as u32).sum();
        let fold = self.fold.filter(|_| f.full && !sizes.is_empty());
        let beside = if fold.is_some() { 0 } else { beside };
        let copy_w = at.width.saturating_sub(aside + beside).max(40);
        let mut copy = self.title_height(f, copy_w);
        if !self.detail.is_empty() {
            copy += BETWEEN + SMALL.tall(&self.detail, copy_w);
        }
        let mut high = copy;
        if self.face.is_some() {
            high = high.max(px(SIDE as i32));
        }
        if fold.is_none() {
            high = sizes.iter().fold(high, |high, s| high.max(px(s.1 as i32)));
        }
        // All of it in 64ths of a pixel; each part takes the nearest pixel.
        let from = px(at.y) + f.rest;
        let top = from + px(PAD);
        let middle = |h: i32| top + (high - h) / 2;
        let x = at.x + aside as i32;
        let mut tall = high + px(2 * PAD);
        let row = boxed(at.x, from, at.width, tall);
        f.paint.push(Paint::Own(
            row,
            Box::new(Body {
                face: self.face,
                title: self.title,
                code: self.code,
                detail: (self.detail, if self.field.is_some() { RED } else { DIM }),
                field: self.field.is_some().then(|| field_height(f.large())),
                copy: (x, middle(copy), copy_w),
                head: snap(middle(px(SIDE as i32))),
            }),
        ));
        if let Some((slot, name)) = self.field {
            let r = boxed(x, middle(copy), copy_w, field_height(f.large()));
            f.targets.push((r, Hit::Field(slot), true));
            f.paint.push(Paint::Own(r, Box::new(Typed { slot, name })));
        }
        if let Some(indent) = fold {
            let under = top + high + px(GAP);
            let gap = GAP as u32;
            let (spots, more) = flow(sizes, (at.x, 0, at.width), indent, (gap, gap));
            for (end, r) in self.ends.into_iter().zip(spots) {
                end.place(f, r.x, under + px(r.y), (r.width, r.height));
            }
            tall += px(GAP + more as i32);
        } else {
            let mut x = x + copy_w as i32;
            for (end, size) in self.ends.into_iter().zip(sizes) {
                end.place(f, x + GAP, middle(px(size.1 as i32)), size);
                x += GAP + size.0 as i32;
            }
        }
        f.ends(at.y, from + tall)
    }
    fn under_rule(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn words(&self) -> String {
        let ends = self.ends.iter().map(|end| match end {
            End::Tag(text) => text.clone(),
            End::Role(role) => role.name.clone(),
            End::Button(b) => b.label.clone(),
            End::Space(_) => String::new(),
        });
        let ends: Vec<_> = ends.collect();
        format!("{} | {} | {}", self.title, self.detail, ends.join(" | "))
    }
}
impl Drawn for Body {
    fn draw(&self, c: &ChatScene, s: &mut Surface, row: Rect, _: State) {
        let (x, mut y, w) = self.copy;
        if let Some((id, here)) = &self.face {
            c.bare_face(s, Rect::new(row.x, self.head, 32, 32), id, *here);
        }
        if let Some(tall) = self.field {
            y += tall;
        } else if self.code {
            for line in mono::wrap(&self.title, 13, w) {
                let at = LineBox::below(13, 13 * 160, y >> 6, (y & 63) * 100 / 64);
                mono::draw_name(s, (x, at), line, 13, INK);
                y += CODE.line();
            }
        } else {
            for (at, line) in TITLE.lines(&self.title, y, w) {
                NAME.draw(s, x, at, line, INK);
            }
            y += TITLE.tall(&self.title, w);
        }
        let (detail, ink) = &self.detail;
        for (at, line) in SMALL.lines(detail, y + BETWEEN, w) {
            DETAIL.draw(s, x, at, line, *ink);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.title.clone(),
            detail: self.detail.0.clone(),
            ..Said::default()
        }
    }
}
/// A field with what is typed in it, in a row.
struct Typed {
    slot: usize,
    name: String,
}
impl Drawn for Typed {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let focus = c.sheet.focus == Some(Hit::Field(self.slot));
        let state = State { focus, ..at };
        c.kit(Place::Sheet, CARD)
            .field(s, r, Well::Set, state, false);
        if let Some((words, entry)) = self.entry(c, r) {
            c.paint_entry(s, words, &entry, focus);
        }
    }
    fn entry(&self, c: &ChatScene, r: Rect) -> Option<(Rect, Entry<Hit>)> {
        let draft = c.sheet.field(self.slot);
        let entry = Entry::new(
            Hit::Field(self.slot),
            draft,
            "",
            field_face(c.sheet_large()),
        );
        Some((words_in(r, 15), entry))
    }
    fn said(&self) -> Said {
        Said {
            name: self.name.clone(),
            ..Said::default()
        }
    }
}
/// Its words, and how far under its whole pixel it begins, in 64ths.
struct Tag(String, i32);
impl Drawn for Tag {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, r.height / 2, OVER);
        let y = TAG.line_from(r.y, self.1, r.height);
        TAG.draw(s, r.x + 8, y, &self.0, DIM);
    }
    fn said(&self) -> Said {
        Said {
            name: self.0.clone(),
            ..Said::default()
        }
    }
}

pub(super) fn pill_width(name: &str, caret: bool) -> u32 {
    (39 + if caret { 18 } else { 0 } + LABEL.width(name)).min(200)
}
/// A role in its pill, `rest` 64ths of a pixel under the top of `r`; then
/// what is under its name and its edge.
pub(super) fn pill(
    s: &mut Surface,
    (r, rest): (Rect, i32),
    (name, color): (&str, Option<Color>),
    caret: bool,
    (back, edge): (Color, Color),
) {
    s.rounded(r, r.height / 2, back);
    s.border(r, r.height / 2, 1, edge);
    let down = |by: i32| r.y + snap(px(by) + rest);
    icon(s, "shield", r.x + 9, down(7), 14, color.unwrap_or(DIM));
    let room = r.width.saturating_sub(39 + if caret { 18 } else { 0 });
    let name = crate::shell::ellipsize_face(name, LABEL, room);
    let y = LABEL.line_from(r.y, rest, r.height);
    LABEL.draw(s, r.x + 29, y, &name, INK);
    if caret {
        let x = r.x + r.width as i32 - 22;
        icon(s, "caret", x, down(8), 12, DIM);
    }
}
/// A role at a row's end, and how far under its whole pixel it begins.
struct Pill(Role, i32);
impl Drawn for Pill {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let (tones, Self(role, rest)) = (&c.appearance.tones, self);
        let spot = (r, *rest);
        let bare = (OVER, tones.line_subtle);
        let named = (role.name.as_str(), role.color);
        let Some((act, _)) = &role.menu else {
            return pill(s, spot, named, false, bare);
        };
        let lit = !role.off && (at.hot || c.sheet_menu_open(act));
        let (back, edge) = if lit {
            (tones.surface_hover, LINE)
        } else {
            bare
        };
        let key = format!("{act:?}");
        let back = s.ease("sheet.pill", &key, back, FAST);
        let edge = s.ease("sheet.pill.edge", &key, edge, FAST);
        let pose = Pose::faded(if role.off { 0.6 } else { 1. });
        s.group(pose, r, |s| pill(s, spot, named, true, (back, edge)));
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, r.height / 2);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.0.menu.as_ref().map_or(&self.0.name, |m| &m.1).clone(),
            off: self.0.off,
            ..Said::default()
        }
    }
}

/// What is under a row that is pressed as a whole, which reaches 10 px past
/// the others on both sides: a wash of the text's colour while pointed at,
/// and the ring inside it, as the row fills its card.
pub(super) fn pressable(c: &ChatScene, s: &mut Surface, r: Rect, key: &str, at: State) {
    // `--set-hover`: 5% of the text.
    let ink = c.appearance.colors[4];
    let wash = Color::rgba(ink.r, ink.g, ink.b, if at.hot { 13 } else { 0 });
    let wash = s.ease("sheet.row", key, wash, FAST);
    s.rounded(r, 10, wash);
    if at.focus {
        s.border(r, 10, 2, BRAND);
    }
}
/// `.ss-subcap`: what the rows under it have in common.
pub(super) struct Caption(pub &'static str);
impl Piece for Caption {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        // It leads a group of its own: 2 px over it, and 2 under it.
        const WORDS: set::Words = set::Words::new(12, 600, 160, DIM);
        let from = px(at.y) + f.rest;
        let end = from
            + px(2)
            + form::say(f, (at.x, from + px(2), at.width), WORDS, self.0.into())
            + px(2);
        f.ends(at.y, end)
    }
    /// The last row of the group before it has no rule under it.
    fn ruled(&self) -> bool {
        false
    }
    fn begins(&self) -> bool {
        true
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.0.into()
    }
}

/// An icon in a colour, before a heading.
pub(super) struct Mark(pub &'static str, pub Color);
impl Drawn for Mark {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        icon(s, self.0, r.x, r.y, r.width, self.1);
    }
}
/// `.ss-back`: the way from what a row opened back to the list.
/// Its words, and how far under its whole pixel it begins, in 64ths.
pub(super) struct Back(pub String, pub i32);
impl Back {
    /// A line of its words, 6 px over and under it.
    pub const TALL: i32 = px(12) + EMPTY.line();
    pub fn width(&self) -> u32 {
        6 + 16 + 6 + LABEL.width(&self.0) + 10
    }
}
impl Drawn for Back {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let (back, ink) = if at.hot {
            (c.appearance.tones.surface_hover, INK)
        } else {
            (Color::default(), BODY)
        };
        let back = s.ease("sheet.back", (), back, FAST);
        let ink = s.ease("sheet.back.ink", (), ink, FAST);
        s.rounded(r, 8, back);
        let mark = r.y + snap(self.1 + (Self::TALL - px(16)) / 2);
        icon(s, "arrowLeft", r.x + 6, mark, 16, ink);
        let y = LABEL.line_below(13 * 160, r.y, 600 + self.1 * 100 / 64);
        LABEL.draw(s, r.x + 28, y, &self.0, ink);
        if at.focus {
            c.kit(Place::Sheet, SHEET).ring(s, r, 8);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.0.clone(),
            ..Said::default()
        }
    }
}

/// A line of words in a card in place of its rows.
pub(super) struct Words {
    text: String,
    words: set::Words,
    pad: i32,
    ruled: bool,
}
impl Words {
    /// `.acc-security-empty`: the list has nothing in it, or what its rows
    /// come to.
    pub fn empty(text: impl Into<String>) -> Block {
        Block::Own(Box::new(Self {
            text: text.into(),
            words: EMPTY,
            pad: 16,
            ruled: true,
        }))
    }
    /// `.ss-none`: nobody matches what is searched for.
    pub fn none(text: &'static str) -> Block {
        Block::Own(Box::new(Self {
            text: text.into(),
            words: FAINT,
            pad: 18,
            ruled: false,
        }))
    }
}
impl Piece for Words {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let from = px(at.y) + f.rest + px(self.pad);
        let tall = form::say(f, (at.x, from, at.width.max(1)), self.words, self.text);
        f.ends(at.y, from + tall + px(self.pad))
    }
    fn ruled(&self) -> bool {
        self.ruled
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.text.clone()
    }
}
