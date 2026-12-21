//! The app's outline, shown while the app is read for the first time: the
//! web's AppSkeleton, block for block at its breakpoints, so nothing moves
//! when the rooms arrive. It stands still, as the web's does.
use super::*;
use crate::appearance::Tones;

/// What a part of the outline is filled with, by the web's token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fill {
    /// `--surface-overlay`: everything that stands for something to come.
    Block,
    Room,
    Side,
    Field,
    Line,
    Faint,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Part {
    rect: Rect,
    radius: u32,
    fill: Fill,
    /// The part of the window it may show in.
    clip: Rect,
}

/// The radius of a block that has none of its own.
const BLOCK: u32 = 6;
const HEAD: i32 = 52;
const SERVERS: i32 = 68;
const RAIL: i32 = 248;
/// The rail's foot: the account row under its line.
const ACCOUNT: i32 = 77;
/// The field and the room round it, the same on both sides of 768 px.
const COMPOSER: i32 = 76;

struct Plan {
    parts: Vec<Part>,
    clip: Rect,
}
impl Plan {
    fn put(&mut self, x: i32, y: i32, w: i32, h: i32, radius: u32, fill: Fill) {
        let rect = Rect::new(x, y, w.max(0) as u32, h.max(0) as u32);
        if rect.width > 0 && rect.height > 0 {
            self.parts.push(Part {
                rect,
                radius,
                fill,
                clip: self.clip,
            });
        }
    }
    fn block(&mut self, x: i32, y: i32, w: i32, h: i32) {
        self.put(x, y, w, h, BLOCK, Fill::Block)
    }
    /// A round one: a face, or a button without a box.
    fn round(&mut self, x: i32, y: i32, side: i32) {
        self.put(x, y, side, side, side as u32 / 2, Fill::Block)
    }

    fn servers(&mut self, h: i32) {
        self.put(SERVERS - 1, 0, 1, h, 0, Fill::Line);
        let tile = |plan: &mut Self, y| plan.put(11, y, 46, 46, 16, Fill::Block);
        tile(self, 12);
        self.put(20, 68, 28, 1, 0, Fill::Line);
        tile(self, 79);
        tile(self, (h - 58).max(135));
    }

    fn rail(&mut self, h: i32) {
        let x = SERVERS;
        self.put(x, 0, RAIL - 1, h, 0, Fill::Side);
        self.put(x + RAIL - 1, 0, 1, h, 0, Fill::Line);
        self.block(x + 10, 17, 104, 18);
        self.round(x + 167, 10, 32);
        self.round(x + 203, 10, 32);
        self.put(x, HEAD - 1, RAIL - 1, 1, 0, Fill::Faint);

        // On a short window the list ends at the account row; the web's
        // runs on under it.
        let foot = h - ACCOUNT;
        let all = std::mem::replace(
            &mut self.clip,
            Rect::new(x, HEAD, RAIL as u32, (foot - HEAD).max(0) as u32),
        );
        let channel = |plan: &mut Self, y, w| {
            plan.block(x + 16, y + 8, 16, 16);
            plan.block(x + 40, y + 11, w, 11);
        };
        self.block(x + 16, 69, 74, 9);
        for (i, w) in [112, 86, 62].into_iter().enumerate() {
            channel(self, 85 + 34 * i as i32, w);
        }
        self.block(x + 16, 201, 58, 9);
        for (i, w) in [112, 86].into_iter().enumerate() {
            let y = 217 + 34 * i as i32;
            channel(self, y, w);
            self.block(x + 215, y + 11, 16, 10);
        }
        for (i, w) in [84, 58].into_iter().enumerate() {
            let y = 285 + 32 * i as i32;
            self.round(x + 36, y + 3, 24);
            self.block(x + 68, y + 10, w, 10);
        }
        self.clip = all;

        self.put(x, foot, RAIL - 1, 1, 0, Fill::Faint);
        self.round(x + 16, foot + 23, 32);
        self.block(x + 54, foot + 27, 76, 11);
        self.block(x + 54, foot + 43, 54, 9);
        self.block(x + 207, foot + 23, 32, 32);
    }

