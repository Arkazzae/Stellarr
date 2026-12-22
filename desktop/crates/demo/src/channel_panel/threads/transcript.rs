use super::*;
use crate::chat_ops::{EventCard, EventHome, cards};
use crate::select::List;
use crate::transcript::Front;
use stellarr_client::chat_ops::Attachment;

#[derive(PartialEq)]
pub(crate) enum Target {
    Profile,
    /// The list of everything the message holds, from the keyboard.
    Menu,
    Text(inline::Hit),
    /// A target of its cards, in their order.
    Card(usize),
    CardAction(cards::Hit),
    /// The toolbar hanging over the message, or a part of the message.
    Entry(Part),
}

impl Front<'_> {
    /// Row `n`'s files where they lie in the window.
    fn files(&self, n: usize) -> impl Iterator<Item = (usize, Rect)> {
        let (area, style) = (self.material(n), self.style);
        let parts = self.messages[n].parts(area.width, style);
        let tiles = parts.flat_map(move |p| p.tiles(style));
        tiles.map(move |(i, r)| {
            let r = Rect::new(area.x + r.x, area.y + r.y, r.width, r.height);
            (i, r)
        })
    }
    /// The file of row `n` under `at`, else the first one it has.
    fn file_at(&self, n: usize, at: Option<(i32, i32)>) -> Option<usize> {
        let under = |r: Rect| at.is_some_and(|(x, y)| r.contains(x, y));
        let found = self.files(n).find(|(_, r)| under(*r));
        found.or_else(|| self.files(n).next()).map(|(i, _)| i)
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
    /// The open thread's rows while their words can be selected.
    pub(crate) fn pick_thread(&self) -> Option<Front<'_>> {
        let t = self.panel.reader.as_ref()?;
        (self.panel.open && t.target.0 == self.active).then(|| self.thread_front())?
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
        self.thread_scrolled()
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
        let Some(front) = self.thread_front() else {
            return false;
        };
        if self.panel.thread_place().map(|(room, _)| room) != Some(self.active)
            || !front.strip().contains(x, y)
            || matches!(self.transcript_hit(x, y), Some((_, Target::Profile)))
        {
            return false;
        }
        let Some(n) = front.row_at(y) else {
            return false;
        };
        let Some(id) = front.messages[n].wire().map(|m| m.id.clone()) else {
            return false;
        };
        let file = front.file_at(n, Some((x, y)));
        self.open_thread_message_menu(&id, (x, y), file)
    }
    /// The menu key on the selected message: its menu at its corner, the
    /// first entry lit.
    pub(super) fn thread_menu_key(&mut self, n: usize) -> bool {
        let Some(front) = self.thread_front() else {
            return false;
        };
        let row = front.messages.get(n);
        let Some(id) = row.and_then(Row::wire).map(|m| m.id.clone()) else {
            return false;
        };
        let (r, file) = (front.entry_rect(n), front.file_at(n, None));
        self.open_thread_message_menu(&id, (r.x + 24, r.y + 8), file)
    }
    /// What a press at `(x, y)` takes of the thread's messages.
    pub(super) fn transcript_hit(&self, x: i32, y: i32) -> Option<(usize, Target)> {
        let front = self.thread_front()?;
        if let Some((n, part)) = self.thread_bar_hit(&front, x, y) {
            return Some((n, Target::Entry(part)));
        }
        if !front.strip().contains(x, y) {
            return None;
        }
        let n = front.row_at(y)?;
        let hit = |target| Some((n, target));
        if let Some(part) = self.thread_part(&front, n, (x, y)) {
            return hit(Target::Entry(part));
        }
        let author = front.author(n).into_iter().flatten();
        if { author }.any(|r| r.contains(x, y)) {
            return hit(Target::Profile);
        }
        let row = &front.messages[n];
        let area = front.material(n);
        if y < area.y {
            // An editor stands in the words' place.
            let words = row.edit.is_none().then(|| front.text_hit(n, (x, y)));
            return words.flatten().map(Target::Text).and_then(hit);
        }
        if let Some(k) = self.card_at(row, area, (x, y)) {
            return hit(Target::Card(k));
        }
        let (i, r) = front.files(n).find(|(_, r)| r.contains(x, y))?;
        let file = &row.wire()?.attachments[i];
        if let Some(part) = self.clip_hit(file, r, (x, y)) {
            return part.and_then(|(part, along)| {
                hit(Target::CardAction(cards::Hit::Clip(i, part, along)))
            });
        }
        if chat_ops::parts::is_picture(file) {
            return hit(Target::CardAction(cards::Hit::Image(i)));
        }
        let save = cards::download_button(r, self.shell.coarse).contains(x, y);
        save.then_some(Target::CardAction(cards::Hit::Download(i)))
            .and_then(hit)
    }
    /// The thread's file under the pointer and its card.
    pub(crate) fn thread_file_at(&self) -> Option<(&Attachment, Rect)> {
        let (x, y) = self.panel.pointer?;
        let front = self.thread_front()?;
        let n = front.strip().contains(x, y).then(|| front.row_at(y))??;
        let (i, r) = front.files(n).find(|(_, r)| r.contains(x, y))?;
        Some((front.messages[n].wire()?.attachments.get(i)?, r))
    }
    pub(super) fn activate_thread_row(&mut self, n: usize, target: Target) {
        let front = self.thread_front();
        let face = front
            .and_then(|front| front.author(n))
            .map(|[face, _]| face);
        let Some(t) = &mut self.panel.reader else {
            return;
        };
        if t.target.0 != self.active {
            return;
        }
        let row = &mut t.rows[n];
        let m = row.wire().unwrap().clone();
        match target {
            Target::Profile => {
                let person = self.shell.members.iter().position(|u| u.id == m.author.id);
                if let (Some(i), Some(face)) = (person, face) {
                    self.show_profile(i, face)
                }
            }
            Target::Text(hit) => self.follow_text(List::Thread, n, hit),
            Target::Card(k) => {
                let Some(front) = self.thread_front() else {
                    return;
                };
                let press = self.card_press(&front.messages[n], front.material(n), k);
                self.press_card(press, Some(m))
            }
            Target::CardAction(cards::Hit::Clip(i, part, along)) => {
                if let Some(of) = row.carried(i) {
                    self.clip_use(&of, part, Some(along))
                }
            }
            Target::Entry(Part::Button(button)) => self.press_thread_button(n, button),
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
            Target::Entry(Part::Dots) => self.open_thread_more(&m.id),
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
