//! The question before a message is deleted (`deleteMessageConfirmation`):
//! the question, that it cannot be undone, the message itself, Cancel
//! first and focused, and Delete in the danger colour. The card stays while
//! the server answers and says so when it refuses.
use super::*;
use stellarr_ui::text::{centred, wrap};

pub(crate) struct Deleting {
    id: String,
    author: String,
    author_id: String,
    text: String,
    busy: bool,
    failed: bool,
    /// 0 is Cancel, 1 is Delete.
    focus: u8,
    hover: Option<u8>,
    down: Option<u8>,
}

struct Card {
    frame: Rect,
    title: Vec<(i32, String)>,
    about: Vec<(i32, String)>,
    subject: Rect,
    words: Vec<(i32, String)>,
    error: Option<i32>,
    buttons: [Rect; 2],
}

/// A button for readers: where it is, its name and whether it has the
/// keyboard.
type ReaderStop = (Rect, &'static str, bool);

/// Cancel, then Delete or the word for a deletion under way.
fn delete_labels(d: &Deleting) -> [&'static str; 2] {
    [
        web!("common.cancel"),
        if d.busy {
            web!("confirm.deleting")
        } else {
            web!("message.action.delete")
        },
    ]
}
fn button_width(label: &str) -> u32 {
    width(label, 13) + 28
}

impl ChatScene {
    /// Asks before deleting row `i`, if this reader may.
    pub(crate) fn ask_delete(&mut self, i: usize) {
        let Some(row) = self.room().messages.get(i) else {
            return;
        };
        let question = self.delete_question(row, row.id(i));
        self.raise_delete_question(question)
    }
    /// Asks before deleting message `id` of the open thread.
    pub(crate) fn ask_thread_delete(&mut self, id: &str) {
        let Some(row) = self.thread_message(id) else {
            return;
        };
        let question = self.delete_question(row, id.to_owned());
        self.raise_delete_question(question)
    }
    /// The question about `row`, if this reader may delete it.
    fn delete_question(&self, row: &Row, id: String) -> Option<Deleting> {
        if !self.viewer_of(row).delete() {
            return None;
        }
        let author_id = row
            .remote
            .as_ref()
            .map_or_else(|| row.name().to_owned(), |m| m.author_id.clone());
        Some(Deleting {
            id,
            author: row.name().to_owned(),
            author_id,
            text: row.body.clone(),
            busy: false,
            failed: false,
            focus: 0,
            hover: None,
            down: None,
        })
    }
    fn raise_delete_question(&mut self, question: Option<Deleting>) {
        let Some(question) = question else {
            return;
        };
        self.entries.deleting = Some(question);
        self.entries.menu = None;
        self.close_reaction_picker(false);
        self.focus.hovered = None;
    }
    fn delete_card(&self) -> Option<Card> {
        let d = self.entries.deleting.as_ref()?;
        let g = &self.geometry;
        let w = g.w.saturating_sub(32).min(400);
        let x = (g.w as i32 - w as i32) / 2;
        let inner = w.saturating_sub(48).max(1);
        let mut y = 22;
        let mut title = vec![];
        for line in wrap(web!("message.delete.title"), 16, inner) {
            title.push((y, line.to_owned()));
            y += 24;
        }
        y += 4;
        let mut about = vec![];
        for line in wrap(web!("message.delete.description"), 14, inner) {
            about.push((y, line.to_owned()));
            y += 21;
        }
        y += 12;
        let text = if d.text.trim().is_empty() {
            web!("confirm.messageNoText").to_owned()
        } else {
            d.text.replace('\n', " ")
        };
        let mut words = vec![];
        let all: Vec<&str> = wrap(&text, 13, inner.saturating_sub(24).max(1)).collect();
        for (n, line) in all.iter().take(3).enumerate() {
            let line = if n == 2 && all.len() > 3 {
                format!("{line}…")
            } else {
                (*line).to_owned()
            };
            words.push((y + 40 + n as i32 * 19, line));
        }
        let subject = Rect::new(x + 24, y, inner, 40 + words.len() as u32 * 19 + 10);
        y += subject.height as i32 + 16;
        let error = d.failed.then(|| {
            let at = y;
            y += 22;
            at
        });
        let confirm = if d.busy {
            web!("confirm.deleting")
        } else {
            web!("message.action.delete")
        };
        let cw = button_width(confirm);
        let bw = button_width(web!("common.cancel"));
        let c = Rect::new(x + w as i32 - 24 - cw as i32, y, cw, 34);
        let b = Rect::new(c.x - 8 - bw as i32, y, bw, 34);
        y += 34 + 22;
        let top = ((g.h as i32 - y) / 2).max(24);
        let down = |v: Vec<(i32, String)>| v.into_iter().map(|(y, l)| (y + top, l)).collect();
        let shift = |r: Rect| Rect::new(r.x, r.y + top, r.width, r.height);
        Some(Card {
            frame: Rect::new(x, top, w, y as u32),
            title: down(title),
            about: down(about),
            subject: shift(subject),
            words: down(words),
            error: error.map(|e| e + top),
            buttons: [shift(b), shift(c)],
        })
    }
    fn answer_delete(&mut self, k: u8) {
        let Some(d) = &mut self.entries.deleting else {
            return;
        };
        if d.busy {
            return;
        }
        if k == 0 {
            self.entries.deleting = None;
            return;
        }
        let id = d.id.clone();
        if self.live.is_some() {
            d.busy = true;
            d.failed = false;
            self.action = Some(Action::Chat(self.active, Op::Remove(id)));
            return;
        }
        self.entries.deleting = None;
        self.remove_demo_row(&id);
    }
    /// The demo has no server: the row goes at once.
    fn remove_demo_row(&mut self, id: &str) {
        let Some(i) = self.row_of(id) else { return };
        let (col, style) = (self.geometry.column(), self.appearance.style);
        let viewport = self.geometry.viewport.height;
        let room = &mut self.rooms[self.active];
        room.messages.remove(i);
        if i < room.messages.len() {
            let (before, after) = room.messages.split_at_mut(i);
            after[0].group(before.last());
        }
        let heights: Vec<_> = room.messages.iter().map(|m| m.height(col, style)).collect();
        let offset = room.timeline.offset();
        let end = room.timeline.row_y(room.timeline.len()) <= i64::from(viewport);
        room.timeline = Timeline::new(&heights, viewport);
        if !end {
            room.timeline.scroll_to(offset);
        }
        self.shell.found = None;
        self.focus.focused = None;
    }
    /// The server's answer to a deletion the card is waiting on.
    pub(super) fn delete_result(&mut self, result: &ResultView) -> bool {
        let Some(d) = &mut self.entries.deleting else {
            return false;
        };
        if !d.busy {
            return false;
        }
        if matches!(result, ResultView::Error(_)) {
            d.busy = false;
            d.failed = true;
        } else {
            self.entries.deleting = None;
        }
        true
    }
    /// While the card is open it takes every input. Escape and a press
    /// beside it answer Cancel unless the deletion is under way.
    pub(super) fn delete_question_event(&mut self, e: &Event) -> bool {
        if self.entries.deleting.is_none() {
            return false;
        }
        let Some(card) = self.delete_card() else {
            return false;
        };
        let at = |p: Option<(i32, i32)>| {
            p.and_then(|(x, y)| card.buttons.iter().position(|r| r.contains(x, y)))
                .map(|k| k as u8)
        };
        let busy = self.entries.deleting.as_ref().is_some_and(|d| d.busy);
        match e {
            Event::Move(x, y) => {
                self.pointer = Some((*x, *y));
                let hover = at(self.pointer);
                if let Some(d) = &mut self.entries.deleting {
                    d.hover = hover;
                }
            }
            Event::Leave => {
                if let Some(d) = &mut self.entries.deleting {
                    d.hover = None;
                }
            }
            Event::Down => {
                let k = at(self.pointer);
                let outside = self
                    .pointer
                    .is_some_and(|(x, y)| !card.frame.contains(x, y));
                if let Some(d) = &mut self.entries.deleting {
                    d.down = k;
                    if let Some(k) = k {
                        d.focus = k;
                    }
                }
                if outside && !busy {
                    self.entries.deleting = None;
                }
            }
            Event::Up => {
                let k = at(self.pointer);
                let down = self.entries.deleting.as_mut().and_then(|d| d.down.take());
                if let Some(k) = k
                    && down == Some(k)
                {
                    self.answer_delete(k);
                }
            }
            Event::Tab { .. } => {
                if let Some(d) = &mut self.entries.deleting {
                    d.focus = 1 - d.focus.min(1);
                }
            }
            Event::Key(Key::Left | Key::Right) => {
                if let Some(d) = &mut self.entries.deleting {
                    d.focus = 1 - d.focus.min(1);
                }
            }
            Event::Key(Key::Enter) => {
                let k = self.entries.deleting.as_ref().map_or(0, |d| d.focus);
                self.answer_delete(k);
            }
            Event::Text(t) if t == " " => {
                let k = self.entries.deleting.as_ref().map_or(0, |d| d.focus);
                self.answer_delete(k);
            }
            Event::Key(Key::Escape) if !busy => self.entries.deleting = None,
            _ => {}
        }
        true
    }
    /// The card over a dimmed scene, as the web's confirm dialog.
    pub(super) fn paint_delete_question(&self, s: &mut Surface) {
        let asked = self.delete_card().zip(self.entries.deleting.as_ref());
        crate::dialog::show(
            s,
            "delete message",
            &crate::dialog::QUESTION,
            self.appearance.tones.scrim_strong,
            asked.map(|(card, d)| (card.frame, (card, d))),
            |s, (card, d)| self.paint_delete_card(s, card, d),
        );
    }
    fn paint_delete_card(&self, s: &mut Surface, card: Card, d: &Deleting) {
        s.rounded(card.frame, 14, PANEL);
        s.border(card.frame, 14, 1, LINE);
        let x = card.frame.x + 24;
        for (y, line) in &card.title {
            stellarr_ui::text::draw_weighted(s, x, *y, line, 16, 600, INK);
        }
        for (y, line) in &card.about {
            draw(s, x, *y + 1, line, 14, BODY);
        }
        let r = card.subject;
        s.rounded(r, 10, FIELD);
        s.border(r, 10, 1, LINE);
        view::avatar(self, s, r.x + 12, r.y + 12, 20, &d.author_id, None);
        view::label(
            s,
            r.x + 40,
            r.y + 14,
            r.x + r.width as i32 - 12,
            &d.author,
            13,
            INK,
        );
        for (y, line) in &card.words {
            let end = r.x + r.width as i32 - 12;
            view::label(s, r.x + 12, *y + 1, end, line, 13, BODY);
        }
        if let Some(y) = card.error {
            view::label(
                s,
                x,
                y + 1,
                card.frame.x + card.frame.width as i32 - 24,
                web!("confirm.messageDeleteFailed"),
                12,
                RED,
            );
        }
        let labels = delete_labels(d);
        for (k, r) in card.buttons.into_iter().enumerate() {
            let (bg, ink) = if k == 0 { (OVER, INK) } else { (RED, CANVAS) };
            s.rounded(r, 8, bg);
            if k == 0 {
                s.border(r, 8, 1, LINE);
            }
            if d.hover == Some(k as u8) && !d.busy {
                s.rounded(r, 8, Color::rgba(255, 255, 255, 20));
            }
            if d.focus == k as u8 {
                self.rail_ring(s, r, 8, 0, false);
            }
            let label = labels[k];
            let ink = if d.busy { DIM } else { ink };
            let lx = r.x + (r.width.saturating_sub(width(label, 13)) / 2) as i32;
            draw(s, lx, r.y + centred(13, r.height), label, 13, ink);
        }
    }
    /// Why the deletion did not happen, read as soon as it is known.
    pub(crate) fn entry_layer_notice(&self) -> Option<&'static str> {
        let d = self.entries.deleting.as_ref()?;
        d.failed.then(|| web!("confirm.messageDeleteFailed"))
    }
    /// The card for readers: its frame and each button with its name and
    /// whether it has the keyboard.
    pub(crate) fn delete_question_nodes(&self) -> Option<(Rect, [ReaderStop; 2])> {
        let d = self.entries.deleting.as_ref()?;
        let card = self.delete_card()?;
        let labels = delete_labels(d);
        Some((
            card.frame,
            [0, 1].map(|k| (card.buttons[k], labels[k], usize::from(d.focus) == k)),
        ))
    }
    /// A reader moving to button `k`.
    pub(crate) fn delete_question_focus(&mut self, k: u8) -> bool {
        let Some(d) = &mut self.entries.deleting else {
            return false;
        };
        if k > 1 {
            return false;
        }
        d.focus = k;
        true
    }
    #[cfg(test)]
    pub(crate) fn delete_question_open(&self) -> bool {
        self.entries.deleting.is_some()
    }
}
