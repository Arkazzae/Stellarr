use super::*;
use stellarr_ui::icons;

pub enum LoginAction {
    Demo,
    Open {
        origin: String,
        path: &'static str,
    },
    Connect {
        origin: String,
        username: String,
        password: String,
    },
}

const TOGGLE: usize = 3;
const FORGOT: usize = 4;
const SUBMIT: usize = 5;
const BROWSER: usize = 6;
const DEMO: usize = 7;
const LINK: Color = rgb(198, 194, 240);

struct Form {
    controls: Layout<usize, 8>,
    heading: Option<i32>,
    sticker: bool,
    scene: Option<Rect>,
}
impl Form {
    fn new(w: u32, h: u32) -> Self {
        let wide = w >= 960;
        let sticker = !wide && h >= 656;
        let width = w.saturating_sub(40).min(392);
        let gap = w.saturating_mul(8).min(9600) / 100;
        let x = if wide {
            (w - 792 - gap) as i32 / 2
        } else {
            (w - width) as i32 / 2
        };
        let scene = wide.then(|| {
            let height = h.saturating_sub(96).min(600);
            let width = height * 2 / 3;
            Rect::new(
                x + 392 + gap as i32 + (400 - width) as i32 / 2,
                (h - height) as i32 / 2,
                width,
                height,
            )
        });
        let head = if h >= 550 {
            136 + 106 * i32::from(sticker)
        } else if h >= 464 {
            50
        } else {
            0
        };
        let (label, step, height, space) = if h < 356 {
            (19, 58, 34, 8)
        } else if h < 464 {
            (21, 70, 40, 11)
        } else {
            (25, 85, 44, 16)
        };
        let content = head + 3 * step + 2 * height + space + 3;
        // Keep room for two error lines even at the 320 × 300 minimum.
        let top = ((h as i32 - content) / 2)
            .min(h as i32 - content - 47)
            .max(0)
            .min(if wide { i32::MAX } else { 56 });
        let field = |i| Rect::new(x, top + head + label + i * step, width, height as u32);
        let pwd = field(2);
        let right = x + width as i32;
        let mut button = Rect::new(x, top + head + 3 * step, width, height as u32);
        let primary = button;
        button.y += height + space;
        button.width = width.saturating_sub(86);
        let controls = Layout([
            (0, field(0)),
            (1, field(1)),
            (2, pwd),
            (TOGGLE, Rect::new(right - 62, pwd.y, 62, pwd.height)),
            (FORGOT, Rect::new(right - 122, pwd.y - label, 122, 18)),
            (SUBMIT, primary),
            (BROWSER, button),
            (DEMO, Rect::new(right - 76, button.y, 76, button.height)),
        ]);
        Self {
            controls,
            heading: (head > 0).then_some(top),
            sticker,
            scene,
        }
    }
    fn rect(&self, i: usize) -> Rect {
        self.controls.0[i].1
    }
    fn inner(&self, i: usize) -> Rect {
        let r = self.rect(i);
        Rect::new(
            r.x + 14,
            r.y + (r.height as i32 - 22) / 2,
            r.width.saturating_sub(if i == 2 { 76 } else { 28 }),
            22,
        )
    }
}

