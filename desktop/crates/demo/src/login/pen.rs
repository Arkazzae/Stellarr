//! The parts of the account screens, after AuthFrame and
//! AuthControls.module.css: one column drawn from top to bottom. A pass
//! without a surface measures it and collects hit rectangles in tab order;
//! the same pass with one paints it. Places down the page are in hundredths
//! of a pixel, as the web's line heights add up to, see [`crate::lines`].
use super::*;
use crate::accessibility::live::Kind;
use crate::{
    appearance::{Tones, code_hidden},
    controls::{Button, Kit, Look, State, Well},
    lines::{balance, pretty, px, tall, text_y, words},
};
use stellarr_ui::{
    motion::{Calm, Curve, Keyframes, Pose, SLOW, STANDARD, Timing},
    paint::Picture,
    text::{Face, LineBox, in_input, mono},
};

pub(super) const CONTROL: i32 = 44;
/// The body's line height, 1.6, for text of `size` px.
pub(super) const fn body(size: u32) -> i32 {
    160 * size as i32
}
/// `opacity` of a field that waits for an answer, and of the rows that do.
const WAITS: f32 = 0.55;
const FADED: f32 = 0.65;
/// The bars and the avatar's face change in this time, and at once for whoever
/// asked for less motion.
const TINT: Timing = SLOW.calm(Calm::None);
/// A browser's own `select:disabled`.
const LISTED: f32 = 0.7;

/// Text in the app's face or, where the web sets a login, a code, a link or
/// a key, in a monospaced one.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Script {
    Sans(Face),
    Mono(u32),
}
impl Script {
    pub fn width(self, text: &str) -> u32 {
        match self {
            Self::Sans(face) => face.width(text),
            Self::Mono(size) => mono::width(text, size),
        }
    }
    pub fn caret_x(self, text: &str, at: usize) -> u32 {
        match self {
            Self::Sans(face) => face.caret_x(text, at),
            Self::Mono(size) => mono::width(&text[..at], size),
        }
    }
    /// The pixel of the caret itself, see [Face::caret_left].
    fn caret_left(self, text: &str, at: usize) -> u32 {
        match self {
            Self::Sans(face) => face.caret_left(text, at),
            Self::Mono(size) => mono::caret_left(text, size, at),
        }
    }
    pub fn caret_at(self, text: &str, x: u32) -> usize {
        match self {
            Self::Sans(face) => face.caret_at(text, x),
            Self::Mono(size) => mono::caret_at(text, size, x),
        }
    }
    fn size(self) -> u32 {
        match self {
            Self::Sans(face) => face.size(),
            Self::Mono(size) => size,
        }
    }
    fn draw(self, s: &mut Surface, x: i32, y: impl Into<LineBox>, text: &str, color: Color) {
        match self {
            Self::Sans(face) => face.draw(s, x, y, text, color),
            Self::Mono(size) => mono::draw(s, x, y, text, size, color),
        }
    }
    /// `text` cut to `room` px, ending in an ellipsis where it does not fit.
    fn cut(self, text: &str, room: u32) -> String {
        if self.width(text) <= room {
            return text.to_owned();
        }
        if let Self::Sans(face) = self {
            return crate::shell::ellipsize_face(text, face, room);
        }
        let room = room.saturating_sub(self.width("…"));
        let fits = |&end: &usize| self.width(&text[..end]) <= room;
        let ends = text.char_indices().map(|(i, _)| i);
        format!("{}…", &text[..ends.take_while(fits).last().unwrap_or(0)])
    }
}

/// What stands in a field's box before its text.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Lead {
    None,
    At,
    Icon(&'static str),
}
impl Lead {
    fn width(self) -> i32 {
        match self {
            Self::None => 0,
            Self::At => mono::width("@", 15) as i32,
            Self::Icon(_) => 18,
        }
    }
}

/// A text box: the shown value (masked when secret), the caret's byte index
/// in it while focused, and the parts drawn around the text.
pub(super) struct Input<'a> {
    pub id: Id,
    pub value: &'a str,
    pub caret: Option<usize>,
    /// What is selected in it, shown with the caret.
    pub picked: std::ops::Range<usize>,
    /// How far the text was scrolled left before.
    pub slid: i32,
    /// How much of the value before the caret an input method still composes.
    pub composed: usize,
    pub placeholder: &'a str,
    pub invalid: bool,
    pub lead: Lead,
    pub toggle: Option<&'a str>,
    /// The spoken name of the toggle, such as "Show password".
    pub reveal: &'a str,
    pub script: Script,
}
impl Input<'_> {
    /// Where the text is and how wide it may grow, in the box `r`.
    pub fn inner(&self, r: Rect) -> Rect {
        let left = match self.lead {
            Lead::None => 14,
            lead => 13 + lead.width() + 6,
        };
        let right = 14 + self.toggle.map_or(0, toggle_width);
        let size = self.script.size();
        Rect::new(
            r.x + left,
            r.y + in_input(size, r.height),
            (r.width as i32 - left - right).max(1) as u32,
            size + 4,
        )
    }
    /// How far the text is scrolled left: no further from where it was than
    /// keeps the caret inside the box, and never past its end.
    pub fn shift(&self, room: u32) -> i32 {
        let Some(at) = self.caret else { return 0 };
        let stands = |at| self.script.caret_x(self.value, at) as i32;
        let least = |x: i32| x + 2 - room as i32;
        let (end, caret) = (stands(self.value.len()), stands(at));
        let slid = self.slid.min(least(end)).min(caret);
        slid.max(least(caret)).max(0)
    }
}
const TOGGLE: Face = Face::new(13, 500);
fn toggle_width(label: &str) -> i32 {
    TOGGLE.width(label) as i32 + 24
}

/// The `letter-spacing` of a key to type by hand.
const KEY: u32 = 40;
/// A key's groups in lines `room` wide, as many whole ones as fit.
pub(super) fn key_lines(groups: &[&str], room: u32) -> Vec<String> {
    let wide = |n: usize| mono::width_tracked(&groups[..n].join(" "), 13, KEY);
    let fits = (1..=groups.len()).rev().find(|&n| wide(n) <= room);
    let lines = groups.chunks(fits.unwrap_or(1));
    lines.map(|line| line.join(" ")).collect()
}
/// The box of a check's label, 17 px and a pixel down.
pub(super) fn tick(label: Rect) -> Rect {
    Rect::new(label.x, label.y + 1, 17, 17)
}
/// Room for text in a plate of a column `w` wide.
pub(super) fn plate_room(w: u32) -> u32 {
    w.saturating_sub(34)
}
/// The height of a plate of `n` lines a `gap` apart.
fn plate_height(n: usize, gap: i32) -> i32 {
    let n = n as i32;
    3000 + n * body(13) + (n - 1).max(0) * gap
}
/// The colour the server names for a person, or the one the app gives them.
pub(super) fn face_color(css: &str, id: &str) -> Color {
    match stellarr_client::chat_ops::appearance::color::css(css) {
        Some(c) => rgb((c >> 16) as u8, (c >> 8) as u8, c as u8),
        None => view::identity(id).0,
    }
}

/// The surface and what the page's theme paints on it.
pub(super) struct Paper<'a> {
    pub s: &'a mut Surface,
    pub kit: Kit<'a>,
    pub tones: &'a Tones,
}

/// Words of the page that are no control's name, as a screen reader has
/// them. What is typed and the setup key are never among them.
pub(super) struct Said {
    /// The hits drawn before the words.
    pub after: usize,
    pub rect: Rect,
    pub words: String,
    pub kind: Kind,
}

