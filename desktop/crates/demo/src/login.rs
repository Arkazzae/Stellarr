use super::*;
use stellarr_client::{Access, Enroll, Enrollment, Recovery, social::Secret};
use stellarr_ui::icons;

pub enum LoginAction {
    Enroll(Enroll),
    Demo,
    Browser(String),
    Cancel,
    Verify(usize, String),
    SendEmail(usize),
    Connect {
        access: Access,
        origin: String,
        username: String,
        password: String,
    },
}

const TOGGLE: usize = 3;
const FORGOT: usize = 4;
const SUBMIT: usize = 5;
const BROWSER: usize = 6;
const REGISTER: usize = 7;
const PASSKEY: usize = 8;
const LANGUAGE: usize = 9;
const DEMO: usize = 10;
const LINK: Color = rgb(198, 194, 240);

struct Form {
    controls: Layout<usize, 11>,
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
            30
        };
        let (label, step, height, space) = if h < 356 {
            (19, 51, 30, 6)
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
            (
                REGISTER,
                Rect::new(right - 115, field(1).y - label, 115, 18),
            ),
            (PASSKEY, Rect::new(right - 122, field(0).y - label, 122, 18)),
            (LANGUAGE, Rect::new(right - 102, top, 102, 27)),
            (DEMO, Rect::new(right - 76, button.y, 76, button.height)),
        ]);
        Self {
            controls,
            heading: (head > 30).then_some(top),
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

#[derive(Default)]
enum Route {
    #[default]
    Login,
    Details {
        origin: String,
        founder: bool,
    },
    Register {
        email: String,
        display_name: String,
        code: Secret,
        founder: bool,
    },
    Forgot,
    Reset,
}
impl Route {
    fn title(&self) -> &'static str {
        match self {
            Self::Login => tr!("Zaloguj się", "Sign in", "Anmelden"),
            Self::Details { .. } | Self::Register { .. } => {
                tr!("Załóż konto", "Create account", "Registrieren")
            }
            Self::Forgot => tr!(
                "Odzyskaj konto",
                "Recover account",
                "Konto wiederherstellen"
            ),
            Self::Reset => tr!("Zmień hasło", "Change password", "Passwort ändern"),
        }
    }
    fn labels(&self) -> [&'static str; 3] {
        match self {
            Self::Login => [
                tr!("Adres instancji", "Instance URL", "Instanz-URL"),
                tr!("Login lub e-mail", "Username or email", "Name oder E-Mail"),
                tr!("Hasło", "Password", "Passwort"),
            ],
            Self::Details { founder, .. } => [
                tr!("E-mail", "Email", "E-Mail"),
                tr!("Wyświetlana nazwa", "Display name", "Anzeigename"),
                if *founder {
                    tr!("Kod konfiguracji", "Setup code", "Einrichtungscode")
                } else {
                    tr!(
                        "Kod lub link zaproszenia",
                        "Invite code or link",
                        "Einladungscode oder Link"
                    )
                },
            ],
            Self::Register { .. } => [
                tr!("Adres instancji", "Instance URL", "Instanz-URL"),
                tr!("Nazwa użytkownika", "Username", "Benutzername"),
                tr!("Hasło", "Password", "Passwort"),
            ],
            Self::Forgot => [
                tr!("Adres instancji", "Instance URL", "Instanz-URL"),
                tr!("E-mail", "Email", "E-Mail"),
                "",
            ],
            Self::Reset => [
                tr!("Adres instancji", "Instance URL", "Instanz-URL"),
                tr!(
                    "Link lub token z poczty",
                    "Email link or token",
                    "Link oder Token aus der E-Mail"
                ),
                tr!("Nowe hasło", "New password", "Neues Passwort"),
            ],
        }
    }
}

pub struct Login {
    pub(super) access_scope: u64,
    route: Route,
    fields: [Draft; 3],
    form: Form,
    focus: Focus<usize>,
    busy: bool,
    browser: bool,
    enrollment: Option<Enrollment>,
    code_page: usize,
    methods: Vec<(String, bool)>,
    key_available: bool,
    method: usize,
    message: String,
    shown: bool,
    pointer: i32,
}
impl Drop for Login {
    fn drop(&mut self) {
        stellarr_ui::text::clear_cache();
    }
}