pub struct Login {
    fields: [Draft; 3],
    form: Form,
    focus: Focus<usize>,
    busy: bool,
    message: String,
    shown: bool,
    pointer: i32,
}
impl Login {
    pub fn new(w: u32, h: u32, origin: String) -> Self {
        let mut fields: [Draft; 3] = Default::default();
        let focused = Some(usize::from(!origin.is_empty()));
        fields[0] = Draft {
            caret: origin.len(),
            body: origin,
        };
        Self {
            fields,
            form: Form::new(w, h),
            focus: Focus {
                focused,
                ..Default::default()
            },
            busy: false,
            message: String::new(),
            shown: false,
            pointer: 0,
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.form = Form::new(w, h);
        self.focus.pressed = None;
        self.focus.hovered = None;
    }
    pub fn error(&mut self, msg: &str) {
        self.busy = false;
        self.message = msg.into();
        self.focus.focused = Some(
            self.fields
                .iter()
                .position(|f| f.body.is_empty())
                .unwrap_or(2),
        );
    }
    pub fn cursor(&self) -> Cursor {
        match self.focus.hovered {
            Some(0..=2) => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    fn display(&self, i: usize) -> (String, i32, i32) {
        let f = &self.fields[i];
        let (value, at) = if i == 2 && !self.shown {
            (
                "•".repeat(f.body.chars().count()),
                f.body[..f.caret].chars().count() * '•'.len_utf8(),
            )
        } else {
            (f.body.clone(), f.caret)
        };
        let caret = width(&value[..at], 15) as i32;
        let inner = self.form.inner(i);
        let x = inner.x - (caret + 2 - inner.width as i32).max(0);
        (value, x, x + caret)
    }
    pub fn ime_position(&self) -> Option<(i32, i32)> {
        let i = self.focus.focused?;
        if self.busy || i >= 2 {
            return None;
        }
        Some((self.display(i).2, self.form.inner(i).y + 22))
    }
    fn place_caret(&mut self, i: usize) {
        let (text, x, _) = self.display(i);
        let at = caret_at(&text, 15, self.pointer.saturating_sub(x).max(0) as u32);
        let f = &mut self.fields[i];
        f.caret = if i == 2 && !self.shown {
            f.body
                .char_indices()
                .nth(at / '•'.len_utf8())
                .map_or(f.body.len(), |(n, _)| n)
        } else {
            at
        };
    }
    pub fn event(&mut self, event: Event) -> Option<LoginAction> {
        if matches!(event, Event::Blur) {
            self.focus = Default::default();
            self.shown = false;
            return None;
        }
        if self.busy {
            return None;
        }
        match event {
            Event::Move(x, y) => {
                self.pointer = x;
                self.focus.hovered = self.form.controls.hit(x, y);
            }
            Event::Leave => self.focus.hovered = None,
            Event::Down => {
                self.focus.press();
                if let Some(i @ 0..=2) = self.focus.focused {
                    self.place_caret(i);
                }
            }
            Event::Up => {
                if self.focus.release()? >= TOGGLE {
                    return self.activate();
                }
            }
            Event::Tab { reverse } => {
                self.focus.focused = self.form.controls.next(self.focus.focused, reverse)
            }
            Event::Key(Key::Enter) => return self.activate(),
            Event::Key(Key::Escape) => {
                self.fields[2] = Draft::default();
                self.shown = false;
                self.focus.focused = Some(0);
                self.message.clear();
            }
            Event::Key(key) => {
                self.fields.get_mut(self.focus.focused?)?.edit(key);
                self.message.clear();
            }
            Event::Text(mut value) => {
                let i = self.focus.focused?;
                if i >= TOGGLE && value == " " {
                    return self.activate();
                }
                let field = self.fields.get_mut(i)?;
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
        None
    }
    fn activate(&mut self) -> Option<LoginAction> {
        let focused = self.focus.focused?;
        match focused {
            DEMO => return Some(LoginAction::Demo),
            TOGGLE => {
                self.shown = !self.shown;
                self.focus.focused = Some(2);
                return None;
            }
            _ => {}
        }
        let origin = self.fields[0].body.trim().to_owned();
        if origin.is_empty() {
            self.message = "Podaj adres instancji.".into();
            self.focus.focused = Some(0);
            return None;
        }
        if matches!(focused, FORGOT | BROWSER) {
            return Some(LoginAction::Open {
                origin,
                path: if focused == FORGOT {
                    "/forgot-password"
                } else {
                    "/login"
                },
            });
        }
        let username = self.fields[1].body.trim().to_owned();
        if username.is_empty() || self.fields[2].body.is_empty() {
            self.message = "Podaj login lub e-mail oraz hasło.".into();
            self.focus.focused = Some(if username.is_empty() { 1 } else { 2 });
            return None;
        }
        self.busy = true;
        self.shown = false;
        self.message.clear();
        Some(LoginAction::Connect {
            origin,
            username,
            password: std::mem::take(&mut self.fields[2]).body,
        })
    }
    pub fn draw(&self, s: &mut Surface) {
        s.clear(rgb(9, 9, 11));
        let first = self.form.rect(0);
        let x = first.x;
        if let Some(scene) = self.form.scene {
            icons::login_scene(s, scene);
        }
        if let Some(top) = self.form.heading {
            icons::draw(s, "brand", x, top, 32, INK);
            draw(s, x + 39, top + 4, "Stellarr", 19, INK);
            if self.form.sticker {
                icons::welcome(s, Rect::new(x - 8, top + 44, 104, 104));
            }
            if s.height() >= 550 {
                let y = top + 50 + 106 * i32::from(self.form.sticker);
                draw(
                    s,
                    x,
                    y,
                    "Zaloguj się",
                    if s.width() <= 420 { 25 } else { 28 },
                    INK,
                );
                draw(s, x, y + 40, "Wróć do rozmów.", 15, BODY);
            }
        }
        for &(i, r) in &self.form.controls.0 {
            let focus = self.focus.focused == Some(i) && !self.busy;
            let hover = self.focus.hovered == Some(i) && !self.busy;
            let active = hover && self.focus.pressed == Some(i);
            if i <= 2 {
                let invalid = focus && !self.message.is_empty();
                let label_y = r.y
                    - match r.height {
                        34 => 19,
                        40 => 21,
                        _ => 25,
                    };
                draw(
                    s,
                    r.x,
                    label_y,
                    ["Adres instancji", "Login lub e-mail", "Hasło"][i],
                    13,
                    BODY,
                );
                if focus && !invalid {
                    s.rounded(
                        Rect::new(r.x - 3, r.y - 3, r.width + 6, r.height + 6),
                        13,
                        rgb(23, 22, 39),
                    );
                }
                s.rounded(r, 10, FIELD);
                s.border(
                    r,
                    10,
                    if focus { 2 } else { 1 },
                    if invalid {
                        rgb(242, 85, 90)
                    } else if focus {
                        BRAND
                    } else if hover {
                        rgb(75, 76, 79)
                    } else {
                        LINE
                    },
                );
                let (value, origin, caret) = self.display(i);
                let inner = self.form.inner(i);
                s.with_clip(inner, |s| {
                    if value.is_empty() && i == 0 {
                        draw(s, origin, inner.y + 1, "https://…", 15, DIM);
                    }
                    draw(s, origin, inner.y + 1, &value, 15, INK);
                    if focus {
                        s.fill(Rect::new(caret, inner.y + 1, 1, 20), INK);
                    }
                });
                continue;
            }
            let label = match i {
                TOGGLE => {
                    if self.shown {
                        "Ukryj"
                    } else {
                        "Pokaż"
                    }
                }
                FORGOT => "Nie pamiętam hasła",
                SUBMIT => {
                    if self.busy {
                        "Logowanie…"
                    } else {
                        "Zaloguj się"
                    }
                }
                DEMO => "Demo",
                _ => "Otwórz w przeglądarce",
            };
            let size = match i {
                TOGGLE | FORGOT => 13,
                SUBMIT => 16,
                _ => 14,
            };
            let color = if self.busy {
                DIM
            } else if i == FORGOT && !hover {
                LINK
            } else if i == TOGGLE && !hover {
                BODY
            } else {
                INK
            };
            let mut y = r.y;
            if i >= SUBMIT {
                let primary = i == SUBMIT;
                let edge = if primary {
                    rgb(74, 65, 161)
                } else {
                    rgb(43, 44, 49)
                };
                s.rounded(Rect { y: y + 3, ..r }, 10, edge);
                if active {
                    y += 3;
                }
                let fill = match (primary, hover, active) {
                    (true, _, true) => edge,
                    (true, true, _) => rgb(136, 128, 219),
                    (true, _, _) => BRAND,
                    (_, true, _) => rgb(39, 39, 42),
                    _ => PANEL,
                };
                s.rounded(Rect { y, ..r }, 10, fill);
                if !primary {
                    s.border(Rect { y, ..r }, 10, 1, LINE);
                }
            }
            if focus {
                s.border(Rect { y, ..r }, if i == FORGOT { 4 } else { 10 }, 1, LINK);
            }
            let tw = width(label, size) as i32;
            let left = r.x
                + if i == FORGOT {
                    r.width as i32 - tw
                } else {
                    (r.width as i32 - tw) / 2
                };
            draw(
                s,
                left,
                y + (r.height as i32 - size as i32 - 4) / 2,
                label,
                size,
                color,
            );
        }
        if !self.message.is_empty() {
            let last = self.form.rect(DEMO);
            let y = last.y + last.height as i32 + 9;
            let lines: Vec<_> = wrap(&self.message, 13, first.width.saturating_sub(16))
                .take(2)
                .collect();
            let top = y.min(s.height() as i32 - 18 * lines.len() as i32 - 6);
            s.rounded(
                Rect::new(x, top, first.width, 18 * lines.len() as u32 + 5),
                6,
                rgb(55, 20, 23),
            );
            for (i, line) in lines.iter().enumerate() {
                draw(s, x + 8, top + 2 + 18 * i as i32, line, 13, INK);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn click(login: &mut Login, id: usize) -> Option<LoginAction> {
        let r = login.form.rect(id);
        login.event(Event::Move(r.x + 1, r.y + 2));
        login.event(Event::Down);
        login.event(Event::Up)
    }
    #[test]
    fn layout_keeps_actions_in_bounds_and_retains_draft() {
        let mut login = Login::new(320, 300, String::new());
        login.event(Event::Text("https://example.test".into()));
        for (w, h) in [(320, 300), (420, 680), (1280, 800)] {
            login.resize(w, h);
            let mut list = Surface::recorder(w, h);
            login.draw(&mut list);
            assert_eq!(
                list.commands()
                    .iter()
                    .filter(|c| c.picture.is_some())
                    .count(),
                usize::from(h > 300)
            );
            for &(id, r) in &login.form.controls.0 {
                assert_eq!(r.intersection(Rect::new(0, 0, w, h)), Some(r));
                assert_eq!(login.form.controls.hit(r.x + 1, r.y + 1), Some(id));
            }
            assert!(
                matches!(click(&mut login,FORGOT),Some(LoginAction::Open{origin,path:"/forgot-password"}) if origin=="https://example.test")
            );
            assert!(matches!(
                click(&mut login, BROWSER),
                Some(LoginAction::Open { path: "/login", .. })
            ));
        }
    }
    #[test]
    fn keyboard_demo_and_password_visibility() {
        let mut login = Login::new(420, 680, String::new());
        login.event(Event::Tab { reverse: true });
        assert!(matches!(
            login.event(Event::Key(Key::Enter)),
            Some(LoginAction::Demo)
        ));
        click(&mut login, 2);
        login.event(Event::Text("żę🦀".into()));
        assert_eq!(login.display(2).0, "•••");
        click(&mut login, TOGGLE);
        assert_eq!(login.display(2).0, "żę🦀");
        login.event(Event::Blur);
        assert_eq!(login.display(2).0, "•••");
        click(&mut login, 2);
        login.event(Event::Key(Key::Delete));
        assert_eq!(login.fields[2].body, "ę🦀");
    }
}