pub(super) struct Pen<'a> {
    paper: Option<Paper<'a>>,
    pub x: i32,
    /// Hundredths of a pixel.
    pub y: i32,
    /// What rounding the last box to a pixel left out, in hundredths.
    rest: i32,
    pub w: u32,
    /// The window's width, which the web's media rules ask for.
    pub window: u32,
    /// Between the parts of a page.
    pub gap: i32,
    /// The title and the sentence of a step whose dialog draws them.
    pub head: Option<(String, String)>,
    pub hits: Vec<Hit>,
    /// Kept only for a screen reader.
    pub said: Option<Vec<Said>>,
    last: String,
    pub focus: Option<Id>,
    pub hover: Option<Id>,
    pub press: Option<Id>,
    /// The keyboard was used last: the web's `:focus-visible`.
    pub keyed: bool,
    /// A request runs: what the web disables meanwhile is faded.
    pub busy: bool,
    /// The screen is shared, so no key and no code to write down is shown
    /// or said.
    pub shared: bool,
}

/// One of several looks in a line that wraps as one.
type Run<'a> = (&'a str, Face, Color);

/// The parts of `runs` on each line, and where in the line each starts.
fn flow<'a>(runs: &[Run<'a>], width: u32) -> Vec<Vec<(i32, Run<'a>)>> {
    let mut lines = vec![Vec::new()];
    let mut x = 0;
    for &(text, face, color) in runs {
        let mut start = 0;
        let mut end = 0;
        for word in words(text) {
            let next = end + word.len();
            let wide = face.width(text[start..next].trim_end()) as i32;
            let full = x + wide > width as i32;
            if full && (end > start || !lines[lines.len() - 1].is_empty()) {
                if end > start {
                    let part = &text[start..end];
                    lines.last_mut().unwrap().push((x, (part, face, color)));
                }
                lines.push(Vec::new());
                (x, start) = (0, end);
            }
            end = next;
        }
        if end > start {
            let part = &text[start..end];
            lines.last_mut().unwrap().push((x, (part, face, color)));
            x += face.width(part) as i32;
        }
    }
    lines
}

impl<'a> Pen<'a> {
    pub fn new(paper: Option<Paper<'a>>, x: i32, w: u32) -> Self {
        Self {
            paper,
            x,
            y: 0,
            rest: 0,
            w,
            window: w,
            gap: 24,
            head: None,
            hits: Vec::new(),
            said: None,
            last: String::new(),
            focus: None,
            hover: None,
            press: None,
            keyed: false,
            busy: false,
            shared: false,
        }
    }
    /// Whether `id` waits while a request runs.
    fn waits(&self, id: Id) -> bool {
        self.busy && !id.leaves()
    }
    fn hit(&mut self, id: Id, rect: Rect, label: &str) {
        self.hits.push(Hit {
            id,
            rect,
            label: label.to_owned(),
            about: String::new(),
        });
    }
    /// What a reader hears of the control `id` after its name.
    pub fn describe(&mut self, id: Id, words: &str) {
        if let Some(hit) = self.hits.iter_mut().rev().find(|h| h.id == id) {
            words.clone_into(&mut hit.about);
        }
    }
    /// The words drawn from `top` down to where the pen is now.
    pub fn say(&mut self, top: i32, kind: Kind, words: &str) {
        let rect = Rect::new(self.x, px(top), self.w, tall(top, (self.y - top).max(0)));
        let after = self.hits.len();
        if let Some(said) = &mut self.said
            && !words.is_empty()
        {
            said.push(Said {
                after,
                rect,
                words: words.to_owned(),
                kind,
            });
        }
    }
    fn state(&self, id: Id, off: bool) -> State {
        let hot = self.hover == Some(id) && !off;
        State {
            hot,
            down: hot && self.press == Some(id),
            focus: self.focus == Some(id) && self.keyed && !off,
            off,
        }
    }
    /// `n` px of nothing: the gap of the column or of the form.
    pub fn space(&mut self, n: i32) {
        self.y += 100 * n;
    }
    /// The gap before the page's next part.
    pub fn part(&mut self) {
        self.space(self.gap);
    }
    /// A box as wide as the column, `height` px tall, and down past it.
    fn block(&mut self, height: i32) -> Rect {
        let r = Rect::new(self.x, px(self.y), self.w, height as u32);
        self.rest = self.y - 100 * r.y;
        self.y += 100 * height;
        r
    }

    /// The mark and the name.
    pub fn lockup(&mut self) {
        // The word's line stands in the middle of the 32 px, not of the
        // pixels the mark is brought to.
        let y = text_y(19, self.y + 650, 1900);
        let r = self.block(32);
        if let Some(p) = &mut self.paper {
            icons::draw(p.s, "brand", r.x, r.y, 32, p.tones.mark);
            let face = Face::new(19, 600).tracking(-10);
            face.draw(p.s, r.x + 39, y, "Stellarr", INK);
        }
    }

    /// The 104 px sticker, less what is empty in it: 6 above, 10 below and
    /// 8 on the left.
    pub fn sticker(&mut self, name: &str) {
        let r = Rect::new(self.x - 8, px(self.y) - 6, 104, 104);
        if let Some(p) = &mut self.paper {
            let tones = p.tones;
            rise(p.s, name, r, |s| sticker(s, name, r, tones));
        }
        self.y += 8800;
    }

    /// Lines already broken, each `line` tall.
    fn lines(&mut self, lines: &[&str], face: Face, color: Color, line: i32) {
        for text in lines {
            if let Some(p) = &mut self.paper {
                face.draw(p.s, self.x, text_y(face.size(), self.y, line), text, color);
            }
            self.y += line;
        }
    }
    fn paragraph(&mut self, text: &str, face: Face, (color, line): (Color, i32), kind: Kind) {
        let top = self.y;
        let lines: Vec<&str> = face.wrap(text, self.w).collect();
        self.lines(&lines, face, color, line);
        self.say(top, kind, text);
    }

