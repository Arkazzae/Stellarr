//! The host's question before swapping the channel's activity for another,
//! as the web client asks it: what ends for whom, and who is inside.
use super::picker::Target;
use super::window::{confirm_button, confirm_title};
use super::*;
use stellarr_ui::text::{Face, centred};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Cancel,
    Confirm,
}
pub(super) struct Swap {
    pub(super) entry: Box<Entry>,
    pub(super) focus: Choice,
    pressed: Option<Choice>,
}
impl Swap {
    pub(super) fn new(entry: Entry) -> Self {
        Self {
            entry: Box::new(entry),
            focus: Choice::Cancel,
            pressed: None,
        }
    }
}
/// The question's card and what it says.
pub(super) struct Card {
    pub(super) rect: Rect,
    pub(super) title: Vec<String>,
    pub(super) detail: Vec<String>,
    /// The activity that ends, and who is inside it.
    pub(super) subject: Rect,
    pub(super) install: String,
    pub(super) name: String,
    pub(super) inside: String,
    pub(super) cancel: Rect,
    pub(super) confirm: Rect,
}
impl Card {
    fn hit(&self, (x, y): (i32, i32)) -> Option<Choice> {
        if self.cancel.contains(x, y) {
            Some(Choice::Cancel)
        } else if self.confirm.contains(x, y) {
            Some(Choice::Confirm)
        } else {
            None
        }
    }
    pub(super) fn cursor(&self, pointer: Option<(i32, i32)>) -> Cursor {
        if pointer.and_then(|xy| self.hit(xy)).is_some() {
            Cursor::Pointer
        } else {
            Cursor::Default
        }
    }
}

