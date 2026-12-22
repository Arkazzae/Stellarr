//! A question about an activity on the app's own card: before the host ends
//! it or puts another in its place, and before it gets a device. Of the
//! three only one is open at a time.
use super::*;
use crate::controls::{Answer, Asking, Place, Question, Reply, Stop, Subject};
use crate::dialog::{self, Entrance};

/// What a question says.
pub(super) struct Words {
    pub(super) title: String,
    pub(super) detail: String,
    pub(super) about: Option<About>,
    pub(super) yes: &'static str,
    pub(super) no: &'static str,
    pub(super) danger: bool,
    /// The answer was given and the server has not said yet.
    pub(super) busy: bool,
    pub(super) failed: Option<&'static str>,
}
/// The activity a question is about, and a line on what of it.
pub(super) struct About {
    pub(super) install: String,
    pub(super) name: String,
    pub(super) line: String,
}
impl Words {
    pub(super) fn question(&self) -> Question<'_> {
        Question {
            title: &self.title,
            detail: &self.detail,
            about: self.about.as_ref().map(|a| Subject::Row {
                name: &a.name,
                detail: &a.line,
            }),
            field: None,
            failed: self.failed,
            yes: self.yes,
            no: self.no,
            danger: self.danger,
            busy: self.busy,
        }
    }
    /// Hears an input, and what it answered if it did.
    pub(super) fn hear(
        &self,
        asking: &mut Asking,
        window: (u32, u32),
        at: Option<(i32, i32)>,
        event: &Event,
    ) -> Option<bool> {
        let question = self.question();
        let card = asking.laid(&question, window);
        match asking.hear(&question, &card, at, event) {
            Reply::Answered(answer) => Some(answer == Answer::Yes),
            Reply::Used | Reply::Field => None,
        }
    }
    pub(super) fn cursor(
        &self,
        asking: &Asking,
        window: (u32, u32),
        at: Option<(i32, i32)>,
    ) -> Cursor {
        let card = asking.laid(&self.question(), window);
        let on = |stop| asking.state(&card, stop, at, false).hot;
        if !self.busy && (on(Stop::No) || on(Stop::Yes)) {
            Cursor::Pointer
        } else {
            Cursor::Default
        }
    }
}

impl ChatScene {
    pub(super) fn window_size(&self) -> (u32, u32) {
        (self.geometry.w, self.geometry.h)
    }
    /// The question that is open, and where the keyboard is in it.
    pub(super) fn open_question(&self) -> Option<(Words, Asking)> {
        let (consent, swap) = (self.consent_asked(), self.swap_asked());
        consent.or(swap).or_else(|| self.end_asked())
    }
    /// The keyboard and the press in that question.
    pub(super) fn asking(&mut self) -> Option<&mut Asking> {
        let a = &mut self.activity;
        let (mut consent, mut end) = (None, None);
        for s in a.sessions.both_mut() {
            consent = consent.or(s.consent.as_mut());
            end = end.or(s.end.as_mut());
        }
        let swap = a.picker.as_deref_mut().and_then(|p| p.swap.as_mut());
        let swap = swap.map(|w| &mut w.asking);
        let consent = consent.map(|c| &mut c.asking);
        consent.or(swap).or(end.map(|e| &mut e.asking))
    }
    /// The question `name` over the window. Drawn every frame, open or not,
    /// so that it can leave.
    pub(super) fn paint_question(
        &self,
        s: &mut Surface,
        name: &str,
        how: &Entrance,
        asked: Option<(Words, Asking)>,
    ) {
        let asked = asked.map(|(words, asking)| {
            let card = asking.laid(&words.question(), self.window_size());
            (card.card, (words, asking, card))
        });
        let scrim = self.appearance.tones.scrim_strong;
        dialog::show(s, name, how, scrim, asked, |s, (words, asking, card)| {
            let kit = self.kit(Place::Dialog, ROOM);
            let keyed = self.keyboard_led();
            let state = |stop| asking.state(&card, stop, self.pointer, keyed);
            kit.question(s, &words.question(), &card, state, |s, r| {
                let Some(about) = &words.about else { return };
                // `.tile`: its icon 26 px in it, or the mark of any activity.
                kit.tile(s, r, |s, r| match self.activity_icon(&about.install) {
                    Some(icon) => {
                        let r = within(r, 26, (icon.width, icon.height));
                        s.kept_bitmap(r, icon, false);
                    }
                    None => icon(s, "game", r.x + 4, r.y + 4, 18, BODY),
                })
            })
        });
    }
}
/// A picture's place in the middle of `r`, whole and `side` px at its longest.
fn within(r: Rect, side: u32, (w, h): (u32, u32)) -> Rect {
    let long = w.max(h).max(1);
    let (w, h) = ((w * side / long).max(1), (h * side / long).max(1));
    let x = r.x + (r.width as i32 - w as i32) / 2;
    Rect::new(x, r.y + (r.height as i32 - h as i32) / 2, w, h)
}
#[cfg(test)]
impl ChatScene {
    /// Where the open question's card and answers are.
    pub(super) fn activity_question_card(&self) -> Option<crate::controls::Asked> {
        let (words, asking) = self.open_question()?;
        Some(asking.laid(&words.question(), self.window_size()))
    }
}