    pub fn heading(&mut self, text: &str) {
        let (size, line) = if self.window <= 420 {
            (25, 2950)
        } else {
            (28, 3304)
        };
        let (face, top) = (Face::new(size, 600).tracking(-15), self.y);
        // The 6.5 px under the line of the smaller one round up at this
        // weight, which lifts its words by a pixel.
        let lift = if size == 25 { 100 } else { 0 };
        self.y -= lift;
        self.lines(&balance(face, text, self.w), face, INK, line);
        self.y += lift;
        self.say(top, Kind::Heading, text);
    }
    pub fn description(&mut self, text: &str) {
        let (face, top) = (Face::new(15, 400), self.y);
        self.lines(&pretty(face, text, self.w), face, BODY, 2325);
        self.say(top, Kind::Copy, text);
    }
    /// A paragraph of the foot.
    pub fn said(&mut self, text: &str) {
        self.paragraph(text, Face::new(14, 400), (BODY, 2100), Kind::Copy);
    }
    /// What the page waits for, or what goes on behind it.
    pub fn checking(&mut self, text: &str) {
        self.paragraph(text, Face::new(14, 400), (BODY, body(14)), Kind::Status);
    }
    pub fn note(&mut self, text: &str) {
        self.paragraph(text, Face::new(13, 400), (BODY, 2015), Kind::Copy);
    }
    pub fn hint(&mut self, text: &str) {
        self.paragraph(text, Face::new(12, 400), (DIM, 1740), Kind::Copy);
    }
    /// A hint about what has just been done.
    pub fn done(&mut self, text: &str) {
        self.paragraph(text, Face::new(12, 400), (DIM, 1740), Kind::Status);
    }
    /// A sentence of a hint, ending in a link.
    pub fn hint_link(&mut self, text: &str, id: Id, link: &str) {
        let (face, strong) = (Face::new(12, 400), Face::new(12, 500));
        let text = format!("{text} ");
        let top = self.y;
        self.say(top, Kind::Copy, text.trim_end());
        for line in flow(&[(&text, face, DIM), (link, strong, INK)], self.w) {
            for (x, (part, face, color)) in line {
                if color == INK {
                    let mut at = Rect::new(self.x + x, px(self.y), 0, 17);
                    at.width = face.width(part.trim_end());
                    self.underlined(id, at, part.trim_end(), link, face, (INK, 1740));
                } else if let Some(p) = &mut self.paper {
                    let y = text_y(12, self.y, 1740);
                    face.draw(p.s, self.x + x, y, part, color);
                }
            }
            self.y += 1740;
        }
    }
    /// A positive line, such as what to do in the browser.
    pub fn notice(&mut self, text: &str) {
        self.paragraph(text, Face::new(14, 400), (MINT, 2100), Kind::Status);
    }
    /// The head of a list, `.miniHead`.
    pub fn head(&mut self, text: &str) {
        self.paragraph(text, Face::new(13, 600), (DIM, body(13)), Kind::Heading);
    }

    /// The label line of a field and, at its end, a small link that Tab
    /// reaches before the box, as on the web.
    pub fn label(&mut self, label: &str, note: Option<&str>, action: Option<(Id, &str)>) {
        self.label_in(label, note, action, body(13));
    }
    /// A label under the last rule, `.foot`, where lines are half as high
    /// again as their letters.
    pub fn foot_label(&mut self, label: &str) {
        self.label_in(label, None, None, 13 * 150);
    }
    fn label_in(&mut self, label: &str, note: Option<&str>, action: Option<(Id, &str)>, line: i32) {
        label.clone_into(&mut self.last);
        if let Some(p) = &mut self.paper {
            let (face, y) = (Face::new(13, 500), text_y(13, self.y, line));
            face.draw(p.s, self.x, y, label, BODY);
            if let Some(note) = note {
                let x = self.x + face.width(&format!("{label} ")) as i32;
                Face::new(13, 400).draw(p.s, x, y, note, DIM);
            }
        }
        if let Some((id, text)) = action {
            let face = Face::new(13, 500);
            let tw = face.width(text);
            let x = self.x + self.w as i32 - tw as i32;
            let r = Rect::new(x, px(self.y), tw, tall(self.y, line));
            self.underlined(id, r, text, text, face, (BODY, line));
        }
        self.y += line + 700;
    }
    pub fn input(&mut self, f: Input) {
        let r = self.block(CONTROL);
        self.input_in(r, f);
    }
    /// A field in a box of its own, such as one with a button beside it.
    fn input_in(&mut self, r: Rect, f: Input) {
        let label = std::mem::take(&mut self.last);
        self.hit(f.id, r, &label);
        let off = self.busy;
        let mut state = self.state(f.id, off);
        state.focus = self.focus == Some(f.id) && !off;
        let toggle = f.toggle.map(|label| {
            let wide = toggle_width(label);
            let t = Rect::new(r.x + r.width as i32 - wide, r.y, wide as u32, r.height);
            self.hit(Id::Show, t, f.reveal);
            (label, t, self.state(Id::Show, off))
        });
        let rest = self.rest;
        let Some(p) = &mut self.paper else { return };
        let (kit, mut text) = (&p.kit, f.inner(r));
        // Text half a pixel off the box's middle is rounded together with
        // the box, not after it.
        let size = f.script.size();
        if rest < 0 && in_input(size, r.height) == in_input(size, r.height + 1) {
            text.y -= 1;
        }
        let waits = Pose::faded(if off { WAITS } else { 1. });
        p.s.group(waits, r, |s| {
            kit.field(s, r, Well::Auth, state, f.invalid);
            match f.lead {
                Lead::None => {}
                Lead::At => {
                    let y = r.y + in_input(15, r.height);
                    Script::Mono(15).draw(s, r.x + 13, y, "@", DIM)
                }
                Lead::Icon(name) => {
                    let y = r.y + (r.height as i32 - 18) / 2;
                    icons::draw(s, name, r.x + 13, y, 18, DIM)
                }
            }
            let x = text.x - f.shift(text.width);
            s.with_clip(text, |s| {
                if f.value.is_empty() {
                    let ink = kit.faint(DIM, 204);
                    f.script.draw(s, text.x, text.y, f.placeholder, ink);
                }
                let stands = |at| x + f.script.caret_x(f.value, at) as i32;
                let picked = f.caret.is_some() && !f.picked.is_empty();
                if picked {
                    let (a, b) = (stands(f.picked.start), stands(f.picked.end));
                    let wide = (b - a).max(0) as u32;
                    s.fill(Rect::new(a, text.y, wide, text.height), BRAND);
                }
                f.script.draw(s, x, text.y, f.value, INK);
                if let Some(at) = f.caret.filter(|_| f.composed > 0) {
                    let (from, to) = (stands(at - f.composed), stands(at));
                    let under = text.y + text.height as i32 - 1;
                    let wide = (to - from).max(0) as u32;
                    s.fill(Rect::new(from, under, wide, 1), INK);
                }
                if let Some(at) = f.caret.filter(|_| !picked) {
                    let left = x + f.script.caret_left(f.value, at) as i32;
                    caret(s, left, text, (f.value, at));
                }
            });
            if let Some((label, t, state)) = toggle {
                let line = body(13);
                let y = LineBox::below(13, line as u32, t.y, rest + 50 * CONTROL - line / 2);
                TOGGLE.draw(s, t.x + 12, y, label, if state.hot { INK } else { BODY });
                if state.focus {
                    kit.accent_ring(s, t, 10);
                }
            }
        });
    }
    /// A field with its button at the end of the same line.
    pub fn joined(&mut self, f: Input, id: Id, label: &str) {
        let r = self.block(CONTROL);
        let b = Button::new(Look::Plain, label);
        let wide = crate::controls::Place::Auth.width(&b).min(r.width / 2);
        let field = Rect::new(r.x, r.y, r.width - wide - 8, r.height);
        self.input_in(field, f);
        let at = Rect::new(field.x + field.width as i32 + 8, r.y, wide, r.height);
        self.button_at(id, at, &b, self.busy);
    }

    /// The danger box of a form, with the warning icon before the text.
    pub fn error(&mut self, text: &str) {
        let face = Face::new(14, 400);
        let room = self.w.saturating_sub(24 + 28);
        let lines: Vec<&str> = face.wrap(text, room).collect();
        let high = 2000 + 2030 * lines.len() as i32;
        if let Some(p) = &mut self.paper {
            let r = Rect::new(self.x, px(self.y), self.w, tall(self.y, high));
            p.s.rounded(r, 10, p.tones.danger_soft);
            let (y, red) = (px(self.y + 1100), p.tones.danger_line);
            icons::draw(p.s, "warning", r.x + 12, y, 18, red);
            for (i, line) in lines.iter().enumerate() {
                let y = text_y(14, self.y + 1000 + 2030 * i as i32, 2030);
                face.draw(p.s, r.x + 40, y, line, INK);
            }
        }
        let top = self.y;
        self.y += high;
        self.say(top, Kind::Alert, text);
    }

