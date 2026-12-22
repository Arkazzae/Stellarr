//! The words of this side's fields of one line: the two searches, the name
//! of a friend to add and the secret of an encryption step.
use super::*;
use crate::editor::Under;
use std::borrow::Cow;
use stellarr_ui::text::in_grown_input;

/// How a field of one line shows its words, and where its caret stands.
pub(in crate::social) struct SideLine<'a> {
    draft: &'a Draft,
    /// The letters it shows: dots for those of a secret.
    pub shown: Cow<'a, str>,
    pub face: Face,
    /// The part of the field its words are seen through.
    pub clip: Rect,
    /// Where the first letter stands, left of `clip` when a long text has
    /// moved for its caret to show.
    pub start: i32,
    /// The top of the letters.
    pub y: i32,
    pub caret: Rect,
}
impl<'a> SideLine<'a> {
    /// `.fr-find` and `.dm-find`. The taller field of a phone has larger type.
    pub fn search(draft: &'a Draft, r: Rect) -> Self {
        let size = if r.height > 32 { 16 } else { 13 };
        Self::new(draft, draft.body.as_str().into(), r, size, (33, 9))
    }
    /// The name of a friend to add.
    pub fn name(draft: &'a Draft, r: Rect, phone: bool) -> Self {
        let size = if phone { 16 } else { 14 };
        Self::new(draft, draft.body.as_str().into(), r, size, (13, 9))
    }
    /// `.set-input` of the password kind: dots, whatever it holds.
    pub fn secret(draft: &'a Draft, r: Rect, size: u32) -> Self {
        let dots = "•".repeat(draft.body.chars().count());
        Self::new(draft, dots.into(), r, size, (15, 14))
    }
    /// `shown` for the words of the field in `r`, whose edges are `left` and
    /// `right` of them.
    fn new(
        draft: &'a Draft,
        shown: Cow<'a, str>,
        r: Rect,
        size: u32,
        (left, right): (i32, i32),
    ) -> Self {
        let x = r.x + left;
        let clip = Rect::new(
            x,
            r.y,
            r.width.saturating_sub((left + right) as u32),
            r.height,
        );
        // A phone's `min-height` makes these inputs taller, but not a code's.
        let top = match shown {
            Cow::Owned(_) => in_input(size, r.height),
            Cow::Borrowed(_) => in_grown_input(size, r.height),
        };
        let mut line = Self {
            draft,
            shown,
            face: Face::regular(size),
            clip,
            start: x,
            y: r.y + top,
            caret: Rect::default(),
        };
        let stop = |at| line.face.caret_x(&line.shown, at) as i32;
        let (at, wide) = (stop(line.stop(draft.caret)), stop(line.shown.len()));
        line.start -= draft.aside(at, wide, clip.width as i32);
        // As tall as the font: its descent is 0.26 em.
        let tall = size + (26 * size + 49) / 100;
        line.caret = Rect::new(line.start + at, line.y, 1, tall);
        line
    }
    fn masked(&self) -> bool {
        matches!(self.shown, Cow::Owned(_))
    }
    /// Where byte `at` of the words is among the letters shown.
    fn stop(&self, at: usize) -> usize {
        if self.masked() {
            self.draft.body[..at].chars().count() * '•'.len_utf8()
        } else {
            at
        }
    }
    /// What of the words is at `x`.
    fn under(&self, x: i32) -> Under<'a> {
        let (into, body) = (x - self.start, &self.draft.body);
        let mut at = self.face.caret_at(&self.shown, into.max(0) as u32);
        let past = self.face.caret_x(&self.shown, at) as i32 > into;
        if self.masked() {
            let letter = body.char_indices().nth(at / '•'.len_utf8());
            at = letter.map_or(body.len(), |(i, _)| i);
        }
        Under::new(body, 0, at, past)
            .masked(self.masked())
            .held(self.draft.held())
    }
    /// The words, or `hint` for none, and with the keyboard, `keys`, what is
    /// selected of them and the caret.
    pub fn paint(&self, s: &mut Surface, hint: &str, keys: bool) {
        let (face, y) = (self.face, self.y);
        s.with_clip(self.clip, |s| {
            if self.shown.is_empty() {
                face.draw(s, self.start, y, hint, DIM)
            }
            if keys {
                let picked = self.draft.selection();
                let picked = self.stop(picked.start)..self.stop(picked.end);
                band(s, face, &self.shown, picked, (self.start, y))
            }
            face.draw(s, self.start, y, &self.shown, INK);
            if keys {
                s.fill(self.caret, INK)
            }
        })
    }
}

impl ChatScene {
    /// The words of the field `b` of this side, which stands in `r`. None for
    /// the message's own field and the boxes of a PIN.
    pub(in crate::social) fn side_line(&self, b: &Button, r: Rect) -> Option<SideLine<'_>> {
        let p = &self.social;
        Some(match b {
            Button::Find => SideLine::search(&p.home.recent, r),
            Button::Input if p.security.is_some() => {
                let open = !p.pin() && !p.pending;
                return open.then(|| SideLine::secret(&p.field, r, self.dm_step_letters()));
            }
            Button::Input if p.conversation.is_some() => return None,
            Button::Input if p.home.tab == Tab::Add => {
                SideLine::name(&p.friends.add, r, self.phone())
            }
            Button::Input => SideLine::search(&p.home.query, r),
            _ => return None,
        })
    }
    /// The button goes down in such a field, or is held on from there: the
    /// caret goes under the pointer, or selects as far. False elsewhere.
    pub(in crate::social) fn point_side_line(
        &mut self,
        controls: &[(Button, Rect, &'static str)],
        drag: bool,
    ) -> bool {
        let mut clicks = std::mem::take(&mut self.clicks);
        let to = self.social.pressed.as_ref().and_then(|b| {
            let (_, r, _) = controls.iter().find(|(c, ..)| c == b)?;
            let (x, _) = self.pointer?;
            Some(clicks.point(&self.side_line(b, *r)?.under(x), drag))
        });
        self.clicks = clicks;
        let Some(to) = to else { return false };
        let p = &mut self.social;
        let draft = if p.pressed == Some(Button::Find) {
            &mut p.home.recent
        } else if p.security.is_some() {
            &mut p.field
        } else if p.home.tab == Tab::Add {
            &mut p.friends.add
        } else {
            &mut p.home.query
        };
        draft.pick(to);
        true
    }
}
