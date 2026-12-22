//! The rows of the lists of people, bans and links, the web's `.sec-row`:
//! who or what at the start, its name over a line of detail, and what can
//! be done with it at the end.
use super::form::{field_face, field_tall};
use super::frame::{Frame, Paint};
use super::panes::{Block, Button};
use super::piece::{Drawn, Piece, Said, flow};
use super::typing::words_in;
use super::*;
use crate::chat_ops::card::Entry;
use crate::controls::{Place, State, Well};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{FAST, Pose};
use stellarr_ui::text::{Face, centred_in, mono};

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
    fn place(self, f: &mut Frame, r: Rect) {
        match self {
            Self::Tag(text) => f.paint.push(Paint::Own(r, Box::new(Tag(text)))),
            Self::Role(role) => {
                if let Some((act, _)) = &role.menu {
                    f.targets.push((r, Hit::Act(act.clone()), true));
                }
                f.paint.push(Paint::Own(r, Box::new(role)));
            }
            Self::Button(b) => {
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
    /// How tall the field in the name's place is.
    field: Option<u32>,
    at: Rect,
}
impl Row {
    /// The name's height in tenths of a pixel: 1.6 of its size a line.
    fn title_height(&self, f: &Frame, w: u32) -> u32 {
        if self.field.is_some() {
            10 * field_tall(f)
        } else if self.code {
            208 * mono::wrap(&self.title, 13, w).count() as u32
        } else {
            224 * NAME.line_count(&self.title, w)
        }
    }
}
impl Piece for Row {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let face = if self.face.is_some() {
            32 + GAP as u32
        } else {
            0
        };
        let sizes: Vec<_> = self.ends.iter().map(|end| end.size(f)).collect();
        let beside: u32 = sizes.iter().map(|s| s.0 + GAP as u32).sum();
        let fold = self.fold.filter(|_| f.full && !sizes.is_empty());
        let beside = if fold.is_some() { 0 } else { beside };
        let copy_w = at.width.saturating_sub(face + beside).max(40);
        // 2 px, then the detail at 1.45.
        let detail = match self.detail.as_str() {
            "" => 0,
            text => 20 + 174 * DETAIL.line_count(text, copy_w),
        };
        let exact = self.title_height(f, copy_w) + detail;
        let copy = (exact + 5) / 10;
        let mut high = copy.max(if face > 0 { 32 } else { 0 });
        if fold.is_none() {
            high = sizes.iter().fold(high, |high, s| high.max(s.1));
        }
        let middle = |h: u32| at.y + PAD + (high as i32 - h as i32) / 2;
        let text = Rect::new(at.x + face as i32, middle(copy), copy_w, copy);
        let row = Rect::new(at.x, at.y, at.width, high + 2 * PAD as u32);
        let (ends, under) = match fold {
            Some(indent) => {
                let gap = GAP as u32;
                let corner = (at.x, at.y + PAD + high as i32 + GAP, at.width);
                let (ends, under) = flow(sizes, corner, indent, (gap, gap));
                (ends, gap + under)
            }
            None => {
                let mut x = text.x + copy_w as i32;
                let next = |(w, h)| {
                    let r = Rect::new(x + GAP, middle(h), w, h);
                    x += GAP + w as i32;
                    r
                };
                (sizes.into_iter().map(next).collect(), 0)
            }
        };
        f.paint.push(Paint::Own(
            row,
            Box::new(Body {
                face: self.face,
                title: self.title,
                code: self.code,
                detail: (self.detail, if self.field.is_some() { RED } else { DIM }),
                field: self.field.is_some().then(|| field_tall(f)),
                at: text,
            }),
        ));
        if let Some((slot, name)) = self.field {
            let r = Rect::new(text.x, text.y, copy_w, field_tall(f));
            f.targets.push((r, Hit::Field(slot), true));
            f.paint.push(Paint::Own(r, Box::new(Typed { slot, name })));
        }
        for (end, r) in self.ends.into_iter().zip(ends) {
            end.place(f, r);
        }
        // Its lines are 22.4 and 17.4 px tall.
        if high == copy {
            f.spare = (exact as i32 - 10 * copy as i32) * 64 / 10;
        }
        row.height + under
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
        let (at, w) = (self.at, self.at.width);
        if let Some((id, here)) = &self.face {
            let y = at.y + (at.height as i32 - 32) / 2;
            c.bare_face(s, Rect::new(row.x, y, 32, 32), id, *here);
        }
        // Lines are set in tenths of a pixel, as their pitch is.
        let mut y = at.y * 10;
        let (detail, ink) = &self.detail;
        if let Some(tall) = self.field {
            y += 10 * tall as i32;
        } else if self.code {
            for line in mono::wrap(&self.title, 13, w) {
                let lead = centred_in(13, 13 * 160, 21);
                mono::draw(s, at.x, (y + 5) / 10 + lead, line, 13, INK);
                y += 208;
            }
        } else {
            for line in NAME.wrap(&self.title, w) {
                let lead = centred_in(14, 14 * 160, 22);
                NAME.draw(s, at.x, (y + 5) / 10 + lead, line, INK);
                y += 224;
            }
        }
        y += 20;
        for line in DETAIL.wrap(detail, w) {
            let lead = centred_in(12, 12 * 145, 17);
            DETAIL.draw(s, at.x, (y + 5) / 10 + lead, line, *ink);
            y += 174;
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
struct Tag(String);
impl Drawn for Tag {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        s.rounded(r, r.height / 2, OVER);
        let y = r.y + centred_in(11, 11 * 160, r.height);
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
/// A role in its pill; `ground` is what is under its name and its edge.
pub(super) fn pill(
    s: &mut Surface,
    r: Rect,
    (name, color): (&str, Option<Color>),
    caret: bool,
    (back, edge): (Color, Color),
) {
    s.rounded(r, r.height / 2, back);
    s.border(r, r.height / 2, 1, edge);
    icon(s, "shield", r.x + 9, r.y + 7, 14, color.unwrap_or(DIM));
    let room = r.width.saturating_sub(39 + if caret { 18 } else { 0 });
    let name = crate::shell::ellipsize_face(name, LABEL, room);
    let y = r.y + centred_in(13, 13 * 160, r.height);
    LABEL.draw(s, r.x + 29, y, &name, INK);
    if caret {
        let x = r.x + r.width as i32 - 22;
        icon(s, "caret", x, r.y + 8, 12, DIM);
    }
}
impl Drawn for Role {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let tones = &c.appearance.tones;
        let rest = (OVER, tones.line_subtle);
        let named = (self.name.as_str(), self.color);
        let Some((act, _)) = &self.menu else {
            return pill(s, r, named, false, rest);
        };
        let lit = !self.off && (at.hot || c.sheet_menu_open(act));
        let (back, edge) = if lit {
            (tones.surface_hover, LINE)
        } else {
            rest
        };
        let key = format!("{act:?}");
        let back = s.ease("sheet.pill", &key, back, FAST);
        let edge = s.ease("sheet.pill.edge", &key, edge, FAST);
        let pose = Pose::faded(if self.off { 0.6 } else { 1. });
        s.group(pose, r, |s| pill(s, r, named, true, (back, edge)));
        if at.focus {
            c.kit(Place::Sheet, CARD).ring(s, r, r.height / 2);
        }
    }
    fn said(&self) -> Said {
        Said {
            name: self.menu.as_ref().map_or(&self.name, |m| &m.1).clone(),
            off: self.off,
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
        let r = Rect::new(at.x, at.y + 18, at.width, 19);
        let face = Face::new(12, 600);
        f.paint.push(Paint::Faced(r, self.0.into(), face, 19, DIM));
        39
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
pub(super) struct Back(pub String);
impl Back {
    pub fn width(&self) -> u32 {
        6 + 16 + 6 + LABEL.width(&self.0) + 10
    }
}
impl Drawn for Back {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, at: State) {
        let ink = if at.hot { INK } else { BODY };
        if at.hot {
            s.rounded(r, 8, c.appearance.tones.surface_hover);
        }
        icon(
            s,
            "arrowLeft",
            r.x + 6,
            r.y + (r.height as i32 - 16) / 2,
            16,
            ink,
        );
        let y = r.y + centred_in(13, 13 * 160, r.height);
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
    pad: u32,
    ink: Color,
    ruled: bool,
}
impl Words {
    /// `.acc-security-empty`: the list has nothing in it, or what its rows
    /// come to.
    pub fn empty(text: impl Into<String>) -> Block {
        Block::Own(Box::new(Self {
            text: text.into(),
            pad: 16,
            ink: BODY,
            ruled: true,
        }))
    }
    /// `.ss-none`: nobody matches what is searched for.
    pub fn none(text: &'static str) -> Block {
        Block::Own(Box::new(Self {
            text: text.into(),
            pad: 18,
            ink: DIM,
            ruled: false,
        }))
    }
}
impl Piece for Words {
    fn place(self: Box<Self>, f: &mut Frame, at: Rect) -> u32 {
        let face = Face::regular(13);
        let h = 21 * face.line_count(&self.text, at.width.max(1));
        let r = Rect::new(at.x, at.y + self.pad as i32, at.width, h);
        f.paint.push(Paint::Faced(r, self.text, face, 21, self.ink));
        h + 2 * self.pad
    }
    fn ruled(&self) -> bool {
        self.ruled
    }
    #[cfg(test)]
    fn words(&self) -> String {
        self.text.clone()
    }
}
