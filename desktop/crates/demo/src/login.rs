use super::*;

pub enum LoginAction {
    Demo,
    Connect {
        origin: String,
        username: String,
        password: String,
    },
}

pub struct Login {
    fields: [Draft; 3],
    layout: Layout<usize, 5>,
    focus: Focus<usize>,
    busy: bool,
    message: String,
}

impl Login {
    pub fn new(w: u32, h: u32, origin: String) -> Self {
        let mut fields: [Draft; 3] = Default::default();
        fields[0] = Draft {
            caret: origin.len(),
            body: origin,
        };
        let focus = Focus {
            focused: Some(usize::from(!fields[0].body.is_empty())),
            ..Default::default()
        };
        Self {
            fields,
            layout: Self::layout(w, h),
            focus,
            busy: false,
            message: String::new(),
        }
    }
    fn layout(w: u32, h: u32) -> Layout<usize, 5> {
        let width = w.saturating_sub(48).min(352);
        let x = (w - width) as i32 / 2;
        let spacing = if h < 430 { 58 } else { 76 };
        let y = (h as i32 - spacing * 3 - 40) / 2 + 12;
        let mut controls =
            std::array::from_fn(|i| (i, Rect::new(x, y + i as i32 * spacing, width, 38)));
        controls[3].1.width = width.saturating_sub(108);
        controls[4].1 = Rect::new(x + width as i32 - 100, y + 3 * spacing, 100, 38);
        Layout(controls)
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.layout = Self::layout(w, h);
        self.focus.pressed = None;
        self.focus.hovered = None;
    }
    pub fn error(&mut self, msg: &str) {
        self.busy = false;
        self.message = msg.into();
        self.focus.focused = Some(if self.fields[0].body.is_empty() {
            0
        } else if self.fields[1].body.is_empty() {
            1
        } else {
            2
        });
    }
    pub fn cursor(&self) -> Cursor {
        match self.focus.hovered {
            Some(0..=2) => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    fn display(&self, i: usize) -> (String, i32) {
        let draft = &self.fields[i];
        let (text, caret) = if i == 2 {
            (
                "•".repeat(draft.body.chars().count()),
                draft.body[..draft.caret].chars().count() * '•'.len_utf8(),
            )
        } else {
            (draft.body.clone(), draft.caret)
        };
        let caret = width(&text[..caret], 15) as i32;
        (text, caret)
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        let i = self.focus.focused?;
        if self.busy || i >= 2 {
            return None;
        }
        let r = self.layout.0[i].1;
        Some((
            r.x + 12 + self.display(i).1.min(r.width.saturating_sub(26) as i32),
            r.y + 28,
        ))
    }
    pub fn event(&mut self, event: Event) -> Option<LoginAction> {
        if self.busy {
            return None;
        }
        let mut activate = false;
        match event {
            Event::Move(x, y) => self.focus.hovered = self.layout.hit(x, y),
            Event::Leave => self.focus.hovered = None,
            Event::Down => self.focus.press(),
            Event::Up => activate = self.focus.release().is_some_and(|i| i >= 3),
            Event::Blur => self.focus = Default::default(),
            Event::Tab { reverse } => {
                self.focus.focused = self.layout.next(self.focus.focused, reverse)
            }
            Event::Key(Key::Enter) => activate = true,
            Event::Key(Key::Escape) => {
                self.fields[2] = Draft::default();
                self.focus.focused = Some(0);
            }
            Event::Key(key) => self.fields.get_mut(self.focus.focused?)?.edit(key),
            Event::Text(mut value) => {
                let field = self.fields.get_mut(self.focus.focused?)?;
                value.retain(|c| !c.is_control());
                if field.body.len() + value.len() > 4096 {
                    self.message = "Za długi tekst".into();
                    return None;
                }
                field.body.insert_str(field.caret, &value);
                field.caret += value.len();
                self.message.clear();
            }
            _ => {}
        }
        if !activate {
            return None;
        }
        if self.focus.focused? == 4 {
            return Some(LoginAction::Demo);
        }
        if let Some(i) = self.fields.iter().enumerate().position(|(i, f)| {
            if i == 2 {
                f.body.is_empty()
            } else {
                f.body.trim().is_empty()
            }
        }) {
            self.focus.focused = Some(i);
            self.message = "Uzupełnij wszystkie pola".into();
            return None;
        }
        self.busy = true;
        self.message.clear();
        Some(LoginAction::Connect {
            origin: self.fields[0].body.trim().into(),
            username: self.fields[1].body.trim().into(),
            password: std::mem::take(&mut self.fields[2]).body,
        })
    }
    pub fn draw(&self, s: &mut Surface) {
        s.clear(PANEL);
        let first = self.layout.0[0].1;
        let last = self.layout.0[3].1;
        if first.y >= 90 {
            let card = Rect::new(
                first.x - 22,
                first.y - 88,
                first.width + 44,
                (last.y - first.y + 180) as u32,
            );
            s.rounded(card, 22, ROOM);
            s.border(card, 22, 1, LINE);
            s.rounded(Rect::new(first.x, first.y - 67, 30, 30), 10, BRAND);
            for dy in -10i32..=10 {
                let half = 1 + (10 - dy.abs()).pow(3) / 118;
                s.fill(
                    Rect::new(first.x + 15 - half, first.y - 52 + dy, 2 * half as u32, 1),
                    INK,
                );
            }
            draw(s, first.x + 42, first.y - 65, "Stellarr", 20, INK);
        }
        for &(i, r) in &self.layout.0 {
            let focus = self.focus.focused == Some(i) && !self.busy;
            let hover = self.focus.hovered == Some(i) && !self.busy;
            s.rounded(r, 10, if i == 3 && !self.busy { BRAND } else { FIELD });
            s.border(
                r,
                10,
                1,
                if focus {
                    LILAC
                } else if hover {
                    BRAND
                } else {
                    LINE
                },
            );
            if i >= 3 {
                let text = if i == 4 {
                    "Demo"
                } else if self.busy {
                    "Łączenie…"
                } else {
                    "Zaloguj się"
                };
                draw(
                    s,
                    r.x + (r.width as i32 - width(text, 15) as i32) / 2,
                    r.y + 9,
                    text,
                    15,
                    INK,
                );
            } else {
                draw(
                    s,
                    r.x,
                    r.y - 19,
                    ["Adres instancji", "Nazwa użytkownika", "Hasło"][i],
                    12,
                    BODY,
                );
                let (text, caret) = self.display(i);
                let inner = Rect::new(r.x + 12, r.y + 8, r.width.saturating_sub(24), 22);
                s.with_clip(inner, |s| {
                    let x = inner.x - (caret + 2 - inner.width as i32).max(0);
                    if text.is_empty() && i == 0 {
                        draw(s, x, inner.y + 1, "https://…", 15, DIM);
                    }
                    draw(s, x, inner.y + 1, &text, 15, INK);
                    if focus {
                        s.fill(Rect::new(x + caret, inner.y, 2, 22), LILAC);
                    }
                });
            }
        }
        for (i, line) in wrap(&self.message, 12, first.width).enumerate() {
            draw(
                s,
                first.x,
                last.y + 44 + i as i32 * 16,
                line,
                12,
                rgb(255, 176, 154),
            );
        }
    }
}
