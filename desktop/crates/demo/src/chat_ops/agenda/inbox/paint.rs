//! How the inbox looks: `notifications.css` on the web's anchored card.
use super::*;
use crate::shell::{fade, mix};
use stellarr_ui::icons::draw as icon;
use stellarr_ui::motion::{Calm, FAST, Keyframes, Pose, STANDARD, Timing};
use stellarr_ui::text::{LineBox, baseline};

/// How a pill sinks onto its edge.
const SINK: Timing = Timing::new(100, STANDARD);

/// `notificationPulse`: a grey line breathing, or `rest` where nothing moves.
const fn pulse(rest: f32) -> Keyframes<f32> {
    Keyframes::new(1150, STANDARD, rest, &[(0., 0.38), (1., 0.9)])
        .forever()
        .alternate()
        .every(33)
        .calm(Calm::None)
}
/// `brightness(1.08)`.
fn brighter(c: Color) -> Color {
    let up = |v: u8| (u32::from(v) * 108 / 100).min(255) as u8;
    Color::rgba(up(c.r), up(c.g), up(c.b), c.a)
}
/// A button of words alone, `pen` 64ths of a pixel in: a line 2 px under them
/// while the pointer is on it.
fn link(s: &mut Surface, pen: i32, y: LineBox, words: &str, hot: bool, ink: Color) {
    LINK.draw_run(s, pen.into(), y, words, ink);
    if hot {
        let under = y.top(12, s.scale()) + baseline(12) + 2;
        let (x, wide) = between(pen, pen + run(LINK, words));
        s.fill(Rect::new(x, under, wide, 1), ink);
    }
}
/// An icon in the middle of its button, half a pixel down and right where
/// the browser puts it.
fn middle(s: &mut Surface, r: Rect, name: &str, size: u32, ink: Color) {
    let at = |from: i32, long: u32| from + (long as i32 - size as i32 + 1) / 2;
    icon(s, name, at(r.x, r.width), at(r.y, r.height), size, ink);
}