    pub fn button(&mut self, id: Id, label: &str, look: Look, icon: Option<&str>) {
        self.button_off(id, label, look, icon, self.busy);
    }
    /// A button that cannot be pressed yet for a reason of its own.
    pub fn button_off(&mut self, id: Id, label: &str, look: Look, icon: Option<&str>, off: bool) {
        let r = self.block(CONTROL);
        let b = Button::new(look, label);
        let b = icon.map_or(b, |name| b.icon(name, 20));
        self.button_at(id, r, &b, off);
        // One that waits, or that says what is being sent, takes no press.
        if off && (!self.busy || id == Id::Submit) {
            let kind = if self.busy { Kind::Status } else { Kind::Copy };
            self.say(self.y - 100 * CONTROL, kind, label);
        }
    }
    fn button_at(&mut self, id: Id, r: Rect, b: &Button, off: bool) {
        if !off || self.busy {
            self.hit(id, r, b.label);
        }
        let state = self.state(id, off);
        if let Some(p) = &mut self.paper {
            p.kit.button(p.s, r, b, state);
        }
    }
    /// Two buttons that share a line.
    pub fn halves(&mut self, items: [(Id, &str); 2]) {
        let r = self.block(CONTROL);
        let half = (r.width - 8) / 2;
        for (i, (id, label)) in items.into_iter().enumerate() {
            let x = r.x + i as i32 * (r.width - half) as i32;
            let b = Button::new(Look::Plain, label);
            self.button_at(id, Rect::new(x, r.y, half, r.height), &b, self.busy);
        }
    }

    /// Small buttons beside each other where they fit, as high as a finger
    /// needs. Each has a label and the one it changes to, and room for the
    /// longer, so that none moves from under the pointer.
    pub fn small_buttons(&mut self, items: &[(Id, [&str; 2])], finger: bool) {
        let high = if finger { CONTROL } else { 36 };
        let mut x = 0;
        for &(id, labels) in items {
            let both = labels.map(|label| Button::new(Look::Plain, label).small());
            let [now, then] = both
                .each_ref()
                .map(|b| crate::controls::Place::Auth.width(b));
            let wide = now.max(then).min(self.w);
            if x > 0 && x + wide > self.w {
                self.space(high + 8);
                x = 0;
            }
            let at = Rect::new(self.x + x as i32, px(self.y), wide, high as u32);
            self.button_at(id, at, &both[0], self.busy);
            x += wide + 8;
        }
        self.space(high);
    }

    pub fn divider(&mut self, label: &str) {
        let (face, line) = (Face::new(12, 400), body(12));
        let (x, w, tw) = (self.x, self.w as i32, face.width(label) as i32);
        if let Some(p) = &mut self.paper {
            let side = ((w - tw) / 2 - 12).max(0) as u32;
            let y = px(self.y + (line - 100) / 2);
            p.s.fill(Rect::new(x, y, side, 1), LINE);
            p.s.fill(Rect::new(x + w - side as i32, y, side, 1), LINE);
            let y = text_y(12, self.y, line);
            face.draw(p.s, x + (w - tw) / 2, y, label, DIM);
        }
        self.y += line;
    }

    /// Two columns of secondary buttons; an odd last one spans both. Each is
    /// `(id, label, read out as, icon)`.
    pub fn alternatives(&mut self, items: &[(Id, &str, &str, &str)]) {
        let half = self.w.saturating_sub(10) / 2;
        for (i, &(id, label, spoken, icon)) in items.iter().enumerate() {
            let last = i + 1 == items.len() && i % 2 == 0;
            let r = Rect::new(
                self.x + if i % 2 == 1 { half as i32 + 10 } else { 0 },
                px(self.y),
                if last { self.w } else { half },
                CONTROL as u32,
            );
            let b = Button::new(Look::Plain, label).icon(icon, 20);
            self.button_at(id, r, &b, self.busy);
            if let Some(hit) = self.hits.last_mut() {
                spoken.clone_into(&mut hit.label);
            }
            if i % 2 == 1 || last {
                self.space(CONTROL + if i + 1 < items.len() { 10 } else { 0 });
            }
        }
    }

    /// `.link` in `r`, whose text stands on a line box `line` tall.
    fn underlined(
        &mut self,
        id: Id,
        r: Rect,
        text: &str,
        spoken: &str,
        face: Face,
        (ink, line): (Color, i32),
    ) {
        self.hit(id, r, spoken);
        let state = self.state(id, self.waits(id));
        if let Some(p) = &mut self.paper {
            let y = LineBox::below(face.size(), line as u32, r.y, 0);
            face.draw(p.s, r.x, y, text, ink);
            let y = y.top(face.size(), p.s.scale());
            let under = Rect::new(r.x, y + face.size() as i32 + 3, r.width, 1);
            let color = if state.hot { ink } else { p.tones.line_strong };
            p.s.fill(under, color);
            if state.focus {
                p.kit.accent_ring(p.s, r, 6);
            }
        }
    }
    fn link_in(&mut self, id: Id, label: &str, size: u32, ink: Color, line: i32) {
        let face = Face::new(size, 500);
        let high = tall(self.y, line);
        let r = Rect::new(self.x, px(self.y), face.width(label), high);
        self.underlined(id, r, label, label, face, (ink, line));
        self.y += line;
    }
    /// A link on a line of its own.
    pub fn link(&mut self, id: Id, label: &str) {
        self.link_in(id, label, 15, INK, body(15));
    }
    /// One in the foot, among its smaller text.
    pub fn foot_link(&mut self, id: Id, label: &str) {
        self.link_in(id, label, 14, INK, 2100);
    }
    /// `.link.small` on a line of its own.
    pub fn small_link(&mut self, id: Id, label: &str) {
        // The text is 13 px on the line of the 15 px block around it.
        self.link_in(id, label, 13, BODY, body(15));
    }

    /// The rule above a page's foot.
    pub fn foot(&mut self) {
        if let Some(p) = &mut self.paper {
            p.s.border_start(Rect::new(self.x, px(self.y), self.w, 1), LINE);
        }
        self.space(19);
    }

