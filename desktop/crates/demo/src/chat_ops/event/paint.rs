//! How an event looks, after `EventCard.module.css`.
use super::*;
use crate::controls::{self, State};
use stellarr_ui::icons::draw as icon;

/// The leaf's weekday is 10.5 px at 700 and its day 21, set solid.
const WEEKDAY: Face = Face::new(10, 700).tracking(60);
const DAY: Face = Face::new(21, 700);

impl Card {
    /// The card itself when it is drawn at `at`.
    pub(in crate::chat_ops) fn frame(&self, at: &Place) -> Rect {
        moved(layout(self, at.w).card, at.x, at.y)
    }
}

impl ChatScene {
    /// A day on a leaf torn off a calendar: the weekday's band, `band` px
    /// tall with the line over it, and the day under it.
    pub(in crate::chat_ops) fn paint_leaf(
        &self,
        s: &mut Surface,
        r: Rect,
        band: u32,
        (weekday, day): &(String, String),
        over: bool,
    ) {
        let tones = &self.appearance.tones;
        let radius = if r.width < LEAF { 9 } else { 10 };
        s.rounded(r, radius, FIELD);
        let inside = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
        let tone = if over { tones.line_strong } else { BRAND };
        s.with_clip(Rect::new(inside.x, inside.y, inside.width, band - 1), |s| {
            s.rounded(inside, radius - 1, tone)
        });
        s.border(r, radius, 1, tones.line_subtle);
        let middle = |face: Face, text: &str| r.x + (r.width as i32 - face.width(text) as i32) / 2;
        let y = r.y + 4 + centred_in(WEEKDAY.size(), 1680, 17);
        WEEKDAY.draw(s, middle(WEEKDAY, weekday), y, weekday, ON_BRAND);
        let (face, size) = if r.width < LEAF {
            (Face::new(17, 700), 17)
        } else {
            (DAY, 21)
        };
        let rest = r.height as i32 - 1 - band as i32;
        let y = r.y + band as i32 + (rest - size as i32) / 2;
        let y = y + centred_in(face.size(), 100 * size, size);
        face.draw(s, middle(face, day), y, day, INK);
    }
    /// Draws a card at `at`.
    pub(in crate::chat_ops) fn paint_event(&self, s: &mut Surface, c: &Card, at: &Place) {
        let l = layout(c, at.w);
        let tones = &self.appearance.tones;
        let on = |r: Rect| moved(r, at.x, at.y);
        let hot = |r: Rect| at.pointer.is_some_and(|(x, y)| r.contains(x, y));
        let live = |level: u8| shell::fade(self.rail_tone(MINT), level);
        let words = |s: &mut Surface, lines: &Lines, face: Face, tall: u32, ink: Color| {
            for (n, line) in lines.text.iter().enumerate() {
                let y = at.y + line_y(lines.top + tall * n as u32, face.size(), tall);
                face.draw(s, at.x + lines.x, y, line, ink);
            }
        };

        let card = on(l.card);
        s.rounded(card, 12, PANEL);
        let edge = if l.phase == Phase::Live {
            live(102)
        } else {
            tones.line_subtle
        };
        s.border(card, 12, 1, edge);
        let over = matches!(l.phase, Phase::Ended | Phase::Cancelled);
        self.paint_leaf(s, on(l.leaf), px(l.band) as u32, &l.date, over);
        words(s, &l.name, NAME, 2080, INK);
        if let Some((r, label)) = l.pill {
            let r = on(r);
            let (fill, ink, x) = if l.phase == Phase::Live {
                (live(36), MINT, r.x + 20)
            } else {
                (OVER, BODY, r.x + 8)
            };
            s.rounded(r, 6, fill);
            if l.phase == Phase::Live {
                s.rounded(Rect::new(r.x + 8, r.y + 8, 6, 6), 3, MINT);
            }
            let y = r.y + centred_in(LABEL.size(), 1840, PILL);
            LABEL.draw(s, x, y, label, ink);
        }
        words(s, &l.when, WORDS, 2080, BODY);
        let mark = on(l.icon);
        let voice = c.event.place.channel_id.is_some();
        let name = if voice { "speaker" } else { "globe" };
        icon(s, name, mark.x, mark.y, ICON, DIM);
        let ink = if l.link.is_some() { LILAC } else { BODY };
        words(s, &l.place, WORDS, 2080, ink);
        if let Some(r) = l.link.filter(|_| at.focus == Some(Part::Link)) {
            self.rail_ring(s, on(r), 4, 2, false);
        }
        if let Some(r) = l.more.map(on) {
            if hot(r) {
                s.rounded(r, 7, tones.surface_hover);
            }
            let ink = if hot(r) { INK } else { DIM };
            icon(s, "dots", r.x + 7, r.y + 7, 16, ink);
            if at.focus == Some(Part::More) {
                self.rail_ring(s, r, 7, 2, false);
            }
        }
        words(s, &l.about, WORDS, 2025, BODY);

        if let Some(foot) = &l.foot {
            let line = Rect::new(card.x + 1, at.y + foot.line, card.width - 2, 1);
            s.fill(line, tones.line_subtle);
            let row = on(foot.faces);
            for (n, person) in c.event.faces.iter().take(SHOWN).enumerate() {
                let x = row.x + STEP * n as i32;
                let ring = Rect::new(x - 2, row.y - 2, FACE + 4, FACE + 4);
                s.rounded(ring, FACE / 2 + 2, PANEL);
                view::avatar(self, s, x, row.y, FACE, &person.id, None);
            }
            words(s, &foot.status, WORDS, 2080, BODY);
            if let Some((r, label, act)) = &foot.button {
                let r = on(*r);
                let state = State {
                    hot: hot(r),
                    down: at.down,
                    focus: at.focus == Some(Part::Act),
                    off: c.busy,
                };
                self.paint_act(s, r, label, *act, state);
            }
        }
        words(s, &l.problem, WORDS, 2000, RED);
    }
    fn paint_act(&self, s: &mut Surface, r: Rect, label: &str, act: Act, state: State) {
        let (fill, line, ink, mark) = match act {
            Act::Look(look) => {
                let kit = self.kit(controls::Place::Room, PANEL);
                return kit.button(s, r, &Button::new(look, label), state);
            }
            Act::Signed => (
                shell::fade(self.rail_tone(MINT), 41),
                Color::default(),
                self.rail_tone(MINT),
                21,
            ),
            Act::Waiting => (
                Color::default(),
                self.appearance.tones.line_strong,
                self.rail_tone(INK),
                0,
            ),
        };
        // `:disabled` is at an opacity of 0.4.
        let seen = |c: Color| shell::fade(c, if state.off { 102 } else { 255 });
        let radius = r.height / 2;
        s.rounded(r, radius, seen(fill));
        s.border(r, radius, 1, seen(line));
        let long = ACTION.width(label) as i32 + mark;
        let x = r.x + (r.width as i32 - long) / 2;
        if mark > 0 {
            icon(
                s,
                "check",
                x,
                r.y + (r.height as i32 - 15) / 2,
                15,
                seen(ink),
            );
        }
        let y = r.y + centred_in(ACTION.size(), 2160, r.height);
        ACTION.draw(s, x + mark, y, label, seen(ink));
        if state.focus && !state.off {
            self.rail_ring(s, r, radius, 2, false);
        }
    }
    /// Draws row `row`'s card inside `area`: in the channel with the pointer
    /// and the keyboard on it, in the thread under the pointer alone.
    pub(crate) fn draw_event(
        &self,
        s: &mut Surface,
        row: &Row,
        channel_index: Option<usize>,
        area: Rect,
    ) {
        let Some(card) = &row.event_card else { return };
        let at = match channel_index {
            Some(i) => self.event_place(i),
            None => self.thread_event_place(row, area),
        };
        self.paint_event(s, card, &at)
    }
    /// Where row `i` of the channel draws its card, with the keyboard on it
    /// while its focus is visible: under the files and the poll.
    pub(super) fn event_place(&self, i: usize) -> Place {
        let (front, area) = (self.front(), self.material(i));
        let row = &front.messages[i];
        let files = row.files_height(area.width, front.style);
        let above = files + row.poll_height(area.width);
        let part = |c: Option<Control>| match c {
            Some(Control::Meeting(j, part)) if i == j => Some(part),
            _ => None,
        };
        Place {
            x: area.x,
            y: area.y + above as i32,
            w: area.width,
            pointer: self.pointer.filter(|_| part(self.focus.hovered).is_some()),
            down: part(self.focus.pressed).is_some(),
            focus: part(self.focus.focused).filter(|_| self.focus_visible()),
        }
    }
    /// The parts of channel row `i`'s card, for the pointer and the keyboard.
    pub(crate) fn event_controls(&self, i: usize) -> Vec<(Control, Rect)> {
        let row = &self.front().messages[i];
        if row.event_card.is_none() {
            return vec![];
        }
        let at = self.event_place(i);
        let parts = row.event_parts((at.x, at.y), at.w).into_iter();
        parts
            .map(|(part, r)| (Control::Meeting(i, part), r))
            .collect()
    }
    /// A click or Enter on a part of channel row `i`'s card.
    pub(crate) fn event_activate(&mut self, i: usize, part: Part) {
        let at =
            (self.event_controls(i).into_iter()).find(|(c, _)| *c == Control::Meeting(i, part));
        let id = self.room().messages.get(i).and_then(Row::wire);
        if let (Some(id), Some((_, r))) = (id.map(|m| m.id.clone()), at) {
            self.event_press(Home::Channel(id), part, r)
        }
    }
}