impl ChatScene {
    pub(in crate::chat_ops) fn draw_inbox(&self, s: &mut Surface) -> bool {
        let (Some(l), Some(inbox)) = (self.inbox_layout(), self.inbox_ref()) else {
            return false;
        };
        let pose = s.play("inbox.in", (), &crate::dialog::VIEW_IN);
        s.group(pose, l.frame, |s| self.paint_inbox(s, inbox, &l));
        self.paint_frame_title(s, self.inbox_title());
        true
    }
    fn paint_inbox(&self, s: &mut Surface, inbox: &Inbox, l: &Layout) {
        let f = l.frame;
        s.shadow(f, 14, 8, 24, self.appearance.tones.elev_drawer);
        s.rounded(f, 14, PANEL);
        let hot = self.pointer.and_then(|(x, y)| l.hit(x, y));
        self.paint_inbox_head(s, inbox, l, hot);
        if inbox.scheduled {
            self.paint_inbox_tabs(s, inbox, l, hot);
            if let Some(q) = self.queue_layout() {
                self.paint_queue(s, &q);
            }
            return;
        }
        s.with_clip(l.list, |s| {
            self.paint_inbox_tabs(s, inbox, l, hot);
            self.paint_inbox_refusal(s, l, hot);
            for row in &l.rows {
                self.paint_inbox_notice(s, inbox, l, row, hot);
            }
            self.paint_inbox_rest(s, inbox, l, hot);
        });
        if let Some(bar) = &l.bar {
            let near = self
                .pointer
                .is_some_and(|(x, y)| bar.thumb().contains(x, y));
            let ink = if near || inbox.held.is_some() {
                self.appearance.tones.line_strong
            } else {
                LINE
            };
            s.fill(bar.mark(), ink);
        }
    }
    /// The page's outline round a control the keyboard is on. Over the
    /// scheduled tab the list holds the focus, the head's too.
    fn inbox_ring(&self, s: &mut Surface, inbox: &Inbox, spot: Spot, r: Rect, radius: u32) {
        let listed = self.queue().and_then(|q| q.focus);
        let on = match (inbox.scheduled, spot) {
            (false, _) => inbox.focus == Some(spot),
            (true, Spot::Close) => listed == Some(queue::Spot::Close),
            (true, Spot::Tab(on)) => listed == Some(queue::Spot::Tab(on)),
            _ => false,
        };
        if self.keyed(on) {
            self.rail_ring(s, r, radius, 2, false);
        }
    }
    fn paint_inbox_head(&self, s: &mut Surface, inbox: &Inbox, l: &Layout, hot: Option<Spot>) {
        let f = l.frame;
        let title = web!("notifications.title");
        let face = Face::new(15, 650);
        let y = LineBox::in_head(15, 1875, f.y, l.head);
        face.draw_run(s, l.pen(15).into(), y, title, INK);
        let after = l.pen(15) + run(face, title) + px(7);
        let mut end = f.x + l.wide as i32;
        for &(spot, r) in &l.spots {
            match spot {
                Spot::Close => {
                    let lit = hot == Some(spot);
                    if lit {
                        s.rounded(r, 6, OVER);
                    }
                    middle(s, r, "x", 16, if lit { INK } else { DIM });
                    self.inbox_ring(s, inbox, spot, r, 6);
                }
                Spot::MarkAll => {
                    if r.width == TICK {
                        middle(s, r, "tick", 16, LILAC);
                    } else {
                        let y = LineBox::centred_in(12, 1560, r.y, r.height);
                        let words = web!("notifications.markAllRead");
                        // It ends 4 px before the cross.
                        let cross = l.rect(Spot::Close).map_or(0, |r| r.x - f.x);
                        let pen = l.pen(cross - 4) - run(LINK, words);
                        link(s, pen, y, words, hot == Some(spot), LILAC);
                    }
                    self.inbox_ring(s, inbox, spot, r, 0);
                }
                _ => continue,
            }
            end = end.min(r.x);
        }
        if inbox.unread == 0 {
            let y = LineBox::in_head(12, 1620, f.y, l.head);
            let words = web!("notifications.allRead");
            let face = Face::regular(12);
            crate::view::label_run(s, after.into(), y, end - 12, words, face, DIM);
        } else {
            // `.ch-unread`, as beside a channel's name.
            let count = badge(inbox.unread);
            let face = Face::new(11, 600).tabular();
            let wide = run(face, &count);
            let whole = wide.max(px(8)) + px(10);
            let (x, across) = between(after, after + whole);
            let r = Rect::new(x, f.y + (l.head as i32 - 19) / 2, across, 18);
            s.rounded(r, 9, BRAND);
            let (pen, y) = (after + (whole - wide) / 2, LineBox::centred(11, r.y, 18));
            face.draw_run(s, pen.into(), y, &count, ON_BRAND);
        }
        let line = Rect::new(f.x, f.y + l.head as i32 - 1, l.wide, 1);
        s.border_start(line, self.appearance.tones.line_subtle);
    }
    fn paint_inbox_tabs(&self, s: &mut Surface, inbox: &Inbox, l: &Layout, hot: Option<Spot>) {
        let pens = tab_pens(l.pen(0));
        for &(spot, r) in &l.spots {
            let Spot::Tab(on) = spot else { continue };
            let chosen = on == inbox.scheduled;
            if chosen {
                s.rounded(r, 6, OVER);
            }
            let label = tab_name(on);
            let ink = if chosen || hot == Some(spot) {
                INK
            } else {
                BODY
            };
            let y = LineBox::centred(13, r.y, r.height);
            let pen = pens[usize::from(on)];
            TAB.draw_run(s, pen.into(), y, label, ink);
            if let Some(count) = inbox.waiting_messages().filter(|_| on) {
                let pen = pen + run(TAB, label) + px(6);
                let digits = TAB.tabular();
                digits.draw_run(s, pen.into(), y, &count.to_string(), DIM);
            }
            self.inbox_ring(s, inbox, spot, r, 6);
            if on {
                let y = r.y + 36;
                let line = Rect::new(l.frame.x, y, l.wide, 1);
                s.border_start(line, self.appearance.tones.line_subtle);
            }
        }
    }
    /// What went wrong, with a way to read the inbox again.
    fn paint_inbox_refusal(&self, s: &mut Surface, l: &Layout, hot: Option<Spot>) {
        let Some(r) = l.refusal else { return };
        s.rounded(r, 6, self.appearance.tones.danger_soft);
        for (i, line) in l.error.iter().enumerate() {
            let y = below(12, 1740, r.y + 9, cut(1740) * i as i32);
            Face::regular(12).draw_run(s, l.pen(22).into(), y, line, RED);
        }
        if let Some(b) = l.rect(Spot::Retry) {
            let y = LineBox::centred_in(12, 1560, b.y, b.height);
            let lit = hot == Some(Spot::Retry);
            let words = web!("common.retry");
            let pen = l.pen(l.wide as i32 - 22) - run(LINK, words);
            link(s, pen, y, words, lit, RED);
            if let Some(inbox) = self.inbox_ref() {
                self.inbox_ring(s, inbox, Spot::Retry, b, 0);
            }
        }
    }
    fn paint_inbox_notice(
        &self,
        s: &mut Surface,
        inbox: &Inbox,
        l: &Layout,
        row: &Row,
        hot: Option<Spot>,
    ) {
        let r = row.frame;
        if r.intersection(l.list).is_none() {
            return;
        }
        let n = &inbox.items[row.index];
        let id = n.id.as_str();
        let tones = &self.appearance.tones;
        let unread = n.read_at.is_none();
        let over = self
            .pointer
            .is_some_and(|(x, y)| r.contains(x, y) && l.list.contains(x, y))
            && inbox.held.is_none();
        let ground = match (unread, over) {
            (false, false) => Color::default(),
            (false, true) => self.rail_tone(OVER),
            (true, false) => tones.accent_soft,
            // 22 % of the accent.
            (true, true) => mix(self.rail_tone(OVER), self.rail_tone(BRAND), 56),
        };
        let ground = s.ease("inbox.row", id, ground, FAST);
        // The card's own corners cut the row at its foot.
        if ground.a > 0 {
            s.with_clip(r, |s| s.rounded(l.frame, 14, ground));
        }
        if row.index + 1 < inbox.items.len() {
            let line = Rect::new(r.x, r.y + r.height as i32 - 1, r.width, 1);
            s.border_start(line, tones.line_subtle);
        }
        let pen = i64::from(l.pen(15));
        let (title, ink) = title_face(unread);
        for (i, line) in row.title.iter().enumerate() {
            let y = below(13, 1755, l.origin, row.title_at + cut(1755) * i as i32);
            title.draw_run(s, pen, y, line, ink);
        }
        let (body, ink) = body_face(unread);
        for (i, line) in row.body.iter().enumerate() {
            let y = below(12, 1800, l.origin, row.body_at + px(18) * i as i32);
            body.draw_run(s, pen, y, line, ink);
        }
        self.paint_inbox_meta(s, l, row, if unread { BODY } else { DIM });
        if let Some(chip) = &row.chip {
            self.paint_inbox_chip(s, inbox, (row.index, l), chip, hot);
            let spot = Spot::Row(row.index);
            self.inbox_ring(s, inbox, spot, chip.rect, chip.rect.height / 2);
        } else if self.keyed(inbox.focus == Some(Spot::Row(row.index))) {
            // An event's notice opens as a whole.
            self.rail_ring(s, r, 6, -2, false);
        }
        for (spot, name, size) in [
            (Spot::Tick(row.index), "tick", 15),
            (Spot::Trash(row.index), "trash", 14),
        ] {
            let Some(b) = l.rect(spot) else { continue };
            let danger = size == 14;
            let lit = if hot == Some(spot) { 1f32 } else { 0. };
            let lit = (s.ease("inbox.tool", (id, danger), lit, FAST) * 255.).round() as u8;
            let (wash, ink) = if danger {
                (tones.danger_soft, RED)
            } else {
                (OVER, INK)
            };
            self.rail_wash(s, b, 6, wash, lit);
            // From where the button begins between the pixels, 3 px over the
            // title.
            let inset = (px(b.width as i32) - px(size)) / 2;
            let x = snap(px(b.x) + l.rest + inset);
            let y = l.origin + snap(row.title_at - px(3) + inset);
            icon(s, name, x, y, size as u32, self.rail_lit(DIM, ink, lit));
            self.inbox_ring(s, inbox, spot, b, 6);
        }
    }
    /// Where a notice comes from and how long ago, the source cut first.
    fn paint_inbox_meta(&self, s: &mut Surface, l: &Layout, row: &Row, ink: Color) {
        let y = below(11, 1485, l.origin, row.meta_at);
        let (source, room) = (&row.meta.source, row.meta.room());
        if run(META, source) <= room {
            META.draw_run(s, l.pen(15).into(), y, source, ink);
        } else if let end @ 1.. = META.cut(source, room.into()) {
            let source = format!("{}…", &source[..end]);
            META.draw_run(s, l.pen(15).into(), y, &source, ink);
        }
        let ago = row.ago_pen(l);
        let dot = ago - px(5) - run(META, "·");
        META.draw_run(s, dot.into(), y, "·", ink);
        DIGITS.draw_run(s, ago.into(), y, &row.meta.ago, ink);
    }
    /// `.notification-open`: a quiet pill with the channel's name, or the
    /// one in the accent, on its edge, that joins a server.
    fn paint_inbox_chip(
        &self,
        s: &mut Surface,
        inbox: &Inbox,
        (i, l): (usize, &Layout),
        chip: &Chip,
        hot: Option<Spot>,
    ) {
        let id = inbox.items[i].id.as_str();
        let mut r = chip.rect;
        let over = hot == Some(Spot::Row(i))
            && self.pointer.is_some_and(|(x, y)| r.contains(x, y))
            && !chip.off;
        let lit = if over { 1f32 } else { 0. };
        let lit = (s.ease("inbox.chip", id, lit, FAST) * 255.).round() as u8;
        let radius = r.height / 2;
        // Its own left edge and top, in 64ths of a pixel.
        let (left, top) = (l.pen(0) + chip.corner.0, chip.corner.1);
        let pad = left + px(chip.pad);
        let end = r.x + r.width as i32 - chip.pad;
        if !chip.join {
            s.rounded(r, radius, OVER);
            self.rail_wash(s, r, radius, self.appearance.tones.surface_pop, lit);
            let ink = self.rail_lit(BODY, INK, lit);
            let y = r.y + (r.height as i32 - 12) / 2;
            icon(s, "hash", snap(pad), y, 12, ink);
            let y = LineBox::centred_in(12, 1560, l.origin + (top >> 6), r.height);
            let (pen, y) = (pad + px(15), y.lowered(top & 63));
            let face = Face::new(12, 550);
            crate::view::label_run(s, pen.into(), y, end, &chip.label, face, ink);
            return;
        }
        let down = over && inbox.down == Some(Spot::Row(i));
        let sunk = s.ease("inbox.chip.down", id, if down { 1f32 } else { 0. }, SINK);
        let edge = Rect::new(r.x, r.y + 2, r.width, r.height);
        let whole = Rect::new(r.x, r.y, r.width, r.height + 2);
        r.y += (sunk * 2.).round() as i32;
        let accent = self.rail_tone(BRAND);
        let face = mix(accent, brighter(accent), lit);
        let faded = if chip.off { 0.55 } else { 1. };
        s.group(Pose::faded(faded), whole, |s| {
            s.rounded(edge, radius, self.appearance.tones.accent_edge);
            s.rounded(r, radius, face);
            let sunk = r.y - chip.rect.y;
            let y = LineBox::centred_in(12, 1560, l.origin + (top >> 6) + sunk, r.height);
            let y = y.lowered(top & 63);
            crate::view::label_run(s, pad.into(), y, end, &chip.label, LINK, ON_BRAND);
        });
    }
    /// What stands in for the rows, and the way to the older ones.
    fn paint_inbox_rest(&self, s: &mut Surface, inbox: &Inbox, l: &Layout, hot: Option<Spot>) {
        if let Some(r) = l.skeleton {
            for i in 0..3 {
                let y = r.y + 2 + i * 70;
                for (n, down, share, tall) in [(0, 13, 44, 7), (1, 30, 78, 7), (2, 49, 28, 6)] {
                    let rest = if n == 2 { 0.65 } else { 1. };
                    let level = s.play("inbox.pulse", (i, n), &pulse(rest));
                    let ink = fade(self.rail_tone(LINE), (level * 255.).round() as u8);
                    let wide = r.width.saturating_sub(27) * share / 100;
                    s.rounded(Rect::new(r.x + 15, y + down, wide, tall), tall / 2, ink);
                }
                let line = Rect::new(r.x, y + 69, r.width, 1);
                s.border_start(line, self.appearance.tones.line_subtle);
            }
        }
        if let Some(r) = l.empty {
            let centre = r.x + r.width as i32 / 2;
            let lines = empty_lines(r.width);
            let tall = empty_tall(lines.len() as i32);
            // 26 px over it and 30 under.
            let top = px(26) + (px(r.height as i32 - 56) - tall).max(0) / 2;
            let bell = Rect::new(centre - 11, r.y + snap(top), 22, 22);
            s.group(Pose::faded(0.55), bell, |s| {
                icon(s, "bell", bell.x, bell.y, 22, DIM)
            });
            let title = web!("notifications.emptyTitle");
            let face = Face::new(13, 600);
            let y = below(13, 2080, r.y, top + px(31));
            face.draw(s, centre - face.width(title) as i32 / 2, y, title, BODY);
            for (i, line) in lines.iter().enumerate() {
                let under = px(36) + cut(2080) + px(18) * i as i32;
                let y = below(12, 1800, r.y, top + under);
                let face = Face::regular(12);
                face.draw(s, centre - face.width(line) as i32 / 2, y, line, DIM);
            }
        }
        if let Some(r) = l.rect(Spot::Older) {
            let busy = inbox.pending == Some(Pending::Older);
            let words = if busy {
                web!("notifications.loadingOlder")
            } else {
                web!("notifications.loadOlder")
            };
            let pen = l.pen(0) + (px(r.width as i32) - run(LINK, words)) / 2;
            let y = LineBox::centred_in(12, 1560, r.y, r.height);
            let lit = !busy && hot == Some(Spot::Older);
            s.group(Pose::faded(if busy { 0.55 } else { 1. }), r, |s| {
                link(s, pen, y, words, lit, LILAC)
            });
            self.inbox_ring(s, inbox, Spot::Older, r, 0);
        }
    }
}
