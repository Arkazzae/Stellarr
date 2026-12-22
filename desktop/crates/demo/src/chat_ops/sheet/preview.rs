//! The web's live preview at the top of a channel's or section's overview:
//! a slice of the rail with the row being edited, beside the room's header
//! for a channel or what the section holds. It follows the draft before it
//! is saved.
use super::frame::mix;
use super::piece::Drawn;
use super::*;
use crate::appearance::rows::{SENTENCE, Words, px, snap};
use crate::controls::State;
use crate::shell::ellipsize_face;
use stellarr_client::chat_ops::admin::Room;
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::Pose;
use stellarr_ui::text::{Face, LineBox};

/// How many of a group's channels the slice draws on each side of the one
/// it shows.
const NEIGHBOURS: usize = 2;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Line {
    /// A caption; `on` for the section being edited, `dim` for a neighbour.
    Caption(String, Shade),
    Row(bool, String, Shade),
    Empty(String),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shade {
    Plain,
    On,
    Dim,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Preview {
    pub rail: Vec<Line>,
    /// The room beside the slice: voice or text, the name and the topic.
    pub room: Option<(bool, String, String)>,
    /// What a section holds, said beside its slice.
    pub side: Option<(String, String)>,
    /// How far under the whole pixel of its box it begins, in 64ths.
    pub rest: i32,
}
/// The rail's groups in its order: channels outside sections by kind, then
/// each section with its text channels before its voice ones.
fn groups(c: &Context) -> Vec<(String, Option<String>, Vec<&Room>)> {
    let loose = |voice: bool| -> Vec<&Room> {
        c.menu
            .channels
            .iter()
            .filter(|r| r.section_id.is_none() && (r.kind == "voice") == voice)
            .collect()
    };
    let mut out = vec![
        (web!("shell.textChannels").to_owned(), None, loose(false)),
        (web!("shell.voiceChannels").to_owned(), None, loose(true)),
    ];
    for x in &c.menu.sections {
        let mut rows: Vec<&Room> = c
            .menu
            .channels
            .iter()
            .filter(|r| r.section_id.as_deref() == Some(x.id.as_str()))
            .collect();
        rows.sort_by_key(|r| r.kind == "voice");
        out.push((x.name.clone(), Some(x.id.clone()), rows));
    }
    out
}
fn voice(r: &Room) -> bool {
    r.kind == "voice"
}

impl ChatScene {
    /// The channel's row among its neighbours and its room's header, with
    /// the name and topic as typed.
    pub(super) fn channel_preview(&self, c: &Context, id: &str) -> Option<Preview> {
        let room = c.menu.channels.iter().find(|r| r.id == id)?;
        let f = &self.sheet.form;
        let name = if f.value(0).is_empty() {
            room.name.clone()
        } else {
            f.value(0).to_owned()
        };
        let groups = groups(c);
        let at = groups.iter().position(|g| g.2.iter().any(|r| r.id == id))?;
        let (caption, _, rows) = &groups[at];
        let mut rail = vec![Line::Caption(caption.clone(), Shade::Plain)];
        let i = rows.iter().position(|r| r.id == id).unwrap_or(0);
        for r in &rows[i.saturating_sub(NEIGHBOURS)..(i + NEIGHBOURS + 1).min(rows.len())] {
            rail.push(if r.id == id {
                Line::Row(voice(room), name.clone(), Shade::On)
            } else {
                Line::Row(voice(r), r.name.clone(), Shade::Plain)
            });
        }
        if let Some((caption, _, rows)) = groups[at + 1..].iter().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            rail.push(Line::Row(voice(rows[0]), rows[0].name.clone(), Shade::Dim));
        }
        let topic = if voice(room) {
            String::new()
        } else {
            f.value(1).to_owned()
        };
        Some(Preview {
            rail,
            room: Some((voice(room), name, topic)),
            side: None,
            rest: 0,
        })
    }
    /// The section's caption among its neighbours, with its channels.
    pub(super) fn section_preview(&self, c: &Context, id: &str) -> Option<Preview> {
        let groups = groups(c);
        let at = groups.iter().position(|g| g.1.as_deref() == Some(id))?;
        let f = &self.sheet.form;
        let name = if f.value(0).is_empty() {
            groups[at].0.clone()
        } else {
            f.value(0).to_owned()
        };
        let mut rail = vec![];
        if let Some((caption, _, rows)) = groups[..at].iter().rev().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            let last = rows[rows.len() - 1];
            rail.push(Line::Row(voice(last), last.name.clone(), Shade::Dim));
        }
        rail.push(Line::Caption(name, Shade::On));
        let rows = &groups[at].2;
        if rows.is_empty() {
            rail.push(Line::Empty(web!("section.emptyYet").into()));
        }
        for r in rows {
            rail.push(Line::Row(voice(r), r.name.clone(), Shade::Plain));
        }
        if let Some((caption, _, rows)) = groups[at + 1..].iter().find(|g| !g.2.is_empty()) {
            rail.push(Line::Caption(caption.clone(), Shade::Dim));
            rail.push(Line::Row(voice(rows[0]), rows[0].name.clone(), Shade::Dim));
        }
        let count = language::counted(
            rows.len() as u32,
            ["kanał", "kanały", "kanałów"],
            ["channel", "channels"],
            ["Kanal", "Kanäle"],
        );
        Some(Preview {
            rail,
            room: None,
            side: Some((count, web!("section.previewDetail").into())),
            rest: 0,
        })
    }
}

