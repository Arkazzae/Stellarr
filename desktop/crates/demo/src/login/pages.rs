//! What each account page shows, top to bottom, after the web's pages and
//! its AuthFrame. Making an account is in [joining], the second step in
//! [steps]. Pages the web does without are the address of the instance, its
//! certificate, an app that broke, and the mailed link pasted by hand.
use super::*;
use crate::accessibility::live::Kind;
use controls::Look;

/// The host part of an origin.
pub(super) fn host(origin: &str) -> &str {
    let rest = origin.split_once("://").map_or(origin, |(_, r)| r);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

impl Login {
    /// The lockup, the picture, the heading and the line that says why.
    pub(super) fn header(&self, p: &mut Pen, title: &str, description: &str) {
        if self.dialog.is_some() {
            // The card has a head of its own.
            p.head = Some((title.to_owned(), description.to_owned()));
        } else {
            self.header_with(p, title, description, |_| {});
        }
    }
    /// The same with something above the heading, such as where a flow is.
    pub(super) fn header_with(
        &self,
        p: &mut Pen,
        title: &str,
        description: &str,
        above: impl FnOnce(&mut Pen),
    ) {
        p.lockup();
        p.space(18);
        if let Some(name) = self.sticker() {
            p.sticker(name);
            p.space(18);
        }
        let start = p.y;
        above(p);
        if p.y > start {
            p.space(6);
        }
        p.heading(title);
        if !description.is_empty() {
            p.space(6);
            p.description(description);
        }
        p.space(24);
    }

    /// A field of a form, with the room after it.
    pub(super) fn field(
        &self,
        p: &mut Pen,
        f: Field,
        label: &str,
        placeholder: &str,
        hint: Option<&str>,
    ) {
        p.label(label, None, None);
        self.boxed(p, f, placeholder);
        if let Some(hint) = hint {
            p.describe(Id::Field(f), hint);
            p.space(7);
            p.hint(hint);
        }
        p.space(16);
    }
    /// The box of a field, under a label of its own.
    pub(super) fn boxed(&self, p: &mut Pen, f: Field, placeholder: &str) {
        let shown = self.shown_value(f);
        p.input(self.input(f, &shown, placeholder));
    }
    /// A password that is being chosen, with what it is worth.
    pub(super) fn new_password(&self, p: &mut Pen, label: &str) {
        self.field(p, Field::Password, label, "", None);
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
        p.space(16);
    }

    /// The form's message, before its main button.
    pub(super) fn problem(&self, p: &mut Pen) {
        if let Some((field, message)) = &self.problem
            && !matches!(field, Some(Field::Invite | Field::Setup))
        {
            p.error(message);
            p.space(16);
        }
    }
    /// The form's main button, which says what it waits for.
    pub(super) fn primary(&self, p: &mut Pen, label: &str, pending: &str) {
        let label = if self.busy { pending } else { label };
        p.button(Id::Submit, label, Look::Primary, None);
    }
    /// The way out of a wait for the browser, or for a passkey: neither
    /// tells the app when the person has given up there.
    pub(super) fn way_out(&self, p: &mut Pen) {
        p.space(10);
        let label = tr!("Anuluj", "Cancel", "Abbrechen");
        p.button_off(Id::Cancel, label, Look::Plain, None, false);
    }

    pub(super) fn compose(&self, p: &mut Pen) {
        match self.page {
            // Drawn whole by draw_instead.
            Page::Loading | Page::Stopped(_) => {}
            Page::Instance => self.instance(p),
            Page::SignIn => self.sign_in(p),
            Page::Register => self.register_page(p),
            Page::Setup => self.setup_page(p),
            Page::Server => self.server_page(p),
            Page::Founded => self.founded_page(p),
            Page::Checking => self.header(
                p,
                web!("auth.invite.checkingTitle"),
                web!("auth.invite.checking"),
            ),
            Page::Invite => self.invite_page(p),
            Page::Certificate => self.certificate_page(p),
            Page::Offline => {
                self.header(
                    p,
                    web!("auth.offline.title"),
                    web!("auth.offline.description"),
                );
                self.primary(p, web!("auth.offline.retry"), web!("auth.offline.retry"));
            }
            Page::Failed => {
                // The heading says what happened, the sentence what to do
                // next, as on the web's outcome pages.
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
            Page::Redeem => {
                self.header(
                    p,
                    web!("auth.recover.title"),
                    web!("auth.recover.description"),
                );
                let label = web!("auth.recover.credential");
                self.field(p, Field::Recovery, label, "", None);
                self.problem(p);
                self.primary(p, web!("auth.recover.submit"), web!("auth.mfa.pending"));
                p.space(24);
                p.link(Id::Home, web!("auth.recover.back"));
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
                p.space(24);
                p.foot();
                p.foot_link(Id::Home, web!("auth.forgot.return"));
            }
            Page::Sent => self.sent_page(p),
            Page::Reset => {
                self.header(p, web!("auth.reset.title"), web!("auth.reset.description"));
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
                        "Fügen Sie den ganzen Link oder nur den Code an seinem Ende ein."
                    )),
                );
                self.new_password(p, web!("auth.reset.newPassword"));
                self.problem(p);
                self.primary(p, web!("auth.reset.submit"), web!("auth.reset.pending"));
                p.space(24);
                p.link(Id::Home, web!("auth.forgot.return"));
            }
            Page::Changed => {
                self.header(
                    p,
                    web!("auth.reset.successTitle"),
                    web!("auth.reset.success"),
                );
                self.primary(p, web!("auth.reset.goLogin"), web!("auth.reset.goLogin"));
            }
            Page::Challenge => self.challenge_page(p),
            Page::Enroll => self.enroll_page(p),
            Page::Key => self.key_page(p),
            Page::Password => self.password_page(p),
            Page::Provider => self.provider_page(p),
            Page::Browser => self.browser_page(p),
            Page::Codes => self.codes_page(p),
        }
    }

    fn instance(&self, p: &mut Pen) {
        let from = self.invited.from.as_deref().map(host);
        let description = match from {
            Some(from) if self.app_gone() => tr_fmt!(
                "To zaproszenie prowadzi do innej instancji Stellarr. Połączenie z {} się zakończyło.",
                "This invite leads to another Stellarr instance. The connection to {} has ended.",
                "Diese Einladung führt zu einer anderen Stellarr-Instanz. Die Verbindung zu {} wurde beendet.",
                from
            ),
            Some(from) if self.invited.invite.is_some() => tr_fmt!(
                "To zaproszenie prowadzi do innej instancji Stellarr. Aplikacja łączy się z jedną naraz, więc rozłączy się z {}.",
                "This invite leads to another Stellarr instance. The app connects to one at a time, so it will disconnect from {}.",
                "Diese Einladung führt zu einer anderen Stellarr-Instanz. Die App verbindet sich immer nur mit einer und trennt daher die Verbindung zu {}.",
                from
            ),
            _ => tr!(
                "Wpisz adres instancji Stellarr, na której masz konto albo zaproszenie.",
                "Enter the address of the Stellarr instance where you have an account or an invite.",
                "Geben Sie die Adresse der Stellarr-Instanz ein, auf der Sie ein Konto oder eine Einladung haben."
            )
            .into(),
        };
        self.header(
            p,
            tr!(
                "Połącz z serwerem",
                "Connect to a server",
                "Mit einem Server verbinden"
            ),
            &description,
        );
        self.call_line(p);
        let label = tr!("Adres serwera", "Server address", "Serveradresse");
        self.field(p, Field::Origin, label, "https://…", None);
        self.problem(p);
        self.primary(
            p,
            tr!("Dalej", "Continue", "Weiter"),
            tr!("Łączenie…", "Connecting…", "Verbindung wird hergestellt…"),
        );
        if let Some(from) = from {
            p.space(24);
            p.foot();
            let label = tr_fmt!("Wróć do {}", "Back to {}", "Zurück zu {}", from);
            p.foot_link(Id::Cancel, &label);
        }
    }

    fn sign_in(&self, p: &mut Pen) {
        let named = self.facts.as_ref().map(|f| f.name.as_str());
        let description = match (&self.joining, named) {
            // Here signing in joins the server at once.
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
        // The form waits for what the instance offers, and after a sign-in
        // for the app.
        if self.checking() {
            p.checking(web!("auth.login.checking"));
            return;
        }
        if let Some(version) = self.facts.as_ref().and_then(|f| f.older) {
            p.note(&crate::old_server::before_signing_in(version));
            p.space(16);
        }
        let label = web!("auth.login.identifier");
        self.field(p, Field::Identifier, label, "", None);
        let forgot = (Id::Forgot, web!("auth.login.forgot"));
        p.label(web!("auth.password"), None, Some(forgot));
        self.boxed(p, Field::Password, "");
        p.space(16);
        p.check(Id::Keep, web!("auth.login.keepSignedIn"), self.keep);
        p.space(16);
        self.problem(p);
        let pending = if self.browser {
            in_browser()
        } else {
            web!("auth.login.pending")
        };
        self.primary(p, web!("auth.login.submit"), pending);
        if self.browser {
            self.way_out(p);
        }
        self.other_ways_in(p);
        p.space(24);
        p.foot();
        match named {
            Some(name) => p.said(&language::filled(
                web_form!("auth.login.inviteOnlyNamed"),
                &[("instance", name)],
            )),
            None => p.said(web!("auth.login.inviteOnly")),
        }
        p.space(10);
        if !self.invite_open {
            p.foot_link(Id::Invite, web!("auth.login.haveInvite"));
            return;
        }
        p.foot_label(web!("auth.invite.linkLabel"));
        let shown = self.shown_value(Field::Invite);
        let example = format!("{}/invite/…", host(&self.origin));
        let field = self.input(Field::Invite, &shown, &example);
        p.joined(field, Id::Invite, web!("auth.invite.open"));
        if let Some((Some(Field::Invite), message)) = &self.problem {
            p.space(7);
            p.error(message);
        }
    }
    /// A passkey where the instance takes one, then each identity provider
    /// in the server's order, under its own name and read out as signing in
    /// with it.
    fn other_ways_in(&self, p: &mut Pen) {
        let facts = self.facts.as_ref();
        let providers = facts.map_or(&[][..], |f| &f.providers);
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
        let mut ways: Vec<(Id, &str, &str, &str)> = Vec::new();
        if PASSKEYS && facts.is_some_and(|f| f.passkey) {
            let (name, spoken) = (web!("auth.login.passkey"), web!("auth.login.passkeyFull"));
            ways.push((Id::Passkey, name, spoken, "key"));
        }
        for (i, provider) in providers.iter().enumerate() {
            ways.push((Id::Provider(i), provider.name.as_str(), &spoken[i], "login"));
        }
        if !ways.is_empty() {
            p.space(24);
            p.divider(web!("auth.login.or"));
            p.space(24);
            p.alternatives(&ways);
        }
    }

    /// The link to a new password is on its way.
    fn sent_page(&self, p: &mut Pen) {
        let address = self.value(Field::Email).trim();
        let description = match self.facts.as_ref().map(|f| f.name.as_str()) {
            Some(instance) => language::filled(
                web_form!("auth.forgot.sentNamed"),
                &[("address", address), ("instance", instance)],
            ),
            None => language::filled(web_form!("auth.forgot.sent"), &[("address", address)]),
        };
        self.header(p, web!("auth.forgot.sentTitle"), &description);
        let wait = self.wait();
        let label = if wait > 0 {
            tr_fmt!(
                "Wyślij ponownie za {} s",
                "Send again in {} s",
                "Schicken Sie wieder in {} s",
                wait
            )
        } else {
            web!("auth.forgot.resend").into()
        };
        p.button_off(Id::Send, &label, Look::Plain, None, self.busy || wait > 0);
        p.space(10);
        if let Some((_, message)) = &self.problem {
            p.error(message);
            p.space(10);
        }
        p.hint(web!("auth.forgot.nothingCame"));
        p.space(10);
        p.small_link(Id::Forgot, web!("auth.forgot.otherAddress"));
        p.space(24);
        p.foot();
        p.foot_link(Id::Home, web!("auth.forgot.return"));
        // The mailed link opens in the browser; it works here as well.
        p.space(10);
        p.link(
            Id::Mail,
            tr!(
                "Wklej link z wiadomości",
                "Paste the link from the email",
                "Link aus der E-Mail einfügen"
            ),
        );
    }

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
                    "Certyfikatu serwera {} nie wystawił zaufany urząd certyfikacji. Zanim mu zaufasz, porównaj poniższy odcisk z\u{a0}odciskiem od administratora serwera.",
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
                    Look::Primary,
                    None,
                );
                p.space(8);
                p.link(Id::Change, change);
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
                p.button(Id::Change, change, Look::Primary, None);
                p.space(24);
                p.said(
                    tr!(
                        "Zaufaj nowemu tylko wtedy, gdy jego odcisk zgadza się z odciskiem od administratora serwera.",
                        "Trust the new one only if its fingerprint matches the one from the server's administrator.",
                        "Vertrauen Sie dem neuen nur, wenn sein Fingerabdruck mit dem des Server-Administrators übereinstimmt."
                    ),
                );
                p.space(12);
                p.button(
                    Id::Trust,
                    tr!(
                        "Zaufaj nowemu certyfikatowi",
                        "Trust the new certificate",
                        "Dem neuen Zertifikat vertrauen"
                    ),
                    Look::Plain,
                    None,
                );
            }
        }
    }
}

/// What a page says while the person is at a provider in their browser.
pub(super) fn in_browser() -> &'static str {
    tr!(
        "Potwierdź w przeglądarce…",
        "Confirm in your browser…",
        "Im Browser bestätigen…"
    )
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
    p.plate(&lines, 400);
    // No secret: it is there to be compared with the administrator's.
    p.say(top, Kind::Copy, &format!("{label}: {}", lines.join(":")));
    p.space(16);
}