    /// An account or a server in one line, `.chip`: its face or tile, a name
    /// and what goes under it, and an action or a tag at the end.
    pub fn chip(&mut self, chip: Chip) {
        let (side, above) = if chip.preview { (12, 10) } else { (8, 8) };
        let end_w = match &chip.end {
            Some(End::Tag(label)) => Face::new(12, 400).width(label) as i32,
            Some(End::Mini(_, label)) => Face::new(13, 400).width(label) as i32 + 20,
            None => -10,
        };
        let tile = chip.tile.side();
        let left = self.x + side + tile + 10;
        let room = (self.x + self.w as i32 - side - end_w - 10 - left).max(1) as u32;
        let under = chip.under.lines(room);
        let rows = under.len() as i32;
        let words = 1820 + 200 + chip.under.line() * rows + 400 * (rows - 1).max(0);
        let inner = words.max(100 * tile);
        let high = inner + 200 * above;
        let from = self.y;
        let r = Rect::new(self.x, px(from), self.w, tall(from, high));
        let middle = |part: i32| from + 100 * above + (inner - part) / 2;
        let (name_top, tile_top) = (middle(words), px(middle(100 * tile)));
        if let Some(p) = &mut self.paper {
            p.s.rounded(r, 14, PANEL);
            p.s.border(r, 14, 1, p.tones.line_subtle);
            chip.tile.paint(p.s, &p.kit, p.tones, r.x + side, tile_top);
            let (face, ink) = if chip.stand_in {
                (Face::new(14, 500), DIM)
            } else {
                (Face::new(14, 600), INK)
            };
            let name = crate::shell::ellipsize_face(chip.name, face, room);
            face.draw(p.s, left, text_y(14, name_top, 1820), &name, ink);
            for (n, line) in under.iter().enumerate() {
                let top = name_top + 2020 + 2090 * n as i32;
                chip.under.paint(p.s, line, left, top, room);
            }
            if let Some(End::Tag(tag)) = chip.end {
                let y = text_y(12, middle(body(12)), body(12));
                let x = r.x + r.width as i32 - side - end_w;
                Face::new(12, 400).draw(p.s, x, y, tag, DIM);
            }
        }
        self.y += high;
        if self.said.is_some() {
            let mut words = vec![chip.name];
            match &chip.under {
                Under::Login(text) => words.push(text),
                Under::Channels(names) => words.extend(names.iter().map(|(_, name)| *name)),
            }
            if let Some(End::Tag(tag)) = chip.end {
                words.push(tag);
            }
            words.retain(|word| !word.is_empty());
            self.say(from, Kind::Copy, &words.join(", "));
        }
        let x = self.x + self.w as i32 - side - end_w;
        match chip.end {
            Some(End::Mini(id, label)) => {
                let top = middle(1000 + body(13));
                let at = Rect::new(x, px(top), end_w as u32, tall(top, 1000 + body(13)));
                if !self.busy {
                    self.hit(id, at, label);
                }
                let state = self.state(id, self.busy);
                if let Some(p) = &mut self.paper {
                    p.s.rounded(at, 6, FIELD);
                    let ink = if state.hot { INK } else { BODY };
                    let y = text_y(13, top + 500, body(13));
                    Face::new(13, 400).draw(p.s, x + 10, y, label, ink);
                    if state.focus {
                        p.kit.accent_ring(p.s, at, 6);
                    }
                }
            }
            Some(End::Tag(_)) | None => {}
        }
    }

    /// Runs beside the mark's three bars, lit up to `lit`, in a row at least
    /// `least` tall. `what` names the bars, which light up in turn.
    fn marked(&mut self, what: &str, lit: usize, runs: &[Run], line: i32, least: i32) {
        let lines = flow(runs, self.w.saturating_sub(31));
        let text = line * lines.len() as i32;
        let high = text.max(least);
        let bars = px(self.y + (high - 1600) / 2);
        let top = self.y + (high - text) / 2;
        if let Some(p) = &mut self.paper {
            for (i, height) in [9, 16, 12].into_iter().enumerate() {
                let at = Rect::new(
                    self.x + 8 * i as i32,
                    bars + (16 - height) / 2,
                    5,
                    height as u32,
                );
                let color = if i < lit { BRAND } else { LINE };
                let color = p.s.ease("auth bar", (what, i), color, TINT);
                p.s.rounded(at, 3, color);
            }
            for (i, parts) in lines.iter().enumerate() {
                let y = text_y(runs[0].1.size(), top + line * i as i32, line);
                for &(x, (part, face, color)) in parts {
                    face.draw(p.s, self.x + 31 + x, y, part, color);
                }
            }
        }
        self.y += high;
    }
    /// Where a three-step flow stands: "Step 2 of 3 · Server".
    pub fn steps(&mut self, lit: usize, label: &str, name: &str) {
        let name = format!(" · {name}");
        let runs = [
            (label, Face::new(13, 500), BODY),
            (name.as_str(), Face::new(13, 400), DIM),
        ];
        let top = self.y;
        self.marked("steps", lit, &runs, body(13), 1600);
        self.say(top, Kind::Copy, &format!("{label}{name}"));
    }
    /// What the password is worth: the bars lit by score, the verdict and
    /// what would better it.
    pub fn meter(&mut self, score: u8, verdict: &str, detail: &str) {
        let more = if verdict.is_empty() || detail.is_empty() {
            detail.to_owned()
        } else {
            format!(" · {detail}")
        };
        let plain = (more.as_str(), Face::new(12, 400), DIM);
        let runs = [(verdict, Face::new(12, 500), INK), plain];
        let runs = if verdict.is_empty() {
            &runs[1..]
        } else {
            &runs[..]
        };
        let top = self.y;
        self.marked("meter", score.into(), runs, 1680, 1800);
        self.say(top, Kind::Status, &format!("{verdict}{more}"));
    }

    /// The invite's heading part: the server's tile, then who asks.
    pub fn invite(&mut self, server: &Tile, inviter: &Tile, from: &str) {
        let (x, face) = (self.x, Face::new(14, 400));
        let lines: Vec<&str> = face.wrap(from, self.w.saturating_sub(30)).collect();
        let line = body(14);
        let high = (line * lines.len() as i32).max(2200);
        let row = self.y + 7200;
        if let Some(p) = &mut self.paper {
            server.paint(p.s, &p.kit, p.tones, x, px(self.y));
            inviter.paint(p.s, &p.kit, p.tones, x, px(row + (high - 2200) / 2));
            for (i, text) in lines.iter().enumerate() {
                let y = text_y(14, row + line * i as i32, line);
                face.draw(p.s, x + 30, y, text, BODY);
            }
        }
        let top = self.y;
        self.y = row + high;
        self.say(top, Kind::Copy, from);
    }

    /// Short facts in one wrapping line, each after its icon.
    pub fn facts(&mut self, items: &[(&str, &str)]) {
        let (face, line) = (Face::new(13, 400), body(13));
        let mut x = self.x;
        for &(icon, text) in items {
            let w = 21 + face.width(text) as i32;
            if x > self.x && x + w > self.x + self.w as i32 {
                x = self.x;
                self.y += line + 600;
            }
            if let Some(p) = &mut self.paper {
                icons::draw(p.s, icon, x, px(self.y + (line - 1500) / 2), 15, DIM);
                face.draw(p.s, x + 21, text_y(13, self.y, line), text, DIM);
            }
            x += w + 16;
        }
        self.y += line;
        for (_, text) in items {
            self.say(self.y - line, Kind::Copy, text);
        }
    }

    /// A label on the left and a switch on the right.
    pub fn switch(&mut self, id: Id, label: &str, on: bool) {
        let r = self.block(crate::controls::SWITCH.1 as i32);
        self.hit(id, r, label);
        let state = self.state(id, self.busy);
        if let Some(p) = &mut self.paper {
            let y = LineBox::centred(14, r.y, r.height);
            Face::new(14, 400).draw(p.s, r.x, y, label, BODY);
            let (w, h) = crate::controls::SWITCH;
            let at = Rect::new(r.x + r.width as i32 - w as i32, r.y, w, h);
            p.kit.switch(p.s, at, on, state);
        }
    }

