//! One column of the account screens after web AuthFrame and
//! AuthControls.module.css. A pass without a surface measures the page and
//! collects hit rectangles in tab order; the same pass with one paints it.
use super::*;
use crate::accessibility::live::Kind;
use stellarr_ui::text::{author_width, centred, centred_in, draw_author, in_input};

pub(super) const LINK: Color = rgb(198, 194, 240);
pub(super) const DANGER: Color = rgb(242, 85, 90);
pub(super) const FAINT: Color = rgb(128, 134, 147);
const DANGER_SOFT: Color = rgb(55, 20, 23);
const HALO: Color = rgb(31, 29, 54);
const EDGE: Color = rgb(74, 65, 161);
const HOVER: Color = rgb(136, 128, 219);
const NEUTRAL_EDGE: Color = rgb(43, 44, 49);
const STRONG: Color = rgb(75, 76, 79);
pub(super) const CONTROL: u32 = 44;

/// A text box: the shown value (masked when secret), the caret's byte index
/// in it while focused, and the parts drawn around the text.
pub(super) struct Input<'a> {
    pub id: Id,
    pub value: &'a str,
    pub caret: Option<usize>,
    pub placeholder: &'a str,
    pub invalid: bool,
    pub lead: Option<&'a str>,
    pub toggle: Option<&'a str>,
    /// The spoken name of the toggle, such as "Show password".
    pub reveal: &'a str,
}

/// Words of the page that are no control's name, as a screen reader has
/// them. What is typed, the setup key and the codes are never among them.
pub(crate) struct Said {
    /// The hits drawn before the words.
    pub after: usize,
    pub rect: Rect,
    pub words: String,
    pub kind: Kind,
}
/// Where the text of a 44 px control starts and how wide it may grow.
pub(super) fn inner(r: Rect, lead: Option<&str>, toggle: Option<&str>) -> Rect {
    let left = 14 + lead.map_or(0, |l| width(l, 15) as i32 + 4);
    let right = toggle.map_or(14, |t| width(t, 13) as i32 + 28);
    Rect::new(
        r.x + left,
        r.y + in_input(15, CONTROL),
        (r.width as i32 - left - right).max(1) as u32,
        19,
    )
}

/// How far the text scrolls left so the caret stays inside the box.
pub(super) fn shift(value: &str, caret: usize, room: u32) -> i32 {
    (caret_x(value, 15, caret.min(value.len())) as i32 + 2 - room as i32).max(0)
}

pub(super) struct Pen<'a> {
    s: Option<&'a mut Surface>,
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub hits: Vec<Hit>,
    /// Kept only for a screen reader.
    pub said: Option<Vec<Said>>,
    last: String,
    pub focus: Option<Id>,
    pub hover: Option<Id>,
    pub press: Option<Id>,
}

impl<'a> Pen<'a> {
    pub fn new(s: Option<&'a mut Surface>, x: i32, y: i32, w: u32) -> Self {
        Self {
            s,
            x,
            y,
            w,
            hits: Vec::new(),
            said: None,
            last: String::new(),
            focus: None,
            hover: None,
            press: None,
        }
    }
    fn paint(&mut self) -> Option<&mut Surface> {
        self.s.as_deref_mut()
    }
    fn hit(&mut self, id: Id, rect: Rect, label: &str) {
        self.hits.push(Hit {
            id,
            rect,
            label: label.to_owned(),
            about: String::new(),
        });
    }
    /// The words drawn from `top` down to where the pen is now.
    pub fn say(&mut self, top: i32, kind: Kind, words: &str) {
        let rect = Rect::new(self.x, top, self.w, (self.y - top).max(0) as u32);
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
    fn state(&self, id: Id) -> (bool, bool, bool) {
        let hover = self.hover == Some(id);
        (
            self.focus == Some(id),
            hover,
            hover && self.press == Some(id),
        )
    }
    fn ring(&mut self, r: Rect, radius: u32) {
        if let Some(s) = self.paint() {
            s.border(
                Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6),
                radius + 3,
                2,
                LINK,
            );
        }
    }
    pub fn space(&mut self, n: i32) {
        self.y += n;
    }

    /// The mark and the name, 32 px tall, with an optional control at the end.
    pub fn lockup(&mut self) {
        let (x, y) = (self.x, self.y);
        if let Some(s) = self.paint() {
            icons::draw(s, "brand", x, y, 32, INK);
            draw(s, x + 39, y + 5, "Stellarr", 19, INK);
        }
        self.y += 32;
    }

