//! Accounts and the way to one, after the web's RegisterScreen, SetupPage and
//! InvitePage: an invite read and accepted, an account made with it, and an
//! instance set up by its owner in three steps.
use super::*;
use controls::Look;
use pen::{Chip, End, Tile, Under};

/// The guide to letting friends in, which a link to a local address needs.
pub(super) const GUIDE: &str = "https://github.com/Arkazzae/Stellarr#inviting-friends";

/// The first invite of a new instance.
pub(super) enum Link {
    Making,
    Ready(String),
    Failed,
}

impl Login {
    /// The owner's account and first server exist; the last setup step shows
    /// the first invite until the owner moves on.
    pub fn founding(&mut self) {
        // A second step the instance asked for may come between.
        if self.busy && (self.page == Page::Server || self.second_step()) {
            self.owner_exists();
            self.link = Link::Making;
            self.go(Page::Founded);
        }
    }
    /// That invite's link, when one could be made.
    pub fn founded(&mut self, link: Option<String>) {
        if self.page == Page::Founded {
            self.link = link.map_or(Link::Failed, Link::Ready);
            self.access_scope = accessibility::fresh_scope();
        }
    }

    /// Opens the field for an invite, or reads the one in it.
    pub(super) fn invite(&mut self) -> Option<LoginAction> {
        if !self.invite_open {
            self.invite_open = true;
            self.focus.focused = Some(Id::Field(Field::Invite));
            self.reveal(Id::Field(Field::Invite));
            return None;
        }
        match check::invite_code(self.value(Field::Invite)) {
            Some(code) => {
                self.set(Field::Invite, &code);
                self.read_invite()
            }
            None => self.fail(Field::Invite, web!("auth.invite.notALink")),
        }
    }
    pub(super) fn read_invite(&mut self) -> Option<LoginAction> {
        let code = self.value(Field::Invite).to_owned();
        self.go(Page::Checking);
        self.sending();
        Some(LoginAction::Connect {
            access: Access::Invite { code },
            origin: self.origin.clone(),
            username: String::new(),
            password: String::new(),
        })
    }
    /// Remembers the invite on screen, so signing in joins its server.
    pub(super) fn remember_invite(&mut self) {
        if let Some(invite) = &self.preview {
            let code = self.value(Field::Invite).to_owned();
            self.joining = Some((code, invite.server.clone()));
        }
    }

    /// Signs in through an identity provider in the browser, or makes an
    /// account there.
    pub(super) fn provider(&mut self, i: usize) -> Option<LoginAction> {
        let provider = self.facts.as_ref()?.providers.get(i)?.clone();
        if self.page == Page::Register {
            // The account is made in the browser, which keeps the provider's
            // answer; the app signs in once it exists. The web keeps an
            // invite per tab, so the browser asks for the link again.
            self.problem = None;
            self.notice = tr_fmt!(
                "W przeglądarce wybierz „Mam link zaproszenia” i wklej link, aby dokończyć zakładanie konta. Potem zaloguj się tutaj przez {}.",
                "In the browser, choose “I have an invite link” and paste the link to finish creating the account. Then log in here with {}.",
                "Wählen Sie im Browser „Ich habe einen Einladungslink“ und fügen Sie den Link ein, um die Registrierung abzuschließen. Melden Sie sich dann hier mit {} an.",
                provider.name
            );
            return Some(LoginAction::Open(provider.sign_up_url(&self.origin)));
        }
        if self.page == Page::Invite {
            // The sign-in page waits for the browser.
            self.remember_invite();
            self.go(Page::SignIn);
        }
        self.sending();
        self.browser = true;
        Some(LoginAction::Connect {
            access: Access::Provider {
                login: provider.login,
                join: self.joining.as_ref().map(|(code, _)| code.clone()),
            },
            origin: self.origin.clone(),
            username: String::new(),
            password: String::new(),
        })
    }