    /// A value to copy in a 48 px box, with its button inside on the right.
    pub fn output(&mut self, value: &str, id: Id, label: &str, icon: &str, look: Look, off: bool) {
        let r = self.block(48);
        let kind = if off { Kind::Status } else { Kind::Copy };
        self.say(self.y - 4800, kind, value);
        let b = Button::new(look, label).icon(icon, 18).small();
        let wide = crate::controls::Place::Auth.width(&b);
        let at = Rect::new(r.x + r.width as i32 - wide as i32 - 6, r.y + 6, wide, 36);
        if let Some(p) = &mut self.paper {
            p.s.rounded(r, 10, FIELD);
            p.s.border(r, 10, 1, LINE);
            let script = Script::Mono(13);
            let text = script.cut(value, (at.x - 8 - r.x - 14).max(0) as u32);
            let y = LineBox::centred(13, r.y, r.height);
            script.draw(p.s, r.x + 14, y, &text, INK);
        }
        self.button_at(id, at, &b, off);
    }

    /// Choices in one box, `.rows`: an icon, a name and what it needs, and
    /// an arrow that says it leads on.
    pub fn rows(&mut self, rows: &[(Id, &str, &str, String)]) {
        let (name, small) = (Face::new(15, 500), Face::new(13, 400));
        let room = self.w.saturating_sub(28 + 20 + 16 + 28);
        let start = self.y;
        let mut laid = Vec::new();
        for (i, (id, icon, title, detail)) in rows.iter().enumerate() {
            let lines: Vec<&str> = small.wrap(detail, room).collect();
            let words = body(15) + 200 + 1820 * lines.len().max(1) as i32;
            let top = self.y + if i > 0 { 100 } else { 0 };
            self.y = top + words + 2600;
            let r = Rect::new(self.x, px(top), self.w, tall(top, self.y - top));
            self.hit(*id, r, title);
            if let Some(hit) = self.hits.last_mut() {
                detail.clone_into(&mut hit.about);
            }
            laid.push((r, top, self.state(*id, self.busy), *icon, *title, lines));
        }
        let end = self.y;
        let off = Pose::faded(if self.busy { FADED } else { 1. });
        let Some(p) = &mut self.paper else { return };
        let whole = Rect::new(self.x, px(start), self.w, tall(start, end - start));
        p.s.border(whole, 14, 1, LINE);
        for (i, (r, top, state, icon, title, lines)) in laid.into_iter().enumerate() {
            if i > 0 {
                p.s.border_start(Rect::new(r.x, r.y - 1, r.width, 1), LINE);
            }
            if state.hot {
                let wash = p.tones.surface_hover;
                p.s.with_clip(r, |s| s.rounded(whole, 14, wash));
            }
            p.s.group(off, r, |s| {
                let icon_y = |size: i32| r.y + (r.height as i32 - size) / 2;
                icons::draw(s, icon, r.x + 14, icon_y(20), 20, BODY);
                let x = r.x + 48;
                name.draw(s, x, text_y(15, top + 1300, body(15)), title, INK);
                for (n, line) in lines.iter().enumerate() {
                    let top = top + 1300 + body(15) + 200 + 1820 * n as i32;
                    small.draw(s, x, text_y(13, top, 1820), line, DIM);
                }
                let at = Rect::new(r.x + r.width as i32 - 30, icon_y(16), 16, 16);
                s.group(Pose::REST.turned(-90.), at, |s| {
                    icons::draw(s, "caret", at.x, at.y, 16, DIM)
                });
            });
            if state.focus {
                // Inside the box, which would cut one round the row.
                let inner = Rect::new(r.x + 6, r.y + 6, r.width - 12, r.height - 12);
                p.kit.accent_ring(p.s, inner, 6);
            }
        }
    }

    /// A closed list to choose from, `.select`, with the choice it holds.
    pub fn select(&mut self, id: Id, value: &str) {
        let r = self.block(CONTROL);
        let label = std::mem::take(&mut self.last);
        self.hit(id, r, &label);
        let mut state = self.state(id, self.busy);
        // A browser's select shows the ring only for the keyboard.
        state.hot = false;
        let off = Pose::faded(if self.busy { LISTED } else { 1. });
        if let Some(p) = &mut self.paper {
            let kit = &p.kit;
            p.s.group(off, r, |s| {
                kit.field(s, r, Well::Auth, state, false);
                let face = Face::new(15, 400);
                let room = r.width.saturating_sub(24 + 24);
                let value = crate::shell::ellipsize_face(value, face, room);
                let line = LineBox::centred(15, r.y, r.height);
                face.draw(s, r.x + 12, line, &value, INK);
                let arrow = r.x + r.width as i32 - 28;
                icons::draw(s, "caret", arrow, r.y + 14, 16, INK);
            });
        }
    }

    pub fn check(&mut self, id: Id, label: &str, checked: bool) {
        let face = Face::new(14, 400);
        let lines: Vec<&str> = face.wrap(label, self.w.saturating_sub(27)).collect();
        let high = (1960 * lines.len() as i32).max(1800);
        let r = Rect::new(self.x, px(self.y), self.w, tall(self.y, high));
        self.hit(id, r, label);
        // The web shuts every box while it waits but that of the saved codes.
        let state = self.state(id, self.busy && id != Id::Saved);
        if let Some(p) = &mut self.paper {
            p.kit.check(p.s, tick(r), checked, state);
            for (i, line) in lines.iter().enumerate() {
                let y = text_y(14, self.y + 1960 * i as i32, 1960);
                face.draw(p.s, r.x + 27, y, line, BODY);
            }
        }
        self.y += high;
    }

    /// Code cells: one value drawn a digit per cell. The name is for a
    /// screen reader.
    pub fn cells(&mut self, id: Id, label: &str, value: &str, invalid: bool) {
        let r = self.block(cells::HEIGHT);
        self.hit(id, r, label);
        let focused = self.focus == Some(id) && !self.busy;
        let off = Pose::faded(if self.busy { FADED } else { 1. });
        if let Some(p) = &mut self.paper {
            let kit = &p.kit;
            p.s.group(off, r, |s| cells::paint(s, kit, r, value, focused, invalid));
        }
    }

    /// A QR code on light paper, which a scanner needs whatever the theme,
    /// with four light modules around. It fills the paper: each edge between
    /// modules is on the nearest pixel, so some are a pixel wider. A reader
    /// has its `name`.
    pub fn qr(&mut self, qr: &stellarr_client::Qr, name: &str) {
        const SIDE: u32 = 176;
        let top = self.y;
        let mut r = self.block(SIDE as i32);
        r.x += (r.width as i32 - SIDE as i32).max(0) / 2;
        r.width = SIDE;
        if self.shared {
            self.withheld(r);
            return self.say(top, Kind::Copy, code_hidden());
        }
        self.say(top, Kind::Copy, name);
        let Some(p) = &mut self.paper else { return };
        p.s.rounded(r, 6, rgb(255, 255, 255));
        let n = qr.size();
        let across = n as i32 + 8;
        let edge = |i: usize| (2 * (i as i32 + 4) * SIDE as i32 + across) / (2 * across);
        for y in 0..n {
            let mut x = 0;
            while x < n {
                if !qr.dark(x, y) {
                    x += 1;
                    continue;
                }
                // One rectangle for each run of dark modules in a row.
                let start = x;
                while x < n && qr.dark(x, y) {
                    x += 1;
                }
                let (left, top) = (edge(start), edge(y));
                let (wide, high) = (edge(x) - left, edge(y + 1) - top);
                p.s.fill(
                    Rect::new(r.x + left, r.y + top, wide as u32, high as u32),
                    rgb(0, 0, 0),
                );
            }
        }
    }