impl ChatScene {
    pub(super) fn swap_card(&self) -> Option<Card> {
        let p = self.activity.picker.as_ref()?;
        let swap = p.swap.as_ref()?;
        let s = self
            .activity
            .session
            .as_ref()
            .filter(|s| s.place == p.place)?;
        let g = &self.geometry;
        let w = 440.min(g.w.saturating_sub(32));
        let channel = if s.channel.is_empty() {
            &p.channel
        } else {
            &s.channel
        };
        let (current, next) = (&s.handle.title, &swap.entry.name);
        let title = tr_fmt!(
            "Zamienić {} na {}?",
            "Replace {} with {}?",
            "{} durch {} ersetzen?",
            current,
            next
        );
        let detail = tr_fmt!(
            "{} zakończy się u wszystkich na kanale {}, a w jej miejsce uruchomi się {}.",
            "{} ends for everyone in {}, and {} starts in its place.",
            "{} endet für alle in {}, und {} beginnt an seiner Stelle.",
            current,
            channel,
            next
        );
        let others = self.others_inside(p);
        let inside = if others.is_empty() {
            web!("activities.insideOnlyYou").to_owned()
        } else {
            tr_fmt!("W środku {}", "Inside: {}", "Dabei: {}", listed(&others))
        };
        let lines = |text: &str, face: Face| -> Vec<String> {
            face.wrap(text, w.saturating_sub(40))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (title, detail) = (
            lines(&title, confirm_title()),
            lines(&detail, Face::regular(13)),
        );
        let h =
            20 + title.len() as u32 * 22 + 8 + detail.len() as u32 * 19 + 16 + 56 + 20 + 36 + 20;
        let rect = Rect::new(
            (g.w.saturating_sub(w) / 2) as i32,
            (g.h.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let sy = rect.y + 20 + title.len() as i32 * 22 + 8 + detail.len() as i32 * 19 + 16;
        let subject = Rect::new(rect.x + 20, sy, w.saturating_sub(40), 56);
        let sw = confirm_button().width(web!("activities.swap")) + 28;
        let cw = confirm_button().width(web!("common.cancel")) + 28;
        let by = rect.y + h as i32 - 20 - 36;
        let confirm = Rect::new(rect.x + w as i32 - 20 - sw as i32, by, sw, 36);
        let cancel = Rect::new(confirm.x - 8 - cw as i32, by, cw, 36);
        Some(Card {
            rect,
            title,
            detail,
            subject,
            install: s.handle.install.clone(),
            name: current.clone(),
            inside,
            cancel,
            confirm,
        })
    }
    /// The question takes every event while it is open.
    pub(super) fn swap_event(&mut self, event: &Event) {
        let Some(card) = self.swap_card() else {
            // Nothing runs here any more: there is nothing to swap.
            if let Some(p) = self.activity.picker.as_mut() {
                p.swap = None;
            }
            return;
        };
        let pointer = match event {
            Event::Move(x, y) => Some((*x, *y)),
            _ => self.pointer,
        };
        let hit = pointer.and_then(|xy| card.hit(xy));
        let Some(swap) = self.activity.picker.as_mut().and_then(|p| p.swap.as_mut()) else {
            return;
        };
        let mut fire = None;
        match event {
            Event::Move(x, y) => self.pointer = Some((*x, *y)),
            Event::Leave => self.pointer = None,
            Event::Blur => swap.pressed = None,
            Event::Down => swap.pressed = hit,
            Event::Up => fire = swap.pressed.take().filter(|c| hit == Some(*c)),
            Event::Key(Key::Escape) => fire = Some(Choice::Cancel),
            Event::Tab { .. } | Event::Key(Key::Left | Key::Right) => {
                swap.focus = match swap.focus {
                    Choice::Cancel => Choice::Confirm,
                    Choice::Confirm => Choice::Cancel,
                }
            }
            Event::Key(Key::Enter | Key::Submit) => fire = Some(swap.focus),
            Event::Text(t) if t == " " => fire = Some(swap.focus),
            _ => {}
        }
        if let Some(c) = fire {
            self.swap_fire(c)
        }
    }
    fn swap_fire(&mut self, choice: Choice) {
        let Some(p) = self.activity.picker.as_mut() else {
            return;
        };
        let Some(swap) = p.swap.take() else {
            return;
        };
        // The card asked about keeps the focus, as a closed question leaves it.
        p.focus = p
            .entries()
            .iter()
            .position(|e| e.install == swap.entry.install)
            .map(Target::Card);
        if choice == Choice::Confirm {
            let place = p.place.clone();
            self.request_launch(place, &swap.entry, true);
        }
    }
    pub(super) fn paint_swap(&self, s: &mut Surface) {
        let Some(card) = self.swap_card() else {
            return;
        };
        let focus = self
            .activity
            .picker
            .as_ref()
            .and_then(|p| p.swap.as_ref())
            .map(|w| w.focus);
        let g = &self.geometry;
        let hover = |b: Rect| self.pointer.is_some_and(|(x, y)| b.contains(x, y));
        s.fill(Rect::new(0, 0, g.w, g.h), Color::rgba(0, 0, 0, 120));
        let r = card.rect;
        s.rounded(
            Rect::new(r.x - 1, r.y + 2, r.width + 2, r.height + 4),
            15,
            Color::rgba(0, 0, 0, 80),
        );
        s.rounded(r, 14, ROOM);
        s.border(r, 14, 1, LINE);
        let mut y = r.y + 20;
        for line in &card.title {
            confirm_title().draw(s, r.x + 20, y + 1, line, INK);
            y += 22;
        }
        y += 8;
        for line in &card.detail {
            draw(s, r.x + 20, y + 1, line, 13, BODY);
            y += 19;
        }
        let b = card.subject;
        s.rounded(b, 10, FIELD);
        s.border(b, 10, 1, LINE);
        self.activity_mark(s, &card.install, &card.name, b.x + 12, b.y + 12, 32);
        let end = b.x + b.width as i32 - 12;
        // ConfirmDialog's `.text b` is 14 px at 600, its `.detail` 13.
        view::label_face(
            s,
            b.x + 56,
            b.y + 8,
            end,
            &card.name,
            Face::new(14, 600),
            INK,
        );
        view::label(s, b.x + 56, b.y + 29, end, &card.inside, 13, DIM);
        s.rounded(
            card.cancel,
            10,
            if hover(card.cancel) { SOFT } else { OVER },
        );
        let button = confirm_button();
        let cancel = web!("common.cancel");
        let y = card.cancel.y + centred(button.size(), card.cancel.height);
        button.draw(s, card.cancel.x + 14, y, cancel, INK);
        s.rounded(
            card.confirm,
            10,
            if hover(card.confirm) {
                rgb(127, 118, 222)
            } else {
                BRAND
            },
        );
        let swap = web!("activities.swap");
        button.draw(s, card.confirm.x + 14, y, swap, ON_BRAND);
        for (c, b) in [
            (Choice::Cancel, card.cancel),
            (Choice::Confirm, card.confirm),
        ] {
            if focus == Some(c) {
                s.border(b, 10, 2, LILAC)
            }
        }
    }
}