    pub fn picture(&mut self, name: &str, r: Rect) {
        if let Some(s) = self.paint() {
            art(s, name, r)
        }
    }

    /// A 104 px sticker with the web trims: up 6, left 10, eight off the bottom.
    pub fn sticker(&mut self, name: &str) {
        let r = Rect::new(self.x - 10, self.y - 6, 104, 104);
        self.picture(name, r);
        self.y += 90;
    }

    pub fn text(&mut self, value: &str, size: u32, color: Color, line: i32) {
        let top = self.y;
        self.lines(value, size, color, line);
        self.say(top, Kind::Copy, value);
    }
    fn lines(&mut self, value: &str, size: u32, color: Color, line: i32) {
        let lines: Vec<&str> = wrap(value, size, self.w).collect();
        let (x, y) = (self.x, self.y);
        let lead = centred_in(size, 100 * line as u32, line as u32);
        if let Some(s) = self.paint() {
            for (i, l) in lines.iter().enumerate() {
                draw(s, x, y + lead + i as i32 * line, l, size, color);
            }
        }
        self.y += line * lines.len() as i32;
    }

    pub fn heading(&mut self, value: &str) {
        let size = if self.w <= 380 { 25 } else { 28 };
        let top = self.y;
        self.lines(value, size, INK, size as i32 + 6);
        self.say(top, Kind::Heading, value);
    }

    /// The label line of a field and, at its end, a small link that Tab
    /// reaches before the box, as on the web.
    pub fn label(&mut self, label: &str, note: Option<&str>, action: Option<(Id, &str)>) {
        let (x, y, w) = (self.x, self.y, self.w);
        label.clone_into(&mut self.last);
        if let Some(s) = self.paint() {
            draw(s, x, y, label, 13, BODY);
            if let Some(note) = note {
                draw(s, x + width(label, 13) as i32 + 4, y, note, 13, FAINT);
            }
        }
        if let Some((id, text)) = action {
            let tw = width(text, 13);
            self.link(id, x + w as i32 - tw as i32, y, text, true);
        }
        self.y += 17 + 7;
    }

