//! A question about an activity, as the web's `ConfirmDialog` asks it: what
//! it is, what it means, the activity it is about, and two answers. The
//! harmless one has the keyboard first, so a stray Enter costs nothing.
use super::window::{confirm_button, confirm_title};
use super::*;
use crate::dialog::{self, Entrance};
use stellarr_ui::text::{Face, centred};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Choice {
    Cancel,
    Confirm,
}
/// The answer the keyboard is on, and the one the pointer holds.
pub(super) struct Answering {
    pub(super) focus: Choice,
    pressed: Option<Choice>,
}
impl Answering {
    pub(super) fn new() -> Self {
        Self {
            focus: Choice::Cancel,
            pressed: None,
        }
    }
    /// An event while the question is open, with the answer under the
    /// pointer; the answer it gives, if it gives one.
    pub(super) fn event(&mut self, event: &Event, hit: Option<Choice>) -> Option<Choice> {
        match event {
            Event::Blur => self.pressed = None,
            Event::Down => self.pressed = hit,
            Event::Up => return self.pressed.take().filter(|c| hit == Some(*c)),
            Event::Key(Key::Escape) => return Some(Choice::Cancel),
            Event::Tab { .. } | Event::Key(Key::Left | Key::Right) => {
                self.focus = match self.focus {
                    Choice::Cancel => Choice::Confirm,
                    Choice::Confirm => Choice::Cancel,
                }
            }
            Event::Key(Key::Enter | Key::Submit) => return Some(self.focus),
            Event::Text(t) if t == " " => return Some(self.focus),
            _ => {}
        }
        None
    }
}
/// What a question says.
pub(super) struct Words {
    pub(super) title: String,
    pub(super) detail: String,
    /// The activity it is about, and a line on what of it.
    pub(super) install: String,
    pub(super) name: String,
    pub(super) line: String,
    pub(super) cancel: &'static str,
    pub(super) confirm: &'static str,
}
/// The question's card, laid out in the window.
pub(super) struct Card {
    pub(super) rect: Rect,
    pub(super) title: Vec<String>,
    pub(super) detail: Vec<String>,
    pub(super) subject: Rect,
    pub(super) cancel: Rect,
    pub(super) confirm: Rect,
    pub(super) words: Words,
}
impl Card {
    pub(super) fn new(words: Words, (gw, gh): (u32, u32)) -> Self {
        let w = 440.min(gw.saturating_sub(32));
        let lines = |text: &str, face: Face| -> Vec<String> {
            face.wrap(text, w.saturating_sub(40))
                .filter(|l| !l.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let (title, detail) = (
            lines(&words.title, confirm_title()),
            lines(&words.detail, Face::regular(13)),
        );
        let h =
            20 + title.len() as u32 * 22 + 8 + detail.len() as u32 * 19 + 16 + 56 + 20 + 36 + 20;
        let rect = Rect::new(
            (gw.saturating_sub(w) / 2) as i32,
            (gh.saturating_sub(h) / 2) as i32,
            w,
            h,
        );
        let sy = rect.y + 20 + title.len() as i32 * 22 + 8 + detail.len() as i32 * 19 + 16;
        let subject = Rect::new(rect.x + 20, sy, w.saturating_sub(40), 56);
        let sw = confirm_button().width(words.confirm) + 28;
        let cw = confirm_button().width(words.cancel) + 28;
        let by = rect.y + h as i32 - 20 - 36;
        let confirm = Rect::new(rect.x + w as i32 - 20 - sw as i32, by, sw, 36);
        let cancel = Rect::new(confirm.x - 8 - cw as i32, by, cw, 36);
        Self {
            rect,
            title,
            detail,
            subject,
            cancel,
            confirm,
            words,
        }
    }
    pub(super) fn hit(&self, (x, y): (i32, i32)) -> Option<Choice> {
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
    /// The answers with their places and names, in their order.
    pub(super) fn answers(&self) -> [(Choice, Rect, &'static str); 2] {
        [
            (Choice::Cancel, self.cancel, self.words.cancel),
            (Choice::Confirm, self.confirm, self.words.confirm),
        ]
    }
}

impl ChatScene {
    /// The question `name` over the window, with the answer the keyboard is
    /// on. Drawn every frame, open or not, so that it can leave.
    pub(super) fn paint_question(
        &self,
        s: &mut Surface,
        name: &str,
        how: &Entrance,
        asked: Option<(Card, Choice)>,
    ) {
        dialog::show(
            s,
            name,
            how,
            self.appearance.tones.scrim_strong,
            asked.map(|(card, focus)| (card.rect, (card, focus))),
            |s, (card, focus)| self.paint_question_card(s, &card, focus),
        );
    }
    fn paint_question_card(&self, s: &mut Surface, card: &Card, focus: Choice) {
        let hover = |b: Rect| self.pointer.is_some_and(|(x, y)| b.contains(x, y));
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
        let (b, words) = (card.subject, &card.words);
        s.rounded(b, 10, FIELD);
        s.border(b, 10, 1, LINE);
        self.activity_mark(s, &words.install, &words.name, b.x + 12, b.y + 12, 32);
        let end = b.x + b.width as i32 - 12;
        // ConfirmDialog's `.text b` is 14 px at 600, its `.detail` 13.
        let name = Face::new(14, 600);
        view::label_face(s, b.x + 56, b.y + 8, end, &words.name, name, INK);
        view::label(s, b.x + 56, b.y + 29, end, &words.line, 13, DIM);
        let button = confirm_button();
        for (choice, b, label) in card.answers() {
            let (bg, ink) = match (choice, hover(b)) {
                (Choice::Cancel, true) => (SOFT, INK),
                (Choice::Cancel, false) => (OVER, INK),
                (Choice::Confirm, true) => (rgb(127, 118, 222), ON_BRAND),
                (Choice::Confirm, false) => (BRAND, ON_BRAND),
            };
            s.rounded(b, 10, bg);
            let y = b.y + centred(button.size(), b.height);
            button.draw(s, b.x + 14, y, label, ink);
            if focus == choice {
                s.border(b, 10, 2, LILAC)
            }
        }
    }
}
