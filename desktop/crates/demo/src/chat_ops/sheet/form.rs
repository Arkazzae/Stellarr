//! `.frm-row`: a setting's name with what it says, and its control beside
//! them or, in a narrow window, under them.
use super::frame::{Frame, Hit, Paint, row_of, sized};
use super::panes::{Button, Control};
use super::*;
use crate::appearance::rows::{LABEL, SENTENCE, Words, px, snap};
use crate::controls::{SWITCH, State, select_height};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::text::{Face, in_input};

/// `.ss-count`: how much of a text is typed, of how much it may be.
const COUNT: Words = Words::new(12, 400, 160, DIM);

/// The face fields are typed in, larger on a phone.
pub(super) fn field_face(window: u32) -> Face {
    Face::new(if window < 768 { 16 } else { 14 }, 400)
}
/// How tall a text field is, in 64ths of a pixel: its line at 1.6 in 11 px of
/// padding and the line round it.
pub(super) fn field_height(window: u32) -> i32 {
    px(24) + Words::new(field_face(window).size(), 400, 160, INK).line()
}

/// What a channel's `<select>` holds, in a field: the browser puts it 4 px
/// further in and draws its own arrow.
pub(super) fn paint_native(s: &mut Surface, r: Rect, value: &str, face: Face) {
    let (x, arrow) = (r.x + 19, r.x + r.width as i32 - 18);
    let value = crate::shell::ellipsize_face(value, face, (arrow - x).max(0) as u32);
    face.draw(s, x, r.y + in_input(face.size(), r.height), &value, INK);
    icon(s, "caret", arrow, r.y + (r.height as i32 - 16) / 2, 16, INK);
}

/// The words of a row, from its top in 64ths of a pixel down.
pub(super) struct Label {
    y: i32,
    title: String,
    detail: String,
}
impl Label {
    fn tall(&self, w: u32) -> i32 {
        let detail = if self.detail.is_empty() {
            0
        } else {
            px(4) + SENTENCE.tall(&self.detail, w)
        };
        LABEL.tall(&self.title, w) + detail
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn paint(&self, s: &mut Surface, r: Rect) {
        for (y, line) in LABEL.lines(&self.title, self.y, r.width) {
            LABEL.face().draw(s, r.x, y, line, INK)
        }
        if self.detail.is_empty() {
            return;
        }
        let y = self.y + LABEL.tall(&self.title, r.width) + px(4);
        for (y, line) in SENTENCE.lines(&self.detail, y, r.width) {
            SENTENCE.face().draw(s, r.x, y, line, DIM)
        }
    }
}
/// How much is typed, at the right end of its line.
struct Typed(String);
impl piece::Drawn for Typed {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let face = COUNT.face().tabular();
        let x = r.x + r.width as i32 - face.width(&self.0) as i32;
        face.draw(s, x, COUNT.at(px(r.y)), &self.0, DIM)
    }
}
/// `.ss-foot-note`, whose top is `0` in 64ths of a pixel.
struct Note(i32, String);
impl piece::Drawn for Note {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        for (y, line) in SENTENCE.lines(&self.1, self.0, r.width) {
            SENTENCE.face().draw(s, r.x, y, line, DIM)
        }
    }
}

