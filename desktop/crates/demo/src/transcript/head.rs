//! What answers the pointer in a block's own lines: the answered message
//! over it (`.reply-ref`) and the author's name (`.who-open`), with the
//! wash of the entry under it.
use super::*;
use crate::view::label_face;
use stellarr_ui::text::{Face, LineBox};

/// `.reply-ref b`: the longest name it shows whole.
const NAME: u32 = 180;
/// 13 px on 1.6 with a pixel over and under it. The line has 2 px under it.
const TALL: u32 = 23;

/// The part of a row the pointer changes the look of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    /// The message itself, which it washes.
    Entry(usize),
    /// The author's name over a block.
    Name(usize),
    /// The answered message over a block.
    Reply(usize),
}

/// What takes the keyboard in the lines over a block, as the web's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HeadStop {
    /// The answered message, where a press goes.
    Reply,
    /// The author's face and name, which open the same card.
    Face,
    Name,
}

/// `.reply-ref`: the answered message on one line.
struct ReplyRef {
    area: Rect,
    /// Who wrote it, and how wide the name stands. The answers of the demo
    /// have none and lead nowhere.
    name: Option<(String, u32)>,
    /// How far after that the words begin, in 1/64 pixels.
    lead: i64,
    words: String,
}

fn name_face() -> Face {
    Face::new(13, 550)
}

impl ChatScene {
    /// The part of a row under the pointer.
    pub(crate) fn row_spot(&self) -> Option<Spot> {
        if self.front().private() {
            return self.private_row_spot();
        }
        if let Some(i) = self.pointed_entry() {
            return Some(Spot::Entry(i));
        }
        let (x, y) = self.page_pointer()?;
        let Some(Control::RowAt(i)) = self.focus.hovered else {
            return None;
        };
        if self.under_layer(x, y) {
            return None;
        }
        if self.author_places(i).is_some_and(|p| p[1].contains(x, y)) {
            return Some(Spot::Name(i));
        }
        self.answers_at(i, x, y).then_some(Spot::Reply(i))
    }
    /// Whether the pointer rests on something a press opens in the lines
    /// over a block.
    pub(crate) fn head_opens(&self) -> bool {
        match (self.focus.hovered, self.row_spot()) {
            (_, Some(Spot::Name(_) | Spot::Reply(_))) => true,
            (Some(Control::RowAt(i)), None) => self.author_target(i).is_some(),
            _ => false,
        }
    }
    /// Keeps what the frame shows under the pointer, so that a move within
    /// the row draws again only when that changes.
    pub(crate) fn note_spot(&self) {
        self.entries.spot.set(self.row_spot());
        self.entries.touch.set(self.touch());
    }
    fn touch(&self) -> Option<(usize, inline::Touch)> {
        let (i, touch, _) = self.words_touch(self.front().list())?;
        Some((i, touch))
    }
    /// What this frame shows under the pointer.
    pub(crate) fn shown_spot(&self) -> Option<Spot> {
        self.entries.spot.get()
    }
    pub(crate) fn spot_moved(&self) -> bool {
        self.entries.spot.get() != self.row_spot() || self.entries.touch.get() != self.touch()
    }