    fn room(&mut self, x: i32, w: i32, h: i32, window: i32) {
        let phone = window < 768;
        let pad = if phone { 12 } else { 20 };
        let gap = if phone { 8 } else { 12 };
        self.put(x, 0, w, h, 0, Fill::Room);
        self.put(x, HEAD - 1, w, 1, 0, Fill::Line);
        let mut at = x + pad;
        if phone {
            self.round(at, 10, 32);
            at += 32 + gap;
        }
        self.block(at, 17, 18, 18);
        at += 18 + gap;
        // The people's button goes once the column of people is there.
        let tools = if window < 1024 { 3 } else { 2 };
        let tools = 32 * tools + 4 * (tools - 1);
        let topic = if phone {
            0
        } else {
            280.min((w - 2 * pad) * 3 / 10)
        };
        let left = x + w - pad - tools - gap - at - if phone { 0 } else { topic + gap };
        let name = left.clamp(40, 112);
        self.block(at, 19, name, 14);
        self.block(at + name + gap, 20, topic, 11);
        for i in 0..(tools + 4) / 36 {
            self.round(x + w - pad - tools + 36 * i, 10, 32);
        }

        let foot = h - COMPOSER;
        let pad = if phone { 16 } else { 20 };
        let all = std::mem::replace(
            &mut self.clip,
            Rect::new(x, HEAD, w as u32, (foot - HEAD).max(0) as u32),
        );
        self.messages(x + pad, w - 2 * pad, foot, phone, h <= 650);
        self.clip = all;

        let tall = if phone { 60 } else { 54 };
        let y = foot + 4;
        self.put(x + pad, y, w - 2 * pad, tall, 16, Fill::Faint);
        self.put(
            x + pad + 1,
            y + 1,
            w - 2 * pad - 2,
            tall - 2,
            15,
            Fill::Field,
        );
        let end = x + w - pad - 11;
        let mut at = x + pad + 17;
        if !phone {
            self.round(at, y + 12, 30);
            at += 38;
        }
        self.block(at, y + (tall - 12) / 2, 280.min((w - 2 * pad - 28) / 2), 12);
        if phone {
            self.round(end - 44, y + 8, 44);
        } else {
            self.round(end - 76, y + 10, 34);
            self.round(end - 34, y + 10, 34);
        }
    }

    /// The day and its messages, which stand on the field, or begin under
    /// the head where they do not fit. A low window has two fewer.
    fn messages(&mut self, x: i32, w: i32, foot: i32, phone: bool, low: bool) {
        // The share of the column a line takes, at most so wide, and whether
        // a second line follows.
        let rows = [
            (88, 620, false),
            (72, 480, true),
            (48, 310, false),
            (88, 620, false),
            (72, 480, true),
        ];
        let rows = if low { &rows[2..] } else { &rows[..] };
        let tall: i32 = rows.iter().map(|r| if r.2 { 67 } else { 60 }).sum();
        let head = HEAD + if phone { 16 } else { 24 };
        let mut y = (foot - 8 - 39 - tall).max(head);
        let side = (w - 42 - 24) / 2;
        self.put(x, y + 22, side, 1, 0, Fill::Faint);
        self.block(x + side + 12, y + 18, 42, 9);
        self.put(x + w - side, y + 22, side, 1, 0, Fill::Faint);
        y += 39;
        let (text, room) = (x + 52, w - 52);
        for &(share, most, wraps) in rows {
            self.round(x, y + 11, 40);
            self.block(text, y + 10, 86, 12);
            self.block(text + 94, y + 12, 38, 9);
            self.block(text, y + 29, most.min(room * share / 100), 11);
            if wraps {
                self.block(text, y + 47, 390.min(room * 58 / 100), 11);
            }
            y += if wraps { 67 } else { 60 };
        }
    }

    fn people(&mut self, x: i32, h: i32, names: bool) {
        let w = if names { 264 } else { 60 };
        self.put(x, 0, w, h, 0, Fill::Side);
        self.put(x, 0, 1, h, 0, Fill::Line);
        if !names {
            self.block(x + 15, 12, 32, 32);
            for i in 1..=4 {
                self.round(x + 15, 12 + 44 * i, 32);
            }
            return;
        }
        self.block(x + 17, 17, 18, 18);
        self.block(x + 45, 18, 62, 15);
        self.block(x + 224, 10, 32, 32);
        self.put(x + 1, HEAD - 1, w - 1, 1, 0, Fill::Faint);
        for (y, label, names) in [(69, 74, [102, 126]), (189, 58, [74, 102])] {
            self.block(x + 21, y, label, 9);
            for (i, name) in names.into_iter().enumerate() {
                let y = y + 16 + 44 * i as i32;
                self.round(x + 21, y + 6, 32);
                self.block(x + 65, y + 17, name, 11);
            }
        }
    }
}

