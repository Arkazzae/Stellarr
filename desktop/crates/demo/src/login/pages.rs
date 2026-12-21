//! What each account page shows, top to bottom, after the web pages and
//! AuthFrame: wide windows put the page's scene beside one 392 px column,
//! narrow ones show its sticker above the heading.
use super::*;
use crate::accessibility::live::Kind;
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

/// Up to two initials of a server's name, like web serverMark.
fn mark(name: &str) -> String {
    let mark: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if mark.is_empty() { "ST".into() } else { mark }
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
        if w >= 960 && self.outcome().is_none() {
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
    /// request runs little more than its Cancel answers.
    pub(super) fn layout(&self) -> (Vec<Hit>, i32) {
        let (mut hits, content) = self.measure();
        let mut dy = self.top(content) - self.scroll;
        if self.instead() {
            (hits, dy) = (self.instead_hits(), 0);
        }
        if self.busy {
            hits.retain(|h| self.answers(h.id));
        }
        for hit in &mut hits {
            hit.rect.y += dy;
        }
        (hits, content)
    }

    /// The hits of `layout`, and the words between them for a reader.
    pub(super) fn reading(&self) -> (Vec<Hit>, Vec<pen::Said>) {
        let (hits, content) = self.layout();
        let mut pen = self.pen(None, self.top(content) - self.scroll);
        pen.said = Some(vec![]);
        self.compose(&mut pen);
        let mut said = pen.said.unwrap_or_default();
        if self.busy {
            // Only the hits that are left count.
            for words in &mut said {
                let before = &pen.hits[..words.after];
                words.after = before.iter().filter(|h| self.answers(h.id)).count();
            }
        }
        (hits, said)
    }

    /// Paints the page in the theme this device keeps.
    pub fn draw(&self, s: &mut Surface, theme: &DeviceTheme) {
        theme.paint(s, |s| {
            if self.instead() {
                self.draw_instead(s, theme)
            } else {
                self.draw_page(s)
            }
        })
    }
    fn draw_page(&self, s: &mut Surface) {
        s.clear(CANVAS);
        let g = self.geometry();
        if let Some(scene) = g.scene {
            pen::art(s, self.scene(), scene);
        }
        let (_, content) = self.measure();
        let top = self.top(content) - self.scroll;
        let mut pen = self.pen(Some(s), top);
        if self.busy {
            pen.hover = pen.hover.filter(|&id| self.answers(id));
            pen.focus = pen.focus.filter(|&id| self.answers(id));
        }
        self.compose(&mut pen);
    }

    fn scene(&self) -> &'static str {
        match self.page {
            Page::Loading
            | Page::Stopped(_)
            | Page::Instance
            | Page::SignIn
            | Page::Offline
            | Page::Failed
            | Page::Certificate => "69-late-night-chat",
            Page::Register => "70-launch-party",
            Page::Setup => "65-home-server-workshop",
            Page::Server => "61-launch-mission",
            Page::Founded => "64-shared-cinema",
            Page::Invite => "68-zero-g-game-night",
            Page::Forgot | Page::Reset | Page::Changed => "67-signal-rescue",
            Page::Challenge | Page::Enroll | Page::Redeem => "66-cockpit-observation",
        }
    }
    fn sticker(&self) -> &'static str {
        match self.page {
            Page::Loading
            | Page::Stopped(_)
            | Page::Instance
            | Page::SignIn
            | Page::Offline
            | Page::Failed
            | Page::Certificate => "01-welcome",
            Page::Register => "38-high-five",
            Page::Setup => "25-self-hosting",
            Page::Server => "04-creating-channel",
            Page::Founded => "30-release",
            Page::Invite => "05-invite-friends",
            Page::Forgot | Page::Reset | Page::Changed => "33-finding-message",
            Page::Challenge | Page::Enroll | Page::Redeem => "41-avatar-online",
        }
    }
    /// Outcome pages, after web AuthFrame `outcome`: their sticker at every
    /// width and no scene, the column alone in the middle.
    pub(super) fn outcome(&self) -> Option<&'static str> {
        match self.page {
            Page::Changed => Some("30-release"),
            Page::Offline => Some("28-offline"),
            Page::Certificate => Some("25-self-hosting"),
            Page::Failed => Some("27-connecting"),
            Page::Invite if matches!(self.preview, Some(None)) => Some("27-connecting"),
            _ => None,
        }
    }

    /// Lockup, sticker, heading and description. Outcome pages keep their
    /// sticker at every width; others show it on narrow windows tall enough
    /// to keep the form in view.
    fn header(&self, p: &mut Pen, title: &str, description: &str) {
        self.above(p);
        self.titles(p, title, description);
    }
    fn above(&self, p: &mut Pen) {
        p.lockup();
        if let Some(sticker) = self.outcome() {
            p.space(18);
            p.sticker(sticker);
        } else if self.w < 960 && self.h >= 656 {
            p.space(18);
            p.sticker(self.sticker());
        }
        p.space(18);
    }
    fn titles(&self, p: &mut Pen, title: &str, description: &str) {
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
            &[("", &detail)],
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

    /// The providers that may make accounts, each a wide button under the
    /// form as on the web, and what to do once the browser is open.
    fn sign_ups(&self, p: &mut Pen) {
        let Some(facts) = &self.facts else {
            return;
        };
        let offered: Vec<_> = facts
            .providers
            .iter()
            .enumerate()
            .filter(|(_, provider)| provider.sign_up)
            .collect();
        if offered.is_empty() {
            return;
        }
        p.space(21);
        p.divider(web!("auth.login.or"));
        p.space(24);
        for (n, (i, provider)) in offered.into_iter().enumerate() {
            if n > 0 {
                p.space(7);
            }
            let label = tr_fmt!(
                "Załóż przez dostawcę {}, bez hasła",
                "Create with {}, no password",
                "Erstellen Sie mit {}, kein Passwort",
                provider.name
            );
            p.button(Id::Provider(i), &label, false, Some("login"));
        }
        if !self.notice.is_empty() {
            p.space(13);
            p.notice(&self.notice);
        }
    }

    pub(super) fn compose(&self, p: &mut Pen) {
        match self.page {
            // Drawn whole by draw_instead.
            Page::Loading | Page::Stopped(_) => {}
            Page::Instance => self.instance(p),
            Page::SignIn => self.sign_in(p),
            Page::Register => {
                let description = match &self.preview {
                    Some(Some(invite)) => tr_fmt!(
                        "Po założeniu od razu dołączysz do serwera {}. Zaprasza {}.",
                        "Once it is created, you join {} right away. {} invited you.",
                        "Nach der Registrierung treten Sie {} bei. Die Einladung stammt von {}.",
                        invite.server,
                        invite.inviter
                    ),
                    _ => web!("auth.register.description").into(),
                };
                self.header(p, web!("auth.register.title"), &description);
                self.account(p, web!("auth.register.previewTag"));
                self.problem(p);
                self.primary(
                    p,
                    web!("auth.register.submit"),
                    web!("auth.register.pending"),
                );
                self.sign_ups(p);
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
                self.above(p);
                self.steps(p, 1, web!("auth.setup.stepOwner"));
                self.titles(p, web!("auth.setup.ownerTitle"), &description);
                self.field(
                    p,
                    Field::Setup,
                    web!("auth.setup.code"),
                    "XXXX-XXXX-XXXX",
                    Some(web!("auth.setup.codeHint")),
                );
                self.account(p, web!("auth.setup.ownerTag"));
                self.problem(p);
                p.button(Id::Submit, web!("auth.setup.continue"), true, None);
                p.space(21);
                p.foot();
                if self.facts.as_ref().is_some_and(|f| f.setup) {
                    p.line_link(
                        Id::Change,
                        tr!("Zmień serwer", "Change server", "Server ändern"),
                    );
                } else {
                    p.line_link(Id::Home, web!("auth.invite.backToLogin"));
                }
                self.utility(p, false);
            }
            Page::Server => self.server_page(p),
            Page::Certificate => self.certificate_page(p),
            Page::Founded => self.founded_page(p),
            Page::Invite => self.invite_page(p),
            Page::Offline | Page::Failed => {
                if self.page == Page::Offline {
                    self.header(
                        p,
                        web!("auth.offline.title"),
                        web!("auth.offline.description"),
                    );
                    self.primary(p, web!("auth.offline.retry"), web!("auth.offline.retry"));
                } else {
                    // The heading says what happened, the sentence what to
                    // do next, as on the web's state screens.
                    self.header(
                        p,
                        tr!(
                            "Połączenie przerwał błąd aplikacji",
                            "An app error broke the connection",
                            "Ein App-Fehler hat die Verbindung getrennt"
                        ),
                        tr!(
                            "Szczegóły zapisano w dzienniku. Połącz się ponownie, aby wrócić do rozmów.",
                            "The details are in the log. Reconnect to get back to your conversations.",
                            "Die Details stehen im Protokoll. Verbinden Sie sich erneut, um zu Ihren Unterhaltungen zurückzukehren."
                        ),
                    );
                    self.primary(p, web!("room.reconnect"), web!("room.reconnect"));
                }
                p.space(21);
                p.foot();
                p.line_link(
                    Id::Change,
                    tr!(
                        "Zmień adres serwera",
                        "Change the server address",
                        "Serveradresse ändern"
                    ),
                );
            }
            Page::Redeem => {
                self.header(
                    p,
                    web!("auth.recover.title"),
                    web!("auth.recover.description"),
                );
                self.field(
                    p,
                    Field::Recovery,
                    web!("auth.recover.credential"),
                    "",
                    None,
                );
                self.problem(p);
                self.primary(p, web!("auth.recover.submit"), web!("auth.mfa.pending"));
                p.space(21);
                p.foot();
                p.line_link(Id::Home, web!("auth.recover.back"));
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
        let named = self.facts.as_ref().map(|f| f.name.as_str());
        let description = match (&self.joining, named) {
            (Some((_, server)), _) => tr_fmt!(
                "Zaloguj się, aby dołączyć do serwera {}.",
                "Log in to join {}.",
                "Melden Sie sich an, um {} beizutreten.",
                server
            ),
            (None, Some(name)) => tr_fmt!(
                "Wróć do rozmów na serwerze {}.",
                "Get back to your conversations on {}.",
                "Zurück zu Ihren Gesprächen auf {}.",
                name
            ),
            (None, None) => web!("auth.login.description").into(),
        };
        self.header(p, web!("auth.login.title"), &description);
        let host = host(&self.origin);
        p.chip(
            Tile::Letter(&initial(named.unwrap_or(host)), SOFT, LILAC),
            named.unwrap_or(host),
            &[("", if named.is_some() { host } else { &self.origin })],
            Some(End::Link(Id::Change, tr!("Zmień", "Change", "Ändern"))),
        );
        p.space(16);
        // The form waits for what the instance offers, and after a sign-in
        // for the app, as the web's does.
        if self.checking() {
            p.text(web!("auth.login.checking"), 14, BODY, 21);
            self.utility(p, false);
            return;
        }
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
        p.check(Id::Keep, web!("auth.login.keepSignedIn"), self.keep);
        p.space(16);
        self.problem(p);
        let inviting = self.busy && self.inviting;
        if inviting {
            p.button(Id::Submit, web!("auth.login.submit"), true, None);
        } else {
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
        }
        // The web's other ways in: a passkey where the instance takes one,
        // then each identity provider in the server's order, under its own
        // name and read out as signing in with it.
        let providers = self.facts.as_ref().map_or(&[][..], |f| &f.providers);
        let spoken: Vec<String> = providers
            .iter()
            .map(|provider| {
                tr_fmt!(
                    "Zaloguj się przez {}",
                    "Log in with {}",
                    "Mit {} anmelden",
                    provider.name
                )
            })
            .collect();
        let mut alternatives: Vec<(Id, &str, &str, &str)> = Vec::new();
        // An instance known to have no passkey sign-in does not offer it.
        if self.facts.as_ref().is_none_or(|f| f.passkey) {
            alternatives.push((
                Id::Passkey,
                web!("auth.login.passkey"),
                web!("auth.login.passkeyFull"),
                "key",
            ));
        }
        for (i, provider) in providers.iter().enumerate() {
            alternatives.push((Id::Provider(i), provider.name.as_str(), &spoken[i], "login"));
        }
        if !alternatives.is_empty() {
            p.space(21);
            p.divider(web!("auth.login.or"));
            p.space(24);
            p.alternatives(&alternatives);
        }
        p.space(24);
        p.foot();
        if self.joining.is_none() {
            match named {
                Some(name) => {
                    let line = tr_fmt!(
                        "Nie masz konta? Na serwer {} dołącza się z zaproszenia.",
                        "No account? You join {} with an invite.",
                        "Noch kein Konto? Für {} benötigen Sie eine Einladung.",
                        name
                    );
                    p.text(&line, 14, BODY, 21);
                }
                None => p.text(web!("auth.login.inviteOnly"), 14, BODY, 21),
            }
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
                if inviting {
                    p.waiting(web!("auth.invite.checking"));
                    p.space(10);
                    p.button(
                        Id::Cancel,
                        tr!("Anuluj", "Cancel", "Abbrechen"),
                        false,
                        None,
                    );
                } else {
                    p.button(Id::Invite, web!("auth.invite.open"), false, None);
                }
                p.space(10);
            } else {
                p.line_link(Id::Invite, web!("auth.login.haveInvite"));
                p.space(6);
            }
        }
        // Known instances already have their owner.
        if self.facts.is_none() {
            p.line_link(
                Id::Owner,
                tr!(
                    "Nowa instancja? Utwórz konto właściciela",
                    "New instance? Create the owner account",
                    "Neue Instanz? Eigentümerkonto anlegen"
                ),
            );
        } else {
            p.space(-22);
        }
        self.utility(p, true);
    }

    fn steps(&self, p: &mut Pen, step: usize, name: &str) {
        let label = tr_fmt!("Krok {} z 3", "Step {} of 3", "Schritt {} von 3", step);
        p.steps(step, &label, name);
        p.space(8);
    }

    /// Setup step two: the first server, with a live preview chip.
    fn server_page(&self, p: &mut Pen) {
        self.above(p);
        self.steps(p, 2, web!("auth.setup.stepServer"));
        self.titles(
            p,
            web!("auth.setup.serverTitle"),
            web!("auth.setup.serverDescription"),
        );
        let name = self.value(Field::Server).trim();
        let text = check::channel(self.value(Field::Text));
        let voice = check::channel(self.value(Field::Voice));
        let blank = web!("auth.setup.channelPlaceholder");
        let mut channels = vec![(
            "hash",
            if text.is_empty() {
                blank
            } else {
                text.as_str()
            },
        )];
        if self.voice {
            channels.push((
                "speaker",
                if voice.is_empty() {
                    blank
                } else {
                    voice.as_str()
                },
            ));
        }
        p.chip(
            Tile::Letter(&mark(name), SOFT, LILAC),
            if name.is_empty() {
                web!("auth.setup.emptyName")
            } else {
                name
            },
            &channels,
            Some(End::Tag(web!("auth.setup.preview"))),
        );
        p.space(16);
        self.field(
            p,
            Field::Server,
            web!("auth.setup.name"),
            web!("auth.setup.namePlaceholder"),
            None,
        );
        p.label(
            web!("auth.setup.descriptionLabel"),
            Some(web!("auth.setup.optional")),
            None,
        );
        let shown = self.shown_value(Field::About);
        p.input(self.input(
            Field::About,
            &shown,
            web!("auth.setup.descriptionPlaceholder"),
        ));
        p.space(16);
        self.field(
            p,
            Field::Text,
            web!("auth.setup.textChannel"),
            "",
            Some(web!("auth.setup.channelHint")),
        );
        p.switch(Id::Voice, web!("auth.setup.voice"), self.voice);
        p.space(16);
        if self.voice {
            self.field(p, Field::Voice, web!("auth.setup.voiceChannel"), "", None);
        }
        self.problem(p);
        self.primary(p, web!("auth.setup.create"), web!("auth.setup.pending"));
        p.space(21);
        p.foot();
        p.line_link(Id::Back, web!("auth.setup.back"));
    }

    /// Setup step three: the first invite to pass on, then the server.
    /// After a browser's warning page: what is wrong, the fingerprint to
    /// compare, and trust as a deliberate step. A changed certificate keeps
    /// leaving as the main action and shows the fingerprint trusted before.
    fn certificate_page(&self, p: &mut Pen) {
        let Some(refusal) = &self.certificate else {
            return;
        };
        let host = &refusal.host;
        let compare = tr!(
            "Odcisk SHA-256",
            "SHA-256 fingerprint",
            "SHA-256-Fingerabdruck"
        );
        let change = tr!(
            "Zmień adres serwera",
            "Change the server address",
            "Serveradresse ändern"
        );
        match refusal.pinned {
            None => {
                let description = tr_fmt!(
                    "Certyfikatu serwera {} nie wystawił zaufany urząd certyfikacji. Zanim mu zaufasz, porównaj poniższy odcisk z odciskiem od administratora serwera.",
                    "The certificate of {} was not issued by a trusted authority. Before you trust it, compare the fingerprint below with the one from the server's administrator.",
                    "Das Zertifikat von {} stammt nicht von einer vertrauenswürdigen Zertifizierungsstelle. Bevor Sie ihm vertrauen, vergleichen Sie den Fingerabdruck unten mit dem des Server-Administrators.",
                    host
                );
                self.header(
                    p,
                    tr!(
                        "Połączenie nie jest prywatne",
                        "Your connection is not private",
                        "Dies ist keine sichere Verbindung"
                    ),
                    &description,
                );
                fingerprint(p, compare, &refusal.seen);
                self.problem(p);
                p.button(
                    Id::Trust,
                    tr!(
                        "Zaufaj temu certyfikatowi",
                        "Trust this certificate",
                        "Diesem Zertifikat vertrauen"
                    ),
                    true,
                    None,
                );
                p.space(21);
                p.foot();
                p.line_link(Id::Change, change);
            }
            Some(before) => {
                let description = tr_fmt!(
                    "{} przedstawił inny certyfikat niż ten, któremu ufa ten komputer. Serwer mógł go odnowić, ale ktoś mógł się też pod niego podszyć.",
                    "{} presented a different certificate from the one this computer trusts. The server may have renewed it, or someone may be posing as the server.",
                    "{} hat ein anderes Zertifikat vorgelegt als das, dem dieser Computer vertraut. Der Server hat es vielleicht erneuert, oder jemand gibt sich als der Server aus.",
                    host
                );
                self.header(
                    p,
                    tr!(
                        "Certyfikat serwera się zmienił",
                        "The server's certificate has changed",
                        "Das Zertifikat des Servers hat sich geändert"
                    ),
                    &description,
                );
                fingerprint(
                    p,
                    tr!(
                        "Nowy odcisk SHA-256",
                        "New SHA-256 fingerprint",
                        "Neuer SHA-256-Fingerabdruck"
                    ),
                    &refusal.seen,
                );
                fingerprint(
                    p,
                    tr!(
                        "Zaufany dotąd odcisk",
                        "Fingerprint trusted until now",
                        "Bisher vertrauter Fingerabdruck"
                    ),
                    &before,
                );
                self.problem(p);
                p.button(Id::Change, change, true, None);
                p.space(21);
                p.text(
                    tr!(
                        "Zaufaj nowemu tylko wtedy, gdy jego odcisk zgadza się z odciskiem od administratora serwera.",
                        "Trust the new one only if its fingerprint matches the one from the server's administrator.",
                        "Vertrauen Sie dem neuen nur, wenn sein Fingerabdruck mit dem des Server-Administrators übereinstimmt."
                    ),
                    14,
                    BODY,
                    21,
                );
                p.space(12);
                p.button(
                    Id::Trust,
                    tr!(
                        "Zaufaj nowemu certyfikatowi",
                        "Trust the new certificate",
                        "Dem neuen Zertifikat vertrauen"
                    ),
                    false,
                    None,
                );
            }
        }
    }

    fn founded_page(&self, p: &mut Pen) {
        self.above(p);
        self.steps(p, 3, web!("auth.setup.stepInvite"));
        let description = tr_fmt!(
            "Serwer {} jest gotowy.",
            "The server {} is ready.",
            "Der Server {} ist bereit.",
            self.value(Field::Server).trim()
        );
        self.titles(p, web!("auth.setup.inviteTitle"), &description);
        let code = self.link.as_deref().and_then(check::local_invite);
        match self.link.as_deref() {
            None => {
                p.error(web!("auth.setup.inviteFailed"));
                p.space(16);
            }
            Some(link) => {
                p.label(
                    if code.is_some() {
                        web!("auth.invite.codeLabel")
                    } else {
                        web!("auth.invite.linkLabel")
                    },
                    None,
                    None,
                );
                let (label, icon) = if self.copied {
                    (web!("auth.setup.copied"), "check")
                } else {
                    (web!("auth.setup.copy"), "copy")
                };
                p.output(
                    code.as_deref().unwrap_or(link),
                    Id::Copy,
                    label,
                    icon,
                    !self.copied,
                );
                p.space(7);
                p.text(
                    if code.is_some() {
                        web!("auth.setup.localInvite")
                    } else {
                        web!("auth.setup.inviteHint")
                    },
                    12,
                    FAINT,
                    17,
                );
                p.space(16);
            }
        }
        self.problem(p);
        if self.busy {
            p.waiting(web!("auth.setup.goToServer"));
        } else {
            p.button(
                Id::Submit,
                web!("auth.setup.goToServer"),
                self.link.is_none(),
                None,
            );
        }
    }

    /// Where an invite leads, or why it leads nowhere, like web InvitePage.
    fn invite_page(&self, p: &mut Pen) {
        let Some(Some(invite)) = &self.preview else {
            self.header(
                p,
                web!("auth.invite.unusableTitle"),
                web!("auth.invite.unusable"),
            );
            p.button(Id::Submit, web!("auth.invite.backToLogin"), true, None);
            return;
        };
        self.above(p);
        let from = tr_fmt!(
            "{} zaprasza Cię na serwer",
            "{} invites you to a server",
            "{} lädt Sie zu einem Server ein",
            invite.inviter
        );
        let face = view::identity(&invite.inviter).0;
        p.invite(
            &mark(&invite.server),
            (&initial(&invite.inviter), face),
            &from,
        );
        p.space(12);
        self.titles(p, &invite.server, &invite.description);
        let until = invite
            .expires
            .as_deref()
            .and_then(stellarr_client::chat_ops::agenda::clock::profile_date)
            .map(|date| tr_fmt!("Ważne do {}", "Valid until {}", "Gültig bis {}", date));
        let mut facts = Vec::new();
        if let Some(channel) = &invite.channel {
            facts.push(("hash", channel.as_str()));
        }
        if let Some(until) = &until {
            facts.push(("clock", until.as_str()));
        }
        if !facts.is_empty() {
            p.facts(&facts);
            p.space(24);
        }
        p.button(Id::Submit, web!("auth.invite.register"), true, None);
        p.space(7);
        p.button(Id::Account, web!("auth.invite.login"), false, None);
        p.space(7);
        let after = tr_fmt!(
            "Zaloguj się lub załóż konto, aby dołączyć do serwera {}.",
            "Log in or create an account to join {}.",
            "Loggen Sie sich ein oder erstellen Sie ein Konto, um {} beizutreten.",
            invite.server
        );
        p.text(&after, 12, FAINT, 17);
        p.space(21);
        p.foot();
        p.line_link(Id::Home, web!("auth.invite.backToLogin"));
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
        // A device the instance remembers answers first, as the web's button.
        if let Some((_, true)) = self.trust {
            p.button(Id::Trusted, web!("auth.mfa.useTrustedDevice"), false, None);
            p.space(21);
            p.divider(web!("auth.mfa.orCode"));
            p.space(24);
        }
        match way.map(|w| w.kind) {
            None => {
                self.remember_box(p);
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
                // Above the code, which goes as soon as its last digit is in.
                self.remember_box(p);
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

    /// The web's box to remember this device, when the step offers it.
    fn remember_box(&self, p: &mut Pen) {
        if let Some((days, _)) = self.trust {
            let label = tr_fmt!(
                "Nie pytaj o kod na tym urządzeniu przez {} dni",
                "Don't ask for a code on this device for {} days",
                "Auf diesem Gerät {} Tage lang nicht nach einem Code fragen",
                days
            );
            p.check(Id::Remember, &label, self.remember);
            p.space(16);
        }
    }

    /// The web title and description of setting a step up, which name an
    /// operator's reset when that is why.
    pub(super) fn enroll_titles(&self) -> (&'static str, &'static str) {
        if self.operator_reset {
            (
                web!("auth.enroll.recoveryTitle"),
                web!("auth.enroll.recoveryDescription"),
            )
        } else {
            (web!("auth.enroll.title"), web!("auth.enroll.description"))
        }
    }

    fn enroll_page(&self, p: &mut Pen) {
        let Some(state) = &self.enrollment else {
            return;
        };
        let (title, description) = self.enroll_titles();
        match state {
            Enrollment::Choose { email, passkey, .. } => {
                self.header(p, title, description);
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
                // A passkey is made from its row at once, so the box is
                // offered here as well as with the code.
                self.remember_box(p);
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
                self.remember_box(p);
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
            Enrollment::Enter(secret, qr) => {
                match secret {
                    Some(secret) => {
                        self.header(p, title, description);
                        if let Some(qr) = qr {
                            p.text(web!("auth.enroll.scan"), 14, BODY, 21);
                            p.space(13);
                            p.qr(qr);
                            p.space(16);
                        }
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
                        p.space(10);
                        let copy = if self.copied {
                            web!("auth.enroll.copied")
                        } else {
                            web!("auth.enroll.copy")
                        };
                        p.button(Id::Copy, copy, false, Some("copy"));
                        p.space(13);
                    }
                    None => self.header(p, title, web!("auth.enroll.emailDescription")),
                }
                // Above the code, which goes as soon as its last digit is in.
                self.remember_box(p);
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
                p.space(10);
                let copy = if self.copied {
                    web!("auth.codes.copied")
                } else {
                    web!("auth.codes.copy")
                };
                p.button(Id::Copy, copy, false, Some("copy"));
                p.space(10);
                p.button(
                    Id::Download,
                    web!("auth.codes.download"),
                    false,
                    Some("download"),
                );
                p.space(13);
                self.problem(p);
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

/// A fingerprint under its label, eight pairs a line, so it fits the column
/// and can be compared a line at a time.
fn fingerprint(p: &mut Pen, label: &str, fingerprint: &[u8; 32]) {
    let top = p.y;
    p.label(label, None, None);
    let lines: Vec<String> = fingerprint
        .chunks(8)
        .map(|chunk| {
            let pairs: Vec<String> = chunk.iter().map(|b| format!("{b:02X}")).collect();
            pairs.join(":")
        })
        .collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    p.plate(&lines, 13);
    // No secret: it is there to be compared with the administrator's.
    p.say(top, Kind::Copy, &format!("{label}: {}", lines.join(":")));
    p.space(16);
}