    /// The answered message over row `i` and the room it takes.
    fn reply_ref(&self, front: &Front, i: usize) -> Option<ReplyRef> {
        let row = front.messages.get(i).filter(|row| !row.grouped)?;
        let reply = row.reply.as_ref()?;
        let x = front.text();
        // Four pixels inside the button on either side.
        let room = (front.end - front.pad - 4 - x).max(0) as u32;
        let name = row.wire().and_then(|m| m.reply_to.as_ref()).map(|q| {
            let name = format!("@{}", q.author_name);
            let wide = name_face().width(&name).min(NAME).min(room);
            (name, wide)
        });
        let words = channel_panel::snippet(reply);
        let lead = name.as_ref().map_or(0, |(name, wide)| {
            let whole = name_face().width(name) <= *wide;
            let own = name_face().run_advance(name) as i64;
            (6 << 6) + if whole { own } else { i64::from(*wide) << 6 }
        });
        let wide = lead + Face::regular(13).run_advance(&words) as i64;
        let wide = (((wide + 32) >> 6) as u32).min(room);
        let top = front.reply_y(i) + row.head_top(front.style) as i32;
        Some(ReplyRef {
            area: match row.reply_line(front.style) {
                REPLY_LINE => Rect::new(x - 4, top, wide + 8, TALL),
                touch => Rect::new(x - 4, top, (wide + 8).max(44), touch - 2),
            },
            name,
            lead,
            words,
        })
    }
    /// Whether `(x, y)` is on the answered message over row `i`.
    pub(crate) fn answers_at(&self, i: usize, x: i32, y: i32) -> bool {
        self.reply_ref(&self.front(), i)
            .is_some_and(|r| r.name.is_some() && r.area.contains(x, y))
    }
    /// The stops over row `i` of `front`, in the order of the web's page.
    pub(crate) fn head_stops(&self, front: &Front, i: usize) -> Vec<(HeadStop, Rect)> {
        let reply = self.reply_ref(front, i).filter(|r| r.name.is_some());
        let mut stops: Vec<_> = reply
            .map(|r| (HeadStop::Reply, r.area))
            .into_iter()
            .collect();
        if let Some([face, name]) = front.author(i) {
            stops.extend([(HeadStop::Face, face), (HeadStop::Name, name)]);
        }
        stops
    }
    fn head_rect(&self, front: &Front, i: usize, stop: HeadStop) -> Option<Rect> {
        let mut stops = self.head_stops(front, i).into_iter();
        stops.find(|(s, _)| *s == stop).map(|(_, r)| r)
    }
    pub(crate) fn press_head(&mut self, i: usize, stop: HeadStop) {
        if self.head_rect(&self.channel_front(), i, stop).is_some() {
            match stop {
                HeadStop::Reply => self.open_answered(i),
                HeadStop::Face => self.open_author(i, true),
                HeadStop::Name => self.open_author(i, false),
            };
        }
    }
    /// The ring on the line, face or name the keyboard is on.
    pub(crate) fn paint_head_ring(&self, s: &mut Surface, front: &Front) {
        let held = if front.thread() {
            self.thread_keyed()
        } else {
            self.focus.focused
        };
        if let Some(Control::Head(i, stop)) = held
            && self.keyed(true)
            && let Some(r) = self.head_rect(front, i, stop)
        {
            let radius = match stop {
                HeadStop::Reply => 6,
                HeadStop::Face => r.width / 2,
                HeadStop::Name => 4,
            };
            let nudge = match stop {
                HeadStop::Reply => front.reply_nudge(s.scale(), i),
                _ => front.row_nudge(s.scale(), i),
            };
            let kit = self.kit(crate::controls::Place::Room, ROOM);
            s.nudged(nudge, |s| kit.ring(s, r, radius));
        }
    }
    /// What of the lines over row `i` of `front` is under the pointer.
    pub(crate) fn spot_over(&self, front: &Front, i: usize) -> Option<Spot> {
        if front.thread() {
            self.thread_spot(front, i)
        } else {
            self.shown_spot()
        }
    }
    /// `.reply-line` over row `i`: the elbow down to the author's face,
    /// then the answered message, lit under the pointer.
    pub(crate) fn paint_reply_line(&self, s: &mut Surface, front: &Front, i: usize) {
        let Some(reply) = self.reply_ref(front, i) else {
            return;
        };
        let hot = self.spot_over(front, i) == Some(Spot::Reply(i));
        s.nudged(front.reply_nudge(s.scale(), i), |s| {
            self.paint_reply(s, front, i, reply, hot)
        })
    }
    fn paint_reply(&self, s: &mut Surface, front: &Front, i: usize, reply: ReplyRef, hot: bool) {
        let (area, name, words) = (reply.area, reply.name, reply.words);
        let tones = &self.appearance.tones;
        let key = front.key(self.active, i);
        // `.reply-elbow`: 26 by 11 px, a 2 px line round a 6 px corner.
        let foot = area.y + area.height as i32;
        let elbow = Rect::new(area.x - 34, foot - 11, 26, 11);
        s.with_clip(elbow, |s| {
            s.border(Rect::new(elbow.x, elbow.y, 52, 30), 6, 2, tones.line_strong)
        });
        let ground = if hot {
            tones.surface_hover
        } else {
            Color::default()
        };
        let ground = s.ease("reply-ground", key, ground, FAST);
        if ground.a > 0 {
            s.rounded(area, 6, ground);
        }
        let ink = s.ease("reply-ink", key, if hot { BODY } else { DIM }, FAST);
        let end = area.x + area.width as i32 - 4;
        // A pixel of padding over its line on 1.6, or the middle of what a
        // finger gets.
        let top = match area.height {
            TALL => LineBox::below(13, 2080, area.y, 100),
            touch => LineBox::centred_in(13, 2080, area.y, touch),
        };
        if let Some((name, wide)) = name {
            let lit = if hot { LILAC } else { BODY };
            let x = area.x + 4;
            label_face(s, x, top, x + wide as i32, &name, name_face(), lit);
        }
        let pen = (i64::from(area.x + 4) << 6) + reply.lead;
        view::label_run(s, pen, top, end, &words, Face::regular(13), ink);
    }
    /// The entry's `--surface-hover`, which comes and goes with the pointer
    /// and with focus.
    pub(crate) fn paint_entry_wash(&self, s: &mut Surface, area: Rect, key: EntryKey, on: bool) {
        let ground = if on {
            self.appearance.tones.surface_hover
        } else {
            Color::default()
        };
        let ground = s.ease("msg-wash", key, ground, FAST);
        if ground.a > 0 {
            s.rounded(area, 6, ground);
        }
    }
}