    /// The box `r` of a secret while the screen is shared: why it is empty.
    fn withheld(&mut self, r: Rect) {
        const LINE_HEIGHT: i32 = 2015;
        let Some(p) = &mut self.paper else { return };
        p.s.rounded(r, 10, FIELD);
        p.s.border(r, 10, 1, LINE);
        let (face, room) = (Face::new(13, 400), r.width.saturating_sub(26));
        let lines: Vec<&str> = face.wrap(code_hidden(), room).collect();
        let spare = 100 * r.height as i32 - LINE_HEIGHT * lines.len() as i32;
        let mut y = 100 * r.y + spare / 2;
        for text in lines {
            let x = r.x + (r.width as i32 - face.width(text.trim_end()) as i32) / 2;
            face.draw(p.s, x, text_y(13, y, LINE_HEIGHT), text, BODY);
            y += LINE_HEIGHT;
        }
    }

    /// Lines to compare or to write down in a box, a `gap` apart.
    pub fn plate(&mut self, lines: &[&str], gap: i32) {
        self.plate_tracked(lines, gap, 0)
    }
    /// The plate of `codes` to write down, for a reader a list called `name`.
    pub fn codes(&mut self, name: &str, codes: &[&str]) {
        const GAP: i32 = 600;
        const TRACKING: u32 = 20;
        const EDGE: i32 = 1500;
        let room = plate_room(self.w);
        let lines = |code| mono::wrap_tracked(code, 13, TRACKING, room);
        let all: Vec<&str> = codes.iter().copied().flat_map(lines).collect();
        let top = self.y;
        if self.shared {
            let high = plate_height(all.len(), GAP);
            self.withheld(Rect::new(self.x, px(top), self.w, tall(top, high)));
            self.y += high;
            return self.say(top, Kind::Copy, code_hidden());
        }
        self.plate_tracked(&all, GAP, TRACKING);
        let end = self.y;
        self.say(top, Kind::List, name);
        let mut at = top + EDGE;
        for &code in codes {
            let n = lines(code).count() as i32;
            self.y = at + n * (body(13) + GAP) - GAP;
            self.say(at, Kind::Item, code);
            at = self.y + GAP;
        }
        self.y = end;
    }
    /// A plate with the letters' `tracking`.
    fn plate_tracked(&mut self, lines: &[&str], gap: i32, tracking: u32) {
        let line = body(13);
        let high = plate_height(lines.len(), gap);
        if let Some(p) = &mut self.paper {
            let r = Rect::new(self.x, px(self.y), self.w, tall(self.y, high));
            p.s.rounded(r, 10, FIELD);
            p.s.border(r, 10, 1, LINE);
            for (i, text) in lines.iter().enumerate() {
                let y = text_y(13, self.y + 1500 + i as i32 * (line + gap), line);
                mono::draw_tracked(p.s, (r.x + 17, y), text, 13, tracking, INK);
            }
        }
        self.y += high;
    }
    /// The groups of a key to type by hand, under `label`, with its Copy
    /// beside it, which works while the page waits and on a shared screen. A
    /// reader never has the key.
    pub fn key(&mut self, label: &str, groups: &[&str], id: Id, copy: &str) {
        self.label(label, None, None);
        let b = Button::new(Look::Plain, copy);
        let wide = crate::controls::Place::Auth.width(&b);
        let boxed = self.w.saturating_sub(wide + 8);
        let lines = key_lines(groups, boxed.saturating_sub(26));
        let line = body(13);
        let text = 2200 + line * lines.len() as i32;
        let high = text.max(100 * CONTROL);
        let start = self.y;
        let top = start + (high - text) / 2;
        let r = Rect::new(self.x, px(top), boxed, tall(top, text));
        self.y += high;
        if self.shared {
            self.withheld(r);
            self.say(start, Kind::Copy, &format!("{label}: {}", code_hidden()));
        } else if let Some(p) = &mut self.paper {
            p.s.rounded(r, 10, FIELD);
            p.s.border(r, 10, 1, LINE);
            for (i, text) in lines.iter().enumerate() {
                let y = text_y(13, top + 1100 + line * i as i32, line);
                mono::draw_tracked(p.s, (r.x + 13, y), text, 13, KEY, INK);
            }
        }
        let y = px(start + (high - 100 * CONTROL) / 2);
        let at = Rect::new(self.x + boxed as i32 + 8, y, wide, CONTROL as u32);
        self.button_at(id, at, &b, false);
    }

    /// The line over that row: what there is to say of a new version, and a
    /// link at its end unless that is empty.
    pub fn news(&mut self, about: &str, (id, link): (Id, &str)) {
        let face = Face::new(13, 400);
        let r = self.block(super::version::NEWS);
        let end = r.x + r.width as i32;
        // A download's numbers change all the time and are not read out.
        let kind = if link.is_empty() {
            Kind::Copy
        } else {
            Kind::Status
        };
        self.say(self.y - 100 * super::version::NEWS, kind, about);
        let (strong, line) = (Face::new(13, 500), body(13));
        let tw = strong.width(link);
        let at = Rect::new(end - tw as i32, r.y + 1, tw, 21);
        if !link.is_empty() {
            self.underlined(id, at, link, link, strong, (INK, line));
        }
        if let Some(p) = &mut self.paper {
            let room = at.x - 8 - r.x;
            let about = crate::shell::ellipsize_face(about, face, room.max(0) as u32);
            face.draw(p.s, r.x, LineBox::centred(13, r.y + 1, 21), &about, DIM);
        }
    }
    /// The row under a page: the language on the left and on the right a
    /// link, after what it is about.
    pub fn bar(&mut self, language: &str, (about, id, link): (&str, Id, &str)) {
        let face = Face::new(13, 400);
        let mut r = self.block(32);
        let end = r.x + r.width as i32;
        r.width = face.width(language) + 44;
        self.hit(Id::Language, r, language);
        let state = self.state(Id::Language, false);
        if let Some(p) = &mut self.paper {
            p.s.rounded(r, 8, if state.hot { OVER } else { PANEL });
            p.s.border(r, 8, 1, LINE);
            icons::draw(p.s, "language", r.x + 10, r.y + 8, 16, BODY);
            let y = LineBox::centred(13, r.y, r.height);
            face.draw(p.s, r.x + 34, y, language, INK);
            if state.focus {
                p.kit.accent_ring(p.s, r, 8);
            }
        }
        if link.is_empty() {
            return;
        }
        let (strong, line) = (Face::new(13, 500), body(13));
        self.say(self.y - 3200, Kind::Copy, about);
        let tw = strong.width(link);
        let at = Rect::new(end - tw as i32, r.y + 6, tw, 21);
        self.underlined(id, at, link, link, strong, (BODY, line));
        if let Some(p) = &mut self.paper {
            let room = at.x - 8 - (r.x + r.width as i32 + 12);
            let about = crate::shell::ellipsize_face(about, face, room.max(0) as u32);
            let x = at.x - 8 - face.width(&about) as i32;
            face.draw(p.s, x, LineBox::centred(13, r.y, r.height), &about, DIM);
        }
    }
}

/// The text caret. It blinks as the browser's does, from the start again
/// after each change, and rests lit after ten seconds without one, as in the
/// message field, so that a page left open draws nothing.
fn caret(s: &mut Surface, x: i32, text: Rect, typed: (&str, usize)) {
    const BLINK: Keyframes<f32> = Keyframes {
        count: Some(10),
        ..Keyframes::new(
            1000,
            Curve::Linear,
            1.,
            &[(0., 1.), (0.5, 1.), (0.5, 0.), (1., 0.)],
        )
        .every(500)
    };
    if s.play("auth caret", (text.x, typed), &BLINK) > 0. {
        s.fill(Rect::new(x, text.y, 1, text.height), INK);
    }
}