    pub fn input(&mut self, f: Input) -> Rect {
        let r = Rect::new(self.x, self.y, self.w, CONTROL);
        let label = std::mem::take(&mut self.last);
        self.hit(f.id, r, &label);
        let (focus, hover, _) = self.state(f.id);
        let text = inner(r, f.lead, f.toggle);
        if let Some(s) = self.paint() {
            if focus {
                s.rounded(
                    Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6),
                    13,
                    HALO,
                );
            }
            s.rounded(r, 10, FIELD);
            let (line, color) = if f.invalid {
                (2, DANGER)
            } else if focus {
                (2, BRAND)
            } else if hover {
                (1, STRONG)
            } else {
                (1, LINE)
            };
            s.border(r, 10, line, color);
            if let Some(lead) = f.lead {
                draw(s, r.x + 14, text.y, lead, 15, DIM);
            }
            let offset = f.caret.map_or(0, |c| shift(f.value, c, text.width));
            s.with_clip(text, |s| {
                if f.value.is_empty() {
                    draw(s, text.x, text.y, f.placeholder, 15, FAINT);
                }
                draw(s, text.x - offset, text.y, f.value, 15, INK);
                if let Some(c) = f.caret {
                    let at = text.x - offset + caret_x(f.value, 15, c.min(f.value.len())) as i32;
                    s.fill(Rect::new(at, text.y, 1, text.height), INK);
                }
            });
        }
        if let Some(label) = f.toggle {
            let tw = width(label, 13);
            let t = Rect::new(
                r.x + r.width as i32 - tw as i32 - 28,
                r.y + 6,
                tw + 20,
                CONTROL - 12,
            );
            self.hit(Id::Show, t, f.reveal);
            let (focus, hover, _) = self.state(Id::Show);
            if let Some(s) = self.paint() {
                if hover {
                    s.rounded(t, 7, OVER);
                }
                draw(
                    s,
                    t.x + 10,
                    t.y + centred(13, t.height),
                    label,
                    13,
                    if hover { INK } else { BODY },
                );
            }
            if focus {
                self.ring(t, 7);
            }
        }
        self.y += CONTROL as i32;
        r
    }

    pub fn hint(&mut self, value: &str, color: Color) {
        self.y += 6;
        let top = self.y;
        self.lines(value, 12, color, 17);
        let kind = if color == DANGER {
            Kind::Alert
        } else {
            Kind::Copy
        };
        self.say(top, kind, value);
    }

    /// The danger box of a form, with the warning icon before the text.
    pub fn error(&mut self, value: &str) {
        let room = self.w.saturating_sub(52);
        let lines: Vec<&str> = wrap(value, 14, room).collect();
        let r = Rect::new(self.x, self.y, self.w, 20 + 20 * lines.len() as u32);
        if let Some(s) = self.paint() {
            s.rounded(r, 10, DANGER_SOFT);
            icons::draw(s, "warning", r.x + 12, r.y + 11, 18, DANGER);
            for (i, l) in lines.iter().enumerate() {
                draw(s, r.x + 40, r.y + 11 + 20 * i as i32, l, 14, INK);
            }
        }
        self.y += r.height as i32;
        self.say(r.y, Kind::Alert, value);
    }

    /// A positive line, such as "Code sent".
    pub fn notice(&mut self, value: &str) {
        let top = self.y;
        self.lines(value, 14, MINT, 21);
        self.say(top, Kind::Status, value);
    }

    pub fn button(&mut self, id: Id, label: &str, primary: bool, icon: Option<&str>) {
        let r = Rect::new(self.x, self.y, self.w, CONTROL);
        self.button_at(id, r, label, primary, icon);
        self.y += CONTROL as i32 + 3;
    }

    /// A pending primary action: same box, no hit, label in its waiting form.
    pub fn waiting(&mut self, label: &str) {
        let r = Rect::new(self.x, self.y, self.w, CONTROL);
        if let Some(s) = self.paint() {
            s.rounded(Rect { y: r.y + 3, ..r }, 10, NEUTRAL_EDGE);
            s.rounded(r, 10, EDGE);
            let tw = author_width(label) as i32;
            let y = r.y + centred(15, r.height);
            draw_author(s, r.x + (r.width as i32 - tw) / 2, y, label, BODY);
        }
        self.y += CONTROL as i32 + 3;
        self.say(r.y, Kind::Status, label);
    }

    pub fn button_at(&mut self, id: Id, r: Rect, label: &str, primary: bool, icon: Option<&str>) {
        self.hit(id, r, label);
        let (focus, hover, active) = self.state(id);
        let y = r.y + if active { 3 } else { 0 };
        let middle = (r.height as i32 - 20) / 2;
        if let Some(s) = self.paint() {
            let edge = if primary { EDGE } else { NEUTRAL_EDGE };
            s.rounded(Rect { y: r.y + 3, ..r }, 10, edge);
            let fill = match (primary, hover, active) {
                (true, _, true) => edge,
                (true, true, _) => HOVER,
                (true, _, _) => BRAND,
                (_, true, _) => OVER,
                _ => PANEL,
            };
            let b = Rect { y, ..r };
            s.rounded(b, 10, fill);
            if !primary {
                s.border(b, 10, 1, LINE);
            }
            let tw = if primary {
                author_width(label)
            } else {
                width(label, 15)
            } as i32;
            let iw = icon.map_or(0, |_| 29);
            let left = r.x + (r.width as i32 - tw - iw) / 2;
            if let Some(icon) = icon {
                let ink = if primary { ON_BRAND } else { INK };
                icons::draw(s, icon, left, y + middle, 20, ink);
            }
            s.with_clip(b, |s| {
                let y = y + centred(15, r.height);
                if primary {
                    draw_author(s, left + iw, y, label, ON_BRAND)
                } else {
                    draw(s, left + iw, y, label, 15, INK)
                }
            });
        }
        if focus {
            self.ring(Rect { y, ..r }, 10);
        }
    }

    pub fn divider(&mut self, label: &str) {
        let (x, y, w) = (self.x, self.y, self.w as i32);
        let tw = width(label, 12) as i32;
        if let Some(s) = self.paint() {
            let side = ((w - tw) / 2 - 12).max(0) as u32;
            s.fill(Rect::new(x, y + 8, side, 1), LINE);
            s.fill(Rect::new(x + w - side as i32, y + 8, side, 1), LINE);
            draw(s, x + (w - tw) / 2, y + 1, label, 12, FAINT);
        }
        self.y += 16;
    }

    /// Two columns of secondary buttons; an odd last one spans both. Each is
    /// `(id, label, read out as, icon)`.
    pub fn alternatives(&mut self, items: &[(Id, &str, &str, &str)]) {
        let half = (self.w.saturating_sub(10)) / 2;
        for (i, &(id, label, spoken, icon)) in items.iter().enumerate() {
            let last = i + 1 == items.len() && i % 2 == 0;
            let r = Rect::new(
                self.x + if i % 2 == 1 { half as i32 + 10 } else { 0 },
                self.y,
                if last { self.w } else { half },
                CONTROL,
            );
            self.button_at(id, r, label, false, Some(icon));
            if let Some(hit) = self.hits.last_mut() {
                spoken.clone_into(&mut hit.label);
            }
            if i % 2 == 1 || last {
                self.y += CONTROL as i32 + 10;
            }
        }
        self.y -= 7;
    }

    /// An underlined link at a given place. Returns its width.
    pub fn link(&mut self, id: Id, x: i32, y: i32, label: &str, small: bool) -> u32 {
        let size = if small { 13 } else { 14 };
        let tw = width(label, size);
        let r = Rect::new(x, y, tw, size + 4);
        self.hit(id, r, label);
        let (focus, hover, _) = self.state(id);
        if let Some(s) = self.paint() {
            let color = if small && !hover { BODY } else { INK };
            draw(s, x, y, label, size, color);
            s.fill(
                Rect::new(x, y + size as i32 + 3, tw, 1),
                if hover { color } else { STRONG },
            );
        }
        if focus {
            self.ring(r, 4);
        }
        tw
    }

    /// A paragraph followed by a link on its own line, as in the web foot.
    pub fn line_link(&mut self, id: Id, label: &str) {
        let (x, y) = (self.x, self.y);
        self.link(id, x, y + 1, label, false);
        self.y += 22;
    }

    /// The rule above a page's foot.
    pub fn foot(&mut self) {
        let (x, y, w) = (self.x, self.y, self.w);
        if let Some(s) = self.paint() {
            s.fill(Rect::new(x, y, w, 1), LINE);
        }
        self.y += 18;
    }

    /// A tile with a letter or face, a name, a detail line and an end part.
    /// The detail is runs of text, each after an optional icon.
    pub fn chip(&mut self, tile: Tile, name: &str, detail: &[(&str, &str)], end: Option<End>) {
        let r = Rect::new(self.x, self.y, self.w, 52);
        let room = match end {
            Some(End::Link(_, t)) => width(t, 13) as i32 + 14,
            Some(End::Tag(t)) => width(t, 12) as i32 + 30,
            None => 0,
        };
        if let Some(s) = self.paint() {
            s.rounded(r, 12, PANEL);
            s.border(r, 12, 1, LINE);
            let face = Rect::new(r.x + 9, r.y + 9, 34, 34);
            let (letter, radius, fill, ink) = match tile {
                Tile::Letter(letter, fill, ink) => (letter, 10, fill, ink),
                Tile::Face(letter, fill) => (letter, 17, fill, ON_BRAND),
            };
            s.rounded(face, radius, fill);
            let tw = width(letter, 16) as i32;
            draw(
                s,
                face.x + (34 - tw) / 2,
                face.y + centred(16, 34),
                letter,
                16,
                ink,
            );
            let text = Rect::new(
                r.x + 53,
                r.y,
                (r.width as i32 - 63 - room).max(1) as u32,
                52,
            );
            s.with_clip(text, |s| {
                // On the baseline of the web's 14 px name.
                draw_author(s, text.x, r.y + 6, name, INK);
                let mut x = text.x;
                for &(icon, run) in detail {
                    if !icon.is_empty() {
                        icons::draw(s, icon, x, r.y + 28, 14, FAINT);
                        x += 18;
                    }
                    draw(s, x, r.y + 28, run, 13, FAINT);
                    x += width(run, 13) as i32 + 12;
                }
            });
            if let Some(End::Tag(tag)) = end {
                let tw = width(tag, 12);
                let t = Rect::new(r.x + r.width as i32 - tw as i32 - 30, r.y + 15, tw + 16, 22);
                s.rounded(t, 11, OVER);
                draw(s, t.x + 8, t.y + centred(12, 22), tag, 12, BODY);
            }
        }
        self.y += 52;
        if self.said.is_some() {
            let tag = match end {
                Some(End::Tag(tag)) => tag,
                _ => "",
            };
            let runs = detail.iter().map(|(_, run)| *run);
            let words: Vec<&str> = std::iter::once(name)
                .chain(runs)
                .chain([tag])
                .filter(|run| !run.is_empty())
                .collect();
            self.say(r.y, Kind::Copy, &words.join(", "));
        }
        if let Some(End::Link(id, label)) = end {
            let tw = width(label, 13) as i32;
            let y = r.y + centred(13, r.height);
            self.link(id, r.x + r.width as i32 - tw - 12, y, label, true);
        }
    }

    /// Where a three-step flow stands: the mark's bars lit up to the step,
    /// then "Step 2 of 3 · Server".
    pub fn steps(&mut self, lit: usize, label: &str, name: &str) {
        let (x, y) = (self.x, self.y);
        if let Some(s) = self.paint() {
            for (i, height) in [9u32, 16, 12].into_iter().enumerate() {
                let on = i < lit;
                s.rounded(
                    Rect::new(x + 8 * i as i32, y + 18 - height as i32, 5, height),
                    2,
                    if on { BRAND } else { LINE },
                );
            }
            let at = x + 31;
            draw(s, at, y + 2, label, 13, BODY);
            let after = at + width(label, 13) as i32;
            draw(s, after, y + 2, &format!(" · {name}"), 13, FAINT);
        }
        self.y += 20;
        self.say(y, Kind::Copy, &format!("{label} · {name}"));
    }

    /// The invite's heading part: the server's 60 px tile, then who asks.
    pub fn invite(&mut self, mark: &str, face: (&str, Color), from: &str) {
        let (x, y) = (self.x, self.y);
        let lines: Vec<&str> = wrap(from, 14, self.w.saturating_sub(28)).collect();
        if let Some(s) = self.paint() {
            let tile = Rect::new(x, y, 60, 60);
            s.rounded(tile, 19, SOFT);
            let tw = width(mark, 20) as i32;
            draw(s, x + (60 - tw) / 2, y + centred(20, 60), mark, 20, LILAC);
            let f = Rect::new(x, y + 72, 20, 20);
            s.rounded(f, 10, face.1);
            let fw = width(face.0, 12) as i32;
            draw(
                s,
                f.x + (20 - fw) / 2,
                f.y + centred(12, 20),
                face.0,
                12,
                ON_BRAND,
            );
            for (i, l) in lines.iter().enumerate() {
                draw(s, x + 28, y + 73 + 21 * i as i32, l, 14, BODY);
            }
        }
        self.y += 72 + 21 * lines.len().max(1) as i32;
        self.say(y, Kind::Copy, from);
    }

    /// Short facts in one wrapping line, each after its icon.
    pub fn facts(&mut self, items: &[(&str, &str)]) {
        let (mut x, mut y) = (self.x, self.y);
        for &(icon, text) in items {
            let w = 21 + width(text, 13) as i32;
            if x > self.x && x + w > self.x + self.w as i32 {
                x = self.x;
                y += 24;
            }
            if let Some(s) = self.paint() {
                icons::draw(s, icon, x, y + 1, 15, FAINT);
                draw(s, x + 21, y, text, 13, FAINT);
            }
            x += w + 16;
        }
        let top = self.y;
        self.y = y + 18;
        for (_, text) in items {
            self.say(top, Kind::Copy, text);
        }
    }

    /// A label on the left and a switch on the right, like web switchRow.
    pub fn switch(&mut self, id: Id, label: &str, on: bool) {
        let r = Rect::new(self.x, self.y, self.w, 24);
        self.hit(id, r, label);
        let (focus, hover, _) = self.state(id);
        let knob = Rect::new(r.x + r.width as i32 - 40, r.y + 2, 40, 22);
        if let Some(s) = self.paint() {
            draw(s, r.x, r.y + centred(14, r.height), label, 14, BODY);
            s.rounded(
                knob,
                11,
                if on {
                    BRAND
                } else if hover {
                    STRONG
                } else {
                    LINE
                },
            );
            let dot = Rect::new(knob.x + if on { 21 } else { 3 }, knob.y + 3, 16, 16);
            s.rounded(dot, 8, if on { ON_BRAND } else { BODY });
        }
        if focus {
            self.ring(knob, 11);
        }
        self.y += 24;
    }

    /// A value to copy in a 48 px box, with its button inside on the right.
    pub fn output(&mut self, value: &str, id: Id, label: &str, icon: &str, primary: bool) {
        let r = Rect::new(self.x, self.y, self.w, 48);
        let tw = if primary {
            author_width(label)
        } else {
            width(label, 15)
        };
        let bw = tw + 29 + 24;
        let b = Rect::new(r.x + r.width as i32 - bw as i32 - 6, r.y + 6, bw, 36);
        if let Some(s) = self.paint() {
            s.rounded(r, 10, FIELD);
            s.border(r, 10, 1, LINE);
            crate::room_header::elide(
                s,
                r.x + 14,
                r.y + centred(13, r.height),
                b.x - 8,
                value,
                13,
                INK,
            );
        }
        self.button_at(id, b, label, primary, Some(icon));
        self.y += 48;
    }

    /// A choice row: icon, name and detail, with a caret at the end.
    pub fn row(&mut self, id: Id, icon: &str, name: &str, detail: &str) {
        let lines: Vec<&str> = wrap(detail, 13, self.w.saturating_sub(84)).collect();
        let r = Rect::new(
            self.x,
            self.y,
            self.w,
            26 + 20 + 17 * lines.len().max(1) as u32,
        );
        self.hit(id, r, name);
        if let Some(hit) = self.hits.last_mut() {
            detail.clone_into(&mut hit.about);
        }
        let (focus, hover, _) = self.state(id);
        if let Some(s) = self.paint() {
            s.rounded(r, 12, if hover { OVER } else { PANEL });
            s.border(r, 12, 1, if hover { STRONG } else { LINE });
            icons::draw(s, icon, r.x + 14, r.y + 15, 20, LILAC);
            draw(s, r.x + 48, r.y + 14, name, 15, INK);
            for (i, l) in lines.iter().enumerate() {
                draw(s, r.x + 48, r.y + 35 + 17 * i as i32, l, 13, FAINT);
            }
            icons::draw(
                s,
                "caret",
                r.x + r.width as i32 - 32,
                r.y + (r.height as i32 - 18) / 2,
                18,
                DIM,
            );
        }
        if focus {
            self.ring(r, 12);
        }
        self.y += r.height as i32;
    }

    pub fn check(&mut self, id: Id, label: &str, checked: bool) {
        let lines: Vec<&str> = wrap(label, 14, self.w.saturating_sub(27)).collect();
        let r = Rect::new(self.x, self.y, self.w, 20 * lines.len() as u32);
        self.hit(id, r, label);
        let (focus, hover, _) = self.state(id);
        if let Some(s) = self.paint() {
            let b = Rect::new(r.x, r.y + 2, 17, 17);
            if checked {
                s.rounded(b, 4, BRAND);
                icons::draw(s, "check", b.x + 1, b.y + 1, 14, ON_BRAND);
            } else {
                s.rounded(b, 4, FIELD);
                s.border(b, 4, 1, if hover { STRONG } else { LINE });
            }
            for (i, l) in lines.iter().enumerate() {
                draw(s, r.x + 27, r.y + 1 + 20 * i as i32, l, 14, BODY);
            }
        }
        if focus {
            self.ring(Rect::new(r.x, r.y + 2, 17, 17), 4);
        }
        self.y += r.height as i32;
    }

    /// Three bars like the web mark, lit by score, then the verdict.
    pub fn meter(&mut self, score: u8, verdict: &str, detail: &str) {
        let (x, y, w) = (self.x, self.y, self.w);
        let text = if verdict.is_empty() {
            detail.to_owned()
        } else if detail.is_empty() {
            verdict.to_owned()
        } else {
            format!("{verdict} · {detail}")
        };
        let lines: Vec<&str> = wrap(&text, 12, w.saturating_sub(27)).collect();
        if let Some(s) = self.paint() {
            for (i, height) in [9u32, 16, 12].into_iter().enumerate() {
                let lit = (i as u8) < score;
                s.rounded(
                    Rect::new(x + 8 * i as i32, y + 17 - height as i32, 5, height),
                    2,
                    if lit { BRAND } else { LINE },
                );
            }
            for (i, l) in lines.iter().enumerate() {
                draw(s, x + 27, y + 1 + 17 * i as i32, l, 12, BODY);
            }
        }
        self.y += 17 * lines.len() as i32 + 1;
        self.say(y, Kind::Status, &text);
    }

    /// Code cells: one value drawn a digit per cell.
    pub fn cells(&mut self, id: Id, value: &str, count: usize, invalid: bool) {
        let r = Rect::new(self.x, self.y, self.w, cells::HEIGHT);
        let label = std::mem::take(&mut self.last);
        self.hit(id, r, &label);
        let (focus, _, _) = self.state(id);
        if let Some(s) = self.paint() {
            cells::paint(s, r, value, count, focus, invalid);
        }
        self.y += cells::HEIGHT as i32;
    }

    /// A QR code on light paper, which a scanner needs whatever the theme,
    /// 176 px square like the web, with at least four light modules around.
    pub fn qr(&mut self, qr: &stellarr_client::Qr) {
        const SIDE: u32 = 176;
        let r = Rect::new(
            self.x + (self.w as i32 - SIDE as i32).max(0) / 2,
            self.y,
            SIDE,
            SIDE,
        );
        if let Some(s) = self.paint() {
            s.rounded(r, 8, rgb(255, 255, 255));
            let n = qr.size();
            let module = (SIDE / (n as u32 + 8)).max(1);
            let at = (SIDE - module * n as u32) as i32 / 2;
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
                    s.fill(
                        Rect::new(
                            r.x + at + (start as u32 * module) as i32,
                            r.y + at + (y as u32 * module) as i32,
                            (x - start) as u32 * module,
                            module,
                        ),
                        rgb(0, 0, 0),
                    );
                }
            }
        }
        self.y += SIDE as i32;
    }

    /// Lines of a secret in a box, such as a key or recovery codes.
    pub fn plate(&mut self, lines: &[&str], size: u32) {
        let line = size as i32 + 8;
        let r = Rect::new(
            self.x,
            self.y,
            self.w,
            24 + (line * lines.len() as i32) as u32,
        );
        if let Some(s) = self.paint() {
            s.rounded(r, 12, PANEL);
            s.border(r, 12, 1, LINE);
            for (i, l) in lines.iter().enumerate() {
                draw(s, r.x + 16, r.y + 14 + line * i as i32, l, size, LINK);
            }
        }
        self.y += r.height as i32;
    }

    /// A row with the language button on the left and a link on the right.
    pub fn utility(&mut self, language: &str, demo: Option<&str>) {
        let r = Rect::new(self.x, self.y, width(language, 13) + 44, 32);
        self.hit(Id::Language, r, language);
        let (focus, hover, _) = self.state(Id::Language);
        if let Some(s) = self.paint() {
            s.rounded(r, 8, if hover { OVER } else { PANEL });
            s.border(r, 8, 1, if hover { STRONG } else { LINE });
            icons::draw(s, "language", r.x + 10, r.y + 8, 16, BODY);
            draw(s, r.x + 34, r.y + centred(13, r.height), language, 13, INK);
        }
        if focus {
            self.ring(r, 8);
        }
        if let Some(demo) = demo {
            let tw = width(demo, 13) as i32;
            let (x, y) = (self.x + self.w as i32 - tw, self.y + centred(13, 32));
            self.link(Id::Demo, x, y, demo, true);
        }
        self.y += 32;
    }
}

#[derive(Clone, Copy)]
pub(super) enum End<'a> {
    Link(Id, &'a str),
    Tag(&'a str),
}

#[derive(Clone, Copy)]
pub(super) enum Tile<'a> {
    Letter(&'a str, Color, Color),
    Face(&'a str, Color),
}

/// Pictures of the account screens: the sign-in scene and welcome sticker come
/// from the static atlas so the first frame decodes nothing; the rest decode
/// from the embedded web files on first use.
pub(crate) fn art(s: &mut Surface, name: &str, r: Rect) {
    match name {
        "69-late-night-chat" => icons::login_scene(s, r),
        "01-welcome" => icons::welcome(s, r),
        _ => {
            if let Some((w, h, rgba)) = stellarr_client::mascot::rgba(name) {
                s.kept_bitmap(r, stellarr_ui::paint::Picture::fixed(w, h, rgba), false);
            }
        }
    }
}