/// `.ch-place-cap` and `.ch-place-row`, what is over a later caption, and the
/// slice's padding.
const CAPTION: i32 = 26;
const ROW: i32 = 32;
const APART: i32 = 12;
const PAD: i32 = 12;
/// `.pv-head`, and under it the three lines 9 px tall in 18 px of padding.
const HEAD: i32 = 52;
const ROOM_TALL: i32 = HEAD + 2 * 18 + 3 * 9 + 2 * 12;
/// `.pv-side`: how many channels a section has over what it means.
const HOLDS: Words = Words::new(15, 600, 160, INK);

impl Preview {
    fn lines(&self) -> i32 {
        let tall = |(i, line): (usize, &Line)| match line {
            Line::Caption(..) if i > 0 => APART + CAPTION,
            Line::Caption(..) => CAPTION,
            _ => ROW,
        };
        self.rail.iter().enumerate().map(tall).sum()
    }
    fn rail_wide(&self) -> u32 {
        if self.side.is_some() { 300 } else { 236 }
    }
    /// The words of `.pv-side` in 64ths of a pixel, `w` wide.
    fn side_tall(detail: &str, w: u32) -> i32 {
        HOLDS.line() + px(6) + SENTENCE.tall(detail, w)
    }
    /// How tall it is in `w`, in 64ths of a pixel: the slice beside the
    /// room, or over it on a phone.
    pub(super) fn tall(&self, w: u32, phone: bool) -> i32 {
        let rail = px(self.lines() + 2 * PAD);
        let room = match &self.side {
            Some((_, detail)) if phone => px(32) + Self::side_tall(detail, w.saturating_sub(34)),
            Some((_, detail)) => {
                let w = w.saturating_sub(self.rail_wide() + 2 + 56);
                Self::side_tall(detail, w)
            }
            None => px(ROOM_TALL),
        };
        let inside = if phone {
            rail + px(1) + room
        } else {
            rail.max(room)
        };
        inside + px(2)
    }
    fn draw_line(&self, s: &mut Surface, r: Rect, line: &Line) {
        match line {
            // The rail's `.group-caption`: 11/600, 0.08 em apart.
            Line::Caption(text, shade) => {
                let face = Face::new(11, 600).tracking(80);
                let room = r.width.saturating_sub(12);
                let text = ellipsize_face(&text.to_uppercase(), face, room);
                let ink = if *shade == Shade::On { INK } else { DIM };
                let y = face.line_from(r.y, self.rest, r.height);
                face.draw(s, r.x + 8, y, &text, ink);
            }
            Line::Row(voice, name, shade) => {
                let on = *shade == Shade::On;
                if on {
                    s.rounded(r, 6, CARD);
                }
                // `.ch-place-mark`: 16 px, 8 before and after it.
                let face = Face::regular(13);
                let y = face.line_from(r.y, self.rest, r.height);
                if *voice {
                    icon(s, "speaker", r.x + 9, r.y + 9, 14, DIM);
                } else {
                    let x = r.x + 8 + (16 - face.width("#") as i32) / 2;
                    face.draw(s, x, y, "#", DIM);
                }
                let name = ellipsize_face(name, face, r.width.saturating_sub(40));
                face.draw(s, r.x + 32, y, &name, if on { INK } else { BODY });
            }
            Line::Empty(text) => {
                let face = Face::regular(13);
                let text = ellipsize_face(text, face, r.width.saturating_sub(16));
                let y = face.line_from(r.y, self.rest, r.height);
                face.draw(s, r.x + 8, y, &text, DIM);
            }
        }
    }
    /// The room's header with the name and the topic, and what is said there.
    fn draw_room(&self, s: &mut Surface, r: Rect, room: &(bool, String, String), c: &ChatScene) {
        let (voice, name, topic) = room;
        s.border_end(Rect::new(r.x, r.y + HEAD - 1, r.width, 1), LINE);
        let glyph = if *voice { "speaker" } else { "hash2" };
        // 18 px in the 51 over the line.
        let mark = snap(px(r.y) + self.rest + px(33) / 2);
        icon(s, glyph, r.x + 20, mark, 18, DIM);
        let (x, end) = (r.x + 50, r.x + r.width as i32 - 20);
        let face = Face::new(16, 550);
        let y = LineBox::in_head(16, 16 * 160, r.y, HEAD as u32).lowered(self.rest);
        s.with_clip(
            Rect::new(x, r.y, (end - x).max(0) as u32, HEAD as u32),
            |s| face.draw(s, x, y, name, INK),
        );
        let x = x + face.width(name) as i32 + 12;
        if !topic.is_empty() && x + 13 < end {
            s.border_start(
                Rect::new(x, r.y + 15, 1, 21),
                c.appearance.tones.line_subtle,
            );
            let face = Face::regular(13);
            let topic = ellipsize_face(topic, face, (end - x - 13) as u32);
            let y = LineBox::in_head(13, 13 * 160, r.y, HEAD as u32).lowered(self.rest);
            face.draw(s, x + 13, y, &topic, DIM);
        }
        let tones = &c.appearance.colors;
        let ink = mix(tones[3], tones[0], 50);
        for (i, part) in [62, 84, 48].into_iter().enumerate() {
            let w = r.width.saturating_sub(40) * part / 100;
            let y = r.y + HEAD + 18 + i as i32 * 21;
            s.rounded(Rect::new(r.x + 20, y, w, 9), 5, ink);
        }
    }
}
impl Drawn for Preview {
    fn draw(&self, c: &ChatScene, s: &mut Surface, r: Rect, _: State) {
        let phone = c.geometry.w < 768;
        let line = c.appearance.tones.line_subtle;
        let inner = Rect::new(r.x + 1, r.y + 1, r.width - 2, r.height - 2);
        // The slice, on the sheet's own ground, squared where the room is.
        let rail = if phone {
            Rect::new(r.x, r.y, r.width, (self.lines() + 2 * PAD + 2) as u32)
        } else {
            Rect::new(r.x, r.y, self.rail_wide() + 1, r.height)
        };
        let (right, under) = (rail.x + rail.width as i32, rail.y + rail.height as i32);
        s.rounded(r, 14, CARD);
        s.rounded(rail, 14, SHEET);
        if phone {
            s.fill(Rect::new(rail.x, under - 14, rail.width, 14), SHEET);
            s.border_start(Rect::new(rail.x, under - 1, rail.width, 1), line);
        } else {
            s.fill(Rect::new(right - 14, rail.y, 14, rail.height), SHEET);
            s.border_end(Rect::new(right - 1, rail.y, 1, rail.height), line);
        }
        let mut y = inner.y + PAD;
        let w = (right - 9 - inner.x - 8).max(0) as u32;
        for (i, line) in self.rail.iter().enumerate() {
            let (tall, dim) = match line {
                Line::Caption(_, shade) => (CAPTION, *shade == Shade::Dim),
                Line::Row(_, _, shade) => (ROW, *shade == Shade::Dim),
                Line::Empty(_) => (ROW, false),
            };
            if i > 0 && tall == CAPTION {
                y += APART;
            }
            let at = Rect::new(inner.x + 8, y, w, tall as u32);
            let pose = Pose::faded(if dim { 0.55 } else { 1. });
            s.group(pose, at, |s| self.draw_line(s, at, line));
            y += tall;
        }
        let end = r.y + r.height as i32 - 1;
        let room = if phone {
            Rect::new(inner.x, under, inner.width, (end - under).max(0) as u32)
        } else {
            let w = (inner.x + inner.width as i32 - right).max(0) as u32;
            Rect::new(right, inner.y, w, inner.height)
        };
        if let Some(shown) = &self.room {
            self.draw_room(s, room, shown, c);
        }
        if let Some((count, detail)) = &self.side {
            let pad = if phone { 16 } else { 28 };
            let (x, w) = (room.x + pad, room.width.saturating_sub(2 * pad as u32));
            let tall = Self::side_tall(detail, w);
            let y = px(room.y) + self.rest + (px(room.height as i32) - tall) / 2;
            HOLDS.face().draw(s, x, HOLDS.at(y), count, INK);
            let y = y + HOLDS.line() + px(6);
            for (y, line) in SENTENCE.lines(detail, y, w) {
                SENTENCE.face().draw(s, x, y, line, DIM);
            }
        }
        s.border(r, 14, 1, line);
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{ADMIN, full, scoped};
    use super::*;

    /// Chrome's heights, with the room under the slice on a phone.
    #[test]
    fn a_channels_preview_is_as_tall_as_in_the_browser() {
        let s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
        let p = s.channel_preview(&full(ADMIN), "c1").unwrap();
        assert_eq!(
            [p.tall(778, false), p.tall(380, true)].map(snap),
            [154, 294]
        );
    }

    /// One that begins 0.45 px higher moves the room's name and mark up a row
    /// and leaves the caption beside them where it was.
    #[test]
    fn a_preview_between_two_pixels_puts_each_part_on_its_own() {
        let s = scoped(ADMIN, |s| s.open_channel_settings("c1"));
        let first = |rest: i32| {
            let mut p = s.channel_preview(&full(ADMIN), "c1").unwrap();
            p.rest = rest;
            let mut surface = Surface::new(1280, 800);
            let at = Rect::new(20, 20, 778, 154);
            p.draw(&s, &mut surface, at, State::default());
            let pixel = |x: i32, y: i32| {
                let at = (y * 1280 + x) as usize * 4;
                &surface.pixels()[at..at + 3]
            };
            let ink = |from: i32, to: i32| {
                (24..70).find(|y| (from..to).any(|x| pixel(x, *y) != pixel(from - 2, 24)))
            };
            // The caption, the mark and the name.
            [(38, 90), (277, 295), (307, 340)].map(|(from, to)| ink(from, to).unwrap())
        };
        let [caption, mark, name] = first(0);
        assert_eq!(first(-29), [caption, mark - 1, name - 1]);
    }
}