    /// The second setup step: the first server, checked like the web form.
    pub(super) fn found(&mut self) -> Option<LoginAction> {
        if !check::password_length(self.value(Field::Password)) {
            self.go(Page::Setup);
            return self.fail(Field::Password, web!("auth.password.length"));
        }
        let name = self.value(Field::Server).trim().to_owned();
        if name.is_empty() || name.encode_utf16().count() > 80 {
            return self.fail(Field::Server, web!("auth.setup.invalidName"));
        }
        let description = self.value(Field::About).trim().to_owned();
        if description.encode_utf16().count() > 280 {
            return self.fail(Field::About, web!("auth.setup.serverRefused"));
        }
        let text = check::channel(self.value(Field::Text));
        if !check::valid_channel(&text) {
            return self.fail(Field::Text, web!("auth.setup.invalidChannel"));
        }
        let voice = self.voice.then(|| check::channel(self.value(Field::Voice)));
        if let Some(voice) = &voice {
            if !check::valid_channel(voice) {
                return self.fail(Field::Voice, web!("auth.setup.invalidChannel"));
            }
            if *voice == text {
                return self.fail(Field::Voice, web!("auth.setup.collision"));
            }
        }
        let access = Access::Found {
            email: self.value(Field::Email).trim().to_owned(),
            display_name: self.value(Field::Display).trim().to_owned(),
            code: Secret::new(self.value(Field::Setup).trim().to_owned()),
            server: Box::new(Plan {
                name,
                description,
                text,
                voice,
            }),
        };
        let username = self.value(Field::Username).trim().to_owned();
        self.request(access, username)
    }

