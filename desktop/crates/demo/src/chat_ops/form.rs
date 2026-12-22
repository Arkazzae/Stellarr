//! Editable controls shared by profile, role and command forms.
use super::*;

#[derive(Default)]
pub(super) struct Form {
    pub private: bool,
    pub fields: Vec<Draft>,
}

impl ChatScene {
    /// Whether what is typed goes into the open dialog, as the web's fields
    /// have it: its answer, a field of its form, or one of the import's.
    pub(crate) fn tools_typing(&self) -> bool {
        if self.tools.ask.is_some() {
            return self.ask_ime().is_some();
        }
        self.tools.is_open()
            && (!self.tools.hint.is_empty()
                || self.tools.form_field().is_some()
                || self.import_typing()
                || self.agenda_typing())
    }
    /// Whether that field is for a secret.
    pub(crate) fn tools_secret(&self) -> bool {
        self.import_token_keys() || self.tools.form.private && self.tools.form_field().is_some()
    }
}

impl Tools {
    /// The field of the form that has the keyboard.
    fn form_field(&self) -> Option<usize> {
        match self.choices.get(self.selected) {
            Some((_, Pick::Field(i))) => Some(*i),
            _ => None,
        }
    }
    pub(super) fn field_input(&mut self, e: &Event) -> bool {
        let Some(i) = self.form_field() else {
            return false;
        };
        let Some(f) = self.form.fields.get_mut(i) else {
            return false;
        };
        match e {
            Event::Text(s) => f.insert(&s.replace(['\n', '\r'], " ")),
            Event::Key(Key::SelectAll) => {
                f.anchor = Some(0);
                f.caret = f.body.len();
            }
            Event::Key(
                k @ (Key::Left
                | Key::Right
                | Key::Delete
                | Key::Backspace
                | Key::Home
                | Key::End
                | Key::Far(_)),
            ) => f.edit(if self.form.private { k.veiled() } else { *k }),
            _ => return false,
        }
        if matches!(e, Event::Text(_)) || matches!(e, Event::Key(k) if k.erases()) {
            self.nonce = new_message_id();
        }
        self.error.clear();
        true
    }
    /// One field: whether it has the keys, and whether its caret shows now.
    pub(super) fn field(
        &self,
        s: &mut Surface,
        r: Rect,
        index: usize,
        name: &str,
        (active, lit): (bool, bool),
    ) {
        let Some(f) = self.form.fields.get(index) else {
            return;
        };
        let left = r.x + 8;
        let label = (r.width / 3).min(135);
        s.rounded(r, 7, ROOM);
        s.border(r, 7, 1, if active { LILAC } else { LINE });
        s.with_clip(Rect::new(left, r.y, label, r.height), |s| {
            draw(s, left, r.y + 10, name, 13, DIM)
        });
        let x = left + label as i32 + 4;
        let w = r.width.saturating_sub(label + 22);
        s.with_clip(Rect::new(x, r.y, w, r.height), |s| {
            let masked;
            let (body, at) = if self.form.private {
                masked = "•".repeat(f.body.chars().count());
                (
                    masked.as_str(),
                    f.body[..f.caret].chars().count() * '•'.len_utf8(),
                )
            } else {
                (f.body.as_str(), f.caret)
            };
            let caret = caret_x(body, 15, at);
            let start = if active {
                x - caret.saturating_sub(w.saturating_sub(4)) as i32
            } else {
                x
            };
            if active && f.anchor.is_some() {
                s.fill(Rect::new(x, r.y + 9, w, 19), BRAND)
            }
            draw(s, start, r.y + 9, body, 15, INK);
            if lit {
                let caret = stellarr_ui::text::Face::regular(15).caret_left(body, at) as i32;
                s.fill(Rect::new(start + caret, r.y + 9, 1, 19), LILAC)
            }
        });
    }
}

impl Drop for Form {
    fn drop(&mut self) {
        if self.private {
            for field in &mut self.fields {
                drop(stellarr_client::social::Secret::new(std::mem::take(
                    &mut field.body,
                )));
            }
        }
    }
}