fn plan(w: u32, h: u32) -> Vec<Part> {
    let (width, height) = (w as i32, h as i32);
    let mut plan = Plan {
        parts: Vec::new(),
        clip: Rect::new(0, 0, w, h),
    };
    let left = if width < 768 { 0 } else { SERVERS + RAIL };
    let right = match width {
        ..1024 => 0,
        1024..1440 => 60,
        _ => 264,
    };
    if left > 0 {
        plan.servers(height);
        plan.rail(height);
    }
    plan.room(left, width - left - right, height, width);
    if right > 0 {
        plan.people(width - right, height, right == 264);
    }
    plan.parts
}

/// Paints the outline over the whole window.
pub(crate) fn draw(s: &mut Surface, w: u32, h: u32, tones: &Tones) {
    s.fill(Rect::new(0, 0, w, h), CANVAS);
    for part in plan(w, h) {
        let color = match part.fill {
            Fill::Block => OVER,
            Fill::Room => ROOM,
            Fill::Side => PANEL,
            Fill::Field => FIELD,
            Fill::Line => LINE,
            Fill::Faint => tones.line_subtle,
        };
        s.with_clip(part.clip, |s| {
            if part.radius == 0 {
                s.fill(part.rect, color)
            } else {
                s.rounded(part.rect, part.radius, color)
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn right(r: Rect) -> i32 {
        r.x + r.width as i32
    }
    fn bottom(r: Rect) -> i32 {
        r.y + r.height as i32
    }
    /// What shows of each block, without the surfaces and lines behind.
    fn blocks(w: u32, h: u32) -> Vec<Rect> {
        plan(w, h)
            .into_iter()
            .filter(|p| p.fill == Fill::Block)
            .filter_map(|p| p.rect.intersection(p.clip))
            .collect()
    }

    #[test]
    fn blocks_never_meet_or_leave_the_window() {
        for w in [
            320, 360, 420, 560, 767, 768, 920, 1023, 1024, 1280, 1439, 1440, 1920,
        ] {
            for h in [300, 520, 650, 651, 720, 1080] {
                let all = blocks(w, h);
                for (i, a) in all.iter().enumerate() {
                    assert!(
                        a.x >= 0 && a.y >= 0 && right(*a) <= w as i32 && bottom(*a) <= h as i32,
                        "{a:?} at {w}x{h}"
                    );
                    for b in &all[i + 1..] {
                        assert!(a.intersection(*b).is_none(), "{a:?} {b:?} at {w}x{h}");
                    }
                }
            }
        }
    }

    #[test]
    fn rails_stand_where_the_apps_own_will() {
        // The width of each surface, from the left: no rails on a phone, the
        // people's column from 1024 px and with names from 1440.
        let sides = |w| {
            plan(w, 720)
                .into_iter()
                .filter(|p| matches!(p.fill, Fill::Room | Fill::Side) && p.rect.height == 720)
                .map(|p| (p.rect.x, p.rect.width))
                .collect::<Vec<_>>()
        };
        assert_eq!(sides(767), [(0, 767)]);
        assert_eq!(sides(768), [(68, 247), (316, 452)]);
        assert_eq!(sides(1024), [(68, 247), (316, 648), (964, 60)]);
        assert_eq!(sides(1440), [(68, 247), (316, 860), (1176, 264)]);
    }

    #[test]
    fn messages_stand_on_the_field_and_a_low_window_has_fewer() {
        let faces = |h| {
            blocks(1280, h)
                .into_iter()
                .filter(|r| (r.width, r.x) == (40, 336))
                .collect::<Vec<_>>()
        };
        assert_eq!(faces(720).len(), 5);
        let low = faces(520);
        assert_eq!(low.len(), 3);
        // The last message ends 8 px over the field's own margin.
        assert_eq!(low[2].y + 56, 520 - COMPOSER - 8);
    }
}
