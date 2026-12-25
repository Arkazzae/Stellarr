//! `.frm-row`: a setting's name with what it says, and its control beside
//! them or, in a narrow window, under them.
use super::frame::{Frame, Hit, Paint};
use super::panes::{Button, Control};
use super::*;
use crate::appearance::rows::{LABEL, SENTENCE, Words, px, snap};
use crate::controls::{SWITCH, State, native_height, select_height};
use stellarr_ui::text::Face;

/// The least height of `.set-area`.
pub(super) const AREA: i32 = 88;
/// `.ss-count`: how much of a text is typed, of how much it may be.
const COUNT: Words = Words::new(12, 400, 160, DIM);
/// `.ss-people-txt`: the names of who has a role.
const PEOPLE: Words = Words::new(13, 400, 160, BODY);

/// The face fields are typed in, larger on a phone and for a finger.
pub(super) fn field_face(large: bool) -> Face {
    Face::new(if large { 16 } else { 14 }, 400)
}
/// How tall a text field is, in 64ths of a pixel: its line at 1.6 in 11 px of
/// padding and the line round it.
pub(super) fn field_height(f: &Frame) -> i32 {
    px(22) + 2 * f.edge + Words::new(field_face(f.large()).size(), 400, 160, INK).line()
}
/// A box whose top and height are in 64ths of a pixel, on whole ones.
pub(super) fn boxed(x: i32, y: i32, w: u32, tall: i32) -> Rect {
    let from = snap(y);
    Rect::new(x, from, w, (snap(y + tall) - from) as u32)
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
    pub fn detail(&self) -> &str {
        &self.detail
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
/// Words whose top is in 64ths of a pixel.
struct Lines(Words, i32, String);
impl piece::Drawn for Lines {
    fn draw(&self, _: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let Self(set, top, text) = self;
        for (y, line) in set.lines(text, *top, r.width) {
            set.face().draw(s, r.x, y, line, set.color())
        }
    }
    fn said(&self) -> piece::Said {
        piece::Said {
            detail: self.2.clone(),
            ..piece::Said::default()
        }
    }
}

/// Sets `text` in `f` from `top`, in 64ths of a pixel, and says how tall it
/// came out.
pub(super) fn say(f: &mut Frame, (x, top, w): (i32, i32, u32), how: Words, text: String) -> i32 {
    let tall = how.tall(&text, w);
    let at = boxed(x, top, w, tall);
    f.paint
        .push(Paint::Own(at, Box::new(Lines(how, top, text))));
    tall
}

impl ChatScene {
    /// Lays out `.ss-foot`, a card's last row, as `place_form_row` does its
    /// own: a note with 240 px at least and buttons after it, 16 px between
    /// them. Buttons that find no room beside the note go under it together,
    /// on as many lines as they take.
    pub(super) fn place_foot(
        &self,
        f: &mut Frame,
        (x, top, w): (i32, i32, u32),
        note: String,
        buttons: Vec<Button>,
    ) -> i32 {
        const GAP: u32 = 16;
        let mut lines: Vec<Vec<(Button, u32, u32)>> = vec![vec![]];
        let sizes: Vec<_> = buttons.iter().map(|b| f.button(b)).collect();
        // Beside a note either all of them stand or none.
        let all: u32 = sizes.iter().map(|(wide, _)| GAP + wide).sum();
        let mut used = 240;
        if note.is_empty() {
            used = 0;
        } else if all > 0 && used + all > w {
            lines.push(vec![]);
            used = 0;
        }
        for (b, (wide, high)) in buttons.into_iter().zip(sizes) {
            if used + GAP + wide > w {
                lines.push(vec![]);
                used = wide;
            } else {
                used += GAP + wide;
            }
            if let Some(line) = lines.last_mut() {
                line.push((b, wide, high));
            }
        }
        let mut note = Some(note);
        let mut y = top + px(14);
        for line in lines {
            let taken: u32 = line.iter().map(|(_, wide, _)| wide + GAP).sum();
            let mut tall = px(line.iter().map(|b| b.2).max().unwrap_or(0) as i32);
            let mut end = x + w as i32 - taken as i32 + GAP as i32;
            if let Some(note) = note.take().filter(|note| !note.is_empty()) {
                let room = w.saturating_sub(taken);
                let words = SENTENCE.tall(&note, room);
                tall = tall.max(words);
                let from = y + (tall - words) / 2;
                let at = boxed(x, from, room, words);
                f.paint
                    .push(Paint::Own(at, Box::new(Lines(SENTENCE, from, note))));
            }
            for (mut b, wide, high) in line {
                let from = y + (tall - px(high as i32)) / 2;
                let r = b.at(end, from, (wide, high));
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
        let begins = top + px(16);
        let mut label = Label {
            y: begins,
            title,
            detail,
        };
        if let Control::Switch(on, act) = control {
            // Both stand in the row's middle, the control at its end.
            let (sw, sh) = SWITCH;
            let aside = if window > 760 { 28 } else { 10 };
            let room = w.saturating_sub(aside + sw);
            let words = label.tall(room);
            let tall = words.max(px(sh as i32));
            label.y += (tall - words) / 2;
            let y = begins + (tall - px(sh as i32)) / 2;
            let r = Rect::new(x + (w - sw.min(w)) as i32, snap(y), sw, sh);
            f.paint.push(Paint::Switch(r, on, act.is_some()));
            f.targets.extend(act.map(|act| (r, Hit::Act(act), true)));
            f.paint
                .push(Paint::Label(boxed(x, label.y, room, words), label));
            return tall + px(32);
        }
        if let Control::Colours(dots) = control {
            return self.place_colours(f, (x, top, w), label, dots);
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
        let (large, edge, high) = (f.large(), f.edge, field_height(f));
        let face = field_face(large);
        let area = px(self.sheet.stretch.tall().unwrap_or(AREA));
        let mut field = |tall: i32, i: usize, area: bool, hint, open: bool| {
            let r = boxed(cx, y, cw, tall);
            f.paint.push(Paint::Field(r, i, area, hint, face));
            if open {
                f.targets.push((r, Hit::Field(i), true));
            }
            tall
        };
        let tall = match control {
            Control::Input(i, hint) => field(high, i, false, hint, true),
            Control::Locked(i) => field(high, i, false, "", false),
            Control::Area(i, hint) => field(area, i, true, hint, true),
            Control::Counted(i, hint, most) => {
                let area = field(area, i, true, hint, true);
                let typed = self
                    .sheet
                    .field(i)
                    .map_or(0, |d| d.body.encode_utf16().count());
                let count = Typed(format!("{typed}/{most}"));
                let at = boxed(cx, y + area + px(6), cw, COUNT.line());
                f.paint.push(Paint::Own(at, Box::new(count)));
                area + px(6) + COUNT.line()
            }
            Control::Choice(slot, value) => {
                let h = match self.sheet.scope {
                    Scope::Channel(_) => native_height(large, edge),
                    _ => select_height(large, edge),
                };
                // `.ui-dropdown` is 320 px wide at most where there is room.
                let most = match self.sheet.scope {
                    Scope::Server if !f.full => 320,
                    _ => cw,
                };
                let r = boxed(cx, y, cw.min(most), h);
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
            Control::People(stack, names) => {
                // The names go under the faces when they do not fit in one
                // line beside them, 10 px apart either way.
                let faces = stack.width();
                let aside = if faces > 0 { faces + 10 } else { 0 };
                let under = faces > 0 && aside + PEOPLE.fit(&names) > cw;
                let (tx, room) = if under {
                    (cx, cw)
                } else {
                    (cx + aside as i32, cw - aside)
                };
                let text = PEOPLE.tall(&names, room);
                let high = px(roles::Stack::HIGH as i32);
                let (tall, face, line) = if under {
                    (high + px(10) + text, 0, high + px(10))
                } else {
                    let tall = text.max(px(40));
                    (tall, (tall - high) / 2, (tall - text) / 2)
                };
                if faces > 0 {
                    let r = boxed(cx, y + face, faces, high);
                    f.paint.push(Paint::Own(r, Box::new(stack)));
                }
                let r = boxed(tx, y + line, room, text);
                let names = Lines(PEOPLE, y + line, names);
                f.paint.push(Paint::Own(r, Box::new(names)));
                tall
            }
            Control::Switch(..) | Control::Colours(_) => 0,
        };
        let content = if beside {
            (lead + words).max(tall)
        } else {
            words + px(10) + tall
        };
        content + px(32)
    }
    /// `.ap-row`: the colours at the row's end or, on a phone, under what
    /// they are for. There they wrap when they do not fit in one line, and
    /// the wheel stays at its end.
    fn place_colours(
        &self,
        f: &mut Frame,
        (x, top, w): (i32, i32, u32),
        mut label: Label,
        dots: Vec<(Option<Act>, roles::Dot)>,
    ) -> i32 {
        const GAP: u32 = 8;
        let side = if f.touch { 36 } else { 26 };
        let swatches = dots.len().saturating_sub(1) as u32;
        let need = (swatches + 1) * (side + GAP) - GAP;
        let window = self.geometry.w;
        // The web also keeps them beside a name left with less than a word's
        // room, which then runs into them.
        let beside = window > 767 && need + 28 + 48 <= w;
        let room = if beside { w - need - 28 } else { w };
        let words = label.tall(room);
        let line = need.saturating_sub(side + GAP);
        let across = line.min(w.saturating_sub(side + GAP));
        let sizes = (0..swatches).map(|_| (side, side));
        let (mut spots, tall) = piece::flow(sizes, (0, 0, across), 0, (GAP, GAP));
        spots.push(Rect::new(
            (across + GAP) as i32,
            tall.saturating_sub(side) as i32 / 2,
            side,
            side,
        ));
        let high = px(tall as i32);
        let (left, y, content) = if beside {
            let content = words.max(high);
            label.y += (content - words) / 2;
            ((w - need) as i32, (content - high) / 2, content)
        } else {
            let gap = px(if window > 760 { 14 } else { 10 });
            (0, words + gap, words + gap + high)
        };
        let y = snap(top + px(16) + y);
        let at = boxed(x, label.y, room, words);
        f.paint.push(Paint::Label(at, label));
        for ((act, dot), spot) in dots.into_iter().zip(spots) {
            let r = Rect::new(x + left + spot.x, y + spot.y, side, side);
            f.targets.extend(act.map(|act| (r, Hit::Act(act), true)));
            f.paint.push(Paint::Own(r, Box::new(dot)));
        }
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

    /// A role's colours stand at the row's end, and under their name below the
    /// web's 768 px, where the wheel closes the lines they take.
    #[test]
    fn a_roles_colours_go_under_their_name_on_a_phone() {
        let placed = |w: u32| {
            let mut s = opened(w, 800, ADMIN, "owner", Pane::Roles);
            s.sheet_act(Act::Role("r-mod".into()));
            let f = s.sheet_frame();
            let at = |hit: Hit| f.rect(&hit).unwrap().0;
            let (name, wheel) = (at(Hit::Field(0)), at(Hit::Act(Act::OwnColor)));
            let first = at(Hit::Act(Act::Color("#6f65d1")));
            let named = f.paint.iter().find_map(|p| match p {
                Paint::Label(r, l) if l.title() == web!("srv.roles.color") => Some(*r),
                _ => None,
            });
            (name, named.unwrap(), first, wheel)
        };
        for w in [1280, 768] {
            let (name, label, first, wheel) = placed(w);
            assert_eq!(wheel.x + 26, name.x + name.width as i32, "{w}");
            assert_eq!((wheel.x - first.x, wheel.y), (306, first.y), "{w}");
            assert_eq!(label.x + label.width as i32 + 28, first.x, "{w}");
        }
        for (w, gap) in [(767, 14), (760, 10)] {
            let (_, label, first, wheel) = placed(w);
            assert_eq!((first.x, wheel.x - first.x), (label.x, 306), "{w}");
            assert_eq!(first.y - label.y - label.height as i32, gap, "{w}");
        }
        let (_, _, first, wheel) = placed(320);
        assert_eq!((wheel.x - first.x, wheel.y - first.y), (220, 17));
    }

    /// The names of who has a role stand beside their faces while they fit in
    /// one line, and else under them.
    #[test]
    fn many_names_go_under_their_faces() {
        let foot = |name: &str| {
            let mut s = opened(420, 720, ADMIN, "owner", Pane::Roles);
            let members = &mut s.sheet.context.as_mut().unwrap().members;
            members[1].user.display_name = name.into();
            s.sheet_act(Act::Role("r-mod".into()));
            s.draw(&mut Surface::new(420, 720));
            s.sheet_frame().max
        };
        // A name that has the row's 346 px, but not what a face leaves of it.
        let mut name = String::from("G");
        while PEOPLE.fit(&name) <= 346 - 32 - 10 {
            name.push('o');
        }
        // A row 40 px tall grows to a face, 10 px and a line of 20.8.
        let grown = foot(&name) - foot("Ja");
        assert!((22..=23).contains(&grown), "{grown}");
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