impl ChatScene {
    /// Lays out `.ss-foot`, a card's last row, as `place_form_row` does its
    /// own: a note with 240 px at least and buttons after it, 16 px between
    /// them and on as many lines as that takes. A foot without a note keeps
    /// the room of one.
    pub(super) fn place_foot(
        &self,
        f: &mut Frame,
        (x, top, w): (i32, i32, u32),
        note: String,
        buttons: Vec<Button>,
    ) -> i32 {
        const GAP: u32 = 16;
        let place = self.place();
        let mut lines: Vec<Vec<(Button, u32)>> = vec![vec![]];
        let mut used = 240;
        for b in buttons {
            let wide = sized(&b, place);
            if used + GAP + wide > w {
                lines.push(vec![]);
                used = wide;
            } else {
                used += GAP + wide;
            }
            if let Some(line) = lines.last_mut() {
                line.push((b, wide));
            }
        }
        let mut note = Some(note);
        let mut y = top + px(14);
        for line in lines {
            let taken: u32 = line.iter().map(|(_, wide)| wide + GAP).sum();
            let high = |b: &Button| px(place.height(&b.control()) as i32);
            let mut tall = line.iter().map(|(b, _)| high(b)).max().unwrap_or(0);
            let mut end = x + w as i32 - taken as i32 + GAP as i32;
            if let Some(note) = note.take().filter(|note| !note.is_empty()) {
                let room = w.saturating_sub(taken);
                let words = SENTENCE.tall(&note, room);
                tall = tall.max(words);
                let from = y + (tall - words) / 2;
                let at = Rect::new(
                    x,
                    snap(from),
                    room,
                    (snap(from + words) - snap(from)) as u32,
                );
                f.paint.push(Paint::Own(at, Box::new(Note(from, note))));
            }
            for (b, wide) in line {
                let from = snap(y + (tall - high(&b)) / 2);
                let r = Rect::new(end, from, wide, place.height(&b.control()));
                end += (wide + GAP) as i32;
                f.targets.push((r, Hit::Act(b.act.clone()), true));
                f.paint.push(Paint::Button(r, b));
            }
            y += tall + px(GAP as i32);
        }
        y - px(GAP as i32) + px(14) - top
    }
    /// Lays out a row `w` wide whose top is `top`, in 64ths of a pixel, and
    /// says how tall it came out.
    pub(super) fn place_form_row(
        &self,
        f: &mut Frame,
        (x, top, w): (i32, i32, u32),
        (title, detail): (String, String),
        control: Control,
    ) -> i32 {
        let window = self.geometry.w;
        let boxed = |x: i32, y: i32, w: u32, tall: i32| {
            let from = snap(y);
            Rect::new(x, from, w, (snap(y + tall) - from) as u32)
        };
        let begins = top + px(16);
        let mut label = Label {
            y: begins,
            title,
            detail,
        };
        if let Control::Switch(..) | Control::Radio(..) = control {
            // Both stand in the row's middle, the control at its end.
            let (sw, sh) = match control {
                Control::Switch(..) => SWITCH,
                _ => (22, 22),
            };
            let room = w.saturating_sub(28 + sw);
            let words = label.tall(room);
            let tall = words.max(px(sh as i32));
            label.y += (tall - words) / 2;
            let y = begins + (tall - px(sh as i32)) / 2;
            let r = Rect::new(x + (w - sw.min(w)) as i32, snap(y), sw, sh);
            let act = match control {
                Control::Switch(on, act) => {
                    f.paint.push(Paint::Switch(r, on, act.is_some()));
                    act
                }
                Control::Radio(on, act) => {
                    f.paint.push(Paint::Radio(r, on));
                    Some(act)
                }
                _ => None,
            };
            f.targets.extend(act.map(|act| (r, Hit::Act(act), true)));
            f.paint
                .push(Paint::Label(boxed(x, label.y, room, words), label));
            return tall + px(32);
        }
        // 4 to 5, with 28 px between them; one under the other to 760 px.
        let beside = window > 760;
        let column = px(w as i32 - 28) * 4 / 9;
        let (room, cx) = if beside {
            (column as u32 / 64, snap(px(x + 28) + column))
        } else {
            (w, x)
        };
        let cw = (x + w as i32 - cx).max(0) as u32;
        let words = label.tall(room);
        let (lead, y) = if beside {
            (px(9), begins)
        } else {
            (0, begins + words + px(10))
        };
        label.y += lead;
        f.paint
            .push(Paint::Label(boxed(x, label.y, room, words), label));
        let faces = Some((field_face(window), field_face(window)));
        let mut field = |tall: i32, i: usize, area: bool, hint, open: bool| {
            let r = boxed(cx, y, cw, tall);
            f.paint.push(Paint::Field(r, i, area, hint, faces));
            if open {
                f.targets.push((r, Hit::Field(i), true));
            }
            tall
        };
        let tall = match control {
            Control::Input(i, hint) => field(field_height(window), i, false, hint, true),
            Control::Locked(i) => field(field_height(window), i, false, "", false),
            Control::Area(i, hint) => field(px(88), i, true, hint, true),
            Control::Counted(i, hint, most) => {
                let area = field(px(88), i, true, hint, true);
                let typed = self
                    .sheet
                    .field(i)
                    .map_or(0, |d| d.body.encode_utf16().count());
                let count = Typed(format!("{typed}/{most}"));
                let at = boxed(cx, y + area + px(6), cw, COUNT.line());
                f.paint.push(Paint::Own(at, Box::new(count)));
                area + px(6) + COUNT.line()
            }
            Control::Buttons(buttons) => {
                let (rects, h) = row_of(&buttons, cx + cw as i32, cx, snap(y), self.place());
                for (r, b) in rects.into_iter().zip(buttons) {
                    f.targets.push((r, Hit::Act(b.act.clone()), true));
                    f.paint.push(Paint::Button(r, b));
                }
                px(h as i32)
            }
            Control::Choice(slot, value) => {
                let h = px(match self.sheet.scope {
                    Scope::Channel(_) => 44,
                    _ => select_height(window) as i32,
                });
                let r = boxed(cx, y, cw, h);
                f.paint.push(Paint::Choice(r, value));
                f.targets.push((r, Hit::Act(Act::Pick(slot)), true));
                h
            }
            Control::Picture(act) => {
                let r = boxed(cx, y, 44, px(44));
                f.paint
                    .push(Paint::Own(r, Box::new(overview::Icon(self.icon_said()))));
                f.targets.push((r, Hit::Act(act), true));
                px(44)
            }
            Control::Switch(..) | Control::Radio(..) => 0,
        };
        let content = if beside {
            (lead + words).max(tall)
        } else {
            words + px(10) + tall
        };
        content + px(32)
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ADMIN, opened, scoped};
    use super::*;