impl Login {
    pub fn new(w: u32, h: u32, origin: String) -> Self {
        let mut fields: [Draft; 3] = Default::default();
        let focused = Some(usize::from(!origin.is_empty()));
        fields[0].caret = origin.len();
        fields[0].body = origin;
        Self {
            access_scope: accessibility::fresh_scope(),
            fields,
            route: Route::Login,
            form: Form::new(w, h),
            focus: Focus {
                focused,
                ..Default::default()
            },
            busy: false,
            browser: false,
            enrollment: None,
            code_page: 0,
            methods: vec![],
            key_available: false,
            method: 0,
            message: String::new(),
            shown: false,
            pointer: 0,
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) {
        self.form = Form::new(w, h);
        if matches!(self.enrollment, Some(Enrollment::Key(_))) {
            self.code_page = 0;
        }
        self.focus.pressed = None;
        self.focus.hovered = None;
    }
    fn page(&mut self, route: Route, origin: String) {
        stellarr_ui::text::clear_cache();
        self.fields = Default::default();
        self.fields[0].caret = origin.len();
        self.fields[0].body = origin;
        self.focus = Focus {
            focused: Some(usize::from(!self.fields[0].body.is_empty())),
            ..Default::default()
        };
        self.access_scope = accessibility::fresh_scope();
        self.route = route;
        self.shown = false;
        self.message.clear();
        self.busy = false;
    }
    fn back(&mut self) {
        let origin = match &self.route {
            Route::Details { origin, .. } => origin.clone(),
            _ => self.fields[0].body.clone(),
        };
        self.page(Route::Login, origin);
    }
    pub fn recovery(&mut self, result: Recovery) {
        self.back();
        match result {
            Recovery::Requested => {
                self.route = Route::Reset;
                self.message = tr!(
                    "Jeśli konto istnieje, sprawdź pocztę.",
                    "If the account exists, check your email.",
                    "Falls das Konto existiert, prüfe deine E-Mails."
                )
                .into()
            }
            Recovery::Reset => {
                self.message = tr!(
                    "Hasło zmienione. Zaloguj się.",
                    "Password changed. Sign in.",
                    "Passwort geändert. Melde dich an."
                )
                .into()
            }
        }
    }
    pub fn enrollment(&mut self, state: Enrollment) {
        stellarr_ui::text::clear_cache();
        self.fields[2] = Draft::default();
        self.shown = false;
        self.challenge(vec![(
            tr!("Konfiguracja MFA", "Set up MFA", "MFA einrichten").into(),
            false,
        )]);
        self.focus.focused = Some(match state {
            Enrollment::Enter(_) => 2,
            _ => SUBMIT,
        });
        self.code_page = 0;
        self.enrollment = Some(state);
    }
    pub fn challenge_with_key(&mut self, methods: Vec<(String, bool)>) {
        self.challenge(methods);
        self.key_available = true;
        self.focus.focused = Some(PASSKEY);
    }
    pub fn challenge(&mut self, methods: Vec<(String, bool)>) {
        stellarr_ui::text::clear_cache();
        self.shown = false;
        drop(Secret::new(std::mem::take(&mut self.fields[2]).body));
        self.key_available = false;
        self.methods = methods;
        self.method = 0;
        self.challenge_message("");
    }
    pub fn challenge_message(&mut self, message: &str) {
        self.busy = false;
        self.message = message.to_owned();
        self.focus = Focus {
            focused: Some(2),
            ..Default::default()
        };
    }
    pub fn error(&mut self, msg: &str) {
        stellarr_ui::text::clear_cache();
        if matches!(self.enrollment, Some(Enrollment::Key(_))) {
            drop(Secret::new(std::mem::take(&mut self.fields[2]).body));
        }
        self.browser = false;
        self.methods.clear();
        self.key_available = false;
        self.enrollment = None;
        self.fields[2] = Draft::default();
        self.shown = false;
        self.focus = Focus::default();
        self.busy = false;
        self.message = msg.into();
        self.focus.focused = Some(
            self.fields
                .iter()
                .position(|f| f.body.is_empty())
                .unwrap_or(2),
        );
    }
    fn enabled(&self, i: usize) -> bool {
        if i == LANGUAGE {
            return self.methods.is_empty() && !self.busy;
        }
        if matches!(self.enrollment, Some(Enrollment::Save(_))) {
            return !self.busy && i == SUBMIT;
        }
        if matches!(self.enrollment, Some(Enrollment::Key(_))) {
            return !self.busy
                && (matches!(i, SUBMIT | BROWSER) || (cfg!(target_os = "linux") && i == 2));
        }
        if let Some(Enrollment::Choose { email, passkey }) = self.enrollment {
            return !self.busy
                && (matches!(i, SUBMIT | BROWSER) || (email && i == 1) || (passkey && i == 2));
        }
        if self.busy {
            return i == BROWSER;
        }
        if self.methods.is_empty() {
            if !matches!(self.route, Route::Login) {
                return match i {
                    0 => !matches!(self.route, Route::Register { .. } | Route::Reset),
                    1 | SUBMIT | BROWSER => true,
                    2 | TOGGLE => !matches!(self.route, Route::Forgot),
                    REGISTER => matches!(self.route, Route::Details { .. } | Route::Forgot),
                    _ => false,
                };
            }
            return true;
        }
        match i {
            PASSKEY => self.key_available,
            0 => self.methods.len() > 1,
            1 => self.methods[self.method].1,
            2 | SUBMIT | BROWSER => true,
            _ => false,
        }
    }
    pub fn cursor(&self) -> Cursor {
        match self.focus.hovered {
            Some(i @ 0..=2) if i == 2 || self.methods.is_empty() => Cursor::Text,
            Some(_) => Cursor::Pointer,
            None => Cursor::Default,
        }
    }
    fn display(&self, i: usize) -> (String, i32, i32) {
        let f = &self.fields[i];
        let (value, at) =
            if (i == 2 && !self.shown) || (i == 1 && matches!(self.route, Route::Reset)) {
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
        if self.busy || !self.methods.is_empty() || i >= 2 {
            return None;
        }
        Some((self.display(i).2, self.form.inner(i).y + 22))
    }
    fn place_caret(&mut self, i: usize) {
        let (text, x, _) = self.display(i);
        let at = caret_at(&text, 15, self.pointer.saturating_sub(x).max(0) as u32);
        let f = &mut self.fields[i];
        f.caret = if (i == 2 && !self.shown) || (i == 1 && matches!(self.route, Route::Reset)) {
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
        if self.enrollment.is_some()
            && self.busy
            && !matches!(self.enrollment, Some(Enrollment::Key(_)))
        {
            return None;
        }
        if matches!(self.enrollment, Some(Enrollment::Save(_)))
            && matches!(event, Event::Key(Key::Escape))
        {
            return None;
        }
        if (self.busy || !self.methods.is_empty()) && matches!(event, Event::Key(Key::Escape)) {
            self.error("");
            return Some(LoginAction::Cancel);
        }
        match event {
            Event::Move(x, y) => {
                self.pointer = x;
                self.focus.hovered = self.form.controls.hit(x, y).filter(|&i| self.enabled(i));
            }
            Event::Leave => self.focus.hovered = None,
            Event::Down => {
                self.focus.press();
                if let Some(i @ 0..=2) = self.focus.focused
                    && (self.methods.is_empty() || i == 2)
                {
                    self.place_caret(i);
                }
            }
            Event::Up => {
                let i = self.focus.release()?;
                if i == 2 && matches!(self.enrollment, Some(Enrollment::Key(_))) {
                    return None;
                }
                if i >= TOGGLE || !self.methods.is_empty() {
                    return self.activate();
                }
            }
            Event::Tab { reverse } => loop {
                self.focus.focused = self.form.controls.next(self.focus.focused, reverse);
                if self.focus.focused.is_none_or(|i| self.enabled(i)) {
                    break;
                }
            },
            Event::Key(Key::Enter) => return self.activate(),
            Event::Key(Key::Escape) if !matches!(self.route, Route::Login) => self.back(),
            Event::Key(Key::Escape) => {
                self.fields[2] = Draft::default();
                self.shown = false;
                self.focus.focused = Some(0);
                self.message.clear();
            }
            Event::Key(key) => {
                if self.busy || (!self.methods.is_empty() && self.focus.focused != Some(2)) {
                    return None;
                }
                self.fields.get_mut(self.focus.focused?)?.edit(key);
                self.message.clear();
            }
            Event::Text(mut value) => {
                let i = self.focus.focused?;
                if (i >= TOGGLE || (!self.methods.is_empty() && i != 2)) && value == " " {
                    return self.activate();
                }
                if self.busy || (!self.methods.is_empty() && i != 2) {
                    return None;
                }
                let field = self.fields.get_mut(i)?;
                value.retain(|c| !c.is_control());
                if field.body.len() + value.len() > 4096 {
                    self.message = tr!("Za długi tekst", "Text too long", "Text zu lang").into();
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
    fn more_origin(&self) -> bool {
        matches!(&self.enrollment,Some(Enrollment::Key(origin))
          if wrap(origin,13,self.form.rect(0).width).nth(self.code_page+4).is_some())
    }
    fn activate(&mut self) -> Option<LoginAction> {
        let focused = self.focus.focused?;
        if !self.enabled(focused) {
            return None;
        }
        if focused == LANGUAGE {
            use language::Locale::*;
            language::sign_in(match language::current() {
                Pl => En,
                En => De,
                De => Pl,
            });
            self.message.clear();
            return None;
        }
        if focused == BROWSER && (self.busy || !self.methods.is_empty()) {
            self.error("");
            return Some(LoginAction::Cancel);
        }
        if let Some(enrollment) = &self.enrollment {
            let command = match enrollment {
                Enrollment::Key(_) if self.more_origin() => {
                    self.code_page += 4;
                    return None;
                }
                Enrollment::Key(_) => Some(Enroll::UseKey(Secret::new(
                    std::mem::take(&mut self.fields[2]).body,
                ))),
                Enrollment::Choose { passkey: true, .. } if focused == 2 => Some(Enroll::Passkey),
                Enrollment::Choose { .. } => Some(Enroll::Start {
                    email: focused == 1,
                }),
                Enrollment::Save(codes) if self.code_page + 5 < codes.len() => {
                    self.code_page += 5;
                    return None;
                }
                Enrollment::Save(_) => Some(Enroll::Acknowledge),
                _ => None,
            };
            if let Some(command) = command {
                self.busy = true;
                return Some(LoginAction::Enroll(command));
            }
        }
        if focused == PASSKEY && self.key_available {
            self.busy = true;
            self.shown = false;
            self.fields[2] = Draft::default();
            return Some(LoginAction::Enroll(Enroll::Passkey));
        }
        if !self.methods.is_empty() {
            self.shown = false;
            self.message.clear();
            let code = std::mem::take(&mut self.fields[2]).body;
            if focused == 0 {
                self.method = (self.method + 1) % self.methods.len();
                return None;
            }
            if focused != 1 && code.trim().is_empty() {
                self.focus.focused = Some(2);
                self.message = tr!("Wpisz kod.", "Enter the code.", "Gib den Code ein.").into();
                return None;
            }
            self.busy = true;
            self.focus = Focus::default();
            return Some(if focused == 1 {
                LoginAction::SendEmail(self.method)
            } else {
                LoginAction::Verify(self.method, code.trim().into())
            });
        }
        match focused {
            DEMO => return Some(LoginAction::Demo),
            TOGGLE => {
                self.shown = !self.shown;
                if !self.shown {
                    stellarr_ui::text::clear_cache();
                }
                self.focus.focused = Some(2);
                return None;
            }
            _ => {}
        }
        if !matches!(self.route, Route::Login) {
            if focused == BROWSER {
                self.back();
                return None;
            }
            if let Route::Details { origin, founder } = &mut self.route {
                if focused == REGISTER {
                    *founder = !*founder;
                    self.fields[2] = Draft::default();
                    self.shown = false;
                    return None;
                }
                let email = self.fields[0].body.trim().to_owned();
                let display_name = self.fields[1].body.trim().to_owned();
                if !email.contains('@')
                    || display_name.is_empty()
                    || self.fields[2].body.trim().is_empty()
                {
                    self.message = tr!(
                        "Uzupełnij dane i kod.",
                        "Enter your details and code.",
                        "Gib deine Daten und den Code ein."
                    )
                    .into();
                    return None;
                }
                let code = Secret::new(std::mem::take(&mut self.fields[2]).body);
                let next = Route::Register {
                    email,
                    display_name,
                    code,
                    founder: *founder,
                };
                let origin = origin.clone();
                self.page(next, origin);
                return None;
            }
        }
        let origin = self.fields[0].body.trim().to_owned();
        if origin.is_empty() {
            self.message = tr!(
                "Podaj adres instancji.",
                "Enter the instance URL.",
                "Gib die Instanz-URL ein."
            )
            .into();
            self.focus.focused = Some(0);
            return None;
        }
        if focused == PASSKEY {
            self.busy = true;
            self.shown = false;
            self.fields[2] = Draft::default();
            self.focus = Focus::default();
            self.message.clear();
            return Some(LoginAction::Connect {
                access: Access::Passkey,
                origin,
                username: String::new(),
                password: String::new(),
            });
        }
        if focused == BROWSER {
            self.busy = true;
            self.browser = true;
            self.shown = false;
            self.fields[2] = Draft::default();
            self.focus = Focus::default();
            self.message.clear();
            return Some(LoginAction::Browser(origin));
        }
        if matches!(focused, FORGOT | REGISTER) {
            match self.route {
                Route::Forgot => self.page(Route::Reset, origin),
                _ if focused == FORGOT => self.page(Route::Forgot, origin),
                _ => self.page(
                    Route::Details {
                        origin,
                        founder: false,
                    },
                    String::new(),
                ),
            }
            return None;
        }
        if matches!(self.route, Route::Forgot) {
            let email = self.fields[1].body.trim().to_string();
            if !email.contains('@') {
                self.message = tr!(
                    "Wpisz adres e-mail.",
                    "Enter your email.",
                    "Gib deine E-Mail-Adresse ein."
                )
                .into();
                return None;
            }
            self.busy = true;
            return Some(LoginAction::Connect {
                origin,
                username: String::new(),
                password: String::new(),
                access: Access::Forgot { email },
            });
        }
        let username = self.fields[1].body.trim().to_owned();
        if username.is_empty() || self.fields[2].body.is_empty() {
            self.message = tr!(
                "Uzupełnij oba pola.",
                "Fill in both fields.",
                "Fülle beide Felder aus."
            )
            .into();
            self.focus.focused = Some(if username.is_empty() { 1 } else { 2 });
            return None;
        }
        self.busy = true;
        self.shown = false;
        self.message.clear();
        self.focus = Focus::default();
        let access = match std::mem::take(&mut self.route) {
            Route::Register {
                email,
                display_name,
                code,
                founder,
            } => Access::Register {
                email,
                display_name,
                code,
                founder,
            },
            Route::Reset => {
                self.fields[1] = Draft::default();
                Access::Reset {
                    token: Secret::new(username.clone()),
                }
            }
            _ => Access::Password,
        };
        let username = if matches!(access, Access::Reset { .. }) {
            String::new()
        } else {
            username
        };
        Some(LoginAction::Connect {
            access,
            origin,
            username,
            password: std::mem::take(&mut self.fields[2]).body,
        })
    }
    fn button_label(&self, i: usize, mfa: bool) -> &'static str {
        match i {
            TOGGLE => {
                if self.shown {
                    tr!("Ukryj", "Hide", "Aus")
                } else {
                    tr!("Pokaż", "Show", "Zeigen")
                }
            }
            PASSKEY => tr!("Klucz dostępu", "Passkey", "Passkey"),
            SUBMIT if self.more_origin() => tr!(
                "Dalsza część adresu",
                "Show more of the URL",
                "Weitere Adresszeilen"
            ),
            SUBMIT if matches!(self.enrollment, Some(Enrollment::Key(_))) => {
                if self.busy {
                    tr!(
                        "Potwierdź na kluczu…",
                        "Confirm on your key…",
                        "Am Schlüssel bestätigen…"
                    )
                } else {
                    tr!("Użyj klucza", "Use key", "Schlüssel verwenden")
                }
            }
            FORGOT => tr!(
                "Nie pamiętam hasła",
                "Forgot password?",
                "Passwort vergessen?"
            ),
            REGISTER => match self.route {
                Route::Details { founder: true, .. } => {
                    tr!("Zaproszenie", "Invitation", "Einladung")
                }
                Route::Details { founder: false, .. } => {
                    tr!("Pierwsze konto", "First account", "Erstes Konto")
                }
                Route::Forgot => tr!("Mam link", "I have a link", "Link vorhanden"),
                _ => tr!("Załóż konto", "Create account", "Registrieren"),
            },
            BROWSER if !matches!(self.route, Route::Login) => tr!("Wróć", "Back", "Zurück"),
            SUBMIT if !self.busy && !matches!(self.route, Route::Login) => match self.route {
                Route::Details { .. } => tr!("Dalej", "Next", "Weiter"),
                Route::Forgot => tr!("Wyślij link", "Send link", "Link senden"),
                _ => self.route.title(),
            },
            BROWSER if self.busy || mfa => tr!("Anuluj", "Cancel", "Abbrechen"),
            SUBMIT if matches!(self.enrollment, Some(Enrollment::Choose { .. })) => {
                tr!("Użyj aplikacji TOTP", "Use a TOTP app", "TOTP-App nutzen")
            }
            SUBMIT if self.browser => tr!(
                "Potwierdź w przeglądarce…",
                "Confirm in your browser…",
                "Im Browser bestätigen…"
            ),
            SUBMIT if mfa && !self.busy => {
                tr!("Potwierdź kod", "Verify code", "Code bestätigen")
            }
            SUBMIT => {
                if self.busy {
                    tr!("Logowanie…", "Signing in…", "Anmeldung…")
                } else {
                    tr!("Zaloguj się", "Sign in", "Anmelden")
                }
            }
            DEMO => "Demo",
            _ => tr!("SSO w przeglądarce", "SSO in browser", "SSO im Browser"),
        }
    }

    pub(super) fn accessible_login(&self, tree: &mut accessibility::Snapshot) {
        use accesskit::Role;
        if self.enrollment.is_some() || !self.methods.is_empty() {
            return;
        }
        for (i, mut rect) in self.form.controls.0 {
            if !self.enabled(i) {
                continue;
            }
            let (role, label) = match i {
                0..=2 => {
                    let sensitive = i == 2 || matches!(self.route, Route::Reset) && i == 1;
                    if i == 2 {
                        rect.width -= self.form.rect(TOGGLE).width;
                    }
                    (
                        if sensitive {
                            Role::PasswordInput
                        } else {
                            Role::TextInput
                        },
                        self.route.labels()[i],
                    )
                }
                LANGUAGE => (Role::Button, language::current().name()),
                _ => (Role::Button, self.button_label(i, false)),
            };
            if self.busy && i == BROWSER {
                rect.width = self.form.rect(0).width;
            }
            tree.control(
                accessibility::Target::Login(i),
                rect,
                role,
                label,
                self.focus.focused == Some(i),
            );
        }
    }

    pub(super) fn focus_login(&mut self, i: usize) {
        self.focus.focused = Some(i);
        self.focus.pressed = None;
    }

    pub fn draw(&self, s: &mut Surface) {
        s.clear(rgb(9, 9, 11));
        let first = self.form.rect(0);
        let x = first.x;
        if let Some(Enrollment::Save(codes)) = &self.enrollment {
            let r = self.form.rect(SUBMIT);
            let y = (r.y - 166).max(0);
            draw(
                s,
                x,
                y,
                tr!(
                    "Zapisz kody zapasowe MFA",
                    "Save your MFA backup codes",
                    "MFA-Ersatzcodes speichern"
                ),
                15,
                INK,
            );
            for (i, code) in codes.iter().skip(self.code_page).take(5).enumerate() {
                let top = y + 20 + i as i32 * 29;
                draw(s, x, top, &format!("{}.", self.code_page + i + 1), 12, BODY);
                for (line, chunk) in code.reveal().as_bytes().chunks(16).enumerate() {
                    draw(
                        s,
                        x + 25,
                        top + line as i32 * 13,
                        std::str::from_utf8(chunk).unwrap_or_default(),
                        12,
                        LINK,
                    );
                }
            }
            s.rounded(r, 8, BRAND);
            draw(
                s,
                x + 10,
                r.y + 8,
                if self.code_page + 5 < codes.len() {
                    tr!("Dalej · kolejne kody", "Show more codes", "Weitere Codes")
                } else {
                    tr!(
                        "Zapisano wszystkie kody",
                        "I saved all codes",
                        "Alle Codes gespeichert"
                    )
                },
                14,
                INK,
            );
            return;
        }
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
                    if self.methods.is_empty() {
                        self.route.title()
                    } else {
                        tr!("Weryfikacja", "Verification", "Bestätigung")
                    },
                    if s.width() <= 420 { 25 } else { 28 },
                    INK,
                );
                let subtitle = match self.route {
                    Route::Login if self.methods.is_empty() => tr!(
                        "Wróć do rozmów.",
                        "Get back to your chats.",
                        "Zurück zu deinen Chats."
                    ),
                    Route::Login => tr!(
                        "Potwierdź swoją tożsamość.",
                        "Verify your identity.",
                        "Bestätige deine Identität."
                    ),
                    Route::Details { .. } => tr!(
                        "Krok 1 z 2 · Dane konta",
                        "Step 1 of 2 · Account details",
                        "Schritt 1 von 2 · Kontodaten"
                    ),
                    Route::Register { .. } => tr!(
                        "Krok 2 z 2 · Login i hasło",
                        "Step 2 of 2 · Sign-in details",
                        "Schritt 2 von 2 · Anmeldedaten"
                    ),
                    _ => tr!(
                        "Użyj adresu e-mail powiązanego z kontem.",
                        "Use your account email.",
                        "Nutze die E-Mail-Adresse deines Kontos."
                    ),
                };
                draw(s, x, y + 40, subtitle, 14, BODY);
            }
        }
        for &(i, r) in &self.form.controls.0 {
            if i == LANGUAGE {
                if self.enabled(i) {
                    s.rounded(r, 8, PANEL);
                    s.border(
                        r,
                        8,
                        1,
                        if self.focus.focused == Some(i) || self.focus.hovered == Some(i) {
                            LINK
                        } else {
                            LINE
                        },
                    );
                    draw(s, r.x + 10, r.y + 4, language::current().name(), 13, INK);
                    icons::draw(s, "language", r.x + 80, r.y + 6, 15, BODY);
                }
                continue;
            }
            let mfa = !self.methods.is_empty();
            if (i == PASSKEY && !self.enabled(i)) || (mfa && i == TOGGLE) {
                continue;
            }
            if let Some(Enrollment::Key(origin)) = &self.enrollment
                && !matches!(i, SUBMIT | BROWSER)
                && !(i == 2 && cfg!(target_os = "linux"))
            {
                if i == 0 {
                    draw(
                        s,
                        x,
                        r.y,
                        tr!(
                            "Klucz dostępu · sprawdź adres",
                            "Passkey · Check the URL",
                            "Passkey · Adresse prüfen"
                        ),
                        15,
                        INK,
                    );
                    for (n, line) in wrap(origin, 13, r.width)
                        .skip(self.code_page)
                        .take(4)
                        .enumerate()
                    {
                        draw(s, x, r.y + 23 + n as i32 * 16, line, 13, LINK);
                    }
                }
                continue;
            }
            if !mfa
                && !matches!(self.route, Route::Login)
                && (matches!(i, FORGOT | DEMO)
                    || i == REGISTER && !self.enabled(i)
                    || matches!(self.route, Route::Forgot) && matches!(i, 2 | TOGGLE))
            {
                continue;
            }
            if (mfa || self.busy) && matches!(i, FORGOT | REGISTER | DEMO) {
                continue;
            }
            let r = if i == BROWSER && (mfa || self.busy) {
                Rect {
                    width: first.width,
                    ..r
                }
            } else {
                r
            };
            let focus = self.focus.focused == Some(i) && self.enabled(i);
            let hover = self.focus.hovered == Some(i) && self.enabled(i);
            let active = hover && self.focus.pressed == Some(i);
            if let Some(Enrollment::Choose { email, passkey }) = &self.enrollment
                && !matches!(i, SUBMIT | BROWSER)
            {
                if i == 0 {
                    draw(
                        s,
                        x,
                        r.y,
                        tr!(
                            "Włącz weryfikację dwuetapową",
                            "Enable two-step login",
                            "Zwei-Schritt-Anmeldung aktivieren"
                        ),
                        15,
                        INK,
                    );
                }
                if i == 2 && *passkey {
                    s.rounded(r, 8, FIELD);
                    draw(
                        s,
                        x + 10,
                        r.y + 8,
                        tr!("Dodaj klucz dostępu", "Add a passkey", "Passkey hinzufügen"),
                        14,
                        LINK,
                    );
                }
                if i == 1 && *email {
                    s.rounded(r, 8, FIELD);
                    draw(
                        s,
                        x + 10,
                        r.y + 8,
                        tr!(
                            "Wyślij kod e-mailem",
                            "Email me a code",
                            "Code per E-Mail senden"
                        ),
                        14,
                        LINK,
                    );
                }
                continue;
            }
            if let Some(Enrollment::Enter(secret)) = &self.enrollment
                && i < 2
            {
                if i == 0 {
                    if let Some(secret) = secret {
                        draw(
                            s,
                            x,
                            r.y,
                            tr!(
                                "Dodaj klucz w aplikacji TOTP",
                                "Add the key to your TOTP app",
                                "Schlüssel in der TOTP-App eintragen"
                            ),
                            14,
                            INK,
                        );
                        draw(s, x, r.y + 24, &secret.reveal()[..16], 15, LINK);
                        draw(s, x, r.y + 45, &secret.reveal()[16..], 15, LINK);
                    } else {
                        draw(
                            s,
                            x,
                            r.y,
                            tr!(
                                "Sprawdź pocztę i wpisz kod.",
                                "Check your email and enter the code.",
                                "Prüfe deine E-Mails und gib den Code ein."
                            ),
                            14,
                            INK,
                        )
                    }
                }
                continue;
            }
            if mfa && i < 2 {
                let (method, email) = &self.methods[self.method];
                let label = if i == 0 {
                    if self.methods.len() > 1 {
                        tr!("Zmień metodę", "Change method", "Methode ändern")
                    } else {
                        tr!("Metoda", "Method", "Methode")
                    }
                } else if *email {
                    tr!(
                        "Wyślij kod e-mailem",
                        "Email me a code",
                        "Code per E-Mail senden"
                    )
                } else {
                    continue;
                };
                s.rounded(r, 10, FIELD);
                s.border(r, 10, 1, if focus || hover { LINK } else { LINE });
                let inner = self.form.inner(i);
                if i == 0 {
                    draw(s, r.x, r.y - 19, label, 13, BODY);
                }
                s.with_clip(inner, |s| {
                    draw(
                        s,
                        inner.x,
                        inner.y + 1,
                        if i == 0 { method } else { label },
                        15,
                        LINK,
                    )
                });
                continue;
            }
            if i <= 2 {
                let invalid = focus && !self.message.is_empty();
                let label_y = r.y
                    - match r.height {
                        30 => 19,
                        40 => 21,
                        _ => 25,
                    };
                draw(
                    s,
                    r.x,
                    label_y,
                    if matches!(self.enrollment, Some(Enrollment::Key(_))) {
                        tr!(
                            "PIN klucza (puste dla biometrii)",
                            "Key PIN (leave blank for biometrics)",
                            "Schlüssel-PIN (leer für Biometrie)"
                        )
                    } else if mfa {
                        tr!("Kod weryfikacyjny", "Verification code", "Bestätigungscode")
                    } else {
                        self.route.labels()[i]
                    },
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
                    if value.is_empty() && i == 0 && !matches!(self.route, Route::Details { .. }) {
                        draw(s, origin, inner.y + 1, "https://…", 15, DIM);
                    }
                    draw(s, origin, inner.y + 1, &value, 15, INK);
                    if focus {
                        s.fill(Rect::new(caret, inner.y + 1, 1, 20), INK);
                    }
                });
                continue;
            }
            let label = self.button_label(i, mfa);
            let size = match i {
                TOGGLE | FORGOT | REGISTER | PASSKEY => 13,
                SUBMIT => 16,
                _ => 14,
            };
            let color = if self.busy && i != BROWSER {
                DIM
            } else if matches!(i, FORGOT | REGISTER | PASSKEY) && !hover {
                LINK
            } else if i == TOGGLE && !hover {
                BODY
            } else {
                INK
            };
            let mut y = r.y;
            if i >= SUBMIT && !matches!(i, REGISTER | PASSKEY) {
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
                s.border(
                    Rect { y, ..r },
                    if matches!(i, FORGOT | REGISTER | PASSKEY) {
                        4
                    } else {
                        10
                    },
                    1,
                    LINK,
                );
            }
            let tw = width(label, size) as i32;
            let left = r.x
                + if matches!(i, FORGOT | REGISTER | PASSKEY) {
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
    fn enrollment_requires_explicit_choice_and_backup_acknowledgment() {
        use stellarr_client::social::Secret;
        let mut login = Login::new(320, 300, String::new());
        login.enrollment(Enrollment::Choose {
            email: true,
            passkey: true,
        });
        assert!(matches!(
            click(&mut login, 1),
            Some(LoginAction::Enroll(Enroll::Start { email: true }))
        ));
        login.enrollment(Enrollment::Enter(None));
        login.event(Event::Text("123456".into()));
        assert!(
            matches!(login.event(Event::Key(Key::Enter)),Some(LoginAction::Verify(0,code)) if code=="123456")
        );
        login.enrollment(Enrollment::Save(vec![Secret::new("A".repeat(31)); 10]));
        assert!(login.event(Event::Key(Key::Escape)).is_none());
        let mut surface = Surface::new(320, 300);
        login.draw(&mut surface);
        assert!(click(&mut login, SUBMIT).is_none());
        login.draw(&mut surface);
        assert!(matches!(
            click(&mut login, SUBMIT),
            Some(LoginAction::Enroll(Enroll::Acknowledge))
        ));
        login.error("");
        assert!(login.enrollment.is_none());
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
            assert!(click(&mut login, FORGOT).is_none() && matches!(login.route, Route::Forgot));
            click(&mut login, BROWSER);
            assert!(matches!(
                click(&mut login, BROWSER),
                Some(LoginAction::Browser(_))
            ));
            assert!(matches!(
                click(&mut login, BROWSER),
                Some(LoginAction::Cancel)
            ));
        }
    }
    #[test]
    fn challenge_routes_email_and_recovery_and_clears_code() {
        let mut login = Login::new(320, 300, "https://example.test".into());
        click(&mut login, REGISTER);
        assert!(matches!(login.route, Route::Details { .. }));
        click(&mut login, BROWSER);
        login.shown = true;
        login.fields[2].body = "previous".into();
        login.challenge(vec![("Email".into(), true), ("Recovery".into(), false)]);
        assert!(login.fields[2].body.is_empty());
        assert!(!login.enabled(TOGGLE));
        assert!(matches!(
            click(&mut login, 1),
            Some(LoginAction::SendEmail(0))
        ));
        login.challenge_message("Sent");
        login.event(Event::Text("123456".into()));
        assert_eq!(login.display(2).0, "••••••");
        click(&mut login, 0);
        assert!(login.fields[2].body.is_empty());
        click(&mut login, 2);
        login.event(Event::Text("abcd-1234".into()));
        assert!(
            matches!(login.event(Event::Key(Key::Enter)),Some(LoginAction::Verify(1,code)) if code=="abcd-1234")
        );
        assert!(login.fields[2].body.is_empty());
        assert!(matches!(
            login.event(Event::Key(Key::Escape)),
            Some(LoginAction::Cancel)
        ));
        assert!(login.methods.is_empty());
    }
    #[test]
    fn native_passkey_prompts_are_explicit_and_never_send_passwords() {
        let origin = "https://chat.example";
        let mut login = Login::new(320, 300, origin.into());
        click(&mut login, 2);
        login.event(Event::Text("unused".into()));
        assert!(
            matches!(click(&mut login,PASSKEY),Some(LoginAction::Connect{access:Access::Passkey,password,..}) if password.is_empty())
        );
        assert!(login.fields[2].body.is_empty());
        login.enrollment(Enrollment::Choose {
            email: false,
            passkey: true,
        });
        assert!(matches!(
            click(&mut login, 2),
            Some(LoginAction::Enroll(Enroll::Passkey))
        ));
        login.enrollment(Enrollment::Key(origin.into()));
        assert!(!login.enabled(TOGGLE));
        assert!(matches!(
            click(&mut login, SUBMIT),
            Some(LoginAction::Enroll(Enroll::UseKey(_)))
        ));
        let mut login = Login::new(320, 300, origin.into());
        login.challenge_with_key(vec![("Kod zapasowy".into(), false)]);
        assert!(matches!(
            click(&mut login, PASSKEY),
            Some(LoginAction::Enroll(Enroll::Passkey))
        ));
    }
    #[test]
    fn narrow_prompt_requires_every_line_of_the_origin_before_authentication() {
        let origin = format!(
            "https://{}example.test:8443",
            format!("{}.", "m".repeat(48)).repeat(4)
        );
        let mut login = Login::new(320, 300, origin.clone());
        login.enrollment(Enrollment::Key(origin.clone()));
        assert!(login.more_origin());
        let mut shown = String::new();
        loop {
            let width = login.form.rect(0).width;
            for line in wrap(&origin, 13, width).skip(login.code_page).take(4) {
                assert!(super::width(line, 13) <= width);
                shown.push_str(line);
            }
            if !login.more_origin() {
                break;
            }
            assert!(click(&mut login, SUBMIT).is_none());
        }
        assert_eq!(shown, origin);
        assert!(matches!(
            click(&mut login, SUBMIT),
            Some(LoginAction::Enroll(Enroll::UseKey(_)))
        ));
    }
    #[test]
    fn language_picker_keeps_credentials_and_changes_labels_at_minimum_size() {
        let mut login = Login::new(320, 300, String::new());
        login.event(Event::Text("https://example.test".into()));
        for title in ["Sign in", "Anmelden", "Zaloguj się"] {
            click(&mut login, LANGUAGE);
            assert_eq!(login.route.title(), title);
            assert_eq!(login.fields[0].body, "https://example.test");
            assert!(
                login
                    .form
                    .rect(LANGUAGE)
                    .intersection(login.form.rect(PASSKEY))
                    .is_none()
            );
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
    #[test]
    fn register_and_reset_keep_origin_and_hide_credentials() {
        let mut login = Login::new(320, 300, "https://example.test".into());
        click(&mut login, REGISTER);
        for (i, text) in ["qa@example.test", "QA User", "invite"].iter().enumerate() {
            click(&mut login, i);
            login.event(Event::Text(text.to_string()));
        }
        click(&mut login, SUBMIT);
        assert!(matches!(login.route, Route::Register { .. }));
        for (i, text) in [(1, "qauser"), (2, "pw")] {
            click(&mut login, i);
            login.event(Event::Text(text.into()));
        }
        assert!(
            matches!(click(&mut login,SUBMIT),Some(LoginAction::Connect{access:Access::Register{email,code,..},origin,..}) if origin=="https://example.test" && email=="qa@example.test" && code.reveal()=="invite")
        );
        login.error("");
        click(&mut login, FORGOT);
        click(&mut login, REGISTER);
        login.event(Event::Text("dummy".into()));
        assert_eq!(login.display(1).0, "•••••");
        click(&mut login, 2);
        login.event(Event::Text("new password".into()));
        assert!(
            matches!(click(&mut login,SUBMIT),Some(LoginAction::Connect{access:Access::Reset{token},..}) if token.reveal()=="dummy")
        );
        assert!(login.fields[1].body.is_empty());
    }
    #[test]
    #[ignore = "measures the first sign-in frame; run with --nocapture"]
    fn first_frame_cost() {
        use std::time::{Duration, Instant};
        let mut samples: Vec<[Duration; 3]> = Vec::new();
        for _ in 0..111 {
            let start = Instant::now();
            let login = Login::new(1280, 800, String::new());
            let built = start.elapsed();
            let mut list = Surface::recorder(1280, 800);
            login.draw(&mut list);
            let recorded = start.elapsed();
            let mut cpu = Surface::new(1280, 800);
            login.draw(&mut cpu);
            samples.push([built, recorded - built, start.elapsed() - recorded]);
        }
        let cold = samples.remove(0);
        samples.drain(..10);
        for (i, name) in ["construct", "record", "cpu draw"].iter().enumerate() {
            let mut column: Vec<_> = samples.iter().map(|s| s[i].as_micros()).collect();
            column.sort_unstable();
            println!(
                "first frame {name}: cold={} p50={} p95={} max={} us",
                cold[i].as_micros(),
                column[49],
                column[94],
                column[99]
            );
        }
    }
    #[test]
    #[ignore = "write synthetic native previews to STELLARR_PREVIEW_DIR"]
    fn preview_account() {
        use std::io::Write;
        let dir = std::path::PathBuf::from(std::env::var_os("STELLARR_PREVIEW_DIR").unwrap());
        for (w, h) in [(320, 300), (1280, 720)] {
            for page in [
                "login", "passkey", "enroll", "key", "codes", "register", "forgot",
            ] {
                let mut login = Login::new(w, h, "https://example.test".into());
                match page {
                    "passkey" => login.enrollment(Enrollment::Key("https://example.test".into())),
                    "enroll" => login.enrollment(Enrollment::Choose {
                        email: true,
                        passkey: true,
                    }),
                    "key" => login.enrollment(Enrollment::Enter(Some(Secret::new(
                        "DEMOEXAMPLEONLYX".repeat(2),
                    )))),
                    "codes" => login.enrollment(Enrollment::Save(vec![
                        Secret::new(
                            "EXAMPLE-EXAMPLE-EXAMPLE-EXAMPLE".into()
                        );
                        10
                    ])),
                    "register" => {
                        click(&mut login, REGISTER);
                    }
                    "forgot" => {
                        click(&mut login, FORGOT);
                    }
                    _ => {}
                }
                let mut surface = Surface::new(w, h);
                login.draw(&mut surface);
                let mut file = std::io::BufWriter::new(
                    std::fs::File::create(dir.join(format!("v3-{page}-{w}.ppm"))).unwrap(),
                );
                write!(file, "P6\n{w} {h}\n255\n").unwrap();
                for pixel in surface.pixels().as_chunks::<4>().0 {
                    file.write_all(&pixel[..3]).unwrap()
                }
                file.flush().unwrap();
            }
        }
    }
}