    /// The fields of a new account, with a line under the name that shows how
    /// others will see it.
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
        let under = if login.is_empty() {
            web!("auth.register.previewLogin")
        } else {
            login
        };
        p.chip(Chip {
            tile: Tile::Face {
                name: if name.is_empty() { login } else { name },
                color: view::identity(if login.is_empty() { name } else { login }).0,
                small: false,
            },
            name: if name.is_empty() {
                web!("auth.register.previewName")
            } else {
                name
            },
            stand_in: name.is_empty(),
            under: Under::Login(&format!("@{under}")),
            end: Some(End::Tag(tag)),
            preview: true,
        });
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
        self.new_password(p, web!("auth.password"));
    }

    pub(super) fn register_page(&self, p: &mut Pen) {
        let description = match &self.preview {
            Some(invite) => tr_fmt!(
                "Po założeniu od razu dołączysz do serwera {}. Zaprasza {}.",
                "Once it is created, you join {} right away. {} invited you.",
                "Nach der Registrierung treten Sie {} bei. Die Einladung stammt von {}.",
                invite.server,
                invite.inviter
            ),
            None => web!("auth.register.description").into(),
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
        p.space(24);
        p.foot();
        p.said(web!("auth.register.haveAccount"));
        p.space(10);
        p.foot_link(Id::Home, web!("auth.register.logIn"));
    }
    /// The providers that may make accounts, each a wide button under the
    /// form, and what to do once the browser is open.
    fn sign_ups(&self, p: &mut Pen) {
        let providers = self.facts.as_ref().map_or(&[][..], |f| &f.providers);
        let mut offered = providers.iter().enumerate().filter(|(_, p)| p.sign_up);
        let Some(first) = offered.next() else {
            return;
        };
        p.space(24);
        p.divider(web!("auth.login.or"));
        p.space(24);
        for (n, (i, provider)) in std::iter::once(first).chain(offered).enumerate() {
            if n > 0 {
                p.space(10);
            }
            let label = tr_fmt!(
                "Załóż przez dostawcę {}, bez hasła",
                "Create with {}, no password",
                "Erstellen Sie mit {}, kein Passwort",
                provider.name
            );
            p.button(Id::Provider(i), &label, Look::Plain, Some("login"));
        }
        if !self.notice.is_empty() {
            p.space(16);
            p.notice(&self.notice);
        }
    }

    fn step_line(p: &mut Pen, step: usize, name: &str) {
        let label = tr_fmt!("Krok {} z 3", "Step {} of 3", "Schritt {} von 3", step);
        p.steps(step, &label, name);
    }
    /// The first step: the owner's account, which the code from the
    /// server's log entitles to.
    pub(super) fn setup_page(&self, p: &mut Pen) {
        let description = tr_fmt!(
            "To pierwsze konto pod adresem {}. Będzie mieć pełny dostęp do instancji i panelu Cockpit.",
            "The first account on {}. It gets full access to the instance and to Cockpit.",
            "Das erste Konto auf {}. Es erhält vollen Zugriff auf die Instanz und auf Cockpit.",
            pages::host(&self.origin)
        );
        self.header_with(p, web!("auth.setup.ownerTitle"), &description, |p| {
            Self::step_line(p, 1, web!("auth.setup.stepOwner"))
        });
        self.field(
            p,
            Field::Setup,
            web!("auth.setup.code"),
            "XXXX-XXXX-XXXX",
            Some(web!("auth.setup.codeHint")),
        );
        // The code is first and the form is long: its refusal is said beside it.
        if let Some((Some(Field::Setup), message)) = &self.problem {
            p.error(message);
            p.space(16);
        }
        self.account(p, web!("auth.setup.ownerTag"));
        self.problem(p);
        let next = web!("auth.setup.continue");
        self.primary(p, next, next);
    }
    /// The second: the first server, with a line that shows it.
    pub(super) fn server_page(&self, p: &mut Pen) {
        self.header_with(
            p,
            web!("auth.setup.serverTitle"),
            web!("auth.setup.serverDescription"),
            |p| Self::step_line(p, 2, web!("auth.setup.stepServer")),
        );
        let name = self.value(Field::Server).trim();
        let named = |f| {
            let typed = check::channel(self.value(f));
            if typed.is_empty() {
                web!("auth.setup.channelPlaceholder").to_owned()
            } else {
                typed
            }
        };
        let (text, voice) = (named(Field::Text), named(Field::Voice));
        let mut channels = vec![("hash", text.as_str())];
        if self.voice {
            channels.push(("speaker", &voice));
        }
        p.chip(Chip {
            tile: Tile::Server { name, large: false },
            name: if name.is_empty() {
                web!("auth.setup.emptyName")
            } else {
                name
            },
            stand_in: name.is_empty(),
            under: Under::Channels(channels),
            end: Some(End::Tag(web!("auth.setup.preview"))),
            preview: true,
        });
        p.space(24);
        self.field(
            p,
            Field::Server,
            web!("auth.setup.name"),
            web!("auth.setup.namePlaceholder"),
            None,
        );
        let optional = Some(web!("auth.setup.optional"));
        p.label(web!("auth.setup.descriptionLabel"), optional, None);
        self.boxed(p, Field::About, web!("auth.setup.descriptionPlaceholder"));
        p.space(16);
        let hint = Some(web!("auth.setup.channelHint"));
        self.field(p, Field::Text, web!("auth.setup.textChannel"), "", hint);
        p.switch(Id::Voice, web!("auth.setup.voice"), self.voice);
        p.space(16);
        if self.voice {
            self.field(p, Field::Voice, web!("auth.setup.voiceChannel"), "", None);
        }
        self.problem(p);
        self.primary(p, web!("auth.setup.create"), web!("auth.setup.pending"));
        p.space(24);
        p.link(Id::Back, web!("auth.setup.back"));
    }
    /// The third: the first invite to pass on, then the server.
    pub(super) fn founded_page(&self, p: &mut Pen) {
        let description = tr_fmt!(
            "Serwer {} jest gotowy.",
            "The server {} is ready.",
            "Der Server {} ist bereit.",
            self.value(Field::Server).trim()
        );
        self.header_with(p, web!("auth.setup.inviteTitle"), &description, |p| {
            Self::step_line(p, 3, web!("auth.setup.stepInvite"))
        });
        let link = match &self.link {
            Link::Failed => None,
            Link::Making => Some(web!("auth.setup.inviteMaking")),
            Link::Ready(link) => Some(link.as_str()),
        };
        let code = link.and_then(check::local_invite);
        if let Some(link) = link {
            let label = if code.is_some() {
                web!("auth.invite.codeLabel")
            } else {
                web!("auth.invite.linkLabel")
            };
            p.label(label, None, None);
            let (label, icon, look) = if self.copied {
                (web!("auth.setup.copied"), "check", Look::Plain)
            } else {
                (web!("auth.setup.copy"), "copy", Look::Primary)
            };
            let shown = code.as_deref().unwrap_or(link);
            let off = self.busy || matches!(self.link, Link::Making);
            p.output(shown, Id::Copy, label, icon, look, off);
            p.space(7);
            if code.is_some() {
                p.hint_link(
                    web!("auth.setup.localInvite"),
                    Id::Guide,
                    web!("auth.setup.configureAccess"),
                );
            } else {
                p.hint(web!("auth.setup.inviteHint"));
            }
        } else {
            p.error(web!("auth.setup.inviteFailed"));
        }
        p.space(24);
        self.problem(p);
        let look = if link.is_none() {
            Look::Primary
        } else {
            Look::Plain
        };
        p.button(Id::Submit, web!("auth.setup.goToServer"), look, None);
    }

    /// Where an invite leads and how to accept it, or that it leads nowhere.
    pub(super) fn invite_page(&self, p: &mut Pen) {
        let Some(invite) = &self.preview else {
            self.header(
                p,
                web!("auth.invite.unusableTitle"),
                web!("auth.invite.unusable"),
            );
            let back = web!("auth.invite.backToLogin");
            p.button(Id::Submit, back, Look::Primary, None);
            return;
        };
        let from = tr_fmt!(
            "{} zaprasza Cię na serwer",
            "{} invites you to a server",
            "{} lädt Sie zu einem Server ein",
            invite.inviter
        );
        self.header_with(p, &invite.server, &invite.description, |p| {
            let server = Tile::Server {
                name: &invite.server,
                large: true,
            };
            let inviter = Tile::Face {
                name: &invite.inviter,
                color: pen::face_color(&invite.color, &invite.inviter),
                small: true,
            };
            p.invite(&server, &inviter, &from)
        });
        let until = invite
            .expires
            .as_deref()
            .and_then(stellarr_client::chat_ops::agenda::clock::profile_date)
            .map(|date| tr_fmt!("Ważne do {}", "Valid until {}", "Gültig bis {}", date));
        let facts: Vec<_> = [("hash", &invite.channel), ("clock", &until)]
            .into_iter()
            .filter_map(|(icon, fact)| Some((icon, fact.as_deref()?)))
            .collect();
        if !facts.is_empty() {
            p.facts(&facts);
            p.space(24);
        }
        let register = web!("auth.invite.register");
        p.button(Id::Submit, register, Look::Primary, None);
        p.space(10);
        p.button(Id::Account, web!("auth.invite.login"), Look::Plain, None);
        let providers = self.facts.as_ref().map_or(&[][..], |f| &f.providers);
        for (i, provider) in providers.iter().enumerate() {
            let label = tr_fmt!(
                "Dołącz przez {}",
                "Join with {}",
                "Mit {} beitreten",
                provider.name
            );
            p.space(10);
            p.button(Id::Provider(i), &label, Look::Plain, Some("login"));
        }
        p.space(24);
        p.hint(&tr_fmt!(
            "Zaloguj się lub załóż konto, aby dołączyć do serwera {}.",
            "Log in or create an account to join {}.",
            "Loggen Sie sich ein oder erstellen Sie ein Konto, um {} beizutreten.",
            invite.server
        ));
    }
}
