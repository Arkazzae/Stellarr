//! What each account page shows, top to bottom, after the web pages and
//! AuthFrame: wide windows put the page's scene beside one 392 px column,
//! narrow ones show its sticker above the heading.
use super::*;
use pen::{End, FAINT, Tile};

pub(super) struct Geometry {
    pub x: i32,
    pub w: u32,
    pub scene: Option<Rect>,
}

/// Room for text inside a plate.
pub(super) fn plate_width(column: u32) -> u32 {
    column.saturating_sub(32)
}

/// The host part of an origin, for the instance chip.
fn host(origin: &str) -> &str {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

fn initial(value: &str) -> String {
    value
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or("S".into(), |c| c.to_uppercase().collect())
}

impl Login {
    pub(super) fn geometry(&self) -> Geometry {
        let (w, h) = (self.w, self.h);
        if w >= 960 {
            let gap = (w * 8 / 100).clamp(56, 96);
            let x = (w as i32 - (392 + gap + 400) as i32) / 2;
            let height = h.saturating_sub(96).min(600);
            let width = height * 2 / 3;
            Geometry {
                x,
                w: 392,
                scene: Some(Rect::new(
                    x + (392 + gap) as i32 + (400 - width as i32) / 2,
                    (h as i32 - height as i32) / 2,
                    width,
                    height,
                )),
            }
        } else {
            let column = w.saturating_sub(40).min(392);
            Geometry {
                x: (w as i32 - column as i32) / 2,
                w: column,
                scene: None,
            }
        }
    }

    /// Wide pages center the column like the web pair; narrow ones start at
    /// the web's 56 px, less on short windows so fields stay in view.
    pub(super) fn top(&self, content: i32) -> i32 {
        let h = self.h as i32;
        if self.w >= 960 {
            ((h - content) / 2).max(40)
        } else if h >= 600 {
            56
        } else {
            24
        }
    }
    pub(super) fn max_scroll(&self) -> i32 {
        let (_, content) = self.measure();
        (self.top(content) + content + 40 - self.h as i32).max(0)
    }

    fn pen<'a>(&self, s: Option<&'a mut Surface>, y: i32) -> Pen<'a> {
        let g = self.geometry();
        let mut pen = Pen::new(s, g.x, y, g.w);
        pen.focus = self.focus.focused;
        pen.hover = self.focus.hovered;
        pen.press = self.focus.pressed;
        pen
    }
    pub(super) fn measure(&self) -> (Vec<Hit>, i32) {
        let mut pen = self.pen(None, 0);
        self.compose(&mut pen);
        (pen.hits, pen.y)
    }
    /// Hit rectangles on screen in tab order, and the content height. While a
    /// request runs only its Cancel answers.
    pub(super) fn layout(&self) -> (Vec<Hit>, i32) {
        let (mut hits, content) = self.measure();
        let dy = self.top(content) - self.scroll;
        if self.busy {
            hits.retain(|h| h.id == Id::Cancel);
        }
        for hit in &mut hits {
            hit.rect.y += dy;
        }
        (hits, content)
    }

    pub fn draw(&self, s: &mut Surface) {
        s.clear(CANVAS);
        let g = self.geometry();
        if let Some(scene) = g.scene {
            pen::art(s, self.scene(), scene);
        }
        let (_, content) = self.measure();
        let top = self.top(content) - self.scroll;
        let mut pen = self.pen(Some(s), top);
        if self.busy {
            pen.hover = pen.hover.filter(|&id| id == Id::Cancel);
        }
        self.compose(&mut pen);
    }

    fn scene(&self) -> &'static str {
        match self.page {
            Page::Instance | Page::SignIn => "69-late-night-chat",
            Page::Register => "70-launch-party",
            Page::Setup => "65-home-server-workshop",
            Page::Forgot | Page::Reset | Page::Changed => "67-signal-rescue",
            Page::Challenge | Page::Enroll => "66-cockpit-observation",
        }
    }
    fn sticker(&self) -> &'static str {
        match self.page {
            Page::Instance | Page::SignIn => "01-welcome",
            Page::Register => "38-high-five",
            Page::Setup => "25-self-hosting",
            Page::Forgot | Page::Reset => "33-finding-message",
            Page::Changed => "30-release",
            Page::Challenge | Page::Enroll => "41-avatar-online",
        }
    }

    /// Lockup, sticker, heading and description. Outcome pages keep their
    /// sticker at every width; others show it on narrow windows tall enough
    /// to keep the form in view.
    fn header(&self, p: &mut Pen, title: &str, description: &str) {
        p.lockup();
        if self.page == Page::Changed || (self.w < 960 && self.h >= 656) {
            p.space(18);
            p.sticker(self.sticker());
        }
        p.space(18);
        p.heading(title);
        if !description.is_empty() {
            p.space(8);
            p.text(description, 15, BODY, 23);
        }
        p.space(24);
    }

    fn field(&self, p: &mut Pen, f: Field, label: &str, placeholder: &str, hint: Option<&str>) {
        self.field_with(p, f, label, placeholder, hint, None);
    }
    fn field_with(
        &self,
        p: &mut Pen,
        f: Field,
        label: &str,
        placeholder: &str,
        hint: Option<&str>,
        action: Option<(Id, &str)>,
    ) {
        p.label(label, None, action);
        let shown = self.shown_value(f);
        p.input(self.input(f, &shown, placeholder));
        if let Some((Some(Field::Invite), message)) = &self.problem
            && f == Field::Invite
        {
            p.hint(message, pen::DANGER);
        } else if let Some(hint) = hint {
            p.hint(hint, FAINT);
        }
        p.space(16);
    }

    fn password(&self, p: &mut Pen, label: &str, meter: bool, action: Option<(Id, &str)>) {
        p.label(label, None, action);
        let shown = self.shown_value(Field::Password);
        p.input(self.input(Field::Password, &shown, ""));
        if meter {
            p.space(10);
            let login = self.value(Field::Username);
            let (score, hint) = check::strength(self.value(Field::Password), login);
            let verdict = match (score, hint) {
                (0, Some(check::Hint::Short)) => web!("auth.strength.tooShort"),
                (0, _) => "",
                (1, _) => web!("auth.strength.weak"),
                (2, _) => web!("auth.strength.good"),
                _ => web!("auth.strength.strong"),
            };
            let detail = match hint {
                _ if verdict.is_empty() => web!("auth.strength.empty"),
                Some(check::Hint::Short) => web!("auth.strength.short"),
                Some(check::Hint::Guessable) => web!("auth.strength.guessable"),
                Some(check::Hint::Length) => web!("auth.strength.length"),
                None => "",
            };
            p.meter(score, verdict, detail);
        }
        p.space(16);
    }

    /// The form's message, shown before its main button like web FormError.
    fn problem(&self, p: &mut Pen) {
        if let Some((field, message)) = &self.problem
            && *field != Some(Field::Invite)
        {
            p.error(message);
            p.space(16);
        }
    }

    fn primary(&self, p: &mut Pen, label: &str, pending: &str) {
        if self.busy {
            p.waiting(pending);
            p.space(10);
            p.button(
                Id::Cancel,
                tr!("Anuluj", "Cancel", "Abbrechen"),
                false,
                None,
            );
        } else {
            p.button(Id::Submit, label, true, None);
        }
    }

    fn utility(&self, p: &mut Pen, demo: bool) {
        p.space(24);
        p.utility(
            language::current().name(),
            demo.then(|| tr!("Otwórz demo", "Open the demo", "Demo öffnen")),
        );
    }

    fn account(&self, p: &mut Pen, tag: &str) {
        self.field(
            p,
            Field::Display,
            web!("auth.register.displayName"),
            web!("auth.register.displayNamePlaceholder"),
            None,
        );
        let name = self.value(Field::Display).trim();
        let login = self.value(Field::Username).trim();
        let face = view::identity(if login.is_empty() { name } else { login }).0;
        let detail = format!(
            "@{}",
            if login.is_empty() {
                web!("auth.register.previewLogin")
            } else {
                login
            }
        );
        p.chip(
            Tile::Face(&initial(if name.is_empty() { login } else { name }), face),
            if name.is_empty() {
                web!("auth.register.previewName")
            } else {
                name
            },
            &detail,
            Some(End::Tag(tag)),
        );
        p.space(16);
        self.field(
            p,
            Field::Username,
            web!("auth.register.username"),
            "",
            Some(web!("auth.register.usernameHint")),
        );
        self.field(
            p,
            Field::Email,
            web!("auth.email"),
            "",
            Some(web!("auth.register.emailHint")),
        );
        self.password(p, web!("auth.password"), true, None);
    }

    pub(super) fn compose(&self, p: &mut Pen) {
        match self.page {
            Page::Instance => self.instance(p),
            Page::SignIn => self.sign_in(p),
            Page::Register => {
                self.header(
                    p,
                    web!("auth.register.title"),
                    web!("auth.register.description"),
                );
                self.account(p, web!("auth.register.previewTag"));
                self.problem(p);
                self.primary(
                    p,
                    web!("auth.register.submit"),
                    web!("auth.register.pending"),
                );
                p.space(21);
                p.foot();
                p.text(web!("auth.register.haveAccount"), 14, BODY, 21);
                p.space(10);
                p.line_link(Id::Home, web!("auth.register.logIn"));
                self.utility(p, false);
            }
            Page::Setup => {
                let description = tr_fmt!(
                    "To pierwsze konto pod adresem {}. Będzie mieć pełny dostęp do instancji i panelu Cockpit.",
                    "The first account on {}. It gets full access to the instance and to Cockpit.",
                    "Das erste Konto auf {}. Es erhält vollen Zugriff auf die Instanz und auf Cockpit.",
                    host(&self.origin)
                );
                self.header(p, web!("auth.setup.ownerTitle"), &description);
                self.field(
                    p,
                    Field::Setup,
                    web!("auth.setup.code"),
                    "",
                    Some(web!("auth.setup.codeHint")),
                );
                self.account(p, web!("auth.setup.ownerTag"));
                self.problem(p);
                self.primary(p, web!("auth.setup.create"), web!("auth.setup.pending"));
                p.space(21);
                p.foot();
                p.line_link(Id::Home, web!("auth.invite.backToLogin"));
                self.utility(p, false);
            }
            Page::Forgot => {
                self.header(
                    p,
                    web!("auth.forgot.title"),
                    web!("auth.forgot.description"),
                );
                self.field(p, Field::Email, web!("auth.email"), "", None);
                self.problem(p);
                self.primary(p, web!("auth.forgot.submit"), web!("auth.forgot.pending"));
                p.space(21);
                p.foot();
                p.text(
                    tr!(
                        "Masz już link z wiadomości?",
                        "Already have the link from the email?",
                        "Hast du den Link aus der E-Mail schon?"
                    ),
                    14,
                    BODY,
                    21,
                );
                p.space(10);
                p.line_link(
                    Id::Mail,
                    tr!("Wklej link", "Paste the link", "Link einfügen"),
                );
                p.space(6);
                p.line_link(Id::Home, web!("auth.forgot.return"));
                self.utility(p, false);
            }
            Page::Reset => self.reset(p),
            Page::Changed => {
                self.header(
                    p,
                    web!("auth.reset.successTitle"),
                    web!("auth.reset.success"),
                );
                p.button(Id::Submit, web!("auth.reset.goLogin"), true, None);
            }
            Page::Challenge => self.second(p),
            Page::Enroll => self.enroll_page(p),
        }
    }

    fn instance(&self, p: &mut Pen) {
        self.header(
            p,
            tr!(
                "Połącz z serwerem",
                "Connect to a server",
                "Mit einem Server verbinden"
            ),
            tr!(
                "Wpisz adres instancji Stellarr, na której masz konto albo zaproszenie.",
                "Enter the address of the Stellarr instance where you have an account or an invite.",
                "Gib die Adresse der Stellarr-Instanz ein, auf der du ein Konto oder eine Einladung hast."
            ),
        );
        self.field(
            p,
            Field::Origin,
            tr!("Adres serwera", "Server address", "Serveradresse"),
            "https://…",
            None,
        );
        self.problem(p);
        p.button(Id::Submit, tr!("Dalej", "Continue", "Weiter"), true, None);
        p.space(21);
        p.foot();
        p.text(
            tr!(
                "Chcesz się najpierw rozejrzeć? Demo działa bez konta i bez sieci.",
                "Want to look around first? The demo needs no account and no network.",
                "Erst umsehen? Die Demo braucht kein Konto und kein Netz."
            ),
            14,
            BODY,
            21,
        );
        self.utility(p, true);
    }

    fn sign_in(&self, p: &mut Pen) {
        self.header(p, web!("auth.login.title"), web!("auth.login.description"));
        let host = host(&self.origin);
        p.chip(
            Tile::Letter(&initial(host), SOFT, LILAC),
            host,
            &self.origin,
            Some(End::Link(Id::Change, tr!("Zmień", "Change", "Ändern"))),
        );
        p.space(16);
        self.field(
            p,
            Field::Identifier,
            web!("auth.login.identifier"),
            "",
            None,
        );
        self.password(
            p,
            web!("auth.password"),
            false,
            Some((Id::Forgot, web!("auth.login.forgot"))),
        );
        self.problem(p);
        self.primary(
            p,
            web!("auth.login.submit"),
            if self.browser {
                tr!(
                    "Potwierdź w przeglądarce…",
                    "Confirm in your browser…",
                    "Im Browser bestätigen…"
                )
            } else {
                web!("auth.login.pending")
            },
        );
        p.space(21);
        p.divider(web!("auth.login.or"));
        p.space(24);
        p.alternatives(&[
            (Id::Passkey, web!("auth.login.passkey"), "key"),
            (
                Id::Browser,
                tr!("Przez przeglądarkę", "With the browser", "Über den Browser"),
                "login",
            ),
        ]);
        p.space(24);
        p.foot();
        p.text(web!("auth.login.inviteOnly"), 14, BODY, 21);
        p.space(10);
        if self.invite_open {
            self.field(
                p,
                Field::Invite,
                web!("auth.invite.linkLabel"),
                "https://…/invite/…",
                None,
            );
            p.space(-6);
            p.button(Id::Invite, web!("auth.invite.open"), false, None);
            p.space(10);
        } else {
            p.line_link(Id::Invite, web!("auth.login.haveInvite"));
            p.space(6);
        }
        p.line_link(
            Id::Owner,
            tr!(
                "Nowa instancja? Utwórz konto właściciela",
                "New instance? Create the owner account",
                "Neue Instanz? Eigentümerkonto anlegen"
            ),
        );
        self.utility(p, true);
    }

    fn reset(&self, p: &mut Pen) {
        match &self.sent_to {
            Some(address) => {
                let description = tr_fmt!(
                    "Jeśli adres {} należy do konta, wysłaliśmy na niego link do zmiany hasła. Działa przez 60 minut i tylko raz.",
                    "If {} belongs to an account, we sent a link to set a new password there. It works for 60 minutes, and only once.",
                    "Wenn {} zu einem Konto gehört, haben wir dort einen Link geschickt, um ein neues Passwort festzulegen. Es funktioniert für 60 Minuten, und nur einmal.",
                    address
                );
                self.header(p, web!("auth.forgot.sentTitle"), &description);
            }
            None => self.header(p, web!("auth.reset.title"), web!("auth.reset.description")),
        }
        self.field(
            p,
            Field::Token,
            tr!(
                "Link z wiadomości",
                "Link from the email",
                "Link aus der E-Mail"
            ),
            "",
            Some(tr!(
                "Wklej cały link albo sam kod z jego końca.",
                "Paste the whole link or just the code at its end.",
                "Füge den ganzen Link oder nur den Code an seinem Ende ein."
            )),
        );
        self.password(p, web!("auth.reset.newPassword"), true, None);
        self.problem(p);
        self.primary(p, web!("auth.reset.submit"), web!("auth.reset.pending"));
        p.space(21);
        p.foot();
        if self.sent_to.is_some() {
            p.text(web!("auth.forgot.nothingCame"), 14, BODY, 21);
            p.space(10);
            p.line_link(Id::Back, web!("auth.forgot.otherAddress"));
        } else {
            p.line_link(Id::Back, web!("auth.reset.newLink"));
        }
        p.space(6);
        p.line_link(Id::Home, web!("auth.forgot.return"));
        self.utility(p, false);
    }

    fn way_text(&self, way: &Way) -> (&'static str, &'static str, String) {
        let address = way.address.as_deref().unwrap_or(&way.name);
        match way.kind {
            WayKind::App => (
                "mobile",
                web!("auth.mfa.wayTotp"),
                if way.name.is_empty() {
                    web!("auth.mfa.wayTotpDetail").into()
                } else {
                    way.name.clone()
                },
            ),
            WayKind::Email => (
                "mail",
                web!("auth.mfa.wayEmail"),
                tr_fmt!("Na adres {}", "Sent to {}", "Gesendet an {}", address),
            ),
            WayKind::Recovery => (
                "list",
                web!("auth.mfa.wayRecovery"),
                web!("auth.mfa.wayRecoveryDetail").into(),
            ),
        }
    }

    fn code(&self, p: &mut Pen, label: &str) {
        p.label(label, None, None);
        let invalid = self
            .problem
            .as_ref()
            .is_some_and(|(f, _)| *f == Some(Field::Code));
        p.cells(Id::Field(Field::Code), self.value(Field::Code), 6, invalid);
    }

    /// The second step at sign-in: one way at a time, the others below.
    /// Without a code way to start from, the passkey comes first.
    fn second(&self, p: &mut Pen) {
        let way = self.ways.get(self.way);
        match way.map(|w| w.kind) {
            None => self.header(
                p,
                web!("auth.mfa.passkeyTitle"),
                web!("auth.mfa.passkeyDescription"),
            ),
            Some(WayKind::App) => self.header(
                p,
                web!("auth.mfa.totpTitle"),
                web!("auth.mfa.totpDescription"),
            ),
            Some(WayKind::Email) => {
                let way = way.unwrap();
                let description = tr_fmt!(
                    "Wyślemy 6 cyfr na adres {}. Sprawdzamy je od razu po ostatniej cyfrze.",
                    "We will send 6 digits to {}. They are checked as soon as you type the last one.",
                    "Wir werden 6 Ziffern an {} senden. Sie werden überprüft, sobald Sie die letzte eingeben.",
                    way.address.as_deref().unwrap_or(&way.name)
                );
                self.header(p, web!("auth.mfa.emailTitle"), &description);
            }
            Some(WayKind::Recovery) => self.header(
                p,
                web!("auth.mfa.recoveryTitle"),
                web!("auth.mfa.recoveryDescription"),
            ),
        }
        match way.map(|w| w.kind) {
            None => {
                self.problem(p);
                if self.busy {
                    self.primary(p, "", web!("auth.mfa.pending"));
                } else {
                    p.button(Id::Passkey, web!("auth.mfa.usePasskey"), true, Some("key"));
                }
            }
            Some(kind) => {
                if kind == WayKind::Email {
                    p.button(
                        Id::Send,
                        if self.notice.is_empty() {
                            web!("auth.mfa.sendEmail")
                        } else {
                            web!("auth.mfa.resendEmail")
                        },
                        false,
                        Some("mail"),
                    );
                    p.space(13);
                }
                if kind == WayKind::Recovery {
                    self.field(p, Field::Code, web!("auth.mfa.recoveryCode"), "", None);
                } else {
                    self.code(p, web!("auth.mfa.code"));
                    p.space(16);
                }
                if !self.notice.is_empty() {
                    p.notice(&self.notice);
                    p.space(16);
                }
                self.problem(p);
                self.primary(p, web!("auth.mfa.submit"), web!("auth.mfa.pending"));
            }
        }
        let passkey = self.key_available && way.is_some();
        if passkey || self.ways.len() > usize::from(way.is_some()) {
            p.space(21);
            p.label(web!("auth.mfa.otherWays"), None, None);
            if passkey {
                p.row(
                    Id::Passkey,
                    "key",
                    web!("auth.mfa.wayPasskey"),
                    web!("auth.mfa.wayPasskeyDetail"),
                );
                p.space(10);
            }
            for (i, other) in self.ways.iter().enumerate() {
                if i != self.way {
                    let (icon, name, detail) = self.way_text(other);
                    p.row(Id::Way(i), icon, name, &detail);
                    p.space(10);
                }
            }
            p.space(-10);
        }
        p.space(24);
        p.foot();
        p.line_link(Id::Cancel, web!("auth.mfa.cancel"));
    }

    fn enroll_page(&self, p: &mut Pen) {
        let Some(state) = &self.enrollment else {
            return;
        };
        match state {
            Enrollment::Choose { email, passkey } => {
                self.header(
                    p,
                    web!("auth.enroll.title"),
                    web!("auth.enroll.description"),
                );
                p.row(
                    Id::Way(0),
                    "mobile",
                    web!("auth.enroll.totpName"),
                    web!("auth.mfa.wayTotpDetail"),
                );
                if *passkey {
                    p.space(10);
                    p.row(
                        Id::Way(1),
                        "key",
                        web!("auth.enroll.passkeyName"),
                        web!("auth.mfa.wayPasskeyDetail"),
                    );
                }
                if *email {
                    p.space(10);
                    p.row(
                        Id::Way(2),
                        "mail",
                        web!("auth.enroll.emailName"),
                        web!("auth.enroll.wayEmailDetail"),
                    );
                }
                p.space(16);
                self.problem(p);
                if self.busy {
                    p.waiting(web!("auth.enroll.preparing"));
                    p.space(10);
                    p.button(
                        Id::Cancel,
                        tr!("Anuluj", "Cancel", "Abbrechen"),
                        false,
                        None,
                    );
                    return;
                }
            }
            Enrollment::Key(origin) => {
                self.header(
                    p,
                    web!("auth.mfa.passkeyTitle"),
                    tr!(
                        "Klucz potwierdzi tylko ten adres. Sprawdź go, zanim użyjesz klucza.",
                        "The key confirms only this address. Check it before you use the key.",
                        "Der Schlüssel bestätigt nur diese Adresse. Prüfe sie, bevor du ihn nutzt."
                    ),
                );
                let lines: Vec<&str> = wrap(origin, 13, plate_width(p.w))
                    .skip(self.code_page)
                    .take(4)
                    .collect();
                p.plate(&lines, 13);
                p.space(16);
                if cfg!(target_os = "linux") {
                    self.field(
                        p,
                        Field::Pin,
                        tr!(
                            "PIN klucza (puste dla biometrii)",
                            "Key PIN (leave blank for biometrics)",
                            "Schlüssel-PIN (leer für Biometrie)"
                        ),
                        "",
                        None,
                    );
                }
                self.problem(p);
                if self.more_origin() {
                    p.button(
                        Id::Submit,
                        tr!(
                            "Dalsza część adresu",
                            "Show more of the address",
                            "Weitere Adresszeilen"
                        ),
                        false,
                        None,
                    );
                } else {
                    self.primary(
                        p,
                        tr!("Użyj klucza", "Use the key", "Schlüssel verwenden"),
                        tr!(
                            "Potwierdź na kluczu…",
                            "Confirm on your key…",
                            "Am Schlüssel bestätigen…"
                        ),
                    );
                }
            }
            Enrollment::Enter(secret) => {
                match secret {
                    Some(secret) => {
                        self.header(
                            p,
                            web!("auth.enroll.title"),
                            tr!(
                                "Dodaj ten klucz w aplikacji uwierzytelniającej, a potem wpisz kod, który pokaże.",
                                "Add this key to your authenticator app, then enter the code it shows.",
                                "Füge diesen Schlüssel in deiner Authenticator-App hinzu und gib dann den angezeigten Code ein."
                            ),
                        );
                        p.label(web!("auth.enroll.key"), None, None);
                        let groups: Vec<&str> = secret
                            .reveal()
                            .as_bytes()
                            .chunks(4)
                            .filter_map(|c| std::str::from_utf8(c).ok())
                            .collect();
                        let rows: Vec<String> = groups.chunks(4).map(|g| g.join(" ")).collect();
                        let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
                        p.plate(&rows, 15);
                        p.space(16);
                    }
                    None => self.header(
                        p,
                        web!("auth.enroll.title"),
                        web!("auth.enroll.emailDescription"),
                    ),
                }
                self.code(p, web!("auth.mfa.code"));
                p.hint(web!("auth.enroll.codeHint"), FAINT);
                p.space(16);
                if !self.notice.is_empty() {
                    p.notice(&self.notice);
                    p.space(16);
                }
                self.problem(p);
                self.primary(p, web!("auth.enroll.confirm"), web!("auth.mfa.pending"));
            }
            Enrollment::Save(codes) => {
                self.header(p, web!("auth.codes.title"), web!("auth.codes.description"));
                let room = plate_width(p.w);
                let numbered: Vec<String> = codes
                    .iter()
                    .enumerate()
                    .map(|(i, c)| format!("{:>2}. {}", i + 1, c.reveal()))
                    .collect();
                let lines: Vec<&str> = numbered.iter().flat_map(|l| wrap(l, 13, room)).collect();
                p.plate(&lines, 13);
                p.space(16);
                p.check(Id::Saved, web!("auth.codes.saved"), self.saved);
                p.space(16);
                if self.busy {
                    p.waiting(web!("auth.codes.continue"));
                } else {
                    p.button(Id::Submit, web!("auth.codes.continue"), self.saved, None);
                }
                return;
            }
        }
        p.space(21);
        p.foot();
        p.line_link(Id::Cancel, tr!("Anuluj", "Cancel", "Abbrechen"));
    }
}