    /// Chrome's places for the server's name, picture and description.
    #[test]
    fn rows_stand_as_in_the_browser() {
        let s = opened(1280, 800, ADMIN, "owner", Pane::Overview);
        let f = s.sheet_frame();
        let at = |hit: Hit| f.rect(&hit).unwrap().0;
        let name = at(Hit::Field(0));
        // 4 to 5 of the 736 px in the group, 28 px apart.
        assert_eq!((name.x, name.width, name.height), (737, 393, 46));
        let icon = at(Hit::Act(Act::PickIcon));
        let about = at(Hit::Field(1));
        assert_eq!((icon.y - name.y, about.y - name.y), (87, 193));
        assert_eq!((about.height, about.x), (88, 737));
        // One under the other, and in larger letters, on a phone.
        let s = opened(420, 720, ADMIN, "owner", Pane::Overview);
        let f = s.sheet_frame();
        let name = f.rect(&Hit::Field(0)).unwrap().0;
        assert_eq!((name.x, name.width, name.height), (33, 346, 50));
        let label = f.paint.iter().find_map(|p| match p {
            Paint::Label(r, l) if l.title() == web!("srv.name") => Some(*r),
            _ => None,
        });
        let label = label.unwrap();
        assert_eq!(name.y - label.y - label.height as i32, 10);
    }

    /// The same for a channel, whose lists the browser draws.
    #[test]
    fn a_channels_lists_stand_as_in_the_browser() {
        let s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
        let f = s.sheet_frame();
        let at = |hit: Hit| f.rect(&hit).unwrap().0;
        let (name, topic) = (at(Hit::Field(0)), at(Hit::Field(1)));
        let (slow, hide) = (at(Hit::Act(Act::Pick(0))), at(Hit::Act(Act::Pick(2))));
        assert_eq!((name.y, topic.y, slow.y, hide.y), (347, 434, 555, 661));
        assert_eq!((slow.x, slow.width, slow.height), (737, 393, 44));
    }
}
