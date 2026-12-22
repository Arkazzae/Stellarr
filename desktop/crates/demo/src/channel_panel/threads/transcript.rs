use super::*;
use crate::chat_ops::{EventCard, EventHome, cards};
use crate::select::{List, Words};
use stellarr_client::chat_ops::Attachment;

#[derive(PartialEq)]
pub(crate) enum Target {
    Profile,
    /// The list of everything the message holds, from the keyboard.
    Menu,
    /// The phone's dots, which open its sheet of actions.
    More,
    Text(inline::Hit),
    /// A target of its cards, in their order.
    Card(usize),
    CardAction(cards::Hit),
    /// The root's own text, which shows the root in the channel.
    Root,
    /// The toolbar hanging over the message, or a part of the message.
    Entry(Part),
}

impl Row {
    /// Under the message's text: the thread's pin line, its poll, previews
    /// and files at most 480 px wide, then the channel's reaction chips,
    /// which wrap at the column.
    fn thread_extra(&self, column: u32, style: Type) -> u32 {
        self.wire().map_or(0, |m| {
            24 * u32::from(m.pinned_at.is_some()) + self.material_height(column.min(480), style)
        }) + self.chip_height(column, style)
    }
    pub(super) fn thread_height(&self, b: Rect, style: Type) -> u32 {
        let w = column(b);
        // An editor takes the place of the words.
        let words = match &self.edit {
            Some(edit) => edit.height(),
            None => self.body_height(w, style),
        };
        self.divider_inset() + 50 + words + self.thread_extra(w, style)
    }
}
impl Reader {
    pub(super) fn at(&self, b: Rect, n: usize) -> i32 {
        let inset = (b.height as i64 - self.timeline.row_y(self.rows.len())).max(0);
        b.y + (inset + self.timeline.row_y(n)) as i32
    }
    /// The row under `y`.
    pub(super) fn row_at(&self, b: Rect, y: i32) -> Option<usize> {
        self.timeline
            .visible()
            .find(|&n| (self.at(b, n)..self.at(b, n) + self.timeline.height(n) as i32).contains(&y))
    }
    /// Message `n`'s `.msg-entry`, as the channel's: from its text to the
    /// row's foot, 8 px wider than the column on both sides.
    pub(super) fn entry(&self, b: Rect, n: usize) -> Rect {
        let at = self.at(b, n);
        let top = at + self.rows[n].divider_inset() as i32 + 33;
        let bottom = at + self.timeline.height(n) as i32 - 6;
        Rect::new(
            b.x + 60,
            top,
            b.width.saturating_sub(68),
            (bottom - top).max(0) as u32,
        )
    }
    /// The phone's dots in the corner of message `n`, which take presses
    /// around them.
    pub(super) fn more(&self, b: Rect, n: usize) -> Rect {
        let top = self.at(b, n) + self.rows[n].divider_inset() as i32 + 10;
        Rect::new(b.x + b.width as i32 - 44, top - 6, 40, 32)
    }
    pub(super) fn extra(&self, b: Rect, n: usize, style: Type) -> Rect {
        let width = column(b).min(480);
        let height = self.rows[n].thread_extra(column(b), style);
        Rect::new(
            b.x + 68,
            self.at(b, n) + self.timeline.height(n) as i32 - height as i32 - 10,
            width,
            height,
        )
    }
}
impl Reader {
    /// The file of message `n` under `at`, else the first one it has.
    fn file_at(&self, b: Rect, n: usize, style: Type, at: Option<(i32, i32)>) -> Option<usize> {
        let row = &self.rows[n];
        let mut area = self.extra(b, n, style);
        area.y += 24 * i32::from(row.pinned());
        let under = |r: Rect| at.is_some_and(|(x, y)| r.contains(x - area.x, y - area.y));
        let mut files = row.parts(area.width, style).flat_map(|p| p.tiles(style));
        let first = files.next()?;
        if under(first.1) {
            return Some(first.0);
        }
        Some(files.find(|(_, r)| under(*r)).unwrap_or(first).0)
    }
}
impl ChannelPanel {
    pub(crate) fn visible_thread_rows(&self) -> impl Iterator<Item = &Row> {
        self.reader
            .iter()
            .flat_map(|t| t.timeline.visible().map(|n| &t.rows[n]))
    }
    /// The open thread's messages, on screen or not.
    pub(crate) fn thread_rows(&self) -> &[Row] {
        self.reader.as_ref().map_or(&[], |t| &t.rows)
    }
    /// The event of the open thread's `n`th message.
    pub(crate) fn thread_event_mut(&mut self, n: usize) -> Option<&mut EventCard> {
        let row = self.reader.as_mut()?.rows.get_mut(n)?;
        row.event_card.as_deref_mut()
    }
    pub(crate) fn shown_thread_rows_mut(&mut self) -> impl Iterator<Item = &mut Row> {
        self.reader.iter_mut().flat_map(|t| {
            let shown = t.timeline.visible();
            t.rows[shown].iter_mut()
        })
    }
    /// The open thread's `n`th message.
    pub(crate) fn thread_row(&self, n: usize) -> Option<&Row> {
        self.reader.as_ref()?.rows.get(n)
    }
    /// The open thread's message `id`, while the thread is channel `room`'s.
    pub(crate) fn thread_row_mut(&mut self, room: usize, id: &str) -> Option<&mut Row> {
        let t = self.reader.as_mut().filter(|t| t.target.0 == room)?;
        t.rows
            .iter_mut()
            .find(|row| row.wire().is_some_and(|m| m.id == id))
    }
    pub(crate) fn thread_contains(&self, message: &Wire) -> bool {
        self.reader.as_ref().is_some_and(|t| {
            t.rows
                .iter()
                .any(|r| r.wire().is_some_and(|m| m.as_ref() == message))
        })
    }
}
impl ChatScene {
    /// The open thread as its words are found.
    pub(crate) fn pick_thread_words(&self) -> Option<Words<'_>> {
        let t = self.panel.reader.as_ref()?;
        if !self.panel.open || t.target.0 != self.active || t.rows.is_empty() {
            return None;
        }
        let b = self.thread_body();
        Some(Words {
            rows: &t.rows,
            timeline: &t.timeline,
            view: b,
            top: t.at(b, 0) - t.timeline.row_y(0) as i32,
            left: b.x + 68,
            column: column(b),
            style: self.appearance.style,
            lead: |row, _| row.divider_inset() + 33,
            size: |_, style| style,
        })
    }
    pub(crate) fn pick_thread_pointer(&self) -> Option<(i32, i32)> {
        self.panel.pointer
    }
    /// A press on the thread's words that selected opens nothing.
    pub(crate) fn pick_let_go_of_thread(&mut self) {
        if let Some(t) = &mut self.panel.reader {
            t.down = None;
        }
    }
    pub(crate) fn pick_scroll_thread(&mut self, delta: i64) {
        if let Some(t) = &mut self.panel.reader {
            t.timeline.scroll_by(delta);
        }
    }
    /// The thread's messages on screen, each with its place in the list, its
    /// top and its height.
    pub(crate) fn thread_rows_on_screen(&self) -> impl Iterator<Item = (usize, i32, u32, &Row)> {
        let b = self.thread_body();
        self.panel.reader.iter().flat_map(move |t| {
            t.timeline
                .visible()
                .map(move |n| (n, t.at(b, n), t.timeline.height(n), &t.rows[n]))
        })
    }
    /// The open thread's root and all its messages.
    pub(crate) fn thread_history(&self) -> Option<(&str, &[Row])> {
        let t = self.panel.reader.as_ref()?;
        Some((&t.target.1, &t.rows))
    }
    /// A message of the open thread by its ID, while the thread is the open
    /// channel's.
    pub(crate) fn thread_message(&self, id: &str) -> Option<&Row> {
        let t = self.panel.reader.as_ref()?;
        if t.target.0 != self.active {
            return None;
        }
        t.rows
            .iter()
            .find(|row| row.wire().is_some_and(|m| m.id == id))
    }
    /// Answering one of the thread's messages is answering the thread, as
    /// on the web: its field takes the keyboard.
    pub(crate) fn reply_in_thread(&mut self) {
        if self.panel.reply_target().is_none() {
            return;
        }
        self.focus = Focus::default();
        self.panel.focused = true;
        self.panel.stop = None;
        if let Some(t) = &mut self.panel.reader {
            t.selected = None;
        }
    }
    /// A right click on a message of the open thread opens its menu at the
    /// pointer; the author's face and name do not.
    pub(crate) fn raise_thread_menu(&mut self, x: i32, y: i32) -> bool {
        if !self.panel.open || self.room_in_call() {
            return false;
        }
        let b = self.thread_body();
        let Some(t) = self.panel.reader.as_ref() else {
            return false;
        };
        if t.target.0 != self.active || !b.contains(x, y) {
            return false;
        }
        let Some(id) = t
            .row_at(b, y)
            .and_then(|n| t.rows[n].wire())
            .map(|m| m.id.clone())
        else {
            return false;
        };
        if matches!(self.transcript_hit(b, x, y), Some((_, Target::Profile))) {
            return false;
        }
        let file = t
            .row_at(b, y)
            .and_then(|n| t.file_at(b, n, self.appearance.style, Some((x, y))));
        self.open_thread_message_menu(&id, (x, y), file)
    }
    /// The menu key on the selected message: its menu at its corner, the
    /// first entry lit.
    pub(super) fn thread_menu_key(&mut self, n: usize, b: Rect) -> bool {
        let Some(t) = self.panel.reader.as_ref() else {
            return false;
        };
        let Some(id) = t.rows.get(n).and_then(Row::wire).map(|m| m.id.clone()) else {
            return false;
        };
        let r = t.entry(b, n);
        let file = t.file_at(b, n, self.appearance.style, None);
        self.open_thread_message_menu(&id, (r.x + 24, r.y + 8), file)
    }
    pub(super) fn transcript_hit(&self, b: Rect, x: i32, y: i32) -> Option<(usize, Target)> {
        if !b.contains(x, y) {
            return None;
        }
        if let Some((n, part)) = self.thread_bar_hit(b, x, y) {
            return Some((n, Target::Entry(part)));
        }
        let t = self.panel.reader.as_ref()?;
        let n = t.row_at(b, y)?;
        if let Some(k) = t
            .chips(b, n, self.appearance.style)
            .iter()
            .position(|r| r.contains(x, y))
        {
            return Some((n, Target::Entry(Part::Chip(k as u8))));
        }
        if let Some(part) = t.edit_part(b, n, x, y) {
            return Some((n, Target::Entry(Part::Edit(part))));
        }
        let row = &t.rows[n];
        let m = row.wire()?;
        let top = t.at(b, n) + row.divider_inset() as i32 + 10;
        let left = b.x + 68;
        let hit = |v| Some((n, v));
        if Rect::new(b.x + 16, top, 40, 40).contains(x, y)
            || Rect::new(
                left,
                top,
                stellarr_ui::text::author_width(row.name()).min(column(b) / 2),
                23,
            )
            .contains(x, y)
        {
            return hit(Target::Profile);
        }
        // A phone keeps the dots in the toolbar's place.
        if self.geometry.compact_actions && !row.outgoing() && t.more(b, n).contains(x, y) {
            return hit(Target::More);
        }
        let mut area = t.extra(b, n, self.appearance.style);
        if y < area.y {
            // Links and spoilers keep their clicks; the rest of the root's
            // text jumps to it in the channel, as on the web.
            return match row.text_hit(left, top + 23, column(b), self.appearance.style, (x, y)) {
                Some(v) => hit(Target::Text(v)),
                None if y >= top + 23 && m.id == t.target.1 => hit(Target::Root),
                None => None,
            };
        }
        if !area.contains(x, y) {
            return None;
        }
        area.y += 24 * i32::from(m.pinned_at.is_some());
        let style = self.appearance.style;
        if let Some(k) = self.card_at(row, area, (x, y)) {
            return hit(Target::Card(k));
        }
        for (i, r) in self.thread_files(b, n)? {
            if !r.contains(x, y) {
                continue;
            }
            let file = &m.attachments[i];
            if let Some(part) = self.clip_hit(file, r, (x, y)) {
                return part.and_then(|(part, along)| {
                    hit(Target::CardAction(cards::Hit::Clip(i, part, along)))
                });
            }
            if chat_ops::parts::is_picture(file) {
                return hit(Target::CardAction(cards::Hit::Image(i)));
            }
            let save = cards::download_button(r, self.shell.coarse).contains(x, y);
            return save
                .then_some(Target::CardAction(cards::Hit::Download(i)))
                .and_then(hit);
        }
        if let Some(part) = t.poll_part(b, n, style, (x, y)) {
            return hit(Target::Entry(Part::Poll(part)));
        }
        let (part, r) = t.event_part(b, n, style, (x, y))?;
        hit(Target::Entry(Part::Event(part, r)))
    }
    /// The files of the thread's row `n` where they lie in the window.
    fn thread_files(&self, b: Rect, n: usize) -> Option<impl Iterator<Item = (usize, Rect)>> {
        let t = self.panel.reader.as_ref()?;
        let (row, style) = (&t.rows[n], self.appearance.style);
        let mut area = t.extra(b, n, style);
        area.y += 24 * i32::from(row.wire()?.pinned_at.is_some());
        let tiles = row
            .parts(area.width, style)
            .flat_map(move |p| p.tiles(style));
        Some(tiles.map(move |(i, r)| {
            let r = Rect::new(area.x + r.x, area.y + r.y, r.width, r.height);
            (i, r)
        }))
    }
    /// The thread's file under the pointer and its card.
    pub(crate) fn thread_file_at(&self) -> Option<(&Attachment, Rect)> {
        let (x, y) = self.panel.pointer?;
        let b = self.thread_body();
        let t = self.panel.reader.as_ref().filter(|_| b.contains(x, y))?;
        let n = t.row_at(b, y)?;
        let (i, r) = self.thread_files(b, n)?.find(|(_, r)| r.contains(x, y))?;
        Some((t.rows[n].wire()?.attachments.get(i)?, r))
    }
    pub(super) fn activate_thread_row(&mut self, n: usize, target: Target, b: Rect) {
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        if t.target.0 != self.active {
            return;
        }
        let at = t.at(b, n);
        let (channel, root) = t.target.clone();
        let row = &mut t.rows[n];
        let m = row.wire().unwrap().clone();
        match target {
            Target::Root => self.jump_to(channel, root),
            Target::Profile => {
                if let Some(i) = self.shell.members.iter().position(|u| u.id == m.author.id) {
                    let anchor = Rect::new(b.x + 16, at + row.divider_inset() as i32 + 10, 40, 40);
                    self.show_profile(i, anchor)
                }
            }
            Target::Text(hit) => self.follow_text(List::Thread, n, hit),
            Target::Card(k) => {
                let Some(t) = &self.panel.reader else {
                    return;
                };
                let mut area = t.extra(b, n, self.appearance.style);
                area.y += 24 * i32::from(m.pinned_at.is_some());
                let press = self.card_press(&t.rows[n], area, k);
                self.press_card(press, Some(m))
            }
            Target::CardAction(cards::Hit::Clip(i, part, along)) => {
                if let Some(of) = row.carried(i) {
                    self.clip_use(&of, part, Some(along))
                }
            }
            Target::Entry(Part::Button(button)) => self.press_thread_button(n, button, b),
            Target::Entry(Part::Chip(k)) => {
                let emoji = row
                    .reactions()
                    .nth(usize::from(k))
                    .map(|(e, ..)| e.to_owned());
                if let Some(emoji) = emoji {
                    self.toggle_thread_reaction(&m.id, &emoji)
                }
            }
            Target::Entry(Part::Poll(part)) => self.poll_press(true, &m.id, part),
            Target::Entry(Part::Event(part, r)) => {
                self.event_press(EventHome::Thread(m.id.clone()), part, r)
            }
            Target::Entry(Part::Bar) => {}
            Target::Entry(Part::Edit(part)) => self.press_thread_edit(part),
            Target::More => self.open_thread_more(&m.id),
            Target::CardAction(cards::Hit::Image(i)) => {
                self.message_gallery(&m, i);
                if let Some(g) = &mut self.images.gallery {
                    g.thread = Some(m)
                }
            }
            Target::CardAction(cards::Hit::Download(i)) => self.save_file(&m, i),
            target => self.row_detail(m, target, true),
        }
    }
}