pub(super) struct Chip<'a> {
    pub tile: Tile<'a>,
    pub name: &'a str,
    /// The name stands in until one is typed.
    pub stand_in: bool,
    pub under: Under<'a>,
    pub end: Option<End<'a>>,
    /// How others will see it, with more room around.
    pub preview: bool,
}
#[derive(Clone, Copy)]
pub(super) enum End<'a> {
    Tag(&'a str),
    /// `.miniButton`.
    Mini(Id, &'a str),
}
/// The smaller text under a chip's name.
pub(super) enum Under<'a> {
    Login(&'a str),
    /// Channels, each after its icon.
    Channels(Vec<(&'a str, &'a str)>),
}
const UNDER: Face = Face::new(13, 400);
impl Under<'_> {
    /// Which channels share a line, by their places; other text is one line.
    fn lines(&self, room: u32) -> Vec<std::ops::Range<usize>> {
        let Self::Channels(items) = self else {
            return std::iter::once(0..1).collect();
        };
        let mut lines = Vec::new();
        let (mut x, mut start) = (0, 0);
        for (i, (_, name)) in items.iter().enumerate() {
            let w = 18 + UNDER.width(name);
            if i > start && x + w > room {
                lines.push(start..i);
                (x, start) = (0, i);
            }
            x += w + 12;
        }
        lines.push(start..items.len());
        lines
    }
    /// How tall one line is. A login's face stands lower on the line it
    /// shares with the 13 px text around it, which makes it a pixel taller.
    fn line(&self) -> i32 {
        match self {
            Self::Login(_) => 1790,
            Self::Channels(_) => 1690,
        }
    }
    fn paint(
        &self,
        s: &mut Surface,
        line: &std::ops::Range<usize>,
        mut x: i32,
        top: i32,
        room: u32,
    ) {
        let y = text_y(13, top, 1690);
        match self {
            Self::Login(text) => {
                // On the baseline of the text around it.
                let y = text_y(13, top + 100, 1690);
                let script = Script::Mono(13);
                script.draw(s, x, y, &script.cut(text, room), DIM)
            }
            Self::Channels(items) => {
                let end = x + room as i32;
                for (icon, name) in &items[line.clone()] {
                    icons::draw(s, icon, x, px(top + (1690 - 1400) / 2), 14, DIM);
                    let left = (end - x - 18).max(0) as u32;
                    let name = crate::shell::ellipsize_face(name, UNDER, left);
                    UNDER.draw(s, x + 18, y, &name, BODY);
                    x += 18 + UNDER.width(&name) as i32 + 12;
                }
            }
        }
    }
}

/// A person's face or a server's tile, for someone who is not signed in: the
/// instance serves pictures only to a session.
pub(super) enum Tile<'a> {
    /// The colour the server gives the account, and the initials on it. An
    /// empty outline without a name.
    Face {
        name: &'a str,
        color: Color,
        small: bool,
    },
    /// The mark the rail shows, or an empty tile without a name.
    Server { name: &'a str, large: bool },
}
impl Tile<'_> {
    fn side(&self) -> i32 {
        match self {
            Self::Face { small: true, .. } => 22,
            Self::Face { .. } => 34,
            Self::Server { large: true, .. } => 60,
            Self::Server { .. } => 48,
        }
    }
    fn paint(&self, s: &mut Surface, kit: &Kit, tones: &Tones, x: i32, y: i32) {
        let side = self.side() as u32;
        let r = Rect::new(x, y, side, side);
        let middle = |s: &mut Surface, face: Face, text: &str, ink| {
            let x = r.x + (r.width as i32 - face.width(text) as i32) / 2;
            face.draw(
                s,
                x,
                LineBox::centred(face.size(), r.y, r.height),
                text,
                ink,
            );
        };
        let icon = |s: &mut Surface, name, size: u32| {
            let inset = (side - size) as i32 / 2;
            icons::draw(s, name, x + inset, y + inset, size, DIM);
        };
        match self {
            Self::Face { name, color, small } => {
                let none = name.trim().is_empty();
                let fill = if none { Color::default() } else { *color };
                let fill = s.ease("auth face", side, fill, TINT);
                s.rounded(r, side / 2, fill);
                if none {
                    s.border(r, side / 2, 1, tones.line_strong);
                    let mut half = tones.line_strong;
                    half.a /= 2;
                    let inner = Rect::new(x + 1, y + 1, side - 2, side - 2);
                    s.border(inner, side / 2 - 1, 1, half);
                    icon(s, "user", if *small { 12 } else { 18 });
                } else {
                    let face = if *small {
                        Face::new(10, 600)
                    } else {
                        Face::new(13, 600)
                    };
                    middle(s, face, &initials(name), ON_BRAND);
                }
            }
            Self::Server { name, large } => {
                let radius = if *large { 19 } else { 15 };
                if name.trim().is_empty() {
                    s.rounded(r, radius, FIELD);
                    icon(s, "server", 20);
                } else {
                    s.rounded(r, radius, kit.soft());
                    let size = if *large { 21 } else { 16 };
                    let face = Face::new(size, 700).tracking(10);
                    middle(s, face, &initials(name), INK);
                }
            }
        }
    }
}

/// The web's `initials`: the first letters of two words, or two of one.
pub(super) fn initials(name: &str) -> String {
    let mut words = name.split_whitespace();
    let Some(first) = words.next() else {
        return "?".into();
    };
    let letters: String = match words.next() {
        Some(second) => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
        None => first.chars().take(2).collect(),
    };
    letters.to_uppercase()
}

/// A picture of an account screen, fading in on its way up into place.
pub(super) fn rise(s: &mut Surface, name: &str, r: Rect, draw: impl FnOnce(&mut Surface)) {
    const RISE: Timing = Timing::new(350, STANDARD).calm(Calm::None);
    let shown = s.ease_in("auth art", name, 0., 1f32, RISE);
    s.group(Pose::faded(shown).moved(0., 8. * (1. - shown)), r, draw);
}

/// Pictures of the account screens: the sign-in scene and welcome sticker come
/// from the static atlas so the first frame decodes nothing; the rest decode
/// from the embedded web files on first use.
pub(super) fn art(s: &mut Surface, name: &str, r: Rect) {
    match name {
        "69-late-night-chat" => icons::login_scene(s, r),
        "01-welcome" => icons::welcome(s, r),
        _ => {
            if let Some((w, h, rgba)) = stellarr_client::mascot::rgba(name) {
                s.kept_bitmap(r, Picture::fixed(w, h, rgba), false);
            }
        }
    }
}

/// A sticker with the shadow that draws its edge on a light page.
pub(crate) fn sticker(s: &mut Surface, name: &str, r: Rect, tones: &Tones) {
    let [edge, soft] = tones.sticker;
    if edge.a > 0 {
        let picture = match name {
            "01-welcome" => Some(icons::welcome_picture()),
            _ => stellarr_client::mascot::rgba(name).map(|(w, h, rgba)| Picture::fixed(w, h, rgba)),
        };
        if let Some(picture) = picture {
            s.drop_shadow(r, &picture, 3, 8., soft);
            // The browser spreads the 0.8 px asked for as far as this.
            s.drop_shadow(r, &picture, 0, 1.1, edge);
        }
    }
    art(s, name, r)
}
