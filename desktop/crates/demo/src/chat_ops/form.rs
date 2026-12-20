//! Editable controls shared by poll, profile, role and command forms.
use super::*;
fn durations() -> [(&'static str, &'static str); 6] {
    [
        ("1h", web!("channel.slowMode.3600")),
        ("4h", tr!("4 godziny", "4 hours", "4 Stunden")),
        ("8h", tr!("8 godzin", "8 hours", "8 Stunden")),
        ("1d", web!("composer.poll.duration.1d")),
        ("3d", web!("composer.poll.duration.3d")),
        ("1w", tr!("1 tydzień", "1 week", "1 Woche")),
    ]
}

#[derive(Default)]
pub(super) struct Form {
    pub private: bool,
    pub fields: Vec<Draft>,
    pub multiple: bool,
    pub duration: usize,
}

impl Tools {
    pub(super) fn poll(&mut self, focus: usize) {
        if self.form.fields.is_empty() {
            self.form.fields = (0..3).map(|_| Draft::default()).collect();
            self.form.duration = 3;
        }
        let mut choices = vec![(web!("composer.poll.question").into(), Pick::Field(0))];
        for i in 1..self.form.fields.len() {
            choices.push((
                tr_fmt!("Odpowiedź {i}", "Answer {i}", "Antwort {i}"),
                Pick::Field(i),
            ));
        }
        if self.form.fields.len() < 11 {
            choices.push((
                tr!("+ Dodaj odpowiedź", "+ Add answer", "+ Antwort hinzufügen").into(),
                Pick::Add,
            ))
        }
        if self.form.fields.len() > 3 {
            choices.push((
                tr!(
                    "Usuń ostatnią odpowiedź",
                    "Remove last answer",
                    "Letzte Antwort entfernen"
                )
                .into(),
                Pick::Remove,
            ))
        }
        choices.push((
            tr_fmt!(
                "Czas trwania    ·    {}",
                "Duration    ·    {}",
                "Dauer    ·    {}",
                durations()[self.form.duration].1
            ),
            Pick::Duration,
        ));
        choices.push((
            tr_fmt!(
                "Wiele odpowiedzi    ·    {}",
                "Multiple answers    ·    {}",
                "Mehrfachauswahl    ·    {}",
                if self.form.multiple {
                    tr!("tak", "yes", "ja")
                } else {
                    tr!("nie", "no", "nein")
                }
            ),
            Pick::Multiple,
        ));
        choices.push((
            tr!("Opublikuj ankietę", "Post poll", "Umfrage veröffentlichen").into(),
            Pick::Create,
        ));
        let form = std::mem::take(&mut self.form);
        self.show(web!("composer.poll.title"), "", choices);
        self.form = form;
        self.selected = focus.min(self.choices.len() - 1);
    }
    pub(super) fn poll_op(&mut self) -> Option<Op> {
        let mut values = self.form.fields.iter().map(|f| f.body.trim().to_owned());
        let question = values.next()?;
        let answers: Vec<_> = values.collect();
        if !(1..=300).contains(&question.encode_utf16().count()) {
            self.error = tr!(
                "Pytanie musi zawierać 1–300 znaków.",
                "Question must be 1–300 characters.",
                "Frage muss 1–300 Zeichen haben."
            )
            .into();
            self.selected = 0;
            return None;
        }
        if let Some(i) = answers
            .iter()
            .position(|v| !(1..=55).contains(&v.encode_utf16().count()))
        {
            self.error = tr!(
                "Wpisz odpowiedź (1–55 znaków).",
                "Enter an answer (1–55 characters).",
                "Antwort eingeben (1–55 Zeichen)."
            )
            .into();
            self.selected = i + 1;
            return None;
        }
        Some(Op::Poll {
            question,
            answers,
            multiple: self.form.multiple,
            duration: durations()[self.form.duration].0,
            nonce: self.nonce.clone(),
        })
    }
    pub(super) fn field_input(&mut self, e: &Event) -> bool {
        let Some((_, Pick::Field(i))) = self.choices.get(self.selected) else {
            return false;
        };
        let Some(f) = self.form.fields.get_mut(*i) else {
            return false;
        };
        match e {
            Event::Text(s) => f.insert(&s.replace(['\n', '\r'], " ")),
            Event::Key(Key::SelectAll) => {
                f.anchor = Some(0);
                f.caret = f.body.len();
            }
            Event::Key(
                k @ (Key::Left | Key::Right | Key::Delete | Key::Backspace | Key::Home | Key::End),
            ) => f.edit(*k),
            _ => return false,
        }
        if matches!(e, Event::Text(_) | Event::Key(Key::Delete | Key::Backspace)) {
            self.nonce = new_message_id();
        }
        self.error.clear();
        true
    }
    pub(super) fn field(&self, s: &mut Surface, r: Rect, index: usize, name: &str, active: bool) {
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
            let caret = width(&body[..at], 15);
            let start = if active {
                x - caret.saturating_sub(w.saturating_sub(4)) as i32
            } else {
                x
            };
            if active && f.anchor.is_some() {
                s.fill(Rect::new(x, r.y + 7, w, 22), BRAND)
            }
            draw(s, start, r.y + 9, body, 15, INK);
            if active {
                s.fill(Rect::new(start + caret as i32, r.y + 8, 1, 20), LILAC)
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
